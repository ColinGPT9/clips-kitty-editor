// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Voice-over with Clips Kitty's voices (Clips Kitty): Concat's own Text to
//! speech pane, while the host offers it, speaks with the app's voices
//! (the built-in voice, Voicebox, VoiceStudio, ElevenLabs on the person's
//! own key, or their own voice app) instead of a voice model of the
//! editor's own, which this build does not carry (PATCHES.md, section 21).
//!
//! The pane's family list is not touched: `concat-speech` keeps its three
//! families. "Clips Kitty voices" is a mode of the pane, shown in place of
//! upstream's form while the host's offer stands (`speech-pane.slint` and
//! `SpeechDialog` pick the form). Without `--embed`, or with an app that
//! sends no offer, the pane is upstream's.
//!
//! The editor does none of the work, as with Other languages
//! (kitty_langs.rs) and Animations (kitty_anim.rs): it draws the form, keeps
//! its state and asks the host. Its asks go in the same `host.state` `asks`
//! list, numbered by the same `seq` ([`crate::kitty_langs::push_ask`]); the
//! host answers through the `host.voice` method. The host speaks the lines
//! and puts them in the project on screen through `host.live_apply`
//! (kitty_live.rs), so a voice-over, and a redo of one line, is one undo
//! step.
//!
//! Three parts, as kitty_anim.rs:
//! - [`parse`]: the host's messages, checked;
//! - [`Voice`]: the asks and the form's state, a plain reducer with the
//!   clock and the timeline ([`Ctx`]) passed in, tested without a window
//!   (`kitty_voice_tests.rs`);
//! - [`wire`], [`push`] and [`host_message`]: the window and the API's
//!   thread, around one process-wide [`Voice`].
//!
//! The bridge is described in PATCHES.md, section 22.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::kitty_langs::Ask;

/// How many asks a reducer of its own keeps (tests).
const LOCAL_ASKS_KEPT: usize = crate::kitty_langs::ASKS_KEPT;
/// How long the options and a voice list may take.
pub(crate) const ANSWER_WAIT: Duration = Duration::from_secs(15);
/// How long the host may take to take on a make or a redo.
pub(crate) const LONG_WAIT: Duration = Duration::from_secs(30);
/// The longest string a host message may carry, in characters.
pub(crate) const MAX_TEXT: usize = 2000;
/// The most engines the options may list.
pub(crate) const MAX_ENGINES: usize = 16;
/// The most languages the options may list.
pub(crate) const MAX_LANGUAGES: usize = 300;
/// The most voices one list may hold.
pub(crate) const MAX_VOICES: usize = 300;
/// The most lines one voice-over may have.
pub(crate) const MAX_LINES: usize = 60;
/// The longest line, in characters.
pub(crate) const MAX_LINE: usize = 5000;
/// The speeds the form offers when the engine names none.
pub(crate) const SPEEDS: (f64, f64) = (0.5, 2.0);
/// How often, while the pane is open and the picked voice app can't speak
/// (closed), the app is asked again, so the form shows it ready soon after
/// the app is opened (ux:voice: it still said closed 20 s later). Never for
/// a paid engine: each of those asks would reach its service.
pub(crate) const RECHECK: Duration = Duration::from_secs(4);
/// What a quiet look at the engines (`recheck`, while the pane is open and
/// the picked voice can speak) is about: its answer changes the form only
/// when an engine changed, so Voice from says "Open Voicebox to use it."
/// beside a voice app closed since (ux:voice-2), and no voice list is asked
/// for an unchanged engine (a paid engine's list would reach its service).
const QUIET: &str = "quiet";
/// The residual key of a voice-over line's pieces (its sound and its
/// captions): `{take, line, text, voice, language, speed}`.
pub(crate) const VOICE_KEY: &str = "kittyVoice";

/// Every `kind` the host may send.
pub(crate) const MESSAGE_KINDS: [&str; 8] = [
    "offer", "options", "voices", "line", "accepted", "progress", "done", "failed",
];

/// Where a voice comes from, as the host offers it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Engine {
    pub id: String,
    pub name: String,
    /// Can speak now. One that cannot is still listed, with `message`
    /// saying why ("Open Voicebox to use it."): the form never swaps it
    /// for another.
    pub ready: bool,
    pub message: String,
    /// A paid service on the person's own account (ElevenLabs).
    pub paid: bool,
    /// Speaks at a speed of the form's choosing.
    pub pace: bool,
    /// The speeds it takes.
    pub speed: (f64, f64),
}

/// A language the voices speak.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Language {
    pub code: String,
    pub name: String,
}

/// One voice of a list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VoiceRow {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub ready: bool,
}

/// One engine's voices in one language, as the host sent them.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct VoiceList {
    pub voices: Vec<VoiceRow>,
    pub default: String,
    /// Why there are none, or a warning, in the app's words.
    pub message: String,
    /// The app's code for it: "ok", or why the engine can't speak
    /// ("not_running" for a closed voice app, "no_key", "bad_key", ...).
    pub code: String,
}

impl VoiceList {
    /// The engine can't speak now: no voices, and the app says why with a
    /// code that is not "ok" (a closed Voicebox or VoiceStudio).
    pub fn closed(&self) -> bool {
        self.voices.is_empty()
            && !self.message.is_empty()
            && !matches!(self.code.as_str(), "" | "ok")
    }
}

/// A line of a voice-over on the timeline, read from its sound piece's
/// `kittyVoice`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    /// The sound piece's item id.
    pub item: String,
    pub line: String,
    pub take: String,
    pub text: String,
    pub voice: String,
    pub language: String,
    pub speed: Option<f64>,
}

/// What a make was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Make,
    Redo,
}

/// What Try again does beside an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Retry {
    /// Not offered: the message stands, and the main button is the way on.
    No,
    /// The options and the voices are asked afresh; nothing is made.
    Refresh,
    /// The make or redo that failed is asked again, as the form is now.
    Again,
}

/// A make or a redo, from the press to the host's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Making {
    #[default]
    Idle,
    /// Asked; the host has not taken it on yet.
    Asking { re: u64, action: Action },
    /// The host took it on.
    Working { re: u64, action: Action },
}

/// One `host.voice` message, checked.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Message {
    Offer {
        available: bool,
    },
    Options {
        re: u64,
        engines: Vec<Engine>,
        engine: String,
        languages: Vec<Language>,
        language: String,
        speed: Option<(f64, f64)>,
    },
    Voices {
        re: u64,
        engine: String,
        language: String,
        list: VoiceList,
    },
    /// A line's words and voice (an older bridge's answer; the form reads
    /// the line from the timeline itself).
    Line {
        item: String,
        text: String,
    },
    Accepted {
        re: u64,
    },
    Progress {
        re: Option<u64>,
        text: String,
        stage: String,
        line: Option<u64>,
        lines: Option<u64>,
        fraction: Option<f32>,
    },
    Done {
        re: u64,
        action: Option<Action>,
        lines: Option<u64>,
        start: Option<f64>,
        text: String,
        note: String,
        overlap: bool,
    },
    Failed {
        re: Option<u64>,
        text: String,
        retry: bool,
    },
}

fn bad(field: &str) -> String {
    format!("bad message: {field}")
}

fn string_in(value: &Value, field: &str) -> Result<String, String> {
    let text = value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| bad(field))?;
    if text.chars().count() > MAX_TEXT {
        return Err(bad(field));
    }
    Ok(text.to_owned())
}

/// A string field that may be missing or null: empty then.
fn optional_string(value: &Value, field: &str) -> Result<String, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(_) => string_in(value, field),
    }
}

fn bool_in(value: &Value, field: &str) -> Result<bool, String> {
    value
        .get(field)
        .and_then(Value::as_bool)
        .ok_or_else(|| bad(field))
}

