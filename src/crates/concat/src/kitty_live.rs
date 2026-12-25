// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Clips Kitty: live edits on the project on screen (PATCHES.md, section
//! 16): `host.live_read` and `host.live_apply`, two of the host's own
//! methods (embed.rs), so only the embedding host, which holds the embed
//! token, can call them.
//!
//! Clips Kitty changes the project it shows - a new layout from its Layout
//! picker, later its animations and its panels' edits - without closing
//! the editor: the change lands on screen, as ONE step of the editor's own
//! undo history, with the person's unsaved edits kept.
//!
//! The API's server answers on a thread of its own and the window's state
//! never leaves the event loop's thread, so a call is handed to the event
//! loop with `slint::invoke_from_event_loop` and its answer comes back over
//! a channel while the server's thread waits, at most [`PATIENCE`]. That
//! hop is Concat's live-mode pull request's (#601, by Irvingouj, its
//! `live.rs`), as are `Studio::try_apply`, `Session::snapshot` and
//! `Editor::from_project`, which this uses.
//!
//! `host.live_apply {path, rev, job, command}`: one Concat command (a
//! `batch`, or Clips Kitty's `kittyPatch`) applied to the project on
//! screen. In order, it is refused:
//!
//! 1. `not_shown` when the project on screen is not `path`;
//! 2. `export` while an export runs;
//! 3. `sheet` while a sheet or dialog is up (Export, Settings, the project
//!    sheet, relink, a confirmation, the Captions sheet);
//! 4. `drag` while a pointer gesture is in flight (a clip drag or trim, a
//!    stage move, a drop from the bin; a panel divider is not one: it
//!    moves no part of the project, and upstream keeps its press after the
//!    release, so it would refuse every edit after one divider drag);
//!
//! then whatever is still being typed in a field lands (`land_typing`),
//! and then:
//!
//! 5. a `job` id already applied (one of the last [`JOBS_KEPT`]) answers as
//!    it did then and applies nothing, so a resend is safe;
//! 6. `conflict`, with the editor's `rev`, when `rev` is not the editor's
//!    revision; words that landed just now are no conflict for an edit made
//!    for the revision before them that names none of their clips;
//! 7. `failed`, in the edit layer's own sentence, when the editor refuses
//!    the command.
//!
//! Otherwise it is applied, the window published, and the answer is
//! `{rev_before, rev_after, created_id, can_undo, ui_micros}`. A refusal is
//! an answer too: `{code, message, rev?}`. A command that does not read
//! as one is `not_allowed` before anything is handed to the window.
//! `{"$probe": "<path>"}` in place of a file is probed here, on the
//! server's thread, as `media.import` probes one.
//!
//! No notice is raised for these edits: Clips Kitty says what it did in
//! its own window.
//!
//! `host.live_read {path, what}`: `what` lists `document`, `playhead` and
//! `selection` (all three when left out). On the event loop only the cheap
//! part runs - a snapshot of the session (its timelines shared, not
//! copied), the revision, the playhead and the selection - and the
//! document is written out back on the server's thread. Reads are allowed
//! during an export, a sheet or a drag. The answer is `{rev, ui_micros,
//! jobs, document?, playhead?, selection?}`, `jobs` being the ids of the
//! last edits applied.
//!
//! `ui_micros` is how long the call held the event loop's thread.

#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use concat_api::wire;
use concat_doc::commands::Command as DocCommand;
use serde_json::{Map, Value, json};
use slint::ComponentHandle;

use crate::host::Shell;
use crate::studio::{Gesture, Studio, same_folder};

/// How long a caller waits for the window to answer.
const PATIENCE: Duration = Duration::from_secs(10);

/// How many applied jobs are remembered, so a resend is answered and not
/// applied twice.
pub(crate) const JOBS_KEPT: usize = 32;

/// The window's revision as it last published (studio/publish.rs), for
/// `host.state`.
static REVISION: AtomicU64 = AtomicU64::new(0);

/// The project and its document's revision when the count last moved.
static SEEN: Mutex<Option<(String, u64)>> = Mutex::new(None);

/// The window's revision: a count that moves on with every change to the
/// document - each edit, undo and redo, and each project opened or
/// closed - so an edit made for one revision is refused at another. The
/// document's own revision counts the changes of one session only, so the
/// count is kept here, moved on whenever the project or its revision is
/// not the one seen last. Called by every publish (studio/publish.rs) and
/// by each live call.
pub(crate) fn observe(studio: &Studio) -> u64 {
    let now = studio
        .session
        .as_ref()
        .map(|session| (session.path().to_owned(), session.document().revision().0));
    let mut seen = SEEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if *seen != now {
        *seen = now;
        REVISION.fetch_add(1, Ordering::Relaxed);
    }
    REVISION.load(Ordering::Relaxed)
}

