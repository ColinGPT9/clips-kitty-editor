// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Clips Kitty: AI apps on this PC edit the project on screen (PATCHES.md,
//! section 17).
//!
//! The person turns on "Let AI apps edit the open project" in Clips
//! Kitty's Settings. Clips Kitty then calls `host.set_outside {on, roots}`
//! (a host method, so only the embedding host, which holds the embed
//! token, can call it), and this starts a SECOND server in the editor:
//!
//! - on `127.0.0.1` and an ephemeral port, with a token the server mints;
//! - listed in Concat's own `automation.json` (the config folder of
//!   `AppDirs::locate`), so `clips-kitty-editor --mcp window`, started by
//!   the person's own AI app, finds it the way Concat's MCP finds a window
//!   whose Automation page is on; the listing goes when the server stops;
//! - with no `host.*` methods;
//! - behind a gate ([`gate`]) that lets through only what an AI app may do
//!   to the project on screen, and at a pace ([`Limits`]);
//! - with an API that runs every request naming the project on screen in
//!   the window, through [`OutsideLink`] (Concat's `WindowLink`, from its
//!   live-mode pull request #601, by Irvingouj): the edit lands on screen
//!   as ONE step of the window's own undo history, after the same guards
//!   as Clips Kitty's own live edits (`kitty_live.rs`: the project on
//!   screen, no export, no sheet, no drag), and raises a notice.
//!
//! Off (`host.set_outside {on: false}`, `host.close`, the editor ending)
//! stops it, which takes the listing away. While it is off nothing is
//! served or listed: `--mcp window` says the window is not serving, as
//! before. A listing another live editor wrote is left alone (`taken`); a
//! listing whose server is gone is removed.

#![cfg_attr(not(windows), allow(dead_code))]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::net::{SocketAddr, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use concat_api::{ApiError, ErrorCode, WindowLink};
use concat_host::Session;
use concat_host::session::EditorView;
use concat_project::Command;
use concat_project::model::VideoSettings;
use concat_server::{Verdict, discovery};
use serde_json::{Value, json};

use crate::host::Shell;
use crate::studio::{Studio, same_folder};

/// How long a caller waits for the window to answer.
const PATIENCE: Duration = Duration::from_secs(10);

/// How many AI apps may be connected at once.
pub(crate) const SEATS: usize = 2;

/// How long the check of another editor's listing waits for its server.
const ALIVE_PATIENCE: Duration = Duration::from_millis(300);

/// A batch inside a batch inside ...: deeper than this is refused.
const MAX_DEPTH: usize = 8;

/// The commands an AI app may send: Clips Kitty's own list
/// (`kitty_editor/ops.py`, `ALLOWED_OPS`), without `kittyPatch`. One
/// name a line; the app's tests compare it with ops.py.
pub(crate) const ALLOWED_OPS: &str = include_str!("kitty-allowed-ops.txt");

/// What every refusal of a method AI apps may not use says.
pub(crate) const OTHER: &str = "refused: Clips Kitty lets AI apps edit the open project only. Export from the editor's Export button.";

/// What a request naming another project is refused with.
pub(crate) const NOT_SHOWN: &str =
    "refused: only the project open on the Clips Kitty Editor page can be used";

/// What a call over the pace is refused with.
pub(crate) const TOO_MANY: &str = "refused: too many changes at once - wait a moment";

/// What a call that names no command is checked as.
static NULL: Value = Value::Null;

/// Whether the outside server is on: what [`OutsideLink::live`] and the
/// gate read on the server's threads.
static ON: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The outside server, kept on the event loop's thread.
    static SERVER: RefCell<Option<concat_server::Server>> = const { RefCell::new(None) };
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

fn limits() -> MutexGuard<'static, Limits> {
    static LIMITS: OnceLock<Mutex<Limits>> = OnceLock::new();
    lock(&LIMITS, Limits::default)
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

// ── the pace ──

/// A bucket of `burst` calls, refilled at `per_second`.
#[derive(Clone, Debug)]
pub(crate) struct Bucket {
    tokens: f64,
    per_second: f64,
    burst: f64,
    last: Option<Instant>,
}

impl Bucket {
    pub(crate) fn new(per_second: f64, burst: f64) -> Bucket {
        Bucket {
            tokens: burst,
            per_second,
            burst,
            last: None,
        }
    }

