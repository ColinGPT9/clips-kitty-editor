// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Clips Kitty: AI apps on this PC edit the project on screen through
//! Concat's own MCP server (PATCHES.md, section 17).
//!
//! The person turns on "Let AI apps edit the open project" in Clips
//! Kitty's Settings. Clips Kitty then calls `host.set_outside {on, roots}`
//! (a host method, so only the embedding host, which holds the embed
//! token, can call it), and this starts a SECOND server in the editor:
//!
//! - Concat's own `concat_server`, on `127.0.0.1` and an ephemeral port,
//!   with a token the server mints;
//! - listed in Concat's own `automation.json` (the config folder of
//!   `AppDirs::locate`), so Concat's own MCP server, `clips-kitty-editor
//!   --mcp window` started by the person's AI app, finds it unchanged; the
//!   listing goes when the server stops;
//! - with no `host.*` methods, at most [`SEATS`] callers at once;
//! - behind a gate ([`gate`]) that answers every call naming the project on
//!   screen itself: an edit, an undo or a redo goes through Clips Kitty's
//!   own live-edit path (`kitty_live.rs`: refused during an export, a drag
//!   or an open sheet; one step of the window's undo; on screen at once),
//!   and a read is run by a scratch API over a snapshot of the window's
//!   session, so every answer has the API's own shape. There is one
//!   session, the window's, so the window's save writes the AI app's edits
//!   too.
//!
//! Concat v0.2.14 has no live mode of its own (its #601 is unmerged): the
//! stock API refuses a project a window holds. When it gains one, the
//! gate's routing goes and `host.set_outside` stays.
//!
//! What stays out: other projects (the AI app would hold them, and Clips
//! Kitty could no longer open that clip), `export.*` (the person's one
//! export slot), `kittyPatch` (the host's own), a new frame size (it
//! breaks a gaming clip's sections), and files outside the roots.
//!
//! Off (`host.set_outside {on: false}`, `host.close`, the editor ending)
//! stops it, which takes the listing away. While it is off nothing is
//! served or listed, and `--mcp window` says the window is not serving. A
//! listing another live editor wrote is left alone (`taken`); one whose
//! server is gone is removed.

#![cfg_attr(not(windows), allow(dead_code))]

use std::cell::RefCell;
use std::net::{SocketAddr, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use concat_api::{Reply, Request, Response, wire};
use concat_server::{Verdict, discovery};
use serde_json::{Value, json};

use crate::host::Shell;
use crate::kitty_live::{Asked, Refusal};
use crate::studio::{Studio, same_folder};

/// How long a caller waits for the window to answer.
const PATIENCE: Duration = Duration::from_secs(10);

/// How many AI apps may be connected at once.
pub(crate) const SEATS: usize = 2;

/// How long the check of another editor's listing waits for its server.
const ALIVE_PATIENCE: Duration = Duration::from_millis(300);

/// A batch inside a batch inside ...: deeper than this is refused.
const MAX_DEPTH: usize = 8;

/// What every refusal of a method AI apps may not use says.
pub(crate) const OTHER: &str = "refused: Clips Kitty lets AI apps edit the open project only. Export from the editor's Export button.";

/// What a request naming another project is refused with.
pub(crate) const NOT_SHOWN: &str =
    "refused: only the project open on the Clips Kitty Editor page can be used";

/// What a request is refused with while no project is open.
pub(crate) const NONE_OPEN: &str = "refused: no project is open on the Clips Kitty Editor page";

/// What a file outside the roots is refused with.
pub(crate) const OUTSIDE: &str = "refused: that file is outside this project's folder";

/// Whether the outside server is on: what the gate reads on the server's
/// threads.
static ON: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The outside server, kept on the event loop's thread.
    static SERVER: RefCell<Option<concat_server::Server>> = const { RefCell::new(None) };
    /// The API a read of the project on screen runs on, one per caller's
    /// thread: it holds only a snapshot it is lent, claims nothing and
    /// writes only under the roots.
    static SCRATCH: RefCell<Option<concat_api::Api>> = const { RefCell::new(None) };
}