/// The revision `host.state` reports.
pub(crate) fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

/// Why a live call was refused: a code the host matches on, words for the
/// log, and for a conflict the editor's revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub code: &'static str,
    pub message: String,
    pub rev: Option<u64>,
}

impl Refusal {
    fn new(code: &'static str, message: impl Into<String>) -> Refusal {
        Refusal {
            code,
            message: message.into(),
            rev: None,
        }
    }

    /// The refusal as the host is answered.
    pub(crate) fn answer(&self) -> Value {
        let mut answer = json!({ "code": self.code, "message": self.message });
        if let Some(rev) = self.rev {
            answer["rev"] = json!(rev);
        }
        answer
    }
}

fn not_shown(path: &str) -> Refusal {
    Refusal::new("not_shown", format!("{path} is not the project on screen"))
}

fn closing() -> Refusal {
    Refusal::new("failed", "the window is closing")
}

/// What the window is doing, as the guards see it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Window {
    /// The project on screen is the one asked about.
    pub shown: bool,
    /// An export is running.
    pub exporting: bool,
    /// A sheet or dialog is up.
    pub sheet: bool,
    /// A pointer gesture is in flight.
    pub drag: bool,
}

/// The guards, in order: `writes` for an edit; a read needs only the
/// project to be the one on screen.
pub(crate) fn guard(window: Window, path: &str, writes: bool) -> Result<(), Refusal> {
    if !window.shown {
        return Err(not_shown(path));
    }
    if !writes {
        return Ok(());
    }
    if window.exporting {
        return Err(Refusal::new("export", "an export is running"));
    }
    if window.sheet {
        return Err(Refusal::new("sheet", "a sheet or dialog is open"));
    }
    if window.drag {
        return Err(Refusal::new("drag", "something is being dragged"));
    }
    Ok(())
}

/// An edit made for revision `asked` lands only at that revision; none
/// asked means any.
pub(crate) fn check_rev(asked: Option<u64>, now: u64) -> Result<(), Refusal> {
    match asked {
        Some(asked) if asked != now => Err(Refusal {
            code: "conflict",
            message: format!("the editor is at rev {now}; this change was made for rev {asked}"),
            rev: Some(now),
        }),
        _ => Ok(()),
    }
}

/// The jobs applied lately and what each was answered.
#[derive(Default)]
pub(crate) struct Jobs {
    kept: VecDeque<(String, Value)>,
}

impl Jobs {
    /// What `job` was answered, when it was applied lately.
    pub(crate) fn answer_for(&self, job: &str) -> Option<Value> {
        self.kept
            .iter()
            .find(|(id, _)| id == job)
            .map(|(_, answer)| answer.clone())
    }

    /// `job` was applied and answered `answer`.
    pub(crate) fn remember(&mut self, job: &str, answer: Value) {
        self.kept.push_back((job.to_owned(), answer));
        while self.kept.len() > JOBS_KEPT {
            self.kept.pop_front();
        }
    }

    /// The jobs remembered, oldest first.
    pub(crate) fn ids(&self) -> Vec<String> {
        self.kept.iter().map(|(id, _)| id.clone()).collect()
    }
}

fn jobs() -> MutexGuard<'static, Jobs> {
    static JOBS: OnceLock<Mutex<Jobs>> = OnceLock::new();
    JOBS.get_or_init(|| Mutex::new(Jobs::default()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A `host.live_apply`, read.
#[derive(Debug)]
pub(crate) struct Apply {
    pub path: String,
    pub rev: Option<u64>,
    pub job: Option<String>,
    pub command: Asked,
}

/// The edit asked for: one of the API's commands (its JSON, as
/// `edit.apply` takes it), made into the document's own on the window,
/// where the document is; or a command already the document's own (a
/// `kittyPatch`, a file probed for `addMedia`).
// Made once per edit and dropped after it, as upstream says of its
// own commands: no box needed.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub(crate) enum Asked {
    Wire(wire::Command),
    Doc(DocCommand),
}

fn path_of(params: &Value) -> Result<String, Refusal> {
    params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| Refusal::new("not_allowed", "path is the project's folder"))
}