fn optional_bool(value: &Value, field: &str, default: bool) -> Result<bool, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(default),
        Some(flag) => flag.as_bool().ok_or_else(|| bad(field)),
    }
}

fn re_in(value: &Value) -> Result<u64, String> {
    value
        .get("re")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("re"))
}

fn optional_re(value: &Value) -> Result<Option<u64>, String> {
    match value.get("re") {
        None | Some(Value::Null) => Ok(None),
        Some(_) => re_in(value).map(Some),
    }
}

/// A finite number, or `None` when missing or null.
fn number_in(value: &Value, field: &str) -> Result<Option<f64>, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(number) => number
            .as_f64()
            .filter(|number| number.is_finite())
            .map(Some)
            .ok_or_else(|| bad(field)),
    }
}

/// A whole number, or `None` when missing or null.
fn count_in(value: &Value, field: &str) -> Result<Option<u64>, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(number) => number.as_u64().map(Some).ok_or_else(|| bad(field)),
    }
}

/// `{min, max}`: a range of speeds inside [`SPEEDS`], or `None` when
/// missing or null.
fn speeds_in(value: &Value, field: &str) -> Result<Option<(f64, f64)>, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(range) => {
            let min = number_in(range, "min").map_err(|_| bad(field))?;
            let max = number_in(range, "max").map_err(|_| bad(field))?;
            match (min, max) {
                (Some(min), Some(max)) if min > 0.0 && min <= max => {
                    let min = min.clamp(SPEEDS.0, SPEEDS.1);
                    let max = max.clamp(SPEEDS.0, SPEEDS.1);
                    Ok(Some((min, max)))
                }
                _ => Err(bad(field)),
            }
        }
    }
}

/// A list field, at most `most` long; empty when missing or null.
fn list_in<'a>(value: &'a Value, field: &str, most: usize) -> Result<&'a [Value], String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(&[]),
        Some(list) => {
            let list = list.as_array().ok_or_else(|| bad(field))?;
            if list.len() > most {
                return Err(bad(field));
            }
            Ok(list.as_slice())
        }
    }
}

fn engine_in(item: &Value, speed: (f64, f64)) -> Result<Engine, String> {
    let field = |name: &str| format!("engines.{name}");
    Ok(Engine {
        id: string_in(item, "id").map_err(|_| bad(&field("id")))?,
        name: string_in(item, "name").map_err(|_| bad(&field("name")))?,
        ready: optional_bool(item, "ready", true).map_err(|_| bad(&field("ready")))?,
        message: optional_string(item, "message").map_err(|_| bad(&field("message")))?,
        paid: optional_bool(item, "paid", false).map_err(|_| bad(&field("paid")))?,
        pace: optional_bool(item, "pace", true).map_err(|_| bad(&field("pace")))?,
        speed: speeds_in(item, "speed")
            .map_err(|_| bad(&field("speed")))?
            .unwrap_or(speed),
    })
}

fn language_in(item: &Value) -> Result<Language, String> {
    Ok(Language {
        code: string_in(item, "code").map_err(|_| bad("languages.code"))?,
        name: optional_string(item, "name").map_err(|_| bad("languages.name"))?,
    })
}

fn voice_in(item: &Value) -> Result<VoiceRow, String> {
    Ok(VoiceRow {
        id: string_in(item, "id").map_err(|_| bad("voices.id"))?,
        label: optional_string(item, "label").map_err(|_| bad("voices.label"))?,
        detail: optional_string(item, "detail").map_err(|_| bad("voices.detail"))?,
        ready: optional_bool(item, "ready", true).map_err(|_| bad("voices.ready"))?,
    })
}

fn action_in(value: &Value) -> Result<Option<Action>, String> {
    match value.get("action") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(word)) => match word.as_str() {
            "make" => Ok(Some(Action::Make)),
            "redo" => Ok(Some(Action::Redo)),
            _ => Err(bad("action")),
        },
        Some(_) => Err(bad("action")),
    }
}

/// A `host.voice` message, checked: its project and what it says.
pub(crate) fn parse(params: &Value) -> Result<(String, Message), String> {
    if !params.is_object() {
        return Err(bad("params"));
    }
    let project = string_in(params, "project")?;
    let kind = params
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("kind"))?;
    if !MESSAGE_KINDS.contains(&kind) {
        return Err("unknown kind".to_owned());
    }
    let message = match kind {
        "offer" => Message::Offer {
            available: bool_in(params, "available")?,
        },
        "options" => {
            let speed = speeds_in(params, "speed")?;
            let engines = list_in(params, "engines", MAX_ENGINES)?
                .iter()
                .map(|item| engine_in(item, speed.unwrap_or(SPEEDS)))
                .collect::<Result<Vec<_>, _>>()?;
            let languages = list_in(params, "languages", MAX_LANGUAGES)?
                .iter()
                .map(language_in)
                .collect::<Result<Vec<_>, _>>()?;
            Message::Options {
                re: re_in(params)?,
                engines,
                engine: optional_string(params, "engine")?,
                languages,
                language: optional_string(params, "language")?,
                speed,
            }
        }
        "voices" => Message::Voices {
            re: re_in(params)?,
            engine: optional_string(params, "engine")?,
            language: optional_string(params, "language")?,
            list: VoiceList {
                voices: list_in(params, "voices", MAX_VOICES)?
                    .iter()
                    .map(voice_in)
                    .collect::<Result<Vec<_>, _>>()?,
                default: optional_string(params, "default")?,
                message: optional_string(params, "message")?,
                code: optional_string(params, "code")?,
            },
        },
        "line" => Message::Line {
            item: string_in(params, "item")?,
            text: optional_string(params, "text")?,
        },
        "accepted" => Message::Accepted { re: re_in(params)? },
        "progress" => Message::Progress {
            re: optional_re(params)?,
            text: optional_string(params, "text")?,
            stage: optional_string(params, "stage")?,
            line: count_in(params, "line")?,
            lines: count_in(params, "lines")?,
            fraction: number_in(params, "fraction")?
                .map(|fraction| fraction.clamp(0.0, 1.0) as f32),
        },
        "done" => Message::Done {
            re: re_in(params)?,
            action: action_in(params)?,
            lines: count_in(params, "lines")?,
            start: number_in(params, "start")?,
            text: optional_string(params, "text")?,
            note: optional_string(params, "note")?,
            overlap: optional_bool(params, "overlap", false)?,
        },
        "failed" => Message::Failed {
            re: optional_re(params)?,
            text: optional_string(params, "text")?,
            retry: optional_bool(params, "retry", true)?,
        },
        _ => return Err("unknown kind".to_owned()),
    };
    Ok((project, message))
}

/// A voice-over line from its sound piece's `kittyVoice` value; `None`
/// when the value has no line id.
pub(crate) fn line_from(item: &str, value: &Value) -> Option<Line> {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_default()
    };
    let line = text("line");
    if line.is_empty() || item.is_empty() {
        return None;
    }
    Some(Line {
        item: item.to_owned(),
        line,
        take: text("take"),
        text: text("text"),
        voice: text("voice"),
        language: text("language"),
        speed: value
            .get("speed")
            .and_then(Value::as_f64)
            .filter(|speed| speed.is_finite() && *speed > 0.0),
    })
}

/// The script's lines: one per line break, trimmed, blank ones dropped.
pub(crate) fn lines_of(script: &str) -> Vec<String> {
    script
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What the timeline says when the form needs it: the playhead, whether
/// the pane is open, and the one voice-over line selected, if any.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Ctx {
    pub playhead: f64,
    pub open: bool,
    pub line: Option<Line>,
    /// How many voice-over sound pieces the project has, on every tab: fewer
    /// than right after a make means it was taken back (Ctrl+Z), and the form
    /// stops saying it was added (ux:voice-2). Every tab, not the showing
    /// one: turning to a language tab (which never copies a voice-over) is
    /// not an undo (fix:voice-fix-1).
    pub voice_pieces: usize,
}