    /// Takes one call at `now`; false when the bucket is empty.
    pub(crate) fn take(&mut self, now: Instant) -> bool {
        if let Some(last) = self.last {
            let gained = now.saturating_duration_since(last).as_secs_f64() * self.per_second;
            self.tokens = (self.tokens + gained).min(self.burst);
        }
        self.last = Some(now);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// The pace AI apps are held to: edits at most 5 a second with a burst of
/// 10, and 300 a minute; reads at most 20 a second.
#[derive(Clone, Debug)]
pub(crate) struct Limits {
    edits: Bucket,
    minute: VecDeque<Instant>,
    reads: Bucket,
}

/// Edits a minute.
const PER_MINUTE: usize = 300;

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            edits: Bucket::new(5.0, 10.0),
            minute: VecDeque::new(),
            reads: Bucket::new(20.0, 20.0),
        }
    }
}

impl Limits {
    /// Takes one call at `now`: an edit when `edits`, else a read.
    pub(crate) fn take(&mut self, edits: bool, now: Instant) -> bool {
        if !edits {
            return self.reads.take(now);
        }
        while self
            .minute
            .front()
            .is_some_and(|first| now.saturating_duration_since(*first) >= Duration::from_secs(60))
        {
            self.minute.pop_front();
        }
        if self.minute.len() >= PER_MINUTE || !self.edits.take(now) {
            return false;
        }
        self.minute.push_back(now);
        true
    }
}

// ── the gate ──

/// What the gate makes of one call, before the window is asked anything.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ruling {
    /// On to the API.
    Pass,
    /// `project.list`: answered with the project on screen only.
    ListShown,
    /// `project.close`: answered ok, and nothing done.
    Close,
    /// Refused, in this sentence.
    Refuse(String),
}