fn lock<T>(slot: &'static OnceLock<Mutex<T>>, made: fn() -> T) -> MutexGuard<'static, T> {
    slot.get_or_init(|| Mutex::new(made()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The folders an AI app's files must be in: the project's own and Clips
/// Kitty's clips folder, as the host named them, resolved.
fn roots() -> MutexGuard<'static, Vec<PathBuf>> {
    static ROOTS: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
    lock(&ROOTS, Vec::new)
}

/// Why the server is or is not serving, for `host.state`.
fn reason() -> MutexGuard<'static, &'static str> {
    static REASON: OnceLock<Mutex<&'static str>> = OnceLock::new();
    lock(&REASON, || "off")
}

/// `host.state`'s `outside`.
pub(crate) fn state() -> Value {
    json!({ "on": ON.load(Ordering::SeqCst), "reason": *reason() })
}

// ── the gate ──

/// What the window is asked to do for one call naming the project on
/// screen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Errand {
    /// A read, run on a snapshot: the call as the API takes it.
    Read,
    /// `edit.apply`: the command.
    Apply(Value),
    /// `edit.undo`, or `edit.redo` when true.
    Step(bool),
    /// `media.import`: the file.
    Import(String),
    /// `project.save`.
    Save,
}

/// What the gate makes of one call, before the window is asked anything.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ruling {
    /// On to the API (calls that name no project).
    Pass,
    /// `project.list`: answered with the project on screen only.
    ListShown,
    /// Answered with this, and nothing done.
    Answer(Value),
    /// The project on screen, `path` as the call spelled it: the window's.
    Window { path: String, errand: Errand },
    /// Refused, in this sentence.
    Refuse(String),
}

/// Whether `path` is a file inside one of `roots`: absolute, without
/// `..`, and inside once links and junctions are resolved.
pub(crate) fn inside(path: &str, roots: &[PathBuf]) -> bool {
    let given = Path::new(path.trim());
    if !given.is_absolute()
        || given
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return false;
    }
    let Ok(real) = std::fs::canonicalize(given) else {
        return false;
    };
    roots.iter().any(|root| real.starts_with(root))
}

/// Every string a command names under `path`, at any depth.
fn paths(value: &Value, key: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                paths(value, key, found);
            }
        }
        Value::Array(list) => {
            for value in list {
                paths(value, key, found);
            }
        }
        Value::String(text) if key == "path" => found.push(text.clone()),
        _ => {}
    }
}

/// Whether `value` holds a `$probe` anywhere.
fn has_probe(value: &Value) -> bool {
    match value {
        Value::Object(object) => object
            .iter()
            .any(|(key, value)| key == "$probe" || has_probe(value)),
        Value::Array(list) => list.iter().any(has_probe),
        _ => false,
    }
}