/// Reads a `host.live_apply`'s params; `probe` describes a file named by
/// `{"$probe": path}`. Nothing here touches the window.
pub(crate) fn parse_apply(
    params: &Value,
    probe: impl Fn(&str) -> Result<concat_doc::model::Media, String>,
) -> Result<Apply, Refusal> {
    let path = path_of(params)?;
    let rev = match params.get("rev") {
        None | Some(Value::Null) => None,
        Some(rev) => Some(
            rev.as_u64()
                .ok_or_else(|| Refusal::new("not_allowed", "rev is a whole number"))?,
        ),
    };
    let job = match params.get("job") {
        None | Some(Value::Null) => None,
        Some(Value::String(job)) if !job.is_empty() => Some(job.clone()),
        Some(_) => return Err(Refusal::new("not_allowed", "job is a name")),
    };
    let command = match params.get("command") {
        Some(command @ Value::Object(_)) => command.clone(),
        _ => {
            return Err(Refusal::new(
                "not_allowed",
                "command is one of the editor's commands",
            ));
        }
    };
    let op = command.get("op").and_then(Value::as_str).unwrap_or("");
    let command = if op == "kittyPatch" {
        // Probed here, off the window's thread.
        let probed = wire::probe_patch(&command).map_err(|why| Refusal::new("failed", why))?;
        Asked::Doc(DocCommand::KittyPatch {
            patch: command,
            probed,
        })
    } else if op == "addMedia"
        && let Some(path) = command
            .get("item")
            .and_then(|item| item.get("$probe"))
            .and_then(Value::as_str)
    {
        if command["item"]
            .as_object()
            .is_some_and(|item| item.len() != 1)
        {
            return Err(Refusal::new("failed", "$probe stands alone, naming a file"));
        }
        let media = probe(path).map_err(|why| Refusal::new("failed", why))?;
        Asked::Doc(DocCommand::AddMedia { media })
    } else {
        let wanted = serde_json::from_value::<wire::Command>(command).map_err(|error| {
            Refusal::new(
                "not_allowed",
                format!("that is not a command the editor knows: {error}"),
            )
        })?;
        Asked::Wire(wanted)
    };
    Ok(Apply {
        path,
        rev,
        job,
        command,
    })
}

/// What a `host.live_read` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub document: bool,
    pub playhead: bool,
    pub selection: bool,
}

/// Reads a `host.live_read`'s params.
pub(crate) fn parse_read(params: &Value) -> Result<(String, Wanted), Refusal> {
    let path = path_of(params)?;
    let wanted = match params.get("what") {
        None | Some(Value::Null) => Wanted {
            document: true,
            playhead: true,
            selection: true,
        },
        Some(Value::Array(what)) => {
            let has = |name: &str| what.iter().any(|item| item.as_str() == Some(name));
            if what
                .iter()
                .any(|item| !matches!(item.as_str(), Some("document" | "playhead" | "selection")))
            {
                return Err(Refusal::new(
                    "not_allowed",
                    "what lists document, playhead and selection",
                ));
            }
            Wanted {
                document: has("document"),
                playhead: has("playhead"),
                selection: has("selection"),
            }
        }
        Some(_) => {
            return Err(Refusal::new(
                "not_allowed",
                "what lists document, playhead and selection",
            ));
        }
    };
    Ok((path, wanted))
}

/// `host.live_read` and `host.live_apply`, answered on the server's
/// thread. A refusal is an answer, not an error.
pub(crate) fn host_message(method: &str, params: &Value) -> Value {
    let answered = match method {
        "host.live_read" => read(params),
        // Clips Kitty K6 (PATCHES.md, section 17).
        "host.live_undo" => undo(params),
        _ => apply(params),
    };
    answered.unwrap_or_else(|refusal| {
        log::info!(
            "live: {method} refused, {}: {}",
            refusal.code,
            refusal.message
        );
        refusal.answer()
    })
}

/// A file as the bin holds one.
pub(crate) fn probe_file(path: &str) -> Result<concat_doc::model::Media, String> {
    Ok(concat_host::media::probe(path)?.to_new_media())
}

/// Runs `body` on the event loop, and waits for its answer.
fn on_window<T: Send + 'static>(
    body: impl FnOnce() -> Result<T, Refusal> + Send + 'static,
) -> Result<T, Refusal> {
    let (reply, answer) = mpsc::channel();
    slint::invoke_from_event_loop(move || {
        // The receiver gone means the caller stopped waiting; nobody is
        // left to tell.
        let _ = reply.send(body());
    })
    .map_err(|_| closing())?;
    match answer.recv_timeout(PATIENCE) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => Err(Refusal::new(
            "timeout",
            format!("the window did not answer within {} s", PATIENCE.as_secs()),
        )),
        Err(RecvTimeoutError::Disconnected) => Err(closing()),
    }
}