/// How a method is let through.
enum Kind {
    /// Names no project or file.
    Free,
    /// Names the project on screen as `path`.
    Shown,
    /// Names a file as `path`.
    File,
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

/// Refuses a command (and every command in a batch) that is not on
/// [`ALLOWED_OPS`], or that names a file outside `roots`.
pub(crate) fn check_command(command: &Value, roots: &[PathBuf]) -> Result<(), String> {
    fn walk(command: &Value, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("refused: that change is nested too deeply".to_owned());
        }
        let Some(op) = command.get("op").and_then(Value::as_str) else {
            return Err("refused: that isn't an editor command".to_owned());
        };
        if !ALLOWED_OPS.lines().any(|allowed| allowed.trim() == op) {
            return Err(format!(
                "refused: Clips Kitty doesn't let AI apps use {op} in the editor"
            ));
        }
        if op == "batch" {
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
        Ok(())
    }
    walk(command, 0)?;
    if has_probe(command) {
        return Err("refused: name a file by its path".to_owned());
    }
    let mut found = Vec::new();
    paths(command, "", &mut found);
    if found.iter().any(|path| !inside(path, roots)) {
        return Err("refused: that file is outside this project's folder".to_owned());
    }
    Ok(())
}

/// The gate's ruling on `(method, params)`, with `shown` the project on
/// screen, `roots` the folders files must be in and `limits` the pace.
pub(crate) fn rule(
    method: &str,
    params: &Value,
    shown: Option<&str>,
    roots: &[PathBuf],
    limits: &mut Limits,
    now: Instant,
) -> Ruling {
    let (kind, edits) = match method {
        "version" | "catalogue.list" | "template.list" | "project.list" => (Kind::Free, false),
        "project.close" => return Ruling::Close,
        "project.open" | "project.get" | "project.document" | "preview.frame" => {
            (Kind::Shown, false)
        }
        "edit.apply" | "edit.undo" | "edit.redo" | "media.import" | "project.save" => {
            (Kind::Shown, true)
        }
        "media.probe" => (Kind::File, false),
        _ => return Ruling::Refuse(OTHER.to_owned()),
    };
    let path = params.get("path").and_then(Value::as_str).unwrap_or("");
    match kind {
        Kind::Free => {}
        Kind::Shown => {
            let Some(shown) = shown else {
                return Ruling::Refuse(
                    "refused: no project is open on the Clips Kitty Editor page".to_owned(),
                );
            };
            if path.trim().is_empty() || !same_folder(path, shown) {
                return Ruling::Refuse(NOT_SHOWN.to_owned());
            }
        }
        Kind::File => {
            if !inside(path, roots) {
                return Ruling::Refuse(
                    "refused: that file is outside this project's folder".to_owned(),
                );
            }
        }
    }
    if method == "edit.apply" {
        let command = params.get("command").unwrap_or(&NULL);
        if let Err(why) = check_command(command, roots) {
            return Ruling::Refuse(why);
        }
    }
    if method == "media.import" {
        let file = params.get("file").and_then(Value::as_str).unwrap_or("");
        if !inside(file, roots) {
            return Ruling::Refuse(
                "refused: that file is outside this project's folder".to_owned(),
            );
        }
    }
    if !limits.take(edits, now) {
        return Ruling::Refuse(TOO_MANY.to_owned());
    }
    if method == "project.list" {
        return Ruling::ListShown;
    }
    Ruling::Pass
}

/// The gate the outside server runs every call through.
fn gate(method: &str, params: &Value) -> Verdict {
    if !ON.load(Ordering::SeqCst) {
        return Verdict::Refuse("refused: AI apps are turned off in Clips Kitty".to_owned());
    }
    let shown = crate::embed::open_folder();
    let roots = roots().clone();
    let ruling = rule(
        method,
        params,
        shown.as_deref(),
        &roots,
        &mut limits(),
        Instant::now(),
    );
    match ruling {
        Ruling::Pass => Verdict::Pass,
        Ruling::Close => Verdict::Answer(json!({})),
        Ruling::ListShown => {
            let listed: Vec<Value> = shown
                .and_then(|shown| concat_host::projects::open(&shown).ok())
                .and_then(|info| serde_json::to_value(info).ok())
                .into_iter()
                .collect();
            Verdict::Answer(Value::Array(listed))
        }
        Ruling::Refuse(why) => Verdict::Refuse(why),
    }
}

// ── the window's side ──

fn not_open(path: &str) -> ApiError {
    ApiError::new(
        ErrorCode::NotOpen,
        format!("{path} is no longer open on the Clips Kitty Editor page, or AI apps are off"),
    )
}

fn closing() -> ApiError {
    ApiError::failed("the window is closing")
}

fn no_project() -> ApiError {
    ApiError::failed("the window has no project open")
}

/// A refusal of Clips Kitty's guards, as the API answers one.
fn refusal(why: crate::kitty_live::Refusal) -> ApiError {
    let code = if why.code == "not_shown" {
        ErrorCode::NotOpen
    } else {
        ErrorCode::Refused
    };
    ApiError::new(code, format!("{}: {}", why.code, why.message))
}

/// How long the notice stays beside the project's name.
const NOTE_HOLD: Duration = Duration::from_secs(6);

/// Until when the title bar shows the notice beside the project's name.
fn note_until() -> MutexGuard<'static, Option<Instant>> {
    static UNTIL: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    lock(&UNTIL, || None)
}

/// The words the title bar shows in place of "saved" while an AI app's
/// change is new, else `None` ([`crate::studio::Studio::publish_status`]).
pub(crate) fn status_note() -> Option<String> {
    let until = (*note_until())?;
    (Instant::now() < until).then(|| crate::i18n::t("kitty.outside.changed"))
}

/// The notice each change from an AI app raises: the editor's own notice
/// card, and the same words beside the project's name for a few seconds.
/// The card alone was never seen in the window Clips Kitty embeds (the
/// black-box run of 2026-12-02 filmed three changes), while the title bar's
/// words are.
fn notice(studio: &mut Studio) {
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

/// A title an AI app adds with no lane named goes on a lane above the
/// picture: Concat's own `title_add` without `above` puts it on the lowest
/// free lane, under the video, where it is not seen.
pub(crate) fn lift_titles(command: &mut Command) {
    match command {
        Command::AddTextClip {
            track_id: None,
            above,
            ..
        } => *above = true,
        Command::Batch { commands } => commands.iter_mut().for_each(lift_titles),
        _ => {}
    }
}

/// Runs `body` on the event loop after the guards (`writes` for an edit),
/// and waits for its answer.
fn on_window<T: Send + 'static>(
    path: &str,
    writes: bool,
    body: impl FnOnce(&mut Studio) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    if !ON.load(Ordering::SeqCst) {
        return Err(not_open(path));
    }
    let path = path.to_owned();
    let (reply, answer) = mpsc::channel();
    slint::invoke_from_event_loop(move || {
        // The receiver gone means the caller stopped waiting.
        let _ = reply.send(in_window(&path, writes, body));
    })
    .map_err(|_| closing())?;
    match answer.recv_timeout(PATIENCE) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => Err(ApiError::failed(format!(
            "the window did not answer within {} s",
            PATIENCE.as_secs()
        ))),
        Err(RecvTimeoutError::Disconnected) => Err(closing()),
    }
}