/// Refuses a command (and every command in a batch) that is the host's
/// own (`kittyPatch`), that changes the frame (`setTimelineVideo`), or
/// that names a file outside `roots`. Concat's own reading of the command
/// refuses anything else it does not know.
pub(crate) fn check_command(command: &Value, roots: &[PathBuf]) -> Result<(), String> {
    fn walk(command: &Value, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("refused: that change is nested too deeply".to_owned());
        }
        let Some(op) = command.get("op").and_then(Value::as_str) else {
            return Err("refused: that isn't an editor command".to_owned());
        };
        match op {
            "kittyPatch" => {
                return Err("refused: kittyPatch is only for Clips Kitty's own changes".to_owned());
            }
            // A new frame size would break a gaming clip's sections.
            "setTimelineVideo" => return Err(OTHER.to_owned()),
            "batch" => {
                let Some(inner) = command
                    .get("commands")
                    .and_then(Value::as_array)
                    .filter(|inner| !inner.is_empty())
                else {
                    return Err("refused: a batch needs its commands".to_owned());
                };
                for one in inner {
                    walk(one, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    walk(command, 0)?;
    if has_probe(command) {
        return Err("refused: name a file by its path".to_owned());
    }
    let mut found = Vec::new();
    paths(command, "", &mut found);
    if found.iter().any(|path| !inside(path, roots)) {
        return Err(OUTSIDE.to_owned());
    }
    Ok(())
}

/// The gate's ruling on `(method, params)`, with `shown` the project on
/// screen and `roots` the folders files must be in.
pub(crate) fn rule(method: &str, params: &Value, shown: Option<&str>, roots: &[PathBuf]) -> Ruling {
    let errand = match method {
        "version" | "catalogue.list" | "template.list" | "shapes.list" => return Ruling::Pass,
        "project.list" => return Ruling::ListShown,
        // The project is the person's: an AI app closing it does nothing.
        "project.close" => return Ruling::Answer(json!({})),
        "media.probe" => {
            let file = params.get("path").and_then(Value::as_str).unwrap_or("");
            return if inside(file, roots) {
                Ruling::Pass
            } else {
                Ruling::Refuse(OUTSIDE.to_owned())
            };
        }
        "project.open" | "project.get" | "project.document" | "preview.frame" | "clips.bounds"
        | "project.cover" => Errand::Read,
        "edit.apply" => {
            let command = params.get("command").cloned().unwrap_or(Value::Null);
            if let Err(why) = check_command(&command, roots) {
                return Ruling::Refuse(why);
            }
            Errand::Apply(command)
        }
        "edit.undo" => Errand::Step(false),
        "edit.redo" => Errand::Step(true),
        "media.import" => {
            let file = params.get("file").and_then(Value::as_str).unwrap_or("");
            if !inside(file, roots) {
                return Ruling::Refuse(OUTSIDE.to_owned());
            }
            Errand::Import(file.trim().to_owned())
        }
        "project.save" => Errand::Save,
        _ => return Ruling::Refuse(OTHER.to_owned()),
    };
    let Some(shown) = shown else {
        return Ruling::Refuse(NONE_OPEN.to_owned());
    };
    let path = params.get("path").and_then(Value::as_str).unwrap_or("");
    if path.trim().is_empty() || !same_folder(path, shown) {
        return Ruling::Refuse(NOT_SHOWN.to_owned());
    }
    Ruling::Window {
        path: path.to_owned(),
        errand,
    }
}

/// The gate the outside server runs every call through.
fn gate(method: &str, params: &Value) -> Verdict {
    if !ON.load(Ordering::SeqCst) {
        return Verdict::Refuse("refused: AI apps are turned off in Clips Kitty".to_owned());
    }
    let shown = crate::embed::open_folder();
    let roots = roots().clone();
    match rule(method, params, shown.as_deref(), &roots) {
        Ruling::Pass => Verdict::Pass,
        Ruling::Answer(value) => Verdict::Answer(value),
        Ruling::Refuse(why) => Verdict::Refuse(why),
        Ruling::ListShown => {
            let listed: Vec<Value> = shown
                .and_then(|shown| concat_host::projects::open(&shown).ok())
                .and_then(|info| serde_json::to_value(info).ok())
                .into_iter()
                .collect();
            Verdict::Answer(Value::Array(listed))
        }
        Ruling::Window { path, errand } => match run(method, params, &path, errand, &roots) {
            Ok(value) => Verdict::Answer(value),
            Err(why) => {
                log::info!("outside: {method} refused: {why}");
                Verdict::Refuse(why)
            }
        },
    }
}

/// A refusal of the window's guards, as the AI app reads it.
fn said(refusal: Refusal) -> String {
    format!("refused: {} ({})", refusal.message, refusal.code)
}

/// A title an AI app adds with no lane named goes on a lane above the
/// picture: Concat's own `title_add` without `above` puts it on the lowest
/// free lane, under the video, where it is not seen.
pub(crate) fn lift_titles(command: &mut wire::Command) {
    match command {
        wire::Command::AddTextClip {
            track_id: None,
            above,
            ..
        } => *above = true,
        wire::Command::Batch { commands } => commands.iter_mut().for_each(lift_titles),
        _ => {}
    }
}

/// One call naming the project on screen, answered.
fn run(
    method: &str,
    params: &Value,
    path: &str,
    errand: Errand,
    roots: &[PathBuf],
) -> Result<Value, String> {
    let created = match errand {
        Errand::Read => return read(method, params, path, roots),
        Errand::Save => {
            crate::kitty_live::outside_save(path).map_err(said)?;
            return Ok(json!({}));
        }
        Errand::Step(redo) => {
            crate::kitty_live::outside_step(path, redo).map_err(said)?;
            None
        }
        Errand::Apply(command) => {
            let mut command =
                serde_json::from_value::<wire::Command>(command).map_err(|error| {
                    format!("refused: that is not a command the editor knows: {error}")
                })?;
            lift_titles(&mut command);
            let answer =
                crate::kitty_live::outside_apply(path, Asked::Wire(command)).map_err(said)?;
            answer.get("created_id").cloned()
        }
        Errand::Import(file) => {
            let media = crate::kitty_live::probe_file(&file)?;
            let answer = crate::kitty_live::outside_apply(
                path,
                Asked::Doc(concat_doc::commands::Command::AddMedia { media }),
            )
            .map_err(said)?;
            answer.get("created_id").cloned()
        }
    };
    // The project as it stands now, as the API answers an edit.
    let mut view = read("project.get", &json!({ "path": path }), path, roots)?;
    if let Some(Value::String(id)) = created {
        view["createdId"] = json!(id);
    }
    Ok(view)
}

/// A read of the project on screen: the call run by the scratch API over
/// a snapshot of the window's session, with the window's undo and redo.
fn read(method: &str, params: &Value, path: &str, roots: &[PathBuf]) -> Result<Value, String> {
    let (session, can_undo, can_redo) = crate::kitty_live::outside_snapshot(path).map_err(said)?;
    let mut call = match params {
        Value::Object(object) => object.clone(),
        _ => serde_json::Map::new(),
    };
    call.insert("method".to_owned(), json!(method));
    let request = serde_json::from_value::<Request>(Value::Object(call))
        .map_err(|error| format!("refused: {error}"))?;
    let response = SCRATCH.with(|slot| -> Result<Response, String> {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(concat_api::Api::new(Arc::new(|_: concat_api::Event| {}))?);
        }
        let api = slot.as_mut().ok_or("no API to read with")?;
        api.restrict_writes_to(roots.to_vec());
        api.lend(path, session);
        Ok(api.dispatch(request))
    })?;
    match response {
        Response::Result(reply) => {
            let view = matches!(reply, Reply::View(_));
            let mut value = serde_json::to_value(reply).map_err(|error| error.to_string())?;
            if view {
                value["canUndo"] = json!(can_undo);
                value["canRedo"] = json!(can_redo);
            }
            Ok(value)
        }
        Response::Error(error) => Err(error.message),
    }
}

// ── the note ──

/// How long the note stays beside the project's name.
const NOTE_HOLD: Duration = Duration::from_secs(6);

/// Until when the title bar shows the note beside the project's name.
fn note_until() -> MutexGuard<'static, Option<Instant>> {
    static UNTIL: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    lock(&UNTIL, || None)
}

/// The words the title bar shows in place of "saved" while an AI app's
/// change is new, else `None` ([`Studio::publish_status`]).
pub(crate) fn status_note() -> Option<String> {
    let until = (*note_until())?;
    (Instant::now() < until).then(|| crate::i18n::t("kitty.outside.changed"))
}

/// Each change from an AI app is said: the editor's notice, and the same
/// words beside the project's name for a few seconds (Clips Kitty does not
/// say these, as it says its own).
pub(crate) fn noticed(studio: &mut Studio) {
    studio.notify(&crate::i18n::t("kitty.outside.changed"), false);
    *note_until() = Some(Instant::now() + NOTE_HOLD);
    // The title bar goes back to "saved" once the hold is over.
    std::thread::spawn(|| {
        std::thread::sleep(NOTE_HOLD + Duration::from_millis(100));
        let _ = slint::invoke_from_event_loop(|| {
            Shell::with(|shell, app| shell.studio.borrow().publish_status(&app));
        });
    });
}

// ── on and off ──

/// Runs `body` on the event loop, and waits for its answer.
fn on_loop<T: Send + 'static>(
    body: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (reply, answer) = mpsc::channel();
    slint::invoke_from_event_loop(move || {
        let _ = reply.send(body());
    })
    .map_err(|_| "the window is closing".to_owned())?;
    answer
        .recv_timeout(PATIENCE)
        .map_err(|_| "the window did not answer".to_owned())?
}

/// What the listing at `path` says about turning on.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Listed {
    /// No listing, or this process's own.
    Free,
    /// A listing whose server is gone: to be removed.
    Stale,
    /// Another live editor's listing (a Clips Kitty Editor window with its
    /// Automation page on): left alone.
    Taken,
}