/// The form's state.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Page {
    /// The host offers its voices for the open project.
    pub offered: bool,
    /// The options came.
    pub loaded: bool,
    pub engines: Vec<Engine>,
    pub engine: Option<String>,
    pub languages: Vec<Language>,
    pub language: Option<String>,
    /// The speeds when an engine names none.
    pub speeds: (f64, f64),
    /// Each engine's voices, by engine and language.
    pub voices: HashMap<(String, String), VoiceList>,
    pub voice: Option<String>,
    pub speed: f64,
    pub captions: bool,
    /// The script of a new voice-over.
    pub script: String,
    /// The voice-over line selected on the timeline: the form redoes it.
    pub line: Option<Line>,
    /// That line's words, as the form shows them.
    pub redo_text: String,
    pub making: Making,
    /// The host's stage, worded, and how far, when it says.
    pub progress: Option<(String, Option<f32>)>,
    /// What went wrong, and what Try again does about it.
    pub error: Option<(String, Retry)>,
    /// The voice-over line the redo under way speaks: when it fails with
    /// another line picked since, Try again is not offered (it would redo,
    /// and with a paid voice pay for, that other line).
    pub asked_line: Option<String>,
    /// What the last make or redo did.
    pub done: Option<String>,
    /// The host's note on it.
    pub note: Option<String>,
    /// Rises when the form's words are replaced from here (a line picked,
    /// or let go), so the script box takes them over the draft.
    pub seed: i32,
    /// The lines of the make under way, and of the last one done: the same
    /// script again would add a second copy, which the button's tooltip
    /// says (ux:voice).
    pub asked: Option<Vec<String>>,
    pub made: Option<Vec<String>>,
    /// After a make: `Some(None)` until the timeline is next looked at,
    /// then `Some(Some(n))`, the voice-over pieces the tab had then.
    pub made_pieces: Option<Option<usize>>,
}

impl Default for Page {
    fn default() -> Page {
        Page {
            offered: false,
            loaded: false,
            engines: Vec::new(),
            engine: None,
            languages: Vec::new(),
            language: None,
            speeds: SPEEDS,
            voices: HashMap::new(),
            voice: None,
            speed: 1.0,
            captions: true,
            script: String::new(),
            line: None,
            redo_text: String::new(),
            making: Making::Idle,
            progress: None,
            error: None,
            asked_line: None,
            done: None,
            note: None,
            seed: 0,
            asked: None,
            made: None,
            made_pieces: None,
        }
    }
}

impl Page {
    /// The engine picked.
    pub fn engine(&self) -> Option<&Engine> {
        let id = self.engine.as_deref()?;
        self.engines.iter().find(|engine| engine.id == id)
    }

    /// The picked engine's voices in the picked language, when they came.
    pub fn voice_list(&self) -> Option<&VoiceList> {
        let key = (
            self.engine.clone().unwrap_or_default(),
            self.language.clone().unwrap_or_default(),
        );
        self.voices.get(&key)
    }

    /// The speeds the picked engine takes.
    pub fn speed_range(&self) -> (f64, f64) {
        self.engine().map_or(self.speeds, |engine| engine.speed)
    }

    /// Whether the picked engine takes a speed.
    pub fn paced(&self) -> bool {
        self.engine().is_none_or(|engine| engine.pace)
    }

    /// A make or a redo is under way.
    pub fn busy(&self) -> bool {
        self.making != Making::Idle
    }

    /// Redoing a selected line rather than making a new voice-over.
    pub fn redoing(&self) -> bool {
        self.line.is_some()
    }

    /// The words the form shows: the line's, or the script.
    pub fn text(&self) -> &str {
        if self.redoing() {
            &self.redo_text
        } else {
            &self.script
        }
    }

    /// Why the picked engine can't speak now, in the app's words: the
    /// engine is not ready ("Add your ElevenLabs key in Settings > Voice."),
    /// or its voice list came back empty with the reason ("Open Voicebox to
    /// use it."). `None` when it can, or while its list is on its way.
    pub fn problem(&self) -> Option<String> {
        let engine = self.engine()?;
        if !engine.ready {
            return Some(if engine.message.is_empty() {
                crate::i18n::t("kitty.voice.cannotSpeak")
            } else {
                engine.message.clone()
            });
        }
        self.voice_list()
            .filter(|list| list.closed())
            .map(|list| list.message.clone())
    }

    /// Why the main button can't be pressed, in words; `None` when it can.
    /// A voice app that is closed is named before anything else, so the
    /// tooltip never says "Pick a voice first." for it (ux:voice).
    pub fn blocked(&self) -> Option<String> {
        if self.busy() {
            return Some(crate::i18n::t("kitty.voice.busy"));
        }
        if !self.loaded {
            return Some(crate::i18n::t("kitty.voice.asking"));
        }
        if let Some(problem) = self.problem() {
            return Some(problem);
        }
        if self.text().trim().is_empty() {
            return Some(crate::i18n::t("kitty.voice.typeFirst"));
        }
        if self.voice.as_deref().is_none_or(str::is_empty) {
            return Some(crate::i18n::t("kitty.voice.pickVoice"));
        }
        None
    }

    /// Try again beside the error makes (or redoes) again, rather than
    /// asking for the options: the last make failed and the picked voice
    /// can speak. With one that can't (closed since), it is that voice's
    /// own Try again, which reads its state afresh and spends nothing.
    pub fn makes_again(&self) -> bool {
        matches!(self.error, Some((_, Retry::Again))) && !self.busy() && self.problem().is_none()
    }

    fn speed_held(&self) -> f64 {
        let (min, max) = self.speed_range();
        self.speed.clamp(min, max)
    }
}