/// [`on_window`]'s errand, on the event loop.
fn in_window<T>(
    path: &str,
    writes: bool,
    body: impl FnOnce(&mut Studio) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    if !ON.load(Ordering::SeqCst) {
        return Err(not_open(path));
    }
    let mut checked = Err(closing());
    Shell::with(|shell, _| {
        let studio = shell.studio.borrow();
        checked =
            crate::kitty_live::guard(crate::kitty_live::window_of(&studio, path), path, writes)
                .map_err(refusal);
    });
    checked?;
    if writes {
        // Words still in a field land first, with the studio not borrowed.
        crate::embed::commit_typing();
    }
    let mut outcome = Err(closing());
    Shell::with(|shell, app| {
        let result = {
            let mut studio = shell.studio.borrow_mut();
            let window = crate::kitty_live::window_of(&studio, path);
            match crate::kitty_live::guard(window, path, writes) {
                Ok(()) => body(&mut studio),
                Err(why) => Err(refusal(why)),
            }
        };
        if writes && result.is_ok() {
            shell.studio.borrow().publish(&app, &shell.models);
        }
        outcome = result;
    });
    outcome
}

fn session(studio: &Studio) -> Result<&Session, ApiError> {
    studio.session.as_ref().ok_or_else(no_project)
}

/// The window, lent to the outside server's API (Concat's `WindowLink`).
pub(crate) struct OutsideLink;

impl WindowLink for OutsideLink {
    fn live(&self) -> bool {
        ON.load(Ordering::SeqCst)
    }

    fn view(&self, path: &str) -> Result<EditorView, ApiError> {
        on_window(path, false, |studio| Ok(session(studio)?.view()))
    }

    fn snapshot(&self, path: &str) -> Result<Session, ApiError> {
        on_window(path, false, |studio| Ok(session(studio)?.snapshot()))
    }

    fn apply(&self, path: &str, mut command: Command) -> Result<EditorView, ApiError> {
        lift_titles(&mut command);
        if concat_project::kitty_patch::names_patch(&command) {
            return Err(ApiError::new(
                ErrorCode::Refused,
                "kittyPatch is only for Clips Kitty's own changes to the project on screen",
            ));
        }
        on_window(path, true, move |studio| {
            let view = studio
                .try_apply(command)
                .ok_or_else(no_project)?
                .map_err(|why| ApiError::new(ErrorCode::Refused, why))?;
            notice(studio);
            Ok(view)
        })
    }

    fn set_video(&self, _path: &str, _video: VideoSettings) -> Result<EditorView, ApiError> {
        // A new frame size would break a gaming clip's layout.
        Err(ApiError::new(ErrorCode::Refused, OTHER))
    }

    fn undo(&self, path: &str) -> Result<EditorView, ApiError> {
        on_window(path, true, |studio| {
            let could = session(studio)?.can_undo();
            studio.undo();
            if could {
                notice(studio);
            }
            Ok(session(studio)?.view())
        })
    }

    fn redo(&self, path: &str) -> Result<EditorView, ApiError> {
        on_window(path, true, |studio| {
            let could = session(studio)?.can_redo();
            studio.redo();
            if could {
                notice(studio);
            }
            Ok(session(studio)?.view())
        })
    }