/// Whether a server answers at `address`.
fn alive(address: SocketAddr) -> bool {
    TcpStream::connect_timeout(&address, ALIVE_PATIENCE).is_ok()
}

/// What the listing at `path` is, `alive` saying whether a server
/// answers at an address.
pub(crate) fn listed(path: &Path, alive: impl Fn(SocketAddr) -> bool) -> Listed {
    match discovery::read(path) {
        Ok(None) => Listed::Free,
        Ok(Some(listing)) if listing.pid == std::process::id() => Listed::Free,
        Ok(Some(listing)) if alive(listing.address) => Listed::Taken,
        Ok(Some(_)) => Listed::Stale,
        // Another layout: another program's, so left alone.
        Err(_) => Listed::Taken,
    }
}

/// Removes a listing whose server is gone (an editor that ended with the
/// switch on). Run off the event loop at every embedded start.
pub(crate) fn clear_stale_soon() {
    let _ = std::thread::Builder::new()
        .name("kitty outside listing".to_owned())
        .spawn(|| {
            if let Ok(dirs) = concat_host::AppDirs::locate() {
                let path = discovery::path_in(&dirs.config);
                if listed(&path, alive) == Listed::Stale {
                    log::info!("outside: a listing left by an editor that ended was removed");
                    let _ = std::fs::remove_file(&path);
                }
            }
        });
}