/// The pick kept when a list comes again: the one picked when the list
/// still has it, else the one the host named, else the first.
fn keep(picked: &Option<String>, offered: &[String], told: String) -> Option<String> {
    picked
        .clone()
        .filter(|id| offered.contains(id))
        .or_else(|| offered.contains(&told).then_some(told))
        .or_else(|| offered.first().cloned())
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// One ask still waiting for its answer.
#[derive(Clone, Debug, PartialEq)]
struct Waiting {
    re: u64,
    kind: &'static str,
    until: Option<Instant>,
    /// The engine and language a voice list is for.
    about: (String, String),
}

/// The asks and the form, for the life of the process.
#[derive(Debug, Default)]
pub(crate) struct Voice {
    pub page: Page,
    /// The asks go in kitty_langs.rs's list, which `host.state` shows; a
    /// reducer of its own (the tests') keeps them here.
    shared: bool,
    local: VecDeque<Ask>,
    seq: u64,
    waiting: Vec<Waiting>,
    /// The pane was open at the last look (`recheck`).
    was_open: bool,
    /// When a closed voice app was last asked about again.
    checked_at: Option<Instant>,
}

impl Voice {
    fn shared() -> Voice {
        Voice {
            shared: true,
            ..Voice::default()
        }
    }

    /// The asks this reducer kept (not the shared list's).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn asks(&self) -> impl Iterator<Item = &Ask> {
        self.local.iter()
    }

    fn ask(
        &mut self,
        project: &str,
        kind: &'static str,
        params: Value,
        wait: Option<(Instant, Duration)>,
        about: (String, String),
    ) -> u64 {
        let seq = if self.shared {
            crate::kitty_langs::push_ask(project, kind, params)
        } else {
            self.seq += 1;
            self.local.push_back(Ask {
                seq: self.seq,
                project: project.to_owned(),
                kind,
                params,
            });
            while self.local.len() > LOCAL_ASKS_KEPT {
                self.local.pop_front();
            }
            self.seq
        };
        log::info!("kitty voice: ask {seq}, {kind}");
        self.waiting.push(Waiting {
            re: seq,
            kind,
            until: wait.map(|(now, wait)| now + wait),
            about,
        });
        seq
    }

    fn waiting_for(&self, kind: &str) -> bool {
        self.waiting.iter().any(|waiting| waiting.kind == kind)
    }

    fn take(&mut self, re: u64) -> Option<Waiting> {
        let at = self.waiting.iter().position(|waiting| waiting.re == re)?;
        Some(self.waiting.remove(at))
    }

    fn ask_options(&mut self, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        if !self.page.offered {
            return;
        }
        // One ask at a time. A quiet look on its way (`recheck`) answers
        // this one too, so it is quiet no more: its answer is taken in full
        // and the voices are asked after it. Left quiet, an unchanged answer
        // was dropped and the form said "Finding voices..." for good.
        if let Some(waiting) = self
            .waiting
            .iter_mut()
            .find(|waiting| waiting.kind == "voice.options")
        {
            if waiting.about.0 == QUIET {
                waiting.about.0.clear();
                waiting.until = Some(now + ANSWER_WAIT);
            }
            return;
        }
        self.ask(
            project,
            "voice.options",
            json!({ "locale": crate::i18n::current() }),
            Some((now, ANSWER_WAIT)),
            (String::new(), String::new()),
        );
    }

    /// The picked engine's voices in the picked language, asked for once.
    fn ask_voices(&mut self, project: Option<&str>, now: Instant) {
        let (Some(project), Some(engine)) = (project, self.page.engine.clone()) else {
            return;
        };
        let language = self.page.language.clone().unwrap_or_default();
        let about = (engine.clone(), language.clone());
        if self.page.voices.contains_key(&about)
            || self
                .waiting
                .iter()
                .any(|waiting| waiting.kind == "voice.voices" && waiting.about == about)
        {
            return;
        }
        self.ask(
            project,
            "voice.voices",
            json!({ "engine": engine, "language": language }),
            Some((now, ANSWER_WAIT)),
            about,
        );
    }

    /// The voice picked when the list for the picked engine and language
    /// came: the one picked already if the list has it, else the list's
    /// default, else its first ready voice.
    fn settle_voice(&mut self) {
        let Some(list) = self.page.voice_list() else {
            return;
        };
        let has = |id: &str| {
            list.voices
                .iter()
                .any(|voice| voice.id == id && voice.ready)
        };
        if self.page.voice.as_deref().is_some_and(has) {
            return;
        }
        let picked = if has(&list.default) {
            Some(list.default.clone())
        } else {
            list.voices
                .iter()
                .find(|voice| voice.ready)
                .map(|voice| voice.id.clone())
        };
        self.page.voice = picked;
    }

    /// The form came into view: the options are asked for afresh (a voice
    /// app opened since, or a key added, shows as ready).
    pub fn shown(&mut self, project: Option<&str>, now: Instant) {
        self.ask_options(project, now);
    }

    /// The clock's look at the pane (ux:voice). The pane opened again: the
    /// options are asked afresh, so a voice app closed or opened since shows
    /// as it is now in Voice from. While it stays open with a voice app
    /// that can't speak picked (closed), the app is asked again every
    /// [`RECHECK`], so the form turns ready soon after the app is opened.
    /// Never for a paid engine (each ask would reach its service): there
    /// Try again asks. True when the form changed.
    pub fn recheck(&mut self, ctx: &Ctx, project: Option<&str>, now: Instant) -> bool {
        let opened = ctx.open && !self.was_open;
        self.was_open = ctx.open;
        if !ctx.open || !self.page.offered || self.page.busy() {
            return false;
        }
        if opened {
            self.checked_at = Some(now);
            self.ask_options(project, now);
            return false;
        }
        let problem = self.page.problem().is_some();
        let paid = self.page.engine().is_some_and(|engine| engine.paid);
        let due = self
            .checked_at
            .is_none_or(|at| now.saturating_duration_since(at) >= RECHECK);
        if !due || self.waiting_for("voice.options") || self.waiting_for("voice.voices") {
            return false;
        }
        // A paid engine that can't speak is left to Try again.
        if problem && paid {
            return false;
        }
        self.checked_at = Some(now);
        if problem {
            self.refresh(project, now);
        } else {
            self.ask_quiet_options(project, now);
        }
        false
    }

    /// The engines asked again quietly: no list is asked and nothing
    /// changes unless an engine did (ux:voice-2). The host answers from
    /// its own settings and a look at the voice apps on this PC; a paid
    /// service is never asked.
    fn ask_quiet_options(&mut self, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        if !self.page.offered || !self.page.loaded {
            return;
        }
        self.ask(
            project,
            "voice.options",
            json!({ "locale": crate::i18n::current() }),
            Some((now, ANSWER_WAIT)),
            (QUIET.to_owned(), String::new()),
        );
    }

    /// The timeline's voice-over pieces as last seen: after a make, fewer
    /// than right after it means it was taken back, and the form no longer
    /// says it was added, nor that the same script would add a copy
    /// (ux:voice-2). True when the form changed.
    pub fn pieces(&mut self, ctx: &Ctx) -> bool {
        match self.page.made_pieces {
            Some(None) => {
                self.page.made_pieces = Some(Some(ctx.voice_pieces));
                false
            }
            Some(Some(seen)) if ctx.voice_pieces < seen => {
                self.page.made_pieces = None;
                self.page.made = None;
                self.page.done = None;
                self.page.note = None;
                true
            }
            Some(Some(seen)) if ctx.voice_pieces > seen => {
                self.page.made_pieces = Some(Some(ctx.voice_pieces));
                false
            }
            _ => false,
        }
    }

    /// The options asked afresh, and the picked engine's voices after them.
    fn refresh(&mut self, project: Option<&str>, now: Instant) {
        let key = (
            self.page.engine.clone().unwrap_or_default(),
            self.page.language.clone().unwrap_or_default(),
        );
        self.page.voices.remove(&key);
        self.ask_options(project, now);
    }

    /// An engine was picked, by its row.
    pub fn pick_engine(&mut self, index: i32, project: Option<&str>, now: Instant) {
        let Some(engine) = usize::try_from(index)
            .ok()
            .and_then(|row| self.page.engines.get(row))
            .map(|engine| engine.id.clone())
        else {
            return;
        };
        if self.page.engine.as_deref() == Some(engine.as_str()) {
            return;
        }
        // Its voices are asked afresh: a voice app closed or opened since
        // its list came shows as it is now, never its old voices
        // (bb:voice-1: a closed Voicebox still listed them).
        let about = (
            engine.clone(),
            self.page.language.clone().unwrap_or_default(),
        );
        self.page.voices.remove(&about);
        self.page.engine = Some(engine);
        self.page.voice = None;
        self.page.speed = self.page.speed_held();
        // What the last make said, or why it failed, was about the engine
        // picked before.
        self.page.done = None;
        self.page.note = None;
        if !self.page.busy() {
            self.page.error = None;
        }
        self.settle_voice();
        self.ask_voices(project, now);
    }

    /// A language was picked, by its row.
    pub fn pick_language(&mut self, index: i32, project: Option<&str>, now: Instant) {
        let Some(code) = usize::try_from(index)
            .ok()
            .and_then(|row| self.page.languages.get(row))
            .map(|language| language.code.clone())
        else {
            return;
        };
        if self.page.language.as_deref() == Some(code.as_str()) {
            return;
        }
        self.page.language = Some(code);
        self.page.voice = None;
        self.page.done = None;
        self.page.note = None;
        self.settle_voice();
        self.ask_voices(project, now);
    }

    /// A voice was picked, by its row; one that is not ready is not.
    pub fn pick_voice(&mut self, index: i32) {
        let picked = usize::try_from(index)
            .ok()
            .and_then(|row| self.page.voice_list()?.voices.get(row))
            .filter(|voice| voice.ready)
            .map(|voice| voice.id.clone());
        if picked.is_some() {
            self.page.voice = picked;
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.page.speed = if speed.is_finite() { speed } else { 1.0 };
        self.page.speed = self.page.speed_held();
    }

    pub fn set_captions(&mut self, on: bool) {
        self.page.captions = on;
    }

    /// The words typed: the line's while one is selected, else the script.
    pub fn edit(&mut self, text: &str) {
        if self.page.redoing() {
            self.page.redo_text = text.to_owned();
        } else {
            self.page.script = text.to_owned();
        }
    }

    fn start_making(&mut self, re: u64, action: Action) {
        self.page.making = Making::Asking { re, action };
        self.page.progress = None;
        self.page.error = None;
        self.page.done = None;
        self.page.note = None;
    }

    /// Make voice-over: each line of the script spoken, at the playhead.
    pub fn make(&mut self, ctx: &Ctx, project: Option<&str>, now: Instant) {
        if self.page.redoing() || self.page.busy() {
            return;
        }
        if let Some(why) = self.page.blocked() {
            self.page.error = Some((why, Retry::No));
            return;
        }
        let Some(project) = project else {
            return;
        };
        let lines = lines_of(&self.page.script);
        if lines.is_empty() {
            self.page.error = Some((crate::i18n::t("kitty.voice.typeFirst"), Retry::No));
            return;
        }
        if lines.len() > MAX_LINES {
            self.page.error = Some((
                crate::i18n::tf("kitty.voice.tooManyLines", &[&MAX_LINES]),
                Retry::No,
            ));
            return;
        }
        if let Some(row) = lines
            .iter()
            .position(|line| line.chars().count() > MAX_LINE)
        {
            self.page.error = Some((
                crate::i18n::tf("kitty.voice.lineTooLong", &[&(row + 1), &MAX_LINE]),
                Retry::No,
            ));
            return;
        }
        let params = json!({
            "lines": lines,
            "engine": self.page.engine.clone().unwrap_or_default(),
            "voice": self.page.voice.clone().unwrap_or_default(),
            "language": self.page.language.clone().unwrap_or_default(),
            "speed": round3(self.page.speed_held()),
            "start": round3(ctx.playhead.max(0.0)),
            "captions": self.page.captions,
        });
        let re = self.ask(
            project,
            "voice.make",
            params,
            Some((now, LONG_WAIT)),
            (String::new(), String::new()),
        );
        self.start_making(re, Action::Make);
        self.page.asked = Some(lines);
    }

    /// Redo this line: the selected line spoken again with its words as
    /// the form shows them.
    pub fn redo(&mut self, project: Option<&str>, now: Instant) {
        if self.page.busy() {
            return;
        }
        let Some(line) = self.page.line.clone() else {
            return;
        };
        if let Some(why) = self.page.blocked() {
            self.page.error = Some((why, Retry::No));
            return;
        }
        let Some(project) = project else {
            return;
        };
        // One line: a break typed into it joins the words.
        let text = lines_of(&self.page.redo_text).join(" ");
        if text.chars().count() > MAX_LINE {
            self.page.error = Some((
                crate::i18n::tf("kitty.voice.lineTooLong", &[&1, &MAX_LINE]),
                Retry::No,
            ));
            return;
        }
        let params = json!({
            "item": line.item,
            "line": line.line,
            "take": line.take,
            "text": text,
            "engine": self.page.engine.clone().unwrap_or_default(),
            "voice": self.page.voice.clone().unwrap_or_default(),
            "language": if line.language.is_empty() {
                self.page.language.clone().unwrap_or_default()
            } else {
                line.language.clone()
            },
            "speed": round3(self.page.speed_held()),
        });
        let re = self.ask(
            project,
            "voice.redo",
            params,
            Some((now, LONG_WAIT)),
            (String::new(), String::new()),
        );
        self.start_making(re, Action::Redo);
        self.page.asked_line = Some(line.line);
    }

    /// Try again. After a failed make or redo: the same asked again, once,
    /// from the form as it is now, so a voice picked or words changed since
    /// are used and what blocks the main button blocks it too. Otherwise
    /// the options asked afresh, and the picked voices.
    pub fn try_again(&mut self, ctx: &Ctx, project: Option<&str>, now: Instant) {
        // A second press of a double click: the first one is under way.
        if self.page.busy() {
            return;
        }
        if self.page.makes_again() {
            if self.page.redoing() {
                self.redo(project, now);
            } else {
                self.make(ctx, project, now);
            }
            return;
        }
        self.page.error = None;
        self.checked_at = Some(now);
        self.refresh(project, now);
    }

    /// The timeline's selection as last seen: one voice-over line, or not.
    /// True when the form changed.
    pub fn selection(&mut self, ctx: &Ctx, project: Option<&str>, now: Instant) -> bool {
        let same = match (&self.page.line, &ctx.line) {
            (None, None) => true,
            (Some(held), Some(seen)) => held.item == seen.item && held.line == seen.line,
            _ => false,
        };
        if same {
            // The same line, changed on the timeline (redone, or that undone
            // or done again): the form follows it, so Redo this line never
            // speaks words the timeline no longer has (bb:voice-1). What the
            // last redo said stays.
            if let (Some(held), Some(seen)) = (&self.page.line, &ctx.line)
                && held != seen
            {
                if held.text != seen.text {
                    self.page.redo_text = seen.text.clone();
                    self.page.seed += 1;
                }
                self.page.line = ctx.line.clone();
                return true;
            }
            return false;
        }
        self.page.line = ctx.line.clone();
        self.page.seed += 1;
        self.page.done = None;
        self.page.note = None;
        self.page.error = None;
        if let Some(line) = &ctx.line {
            self.page.redo_text = line.text.clone();
            if let Some(speed) = line.speed {
                self.page.speed = speed;
                self.page.speed = self.page.speed_held();
            }
            self.find_voice(&line.voice.clone(), project, now);
        }
        true
    }

    /// Picks `voice` (a line's): its engine's list when one holds it, else
    /// the engine its prefix names, else the voice alone.
    fn find_voice(&mut self, voice: &str, project: Option<&str>, now: Instant) {
        if voice.is_empty() {
            return;
        }
        let held = self
            .page
            .voices
            .iter()
            .find(|(_, list)| list.voices.iter().any(|row| row.id == voice))
            .map(|((engine, _), _)| engine.clone());
        let named = voice
            .split_once(':')
            .map(|(prefix, _)| prefix)
            .filter(|prefix| self.page.engines.iter().any(|engine| engine.id == *prefix))
            .map(str::to_owned);
        if let Some(engine) = held.or(named)
            && self.page.engine.as_deref() != Some(engine.as_str())
        {
            self.page.engine = Some(engine);
            self.ask_voices(project, now);
        }
        self.page.voice = Some(voice.to_owned());
    }

    /// The clock moved: an ask past its time gives up. True when the form
    /// changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let (late, kept): (Vec<Waiting>, Vec<Waiting>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|waiting| waiting.until.is_some_and(|until| until <= now));
        self.waiting = kept;
        // A quiet look that had no answer says nothing: the next one asks again.
        let late: Vec<Waiting> = late
            .into_iter()
            .filter(|waiting| waiting.about.0 != QUIET)
            .collect();
        if late.is_empty() {
            return false;
        }
        for waiting in &late {
            log::warn!(
                "kitty voice: ask {} ({}) had no answer in time",
                waiting.re,
                waiting.kind
            );
            if self.making_re() == Some(waiting.re) {
                self.page.making = Making::Idle;
                self.page.progress = None;
            }
        }
        self.page.error = Some((crate::i18n::t("kitty.voice.noAnswer"), Retry::Refresh));
        true
    }

    fn making_re(&self) -> Option<u64> {
        match self.page.making {
            Making::Idle => None,
            Making::Asking { re, .. } | Making::Working { re, .. } => Some(re),
        }
    }

    fn making_action(&self) -> Option<Action> {
        match self.page.making {
            Making::Idle => None,
            Making::Asking { action, .. } | Making::Working { action, .. } => Some(action),
        }
    }

    /// A message from the host, already parsed and found to be for the open
    /// project. True when the form changed.
    pub fn answer(&mut self, message: Message, project: Option<&str>, now: Instant) -> bool {
        match message {
            Message::Offer { available } => {
                if available == self.page.offered {
                    // Said again (the app's Editor page shown again, its
                    // voice settings changed): the options are asked
                    // afresh, so a key added or a voice app closed since
                    // shows as it is now, not a stale line (bb:voice-1).
                    if available && !self.page.busy() && !self.waiting_for("voice.options") {
                        self.page.error = None;
                        self.ask_options(project, now);
                        return true;
                    }
                    return false;
                }
                self.page.offered = available;
                if available {
                    self.ask_options(project, now);
                } else {
                    // Gone: whatever was waiting will not be answered.
                    self.waiting.clear();
                    self.page.making = Making::Idle;
                    self.page.progress = None;
                }
                true
            }
            Message::Options {
                re,
                engines,
                engine,
                languages,
                language,
                speed,
            } => {
                let Some(waiting) = self.take(re) else {
                    return false;
                };
                if waiting.about.0 == QUIET
                    && self.page.loaded
                    && engines == self.page.engines
                    && languages == self.page.languages
                {
                    return false;
                }
                let engine_ids: Vec<String> = engines.iter().map(|e| e.id.clone()).collect();
                let codes: Vec<String> = languages.iter().map(|l| l.code.clone()).collect();
                self.page.engine = keep(&self.page.engine, &engine_ids, engine);
                self.page.language = keep(&self.page.language, &codes, language);
                self.page.engines = engines;
                self.page.languages = languages;
                self.page.speeds = speed.unwrap_or(SPEEDS);
                self.page.speed = self.page.speed_held();
                self.page.voices.clear();
                // Lists asked before these options are asked again.
                self.waiting
                    .retain(|waiting| waiting.kind != "voice.voices");
                self.page.loaded = true;
                if self
                    .page
                    .error
                    .as_ref()
                    .is_some_and(|(_, retry)| *retry == Retry::Refresh && !self.page.busy())
                {
                    self.page.error = None;
                }
                self.ask_voices(project, now);
                true
            }
            Message::Voices {
                re,
                engine,
                language,
                list,
            } => {
                let Some(waiting) = self.take(re) else {
                    return false;
                };
                let (engine, language) = if engine.is_empty() {
                    waiting.about
                } else {
                    (engine, language)
                };
                self.page.voices.insert((engine, language), list);
                self.settle_voice();
                true
            }
            Message::Line { item, text } => {
                // The form reads the line from the timeline; an answer
                // for the line still selected only fills in its words.
                match &self.page.line {
                    Some(line) if line.item == item && self.page.redo_text.is_empty() => {
                        self.page.redo_text = text;
                        self.page.seed += 1;
                        true
                    }
                    _ => false,
                }
            }
            Message::Accepted { re } => {
                let _ = self.take(re);
                match self.page.making {
                    Making::Asking { re: asked, action } if asked == re => {
                        self.page.making = Making::Working { re, action };
                        true
                    }
                    _ => false,
                }
            }
            Message::Progress {
                re,
                text,
                stage,
                line,
                lines,
                fraction,
            } => {
                let Some(making) = self.making_re() else {
                    return false;
                };
                if re.is_some_and(|re| re != making) {
                    return false;
                }
                if let Making::Asking { re, action } = self.page.making {
                    let _ = self.take(re);
                    self.page.making = Making::Working { re, action };
                }
                let words = match stage.as_str() {
                    "speaking" => match (line, lines) {
                        (Some(line), Some(lines)) => {
                            crate::i18n::tf("kitty.voice.speaking", &[&line, &lines])
                        }
                        _ => crate::i18n::t("kitty.voice.speakingAll"),
                    },
                    "timing" => crate::i18n::t("kitty.voice.timing"),
                    "placing" => crate::i18n::t("kitty.voice.placing"),
                    _ if !text.is_empty() => text,
                    _ => crate::i18n::t("kitty.voice.working"),
                };
                self.page.progress = Some((words, fraction));
                true
            }
            Message::Done {
                re,
                action,
                lines,
                start,
                text,
                note,
                overlap,
            } => {
                let _ = self.take(re);
                if self.making_re() != Some(re) {
                    return false;
                }
                let action = action.or(self.making_action()).unwrap_or(Action::Make);
                if action == Action::Make {
                    self.page.made = self.page.asked.take();
                    self.page.made_pieces = Some(None);
                }
                self.page.asked = None;
                self.page.making = Making::Idle;
                self.page.progress = None;
                self.page.error = None;
                self.page.done = Some(if !text.is_empty() {
                    text
                } else {
                    match action {
                        Action::Make => crate::i18n::tf(
                            "kitty.voice.added",
                            &[&format!("{:.2}", start.unwrap_or(0.0)), &lines.unwrap_or(0)],
                        ),
                        Action::Redo => crate::i18n::t("kitty.voice.redone"),
                    }
                });
                let mut notes = Vec::new();
                if !note.is_empty() {
                    notes.push(note);
                }
                if overlap {
                    notes.push(crate::i18n::t("kitty.voice.bothCaptions"));
                }
                self.page.note = (!notes.is_empty()).then(|| notes.join(" "));
                true
            }
            Message::Failed { re, text, retry } => {
                let words = if text.is_empty() {
                    crate::i18n::t("kitty.voice.failed")
                } else {
                    text
                };
                // What failed, when it is a make or a redo: Try again then
                // makes it again, while the form still shows the same one.
                let made = self
                    .making_action()
                    .filter(|_| re.is_none() || re == self.making_re());
                let same = match made {
                    Some(Action::Make) => !self.page.redoing(),
                    Some(Action::Redo) => {
                        self.page.line.as_ref().map(|line| &line.line)
                            == self.page.asked_line.as_ref()
                    }
                    None => false,
                };
                match re {
                    Some(re) if self.making_re() == Some(re) => {
                        let _ = self.take(re);
                        self.page.making = Making::Idle;
                        self.page.progress = None;
                        self.page.asked = None;
                    }
                    Some(re) => {
                        // Another ask of the form's (the options, a voice
                        // list): it says why, and Try again asks again.
                        if self.take(re).is_none() {
                            return false;
                        }
                    }
                    None if self.page.busy() => {
                        self.page.making = Making::Idle;
                        self.page.progress = None;
                        self.page.asked = None;
                    }
                    None => {}
                }
                let retry = match (retry, made) {
                    (false, _) => Retry::No,
                    (true, None) => Retry::Refresh,
                    (true, Some(_)) if same => Retry::Again,
                    (true, Some(_)) => Retry::No,
                };
                self.page.error = Some((words, retry));
                true
            }
        }
    }

    /// The editor opened another project: the form is offered no more
    /// until the host says so, and starts afresh, keeping only the script
    /// being written and the switches.
    pub fn switched(&mut self) {
        let page = Page {
            script: std::mem::take(&mut self.page.script),
            captions: self.page.captions,
            seed: self.page.seed + 1,
            ..Page::default()
        };
        self.page = page;
        self.waiting.clear();
        self.checked_at = None;
    }
}