    fn save(&self, path: &str) -> Result<(), ApiError> {
        on_window(path, false, |studio| {
            studio.save(false);
            Ok(())
        })
    }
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

/// Removes a listing whose server is gone (an editor that crashed with
/// the switch on). Run off the event loop at every embedded start.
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
        api.share_window(Arc::new(OutsideLink));
        Ok(api)
    })?;
    if !server
        .json_addr()
        .is_some_and(|address| address.ip().is_loopback())
    {
        server.stop_detached();
        return Err("the server for AI apps would not be on loopback".to_owned());
    }
    *limits() = Limits::default();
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
            let mut command: Command = serde_json::from_value(value).expect("a command");
            lift_titles(&mut command);
            serde_json::to_value(&command).expect("json")
        };
        let alone = lifted(json!({ "op": "addTextClip", "trackId": null, "start": 2.0 }));
        assert_eq!(alone["above"], json!(true), "{alone}");
        let named = lifted(json!({ "op": "addTextClip", "trackId": "t1", "start": 2.0 }));
        assert_ne!(
            named["above"],
            json!(true),
            "a lane the app named is kept: {named}"
        );
        let batch = lifted(json!({ "op": "batch", "commands": [
            { "op": "addTextClip", "trackId": null, "start": 1.0 },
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
    fn kitty_outside_allows_kitty_s_list_without_kitty_patch() {
        let ops: Vec<&str> = ALLOWED_OPS.lines().map(str::trim).collect();
        assert!(ops.contains(&"addTextClip") && ops.contains(&"batch"));
        assert!(!ops.contains(&"kittyPatch"));
        assert!(!ops.iter().any(|op| op.is_empty()), "no blank lines");
        assert!(ok(json!({"op": "addTextClip", "start": 1.0}), &[]));
        assert!(!ok(json!({"op": "kittyPatch", "timelines": []}), &[]));
        assert!(!ok(json!({"op": "setTimelineVideo"}), &[]));
        assert!(!ok(json!({"start": 1.0}), &[]));
        // Through batches, however deep.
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
        let root = std::fs::canonicalize(scratch.path().join(".")).expect("real");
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
    fn kitty_outside_gate_rules_by_method() {
        let scratch = Scratch::new("scratch");
        let shown = scratch.path().to_string_lossy().into_owned();
        let roots = vec![std::fs::canonicalize(scratch.path()).expect("real")];
        let mut limits = Limits::default();
        let now = Instant::now();
        let mut ask = |method: &str, params: Value| {
            rule(
                method,
                &params,
                Some(shown.as_str()),
                &roots,
                &mut limits,
                now,
            )
        };
        assert_eq!(ask("version", json!({})), Ruling::Pass);
        assert_eq!(ask("project.list", json!({})), Ruling::ListShown);
        assert_eq!(ask("project.close", json!({"path": "x"})), Ruling::Close);
        assert_eq!(ask("project.get", json!({"path": shown})), Ruling::Pass);
        assert_eq!(
            ask(
                "edit.apply",
                json!({"path": shown, "command": {"op": "addTrack", "bottom": false}})
            ),
            Ruling::Pass
        );
        for method in [
            "project.create",
            "template.instantiate",
            "project.setVideo",
            "export.run",
            "export.status",
            "export.cancel",
            "template.save",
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
        assert!(matches!(
            ask("media.import", json!({"path": shown, "file": elsewhere})),
            Ruling::Refuse(_)
        ));
        assert!(matches!(
            ask("media.probe", json!({"path": elsewhere})),
            Ruling::Refuse(_)
        ));
        // Nothing on screen: nothing named a project goes through.
        let mut limits = Limits::default();
        assert!(matches!(
            rule(
                "project.get",
                &json!({"path": shown}),
                None,
                &roots,
                &mut limits,
                now
            ),
            Ruling::Refuse(_)
        ));
    }

    #[test]
    fn kitty_outside_paces_edits_and_reads() {
        let mut limits = Limits::default();
        let start = Instant::now();
        let edits = (0..40).filter(|_| limits.take(true, start)).count();
        assert_eq!(edits, 10, "a burst of 10");
        assert!(!limits.take(true, start));
        assert!(
            limits.take(true, start + Duration::from_millis(250)),
            "5 a second come back"
        );
        let reads = (0..40).filter(|_| limits.take(false, start)).count();
        assert_eq!(reads, 20);
        // 300 a minute, however they are spread.
        let mut limits = Limits::default();
        let mut taken = 0;
        for tick in 0..2000u64 {
            if limits.take(true, start + Duration::from_millis(tick * 25)) {
                taken += 1;
            }
        }
        assert!(taken <= PER_MINUTE, "{taken} in 50 s");
        let mut limits = Limits::default();
        let mut later = 0;
        for tick in 0..1000u64 {
            if limits.take(true, start + Duration::from_millis(61_000 + tick * 200)) {
                later += 1;
            }
        }
        assert!(later > 0, "the minute rolls on");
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