/// Stops the outside server, which takes its listing away. On the event
/// loop.
pub(crate) fn stop() {
    ON.store(false, Ordering::SeqCst);
    let server = SERVER.with(|slot| slot.borrow_mut().take());
    if let Some(server) = server {
        server.stop_detached();
        log::info!("outside: AI apps can no longer reach the editor");
    }
}

/// Starts the outside server, on the event loop.
fn start(listing: PathBuf, roots: Vec<PathBuf>) -> Result<(), String> {
    if SERVER.with(|slot| slot.borrow().is_some()) {
        ON.store(true, Ordering::SeqCst);
        return Ok(());
    }
    let mut parts = None;
    Shell::with(|shell, _| {
        let studio = shell.studio.borrow();
        parts = Some((
            studio.host.exporter.clone(),
            studio.host.open_projects.clone(),
        ));
    });
    let (exporter, open_projects) = parts.ok_or("the window is closing")?;
    let config = concat_server::Config {
        json: Some(SocketAddr::from(([127, 0, 0, 1], 0))),
        // Minted by the server; only the listing, owner-only, holds it.
        token: None,
        roots,
        discovery: Some(listing),
        host: None,
        gate: Some(concat_server::Gates::new(gate)),
        max_connections: Some(SEATS),
        ..concat_server::Config::default()
    };
    let server = concat_server::Server::start(config, move |events| {
        let mut api = concat_api::Api::new(events)?;
        api.share_exporter(exporter);
        api.share_open_projects(open_projects);
        Ok(api)
    })?;
    if !server
        .json_addr()
        .is_some_and(|address| address.ip().is_loopback())
    {
        server.stop_detached();
        return Err("the server for AI apps would not be on loopback".to_owned());
    }
    SERVER.with(|slot| *slot.borrow_mut() = Some(server));
    ON.store(true, Ordering::SeqCst);
    log::info!("outside: AI apps on this PC can edit the project on screen");
    Ok(())
}