fn voice() -> MutexGuard<'static, Voice> {
    static VOICE: OnceLock<Mutex<Voice>> = OnceLock::new();
    VOICE
        .get_or_init(|| Mutex::new(Voice::shared()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The playhead the window last showed, in seconds, while the host offers
/// its voices; `None` before. `host.state` lists it under `project`, so the
/// app can start a voice-over made from elsewhere (AI Chat) at the
/// playhead too.
fn playhead_cell() -> MutexGuard<'static, Option<f64>> {
    static PLAYHEAD: OnceLock<Mutex<Option<f64>>> = OnceLock::new();
    PLAYHEAD
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The playhead for `host.state`.
pub(crate) fn playhead() -> Option<f64> {
    *playhead_cell()
}

/// The host offers its voices for the open project: the Text to speech
/// pane is the voice-over tool, and File's menu names it so.
pub(crate) fn offered() -> bool {
    voice().page.offered && crate::embed::active()
}

/// The words of a host's name for a screen reader and the window: the
/// bidi isolation marks the app wraps a language's own name in are left
/// out (a reader said them as "?English?").
pub(crate) fn plain_name(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(*c, '\u{2066}'..='\u{2069}'))
        .collect()
}

/// A `host.voice` call against `voice`: checked, matched to the open
/// project, and applied. Answers `{}`, or the refusal. The bool says
/// whether the form changed.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn receive(
    voice: &mut Voice,
    params: &Value,
    is_open: impl Fn(&str) -> bool,
    project: Option<&str>,
    now: Instant,
) -> Result<(Value, bool), String> {
    let (folder, message) = parse(params)?;
    if !is_open(&folder) {
        return Err("not the open project".to_owned());
    }
    let changed = voice.answer(message, project.or(Some(folder.as_str())), now);
    Ok((json!({}), changed))
}