/// The window as the guards see it, for the project at `path`.
pub(crate) fn window_of(studio: &Studio, path: &str) -> Window {
    let exporting =
        studio.host.exporter.is_busy() || studio.export.phase == crate::ui::ExportPhase::Running;
    Window {
        shown: studio
            .session
            .as_ref()
            .is_some_and(|session| same_folder(session.path(), path)),
        exporting,
        sheet: studio.export.open
            || studio.settings.open
            || studio.relink.open
            || studio.project_sheet.open
            || studio.captions.open
            || studio.confirm.is_some(),
        drag: !matches!(studio.gesture, Gesture::None)
            || !studio.stage_guides.is_empty()
            || studio.drop.is_some(),
    }
}

fn micros(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// Words still in a field land before the edit, as before the host's close
/// (`commit_typing`), and with them the commit the inspector holds until
/// its controls rest (`Studio::clip_commit`): it waits on the echo, which
/// the edit drops, so a title typed just before a layout was picked in
/// Clips Kitty said "New title" again. The words are a step of their own
/// and move the revision on, so an edit made for the project without them
/// is refused (`conflict`) and made again with them; published here, since
/// the refused edit publishes nothing. With the studio not borrowed: the
/// fields' commits borrow it.
///
/// While the answer is held the field is let go for the edit; dropped, once
/// the edit is in and published, the field that asks for it has the keyboard
/// back (`KittyTyping` in ui/util.slint).
#[must_use]
fn land_typing() -> Landing {
    Landing::set(true);
    let mut typed = Typed::default();
    Shell::with(|shell, _| typed.from = observe(&shell.studio.borrow()));
    crate::embed::commit_typing();
    Shell::with(|shell, app| {
        let landed = {
            let mut studio = shell.studio.borrow_mut();
            let before = observe(&studio);
            // Anything another field wrote on its way out is a change like
            // any other: only the held words are known by their clips.
            if before == typed.from {
                typed.clips = studio.held_for().to_vec();
            }
            studio.flush_commit();
            typed.now = observe(&studio);
            typed.now != before
        };
        if landed {
            shell.studio.borrow().publish(&app, &shell.models);
        }
    });
    Landing(typed)
}

/// An edit from outside is landing; see [`land_typing`].
struct Landing(Typed);

impl Landing {
    fn set(on: bool) {
        Shell::with(|_, app| app.global::<crate::ui::KittyTyping>().set_landing(on));
    }
}

/// What was typed moved the revision `from` one `now`, on `clips` alone.
#[derive(Default)]
struct Typed {
    from: u64,
    now: u64,
    clips: Vec<String>,
}

impl Typed {
    /// The revision an edit made for `rev` is held to. One made for the
    /// document before the typing, that names none of the clips typed on,
    /// goes in after it: refused for the letters, it met new ones at every
    /// further try while somebody typed on.
    fn holds(&self, rev: Option<u64>, command: &str) -> Option<u64> {
        let named = |id: &String| command.contains(&format!("\"{id}\""));
        if rev == Some(self.from) && !self.clips.is_empty() && !self.clips.iter().any(named) {
            return Some(self.now);
        }
        rev
    }
}

impl Drop for Landing {
    fn drop(&mut self) {
        Self::set(false);
        // The fields' change handlers, at once: a key pressed next is theirs.
        slint::platform::update_timers_and_animations();
    }
}

fn apply(params: &Value) -> Result<Value, Refusal> {
    let Apply {
        path,
        rev,
        job,
        command,
    } = parse_apply(params, probe_file)?;
    let named = params["command"].to_string();
    on_window(move || {
        let began = Instant::now();
        // The guards first, with nothing changed.
        let mut checked = Err(closing());
        Shell::with(|shell, _| {
            checked = guard(window_of(&shell.studio.borrow(), &path), &path, true);
        });
        checked?;
        let typing = land_typing();
        let rev = typing.0.holds(rev, &named);
        let mut outcome = Err(closing());
        Shell::with(|shell, app| {
            let landed = {
                let mut studio = shell.studio.borrow_mut();
                land(&mut studio, &path, rev, job.as_deref(), command)
            };
            if landed.is_ok() {
                shell.studio.borrow().publish(&app, &shell.models);
            }
            outcome = landed;
        });
        let mut answer = outcome?;
        answer["ui_micros"] = json!(micros(began));
        Ok(answer)
    })
}

/// The edit itself, on the event loop: the job memory, the revision, then
/// the command as one step.
fn land(
    studio: &mut Studio,
    path: &str,
    rev: Option<u64>,
    job: Option<&str>,
    command: Asked,
) -> Result<Value, Refusal> {
    // Again: the field's commit runs the window's own handlers.
    guard(window_of(studio, path), path, true)?;
    if let Some(job) = job
        && let Some(mut again) = jobs().answer_for(job)
    {
        again["again"] = json!(true);
        return Ok(again);
    }
    let before = observe(studio);
    check_rev(rev, before)?;
    let command = match command {
        Asked::Doc(command) => command,
        Asked::Wire(wanted) => {
            wire::to_doc(studio.doc(), &wanted).map_err(|why| Refusal::new("not_allowed", why))?
        }
    };
    let minted = match &command {
        DocCommand::KittyPatch { patch, .. } => {
            Some(concat_doc::file::kitty_patch::new_names(patch))
        }
        _ => None,
    };
    let applied = studio
        .try_apply(command)
        .ok_or_else(|| not_shown(path))?
        .map_err(|why| Refusal::new("failed", why))?;
    let can_undo = studio
        .session
        .as_ref()
        .is_some_and(|session| session.can_undo());
    let mut answer = json!({
        "rev_before": before,
        "rev_after": observe(studio),
        "created_id": applied.created.map(|id| id.to_string()),
        "can_undo": can_undo,
        "ui_micros": 0,
    });
    // A kittyPatch's `new:` names and the ids they became.
    if let Some(names) = minted {
        let made: Map<String, Value> = names
            .into_iter()
            .zip(applied.minted.iter())
            .map(|((_, name), id)| (name, json!(id.to_string())))
            .collect();
        answer["made"] = Value::Object(made);
    }
    if let Some(job) = job {
        jobs().remember(job, answer.clone());
    }
    log::info!(
        "live: an edit landed on the project on screen, rev {before} to {}",
        observe(studio)
    );
    Ok(answer)
}

/// `host.live_undo {path, rev}` (PATCHES.md, section 17): the window's
/// own undo, one step, for AI Chat's "undo that". The same guards as an
/// apply, and only at revision `rev` - the one AI Chat's own change left -
/// so an edit made by hand since is never undone from the chat.
fn undo(params: &Value) -> Result<Value, Refusal> {
    let path = path_of(params)?;
    let rev = params
        .get("rev")
        .and_then(Value::as_u64)
        .ok_or_else(|| Refusal::new("not_allowed", "rev is the revision the undo is for"))?;
    on_window(move || {
        let began = Instant::now();
        let mut checked = Err(closing());
        Shell::with(|shell, _| {
            checked = guard(window_of(&shell.studio.borrow(), &path), &path, true);
        });
        checked?;
        let _typing = land_typing();
        let mut outcome = Err(closing());
        Shell::with(|shell, app| {
            let undone = {
                let mut studio = shell.studio.borrow_mut();
                step_back(&mut studio, &path, rev)
            };
            if undone.is_ok() {
                shell.studio.borrow().publish(&app, &shell.models);
            }
            outcome = undone;
        });
        let mut answer = outcome?;
        answer["ui_micros"] = json!(micros(began));
        Ok(answer)
    })
}

/// The undo itself, on the event loop.
fn step_back(studio: &mut Studio, path: &str, rev: u64) -> Result<Value, Refusal> {
    guard(window_of(studio, path), path, true)?;
    let before = observe(studio);
    check_rev(Some(rev), before)?;
    if !studio
        .session
        .as_ref()
        .is_some_and(|session| session.can_undo())
    {
        return Err(Refusal::new("failed", "there is nothing to undo"));
    }
    studio.undo();
    let session = studio.session.as_ref().ok_or_else(|| not_shown(path))?;
    let after = observe(studio);
    log::info!("live: an undo landed on the project on screen, rev {before} to {after}");
    Ok(json!({
        "rev_before": before,
        "rev_after": after,
        "can_undo": session.can_undo(),
        "can_redo": session.can_redo(),
        "ui_micros": 0,
    }))
}

// ── Clips Kitty (PATCHES.md, section 17): the same path for AI apps ──
//
// The editor's server for AI apps (kitty_outside.rs) hands the project on
// screen's calls here, so an AI app's edit lands exactly as Clips Kitty's
// own do: refused while an export runs, a sheet is up or something is
// being dragged, after what is typed lands, as ONE step of the window's
// undo history, published at once. The window's own save writes it.

/// Runs `body` on the event loop as an edit of the project at `path`:
/// the guards, the words in a field landed, `body`, then a publish.
fn write_on_window(
    path: String,
    body: impl FnOnce(&mut Studio, &str) -> Result<Value, Refusal> + Send + 'static,
) -> Result<Value, Refusal> {
    on_window(move || {
        let mut checked = Err(closing());
        Shell::with(|shell, _| {
            checked = guard(window_of(&shell.studio.borrow(), &path), &path, true);
        });
        checked?;
        let _typing = land_typing();
        let mut outcome = Err(closing());
        Shell::with(|shell, app| {
            let done = {
                let mut studio = shell.studio.borrow_mut();
                guard(window_of(&studio, &path), &path, true)
                    .and_then(|()| body(&mut studio, &path))
            };
            if done.is_ok() {
                shell.studio.borrow().publish(&app, &shell.models);
            }
            outcome = done;
        });
        outcome
    })
}

/// An AI app's edit of the project on screen: one step, then the note
/// that says an AI app made it. The answer is [`land`]'s.
pub(crate) fn outside_apply(path: &str, command: Asked) -> Result<Value, Refusal> {
    write_on_window(path.to_owned(), move |studio, path| {
        let answer = land(studio, path, None, None, command)?;
        crate::kitty_outside::noticed(studio);
        Ok(answer)
    })
}

/// An AI app's undo (`redo` false) or redo of the project on screen: the
/// window's own, one step, with the same guards; nothing to take back is
/// no error, as the API's own undo answers.
pub(crate) fn outside_step(path: &str, redo: bool) -> Result<Value, Refusal> {
    write_on_window(path.to_owned(), move |studio, path| {
        let session = studio.session.as_ref().ok_or_else(|| not_shown(path))?;
        let could = if redo {
            session.can_redo()
        } else {
            session.can_undo()
        };
        if could {
            if redo {
                studio.redo();
            } else {
                studio.undo();
            }
            crate::kitty_outside::noticed(studio);
        }
        Ok(json!({ "stepped": could }))
    })
}

/// The window's own save of the project on screen, for an AI app's
/// `project.save`.
pub(crate) fn outside_save(path: &str) -> Result<(), Refusal> {
    let path = path.to_owned();
    on_window(move || {
        let mut outcome = Err(closing());
        Shell::with(|shell, app| {
            let saved = {
                let mut studio = shell.studio.borrow_mut();
                guard(window_of(&studio, &path), &path, false).map(|()| studio.save(false))
            };
            if saved.is_ok() {
                shell.studio.borrow().publish_status(&app);
            }
            outcome = saved;
        });
        outcome
    })
}

/// A snapshot of the project on screen (its timelines shared, not
/// copied) with whether it can undo and redo: what an AI app's reads are
/// answered from. Allowed through an export, a sheet and a drag.
pub(crate) fn outside_snapshot(path: &str) -> Result<(concat_host::Session, bool, bool), Refusal> {
    let path = path.to_owned();
    on_window(move || {
        let mut taken = Err(closing());
        Shell::with(|shell, _| {
            let studio = shell.studio.borrow();
            taken = guard(window_of(&studio, &path), &path, false).and_then(|()| {
                let session = studio.session.as_ref().ok_or_else(|| not_shown(&path))?;
                Ok((
                    session.kitty_snapshot(),
                    session.can_undo(),
                    session.can_redo(),
                ))
            });
        });
        taken
    })
}

/// What a read takes on the event loop.
struct Taken {
    document: Option<concat_doc::Document<concat_doc::model::Model>>,
    rev: u64,
    playhead: f32,
    selection: Vec<String>,
    ui_micros: u64,
}

fn read(params: &Value) -> Result<Value, Refusal> {
    let (path, wanted) = parse_read(params)?;
    let taken = on_window(move || {
        let began = Instant::now();
        let mut taken = Err(closing());
        Shell::with(|shell, _| {
            let studio = shell.studio.borrow();
            taken = guard(window_of(&studio, &path), &path, false).and_then(|()| {
                let session = studio.session.as_ref().ok_or_else(|| not_shown(&path))?;
                Ok(Taken {
                    document: wanted.document.then(|| session.document()),
                    rev: observe(&studio),
                    playhead: studio.playhead,
                    selection: studio.selection.clone(),
                    ui_micros: 0,
                })
            });
        });
        let mut taken = taken?;
        taken.ui_micros = micros(began);
        Ok(taken)
    })?;
    let mut answer = Map::new();
    answer.insert("rev".to_owned(), json!(taken.rev));
    answer.insert("ui_micros".to_owned(), json!(taken.ui_micros));
    answer.insert("jobs".to_owned(), json!(jobs().ids()));
    if let Some(document) = &taken.document {
        // Written out here, on the server's thread, not on the window's:
        // project.concat's own form, as a saved file has it.
        let text = concat_doc::file::write(document);
        let value = serde_json::from_str(&text).unwrap_or(Value::Null);
        answer.insert("document".to_owned(), value);
        answer.insert("form".to_owned(), json!("project.concat"));
    }
    if wanted.playhead {
        answer.insert("playhead".to_owned(), json!(taken.playhead));
    }
    if wanted.selection {
        answer.insert("selection".to_owned(), json!(taken.selection));
    }
    Ok(Value::Object(answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_probe(path: &str) -> Result<concat_doc::model::Media, String> {
        Err(format!("{path} was not to be probed"))
    }

    #[test]
    fn kitty_live_guards_refuse_in_order() {
        let all = Window {
            shown: true,
            exporting: true,
            sheet: true,
            drag: true,
        };
        let code = |window: Window| guard(window, "P", true).err().map(|refusal| refusal.code);
        assert_eq!(
            code(Window {
                shown: false,
                ..all
            }),
            Some("not_shown")
        );
        assert_eq!(code(all), Some("export"));
        assert_eq!(
            code(Window {
                exporting: false,
                ..all
            }),
            Some("sheet")
        );
        assert_eq!(
            code(Window {
                exporting: false,
                sheet: false,
                ..all
            }),
            Some("drag")
        );
        assert_eq!(
            code(Window {
                shown: true,
                ..Window::default()
            }),
            None
        );
        // A read is allowed through an export, a sheet and a drag, but not
        // on another project.
        assert!(guard(all, "P", false).is_ok());
        assert_eq!(
            guard(Window::default(), "P", false).unwrap_err().code,
            "not_shown"
        );
    }

    #[test]
    fn kitty_live_an_edit_lands_only_at_its_revision() {
        assert!(check_rev(Some(7), 7).is_ok());
        assert!(check_rev(None, 7).is_ok(), "no revision asked: any");
        let conflict = check_rev(Some(6), 7).unwrap_err();
        assert_eq!(conflict.code, "conflict");
        assert_eq!(conflict.rev, Some(7));
        assert_eq!(conflict.answer()["rev"], 7);
        assert!(conflict.message.contains("rev 7"));
    }

    /// Somebody types a title while Clips Kitty puts a voice-over in: the
    /// words land first and the edit, made for the document before them,
    /// goes in after. One that names the title is still a conflict, and so
    /// is one made for any other revision.
    #[test]
    fn kitty_live_typing_does_not_refuse_an_edit_elsewhere() {
        let typed = Typed {
            from: 7,
            now: 8,
            clips: vec!["c13".to_owned()],
        };
        let elsewhere = r#"{"op":"kittyPatch","patch":{"items":{"c131":{}}}}"#;
        let title = r#"{"op":"kittyPatch","patch":{"items":{"c13":{}}}}"#;
        assert_eq!(typed.holds(Some(7), elsewhere), Some(8));
        assert_eq!(typed.holds(Some(7), title), Some(7));
        assert_eq!(typed.holds(Some(6), elsewhere), Some(6));
        assert_eq!(typed.holds(None, elsewhere), None);
        // Another field's own commit: nothing is known of what it changed.
        let other = Typed {
            from: 7,
            now: 8,
            clips: Vec::new(),
        };
        assert_eq!(other.holds(Some(7), elsewhere), Some(7));
    }

    #[test]
    fn kitty_live_remembers_the_last_jobs() {
        let mut jobs = Jobs::default();
        assert_eq!(jobs.answer_for("j-1"), None);
        for n in 0..40 {
            jobs.remember(&format!("j-{n}"), json!({ "rev_after": n }));
        }
        assert_eq!(jobs.ids().len(), JOBS_KEPT);
        assert_eq!(jobs.answer_for("j-39"), Some(json!({ "rev_after": 39 })));
        assert_eq!(jobs.answer_for("j-8"), Some(json!({ "rev_after": 8 })));
        assert_eq!(jobs.answer_for("j-7"), None, "the oldest are let go");
    }

    #[test]
    fn kitty_live_refusals_answer_with_their_code() {
        let refusal = Refusal::new("sheet", "a sheet or dialog is open");
        assert_eq!(
            refusal.answer(),
            json!({ "code": "sheet", "message": "a sheet or dialog is open" })
        );
        assert!(refusal.answer().get("rev").is_none());
    }

    #[test]
    fn kitty_live_reads_an_apply() {
        let asked = parse_apply(
            &json!({
                "path": "D:/p/x",
                "rev": 41,
                "job": "j-17",
                "command": {"op": "batch", "commands": [{"op": "addTrack", "bottom": false}]}
            }),
            no_probe,
        )
        .expect("reads");
        assert_eq!(asked.path, "D:/p/x");
        assert_eq!(asked.rev, Some(41));
        assert_eq!(asked.job.as_deref(), Some("j-17"));
        assert!(matches!(
            asked.command,
            Asked::Wire(wire::Command::Batch { .. })
        ));
        let open = parse_apply(
            &json!({"path": "D:/p/x", "rev": null, "command": {"op": "kittyPatch"}}),
            no_probe,
        )
        .expect("rev and job may be left out");
        assert_eq!(open.rev, None);
        assert!(matches!(
            open.command,
            Asked::Doc(DocCommand::KittyPatch { .. })
        ));
    }

    #[test]
    fn kitty_live_an_undo_needs_its_path_and_rev() {
        let refused = undo(&json!({"rev": 3})).expect_err("no path");
        assert_eq!(refused.code, "not_allowed");
        let refused = undo(&json!({"path": "C:/p"})).expect_err("no rev");
        assert_eq!(refused.code, "not_allowed");
        // Only at the revision AI Chat's change left.
        assert_eq!(
            check_rev(Some(4), 5).expect_err("moved on").code,
            "conflict"
        );
    }

    #[test]
    fn kitty_live_bad_calls_are_refused_before_the_window() {
        let cases = [
            json!({"rev": 1, "command": {"op": "addTrack", "bottom": false}}),
            json!({"path": "", "rev": 1, "command": {"op": "addTrack", "bottom": false}}),
            json!({"path": "P", "rev": -1, "command": {"op": "addTrack", "bottom": false}}),
            json!({"path": "P", "rev": "1", "command": {"op": "addTrack", "bottom": false}}),
            json!({"path": "P", "rev": 1, "job": 5, "command": {"op": "addTrack", "bottom": false}}),
            json!({"path": "P", "rev": 1}),
            json!({"path": "P", "rev": 1, "command": "addTrack"}),
            json!({"path": "P", "rev": 1, "command": {"op": "noSuchThing"}}),
            json!({"path": "P", "rev": 1, "command": {"op": "addClip"}}),
        ];
        for params in cases {
            let refused = parse_apply(&params, no_probe).expect_err("refused");
            assert_eq!(refused.code, "not_allowed", "{params}");
        }
    }

    #[test]
    fn kitty_live_a_probe_stands_in_for_the_file() {
        let probed = |path: &str| -> Result<concat_doc::model::Media, String> {
            Ok(concat_doc::model::Media {
                path: path.to_owned(),
                ..Default::default()
            })
        };
        let asked = parse_apply(
            &json!({"path": "P", "rev": 1, "command": {"op": "addMedia", "item": {"$probe": "D:/p/cam.mp4"}}}),
            probed,
        )
        .expect("reads");
        match asked.command {
            Asked::Doc(DocCommand::AddMedia { media }) => assert_eq!(media.path, "D:/p/cam.mp4"),
            other => panic!("not addMedia: {other:?}"),
        }
        let failed = parse_apply(
            &json!({"path": "P", "rev": 1, "command": {"op": "addMedia", "item": {"$probe": "D:/gone.mp4"}}}),
            no_probe,
        )
        .expect_err("a file that will not probe");
        assert_eq!(failed.code, "failed");
        let crowded = parse_apply(
            &json!({"path": "P", "rev": 1, "command": {"op": "addMedia", "item": {"$probe": "D:/a.mp4", "name": "x"}}}),
            probed,
        )
        .expect_err("a probe stands alone");
        assert_eq!(crowded.code, "failed");
    }

    #[test]
    fn kitty_live_reads_what_a_read_wants() {
        let (path, all) = parse_read(&json!({"path": "P"})).expect("reads");
        assert_eq!(path, "P");
        assert!(all.document && all.playhead && all.selection);
        let (_, some) = parse_read(&json!({"path": "P", "what": ["playhead"]})).expect("reads");
        assert_eq!(
            some,
            Wanted {
                document: false,
                playhead: true,
                selection: false
            }
        );
        assert!(parse_read(&json!({"path": "P", "what": ["everything"]})).is_err());
        assert!(parse_read(&json!({"what": ["document"]})).is_err());
    }
}