/// The folders named in `roots`, resolved; those that are not folders
/// are left out.
fn resolve_roots(params: &Value) -> Vec<PathBuf> {
    params
        .get("roots")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .filter_map(|root| std::fs::canonicalize(root.trim()).ok())
                .filter(|root| root.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

/// `host.set_outside {on, roots}`: answers `{on, reason}`, never the
/// address or the token.
pub(crate) fn host_message(params: &Value) -> Result<Value, String> {
    let on = params
        .get("on")
        .and_then(Value::as_bool)
        .ok_or("on is true or false")?;
    if !on {
        turn_off();
        return Ok(state());
    }
    let roots = resolve_roots(params);
    if roots.is_empty() {
        return Err("roots names the project's folder".to_owned());
    }
    *self::roots() = roots.clone();
    let dirs = concat_host::AppDirs::locate()?;
    let listing = discovery::path_in(&dirs.config);
    if !ON.load(Ordering::SeqCst) {
        match listed(&listing, alive) {
            Listed::Taken => {
                *reason() = "taken";
                return Ok(state());
            }
            Listed::Stale => {
                let _ = std::fs::remove_file(&listing);
            }
            Listed::Free => {}
        }
    }
    match on_loop(move || start(listing, roots)) {
        Ok(()) => *reason() = "serving",
        Err(why) => {
            log::warn!("outside: AI apps could not be let in: {why}");
            *reason() = "failed";
        }
    }
    Ok(state())
}

/// Turns the outside server off, from any thread but the event loop's.
pub(crate) fn turn_off() {
    ON.store(false, Ordering::SeqCst);
    *reason() = "off";
    let _ = on_loop(|| {
        stop();
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for one test, removed after it.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|since| since.as_nanos())
                .unwrap_or_default();
            let path = std::env::temp_dir().join(format!(
                "kitty-outside-{name}-{}-{unique}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("a scratch folder");
            Scratch(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn ok(command: Value, roots: &[PathBuf]) -> bool {
        check_command(&command, roots).is_ok()
    }

    #[test]
    fn kitty_outside_lifts_a_title_with_no_lane_above_the_picture() {
        let lifted = |value: Value| {
            let mut command: wire::Command = serde_json::from_value(value).expect("a command");
            lift_titles(&mut command);
            serde_json::to_value(&command).expect("json")
        };
        let alone = lifted(json!({ "op": "addTextClip", "start": 2.0 }));
        assert_eq!(alone["above"], json!(true), "{alone}");
        let named = lifted(json!({ "op": "addTextClip", "trackId": "t1", "start": 2.0 }));
        assert_ne!(
            named["above"],
            json!(true),
            "a lane the app named is kept: {named}"
        );
        let batch = lifted(json!({ "op": "batch", "commands": [
            { "op": "addTextClip", "start": 1.0 },
            { "op": "batch", "commands": [{ "op": "addTextClip", "start": 3.0 }] }
        ] }));
        assert_eq!(batch["commands"][0]["above"], json!(true), "{batch}");
        assert_eq!(
            batch["commands"][1]["commands"][0]["above"],
            json!(true),
            "{batch}"
        );
    }

    #[test]
    fn kitty_outside_refuses_the_host_s_patch_and_a_new_frame_through_batches() {
        assert!(ok(json!({"op": "addTextClip", "start": 1.0}), &[]));
        assert!(!ok(json!({"op": "kittyPatch", "timelines": []}), &[]));
        assert!(!ok(json!({"op": "setTimelineVideo"}), &[]));
        assert!(!ok(json!({"start": 1.0}), &[]));
        let deep = json!({"op": "batch", "commands": [
            {"op": "batch", "commands": [{"op": "kittyPatch"}]}
        ]});
        assert!(!ok(deep, &[]));
        assert!(!ok(json!({"op": "batch", "commands": []}), &[]));
        let mut nested = json!({"op": "addTrack"});
        for _ in 0..=MAX_DEPTH {
            nested = json!({"op": "batch", "commands": [nested]});
        }
        assert!(!ok(nested, &[]), "too deep");
    }

    #[test]
    fn kitty_outside_files_must_be_inside_the_roots() {
        let scratch = Scratch::new("scratch");
        let root = std::fs::canonicalize(scratch.path()).expect("real");
        let inner = root.join("clip.mp4");
        std::fs::write(&inner, b"x").expect("writes");
        let other = Scratch::new("other");
        let outer = other.path().join("other.mp4");
        std::fs::write(&outer, b"x").expect("writes");
        let roots = vec![root.clone()];
        let inner_text = inner.to_string_lossy().into_owned();
        let outer_text = outer.to_string_lossy().into_owned();
        assert!(inside(&inner_text, &roots));
        assert!(!inside(&outer_text, &roots));
        assert!(!inside("clip.mp4", &roots), "relative");
        let climbing = root.join("..").join("x.mp4");
        assert!(!inside(&climbing.to_string_lossy(), &roots), "..");
        assert!(!inside(&root.join("missing.mp4").to_string_lossy(), &roots));
        assert!(ok(
            json!({"op": "addMedia", "item": {"path": inner_text}}),
            &roots
        ));
        assert!(!ok(
            json!({"op": "addMedia", "item": {"path": outer_text}}),
            &roots
        ));
        assert!(!ok(
            json!({"op": "addMedia", "item": {"$probe": inner_text}}),
            &roots
        ));
    }

    #[test]
    fn kitty_outside_gate_sends_the_project_on_screen_to_the_window() {
        let scratch = Scratch::new("scratch");
        let shown = scratch.path().to_string_lossy().into_owned();
        let roots = vec![std::fs::canonicalize(scratch.path()).expect("real")];
        let ask = |method: &str, params: Value| rule(method, &params, Some(shown.as_str()), &roots);
        assert_eq!(ask("version", json!({})), Ruling::Pass);
        assert_eq!(ask("catalogue.list", json!({})), Ruling::Pass);
        assert_eq!(ask("project.list", json!({})), Ruling::ListShown);
        assert_eq!(
            ask("project.close", json!({"path": "x"})),
            Ruling::Answer(json!({}))
        );
        for method in [
            "project.open",
            "project.get",
            "project.document",
            "preview.frame",
            "clips.bounds",
        ] {
            assert_eq!(
                ask(method, json!({"path": shown})),
                Ruling::Window {
                    path: shown.clone(),
                    errand: Errand::Read
                },
                "{method}"
            );
        }
        let command = json!({"op": "addTrack", "bottom": false});
        assert_eq!(
            ask("edit.apply", json!({"path": shown, "command": command})),
            Ruling::Window {
                path: shown.clone(),
                errand: Errand::Apply(command.clone())
            }
        );
        assert_eq!(
            ask("edit.redo", json!({"path": shown})),
            Ruling::Window {
                path: shown.clone(),
                errand: Errand::Step(true)
            }
        );
        assert_eq!(
            ask("project.save", json!({"path": shown})),
            Ruling::Window {
                path: shown.clone(),
                errand: Errand::Save
            }
        );
        for method in [
            "project.create",
            "template.instantiate",
            "template.save",
            "project.setVideo",
            "export.run",
            "export.status",
            "export.cancel",
            "captions.transcribe",
            "host.state",
            "host.live_apply",
            "nothing",
        ] {
            assert_eq!(
                ask(method, json!({"path": shown})),
                Ruling::Refuse(OTHER.to_owned()),
                "{method}"
            );
        }
        let other = Scratch::new("other");
        let elsewhere = other.path().to_string_lossy().into_owned();
        for method in ["project.open", "project.get", "edit.undo", "project.save"] {
            assert_eq!(
                ask(method, json!({"path": elsewhere})),
                Ruling::Refuse(NOT_SHOWN.to_owned()),
                "{method}"
            );
        }
        assert!(matches!(
            ask(
                "edit.apply",
                json!({"path": shown, "command": {"op": "kittyPatch"}})
            ),
            Ruling::Refuse(_)
        ));
        assert_eq!(
            ask("media.import", json!({"path": shown, "file": elsewhere})),
            Ruling::Refuse(OUTSIDE.to_owned())
        );
        assert_eq!(
            ask("media.probe", json!({"path": elsewhere})),
            Ruling::Refuse(OUTSIDE.to_owned())
        );
        // Nothing on screen: nothing naming a project goes through.
        assert_eq!(
            rule("project.get", &json!({"path": shown}), None, &roots),
            Ruling::Refuse(NONE_OPEN.to_owned())
        );
    }

    #[test]
    fn kitty_outside_leaves_another_live_editor_s_listing_alone() {
        let scratch = Scratch::new("scratch");
        let path = discovery::path_in(&scratch.path().join("config"));
        assert_eq!(listed(&path, |_| true), Listed::Free, "none");
        let address: SocketAddr = "127.0.0.1:9".parse().expect("an address");
        let mut listing = discovery::Listing::new(address, "a-token-long-enough-to-be-a-token");
        discovery::write(&path, &listing).expect("writes");
        assert_eq!(listed(&path, |_| false), Listed::Free, "our own");
        listing.pid = listing.pid.wrapping_add(1);
        discovery::write(&path, &listing).expect("writes");
        assert_eq!(listed(&path, |_| true), Listed::Taken);
        assert_eq!(listed(&path, |_| false), Listed::Stale);
        std::fs::write(&path, b"not a listing").expect("writes");
        assert_eq!(listed(&path, |_| false), Listed::Taken, "another program's");
    }
}