/// The voice-over line `id` belongs to, when it is a piece of one: its
/// sound piece, or one of its captions (then the sound piece with the same
/// line id stands for it).
#[cfg_attr(not(windows), allow(dead_code))]
fn line_of(doc: &concat_doc::model::Model, id: &str) -> Option<Line> {
    use crate::doc_view;
    let line_id = |item: &concat_doc::model::Item| {
        concat_doc::kitty::get(&item.residual, VOICE_KEY)
            .and_then(|value| value.get("line")?.as_str().map(str::to_owned))
    };
    let item = doc_view::item_by(doc, id)?;
    let wanted = line_id(item)?;
    if doc_view::title(item).is_none() {
        let value = concat_doc::kitty::get(&item.residual, VOICE_KEY)?;
        return line_from(id, &value);
    }
    let sequence = doc_view::showing(doc)?;
    doc_view::items_of(doc, sequence)
        .into_iter()
        .find(|(_, other)| {
            doc_view::title(other).is_none() && line_id(other).as_deref() == Some(wanted.as_str())
        })
        .and_then(|(other_id, other)| {
            let value = concat_doc::kitty::get(&other.residual, VOICE_KEY)?;
            line_from(&other_id.to_string(), &value)
        })
}

/// The voice-over sound pieces on every tab of the project.
#[cfg_attr(not(windows), allow(dead_code))]
fn voice_pieces(doc: &concat_doc::model::Model) -> usize {
    use crate::doc_view;
    doc.sequences
        .ids()
        .map(|sequence| {
            doc_view::items_of(doc, sequence)
                .into_iter()
                .filter(|(_, item)| {
                    doc_view::title(item).is_none()
                        && concat_doc::kitty::get(&item.residual, VOICE_KEY).is_some()
                })
                .count()
        })
        .sum()
}

/// The timeline as the form needs it, from the studio.
#[cfg_attr(not(windows), allow(dead_code))]
fn ctx_of(studio: &crate::studio::Studio) -> Ctx {
    let line = match studio.selection.as_slice() {
        [id] => line_of(studio.doc(), id),
        _ => None,
    };
    Ctx {
        playhead: f64::from(studio.playhead).max(0.0),
        open: studio.speech.open,
        line,
        voice_pieces: voice_pieces(studio.doc()),
    }
}

/// The timeline now, read on the event loop's thread; empty when the
/// window is busy with it.
#[cfg_attr(not(windows), allow(dead_code))]
fn ctx_now() -> Ctx {
    let mut ctx = Ctx::default();
    crate::host::Shell::with(|shell, _| {
        if let Ok(studio) = shell.studio.try_borrow() {
            ctx = ctx_of(&studio);
        }
    });
    ctx
}

/// `host.voice`, on the API's thread: checked here, so a refusal is the
/// call's answer, then applied on the event loop's thread.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn host_message(params: &Value) -> Result<Value, String> {
    let (folder, _) = parse(params)?;
    if !crate::embed::is_open_folder(&folder) {
        return Err("not the open project".to_owned());
    }
    let params = params.clone();
    let _ = slint::invoke_from_event_loop(move || {
        let project = crate::embed::open_folder();
        let changed = receive(
            &mut voice(),
            &params,
            crate::embed::is_open_folder,
            project.as_deref(),
            Instant::now(),
        )
        .map(|(_, changed)| changed)
        .unwrap_or(false);
        if changed {
            crate::host::Shell::with(|_, app| push(&app));
        }
    });
    Ok(json!({}))
}

/// The editor opened another project (embed.rs).
pub(crate) fn project_switched() {
    voice().switched();
    *playhead_cell() = None;
    let _ = slint::invoke_from_event_loop(|| {
        crate::host::Shell::with(|_, app| push(&app));
    });
}

thread_local! {
    /// The clock of the form's waits and of the selection watch.
    static TICK: slint::Timer = slint::Timer::default();
}

fn strings(list: Vec<String>) -> slint::ModelRc<slint::SharedString> {
    let rows: Vec<slint::SharedString> = list.into_iter().map(Into::into).collect();
    slint::ModelRc::new(slint::VecModel::from(rows))
}

fn bools(list: Vec<bool>) -> slint::ModelRc<bool> {
    slint::ModelRc::new(slint::VecModel::from(list))
}

/// The form as Slint shows it.
pub(crate) fn data(page: &Page) -> crate::ui::KittyVoiceData {
    use crate::i18n::{t, tf};
    let engine = page.engine();
    let list = page.voice_list();
    let (min, max) = page.speed_range();
    let voices_note = match list {
        None if page.loaded && engine.is_some() => t("kitty.voice.findingVoices"),
        None => String::new(),
        // A closed voice app's reason is the engine's warning line instead.
        Some(list) if list.closed() => String::new(),
        Some(list) if !list.message.is_empty() => list.message.clone(),
        Some(list) if list.voices.is_empty() => t("kitty.voice.noVoices"),
        Some(_) => String::new(),
    };
    let blocked = page.blocked();
    let problem = page.problem();
    // What the main button does; with a paid engine, that it spends its
    // credits; with the script already made, that it adds another copy.
    let mut act_tip = if page.redoing() {
        t("kitty.voice.redoTip")
    } else {
        t("kitty.voice.makeTip")
    };
    if !page.redoing()
        && page
            .made
            .as_ref()
            .is_some_and(|made| *made == lines_of(&page.script))
    {
        act_tip = format!("{act_tip} {}", t("kitty.voice.makeAgainTip"));
    }
    if let Some(engine) = engine.filter(|engine| engine.paid) {
        act_tip = format!("{act_tip} {}", tf("kitty.voice.paidTip", &[&engine.name]));
    }
    crate::ui::KittyVoiceData {
        loaded: page.loaded,
        busy: page.busy(),
        redo: page.redoing(),
        text: page.text().into(),
        seed: page.seed,
        engine: page
            .engine
            .as_deref()
            .and_then(|id| page.engines.iter().position(|engine| engine.id == id))
            .map_or(-1, |row| row as i32),
        engine_retry: problem.is_some() && !page.busy(),
        engine_note: problem.unwrap_or_default().into(),
        paid_note: engine
            .filter(|engine| engine.paid)
            .map(|engine| tf("kitty.voice.paid", &[&engine.name]))
            .unwrap_or_default()
            .into(),
        language: page
            .language
            .as_deref()
            .and_then(|code| page.languages.iter().position(|held| held.code == code))
            .map_or(-1, |row| row as i32),
        voice: page
            .voice
            .as_deref()
            .and_then(|id| list?.voices.iter().position(|voice| voice.id == id))
            .map_or(-1, |row| row as i32),
        voices_note: voices_note.into(),
        pace: page.paced(),
        speed: page.speed_held() as f32,
        speed_min: min as f32,
        speed_max: max as f32,
        speed_note: if (min, max) != SPEEDS {
            tf(
                "kitty.voice.speedRange",
                &[
                    &engine.map(|engine| engine.name.clone()).unwrap_or_default(),
                    &format!("{min}"),
                    &format!("{max}"),
                ],
            )
        } else {
            String::new()
        }
        .into(),
        captions: page.captions,
        can_act: blocked.is_none(),
        blocked: blocked.unwrap_or_default().into(),
        // Making again does what the main button does, so it says the same:
        // with a paid voice, that it spends its credits.
        retry_tip: if page.makes_again() {
            act_tip.clone()
        } else {
            t("kitty.voice.tryAgainTip")
        }
        .into(),
        act_tip: act_tip.into(),
        stage: page
            .progress
            .as_ref()
            .map(|(words, _)| words.clone())
            .unwrap_or_else(|| {
                if page.busy() {
                    t("kitty.voice.asking")
                } else {
                    String::new()
                }
            })
            .into(),
        fraction: page
            .progress
            .as_ref()
            .and_then(|(_, fraction)| *fraction)
            .unwrap_or(0.0),
        has_fraction: page
            .progress
            .as_ref()
            .is_some_and(|(_, fraction)| fraction.is_some()),
        error: page
            .error
            .as_ref()
            .map(|(words, _)| words.clone())
            .unwrap_or_default()
            .into(),
        retry: page
            .error
            .as_ref()
            .is_some_and(|(_, retry)| *retry != Retry::No),
        done: page.done.clone().unwrap_or_default().into(),
        note: page.note.clone().unwrap_or_default().into(),
    }
}

/// What Voice from shows beside an engine: why it can't speak now, from
/// the options, or from its voice list when that came back closed (a voice
/// app closed since the options came); empty for one that can.
pub(crate) fn engine_detail(page: &Page, engine: &Engine) -> String {
    if !engine.ready {
        return engine.message.clone();
    }
    page.voices
        .iter()
        .find(|((id, _), list)| *id == engine.id && list.closed())
        .map(|(_, list)| list.message.clone())
        .unwrap_or_default()
}

/// Puts the form on the window. On the event loop's thread; the state is
/// read and let go before the window is touched.
pub(crate) fn push(app: &crate::ui::App) {
    use slint::ComponentHandle;
    let (offered, form, lists) = {
        let voice = voice();
        let page = &voice.page;
        let list = page.voice_list();
        let lists = (
            page.engines
                .iter()
                .map(|e| e.name.clone())
                .collect::<Vec<_>>(),
            page.engines
                .iter()
                .map(|e| engine_detail(page, e))
                .collect::<Vec<_>>(),
            page.languages
                .iter()
                .map(|l| {
                    if l.name.is_empty() {
                        l.code.clone()
                    } else {
                        plain_name(&l.name)
                    }
                })
                .collect::<Vec<_>>(),
            list.map(|list| {
                list.voices
                    .iter()
                    .map(|v| v.label.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default(),
            list.map(|list| {
                list.voices
                    .iter()
                    .map(|v| v.detail.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default(),
            list.map(|list| list.voices.iter().map(|v| !v.ready).collect::<Vec<_>>())
                .unwrap_or_default(),
        );
        (page.offered && crate::embed::active(), data(page), lists)
    };
    let global = app.global::<crate::ui::KittyVoice>();
    global.set_offered(offered);
    global.set_engines(strings(lists.0));
    global.set_engine_details(strings(lists.1));
    global.set_languages(strings(lists.2));
    global.set_voices(strings(lists.3));
    global.set_voice_details(strings(lists.4));
    global.set_voice_disabled(bools(lists.5));
    global.set_data(form);
}

/// Runs one of the form's events against the process's state, then puts
/// the form on the window.
fn event(
    app: &slint::Weak<crate::ui::App>,
    body: impl FnOnce(&mut Voice, &Ctx, Option<&str>, Instant),
) {
    let project = crate::embed::open_folder();
    let ctx = ctx_now();
    body(&mut voice(), &ctx, project.as_deref(), Instant::now());
    if let Some(app) = app.upgrade() {
        push(&app);
    }
}

/// Connects the form's callbacks, and while embedded starts the clock that
/// gives up on unanswered asks and watches the timeline's selection.
pub(crate) fn wire(app: &crate::ui::App) {
    use slint::ComponentHandle;
    let global = app.global::<crate::ui::KittyVoice>();
    let weak = app.as_weak();
    global.on_shown({
        let weak = weak.clone();
        move || {
            event(&weak, |voice, ctx, project, now| {
                voice.shown(project, now);
                voice.selection(ctx, project, now);
            })
        }
    });
    global.on_engine_changed({
        let weak = weak.clone();
        move |index| {
            event(&weak, |voice, _, project, now| {
                voice.pick_engine(index, project, now)
            })
        }
    });
    global.on_language_changed({
        let weak = weak.clone();
        move |index| {
            event(&weak, |voice, _, project, now| {
                voice.pick_language(index, project, now)
            })
        }
    });
    global.on_voice_changed({
        let weak = weak.clone();
        move |index| event(&weak, |voice, _, _, _| voice.pick_voice(index))
    });
    global.on_speed_changed({
        let weak = weak.clone();
        move |speed| event(&weak, |voice, _, _, _| voice.set_speed(f64::from(speed)))
    });
    global.on_captions_changed({
        let weak = weak.clone();
        move |on| event(&weak, |voice, _, _, _| voice.set_captions(on))
    });
    global.on_text_edited({
        let weak = weak.clone();
        move |text| event(&weak, |voice, _, _, _| voice.edit(&text))
    });
    global.on_make({
        let weak = weak.clone();
        move || {
            event(&weak, |voice, ctx, project, now| {
                voice.make(ctx, project, now)
            })
        }
    });
    global.on_redo({
        let weak = weak.clone();
        move || event(&weak, |voice, _, project, now| voice.redo(project, now))
    });
    global.on_try_again({
        let weak = weak.clone();
        move || {
            event(&weak, |voice, ctx, project, now| {
                voice.try_again(ctx, project, now)
            })
        }
    });
    push(app);
    if crate::embed::active() {
        TICK.with(|timer| {
            timer.start(
                slint::TimerMode::Repeated,
                Duration::from_millis(250),
                move || {
                    let project = crate::embed::open_folder();
                    let (mut changed, offered) = {
                        let mut voice = voice();
                        (voice.tick(Instant::now()), voice.page.offered)
                    };
                    // The timeline is read only while the host offers its
                    // voices: then the playhead is kept for host.state, and
                    // while the pane is open a click on a voice-over line
                    // opens it here.
                    if offered {
                        let ctx = ctx_now();
                        *playhead_cell() = Some(round3(ctx.playhead));
                        let mut voice = voice();
                        if ctx.open {
                            changed |= voice.selection(&ctx, project.as_deref(), Instant::now());
                        }
                        changed |= voice.pieces(&ctx);
                        changed |= voice.recheck(&ctx, project.as_deref(), Instant::now());
                    }
                    if changed && let Some(app) = weak.upgrade() {
                        push(&app);
                    }
                },
            );
        });
    }
}
