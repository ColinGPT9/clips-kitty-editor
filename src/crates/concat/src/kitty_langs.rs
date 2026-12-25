// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Other languages (Clips Kitty): the Library's Text & Captions page that
//! makes a tab per language, with the captions translated and, if asked,
//! the voice dubbed.
//!
//! The editor does none of that work. It draws the page, keeps its state,
//! and asks the host: each ask is listed in `host.state` under `asks`, with
//! a `seq` that rises by one per ask, and the host answers through the
//! `host.languages` method. The host is the Clips Kitty desktop app, which
//! translates, dubs and adds the tabs (closing the editor and opening it
//! again, as Layout does). Nothing here touches the disk or the network.
//!
//! Three parts:
//! - [`parse`]: the host's messages, checked;
//! - [`Langs`]: the asks and the page's state, a plain reducer with the
//!   clock passed in, so it is tested without a window
//!   (`kitty_langs_tests.rs`);
//! - [`wire`], [`push`] and [`host_message`]: the window and the API's
//!   thread, around one process-wide [`Langs`].
//!
//! The bridge is described in PATCHES.md, section 12.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// How many asks `host.state` keeps, as it keeps ended exports.
pub(crate) const ASKS_KEPT: usize = 20;
/// How long an ask waits for its answer before the page says so.
pub(crate) const ANSWER_WAIT: Duration = Duration::from_secs(15);
/// How long Make waits for the host to take the job.
pub(crate) const MAKE_WAIT: Duration = Duration::from_secs(30);
/// How long after the last change the picks are handed to the host to
/// remember: one ask for a run of quick clicks.
pub(crate) const REMEMBER_AFTER: Duration = Duration::from_millis(500);
/// The longest string a host message may carry, in characters.
pub(crate) const MAX_TEXT: usize = 2000;
/// The most languages a host message may list.
pub(crate) const MAX_LANGUAGES: usize = 64;
/// The most voices a host message may list.
pub(crate) const MAX_VOICES: usize = 300;
/// The longest glossary word the editor sends, in characters.
pub(crate) const MAX_TERM: usize = 100;

/// Every `kind` the host may send.
pub(crate) const MESSAGE_KINDS: [&str; 9] = [
    "offer", "options", "voices", "glossary", "model", "accepted", "progress", "done", "failed",
];

/// One ask, as `host.state` lists it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ask {
    pub seq: u64,
    pub project: String,
    pub kind: &'static str,
    pub params: Value,
}

/// A language the host offers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Language {
    pub code: String,
    /// Its English name: the last resort for naming it.
    pub name: String,
    /// Its own name, shown in brackets after the shown name.
    pub native: String,
    /// Its name in the language of `Options::names_in` (the editor's, when
    /// the host could): the first part of its label. Empty from an older
    /// host. See `Page::label`.
    pub shown: String,
    /// The host has a voice for it.
    pub can_dub: bool,
}

/// One voice for a language.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Voice {
    pub id: String,
    pub label: String,
    /// False: shown, and not to be picked.
    pub ready: bool,
}

/// A language's voices, as the host answered.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Voices {
    pub list: Vec<Voice>,
    pub default: Option<String>,
    /// The voice app's warning, empty when there is none.
    pub message: String,
}

/// What the translation model line says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModelState {
    /// A model is set for translation.
    Using,
    /// Qwen is installed and not used yet.
    QwenInstalled,
    /// Install the named model for better translations.
    Suggest,
    /// A cloud AI: no line.
    Cloud,
}

/// The `options` answer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Options {
    pub languages: Vec<Language>,
    pub dubbing: bool,
    pub have: Vec<String>,
    pub pending: Vec<String>,
    pub picked: Vec<String>,
    pub voices: HashMap<String, String>,
    /// Kept words and words let be, or `None` with no clip to keep them for.
    pub glossary: Option<(Vec<String>, Vec<String>)>,
    pub model: (ModelState, String),
    pub ready: (bool, String),
    /// A make for this project already under way: its text and fraction.
    pub busy: Option<(String, Option<f32>)>,
    /// The locale the `shown` names are in. Empty from an older host.
    pub names_in: String,
    /// "Dub the voice" as the host remembered it; `None` from an older host.
    pub dub: Option<bool>,
    /// The project's language tabs, by timeline id; `None` when the host
    /// did not say.
    pub tabs: Option<HashMap<String, String>>,
    /// A dub is spoken by a paid service (ElevenLabs on the person's own
    /// key): its name, and about how many characters one language's dub
    /// sends (the clip's captions). `None` when a dub costs nothing.
    pub paid: Option<(String, u64)>,
}

/// One message from the host, through `host.languages`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Message {
    Offer {
        available: bool,
        /// The project's language tabs, by timeline id, when the host says.
        tabs: Option<HashMap<String, String>>,
    },
    Options {
        re: u64,
        options: Box<Options>,
    },
    Voices {
        re: u64,
        language: String,
        voices: Voices,
    },
    Glossary {
        re: u64,
        protected: Vec<String>,
        ignored: Vec<String>,
    },
    Model {
        re: u64,
        state: ModelState,
        model: String,
    },
    Accepted {
        re: u64,
    },
    Progress {
        text: String,
        fraction: Option<f32>,
    },
    Done {
        added: Vec<String>,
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

fn re_in(value: &Value) -> Result<u64, String> {
    value
        .get("re")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("re"))
}

fn fraction_in(value: &Value, field: &str) -> Result<Option<f32>, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(number) => number
            .as_f64()
            .filter(|fraction| fraction.is_finite())
            .map(|fraction| Some(fraction.clamp(0.0, 1.0) as f32))
            .ok_or_else(|| bad(field)),
    }
}

fn strings_in(value: &Value, field: &str, most: usize) -> Result<Vec<String>, String> {
    let list = value
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| bad(field))?;
    if list.len() > most {
        return Err(bad(field));
    }
    list.iter()
        .map(|item| {
            item.as_str()
                .filter(|text| text.chars().count() <= MAX_TEXT)
                .map(str::to_owned)
                .ok_or_else(|| bad(field))
        })
        .collect()
}

fn voice_map_in(value: &Value, field: &str) -> Result<HashMap<String, String>, String> {
    let map = match value.get(field) {
        None | Some(Value::Null) => return Ok(HashMap::new()),
        Some(map) => map.as_object().ok_or_else(|| bad(field))?,
    };
    if map.len() > MAX_LANGUAGES {
        return Err(bad(field));
    }
    map.iter()
        .map(|(code, voice)| {
            let voice = voice
                .as_str()
                .filter(|text| text.chars().count() <= MAX_TEXT && code.chars().count() <= MAX_TEXT)
                .ok_or_else(|| bad(field))?;
            Ok((code.clone(), voice.to_owned()))
        })
        .collect()
}

/// `tabs`: a project's language tabs, timeline id to language code. `None`
/// when the host did not say.
fn tabs_in(value: &Value) -> Result<Option<HashMap<String, String>>, String> {
    match value.get("tabs") {
        None | Some(Value::Null) => Ok(None),
        Some(_) => voice_map_in(value, "tabs").map(Some),
    }
}

fn model_in(value: &Value) -> Result<(ModelState, String), String> {
    let model = value.get("model").ok_or_else(|| bad("model"))?;
    let state = match model.get("state").and_then(Value::as_str) {
        Some("using") => ModelState::Using,
        Some("qwenInstalled") => ModelState::QwenInstalled,
        Some("suggest") => ModelState::Suggest,
        Some("cloud") => ModelState::Cloud,
        _ => return Err(bad("model.state")),
    };
    let name = optional_string(model, "model").map_err(|_| bad("model.model"))?;
    Ok((state, name))
}

fn options_in(value: &Value) -> Result<Options, String> {
    let list = value
        .get("languages")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("languages"))?;
    if list.len() > MAX_LANGUAGES {
        return Err(bad("languages"));
    }
    let languages = list
        .iter()
        .map(|language| {
            let code = string_in(language, "code").map_err(|_| bad("languages.code"))?;
            if code.is_empty() {
                return Err(bad("languages.code"));
            }
            let name = optional_string(language, "name").map_err(|_| bad("languages.name"))?;
            let native =
                optional_string(language, "native").map_err(|_| bad("languages.native"))?;
            let shown = optional_string(language, "shown").map_err(|_| bad("languages.shown"))?;
            let can_dub = match language.get("canDub") {
                None | Some(Value::Null) => false,
                Some(flag) => flag.as_bool().ok_or_else(|| bad("languages.canDub"))?,
            };
            Ok(Language {
                native: if native.is_empty() {
                    if name.is_empty() {
                        code.clone()
                    } else {
                        name.clone()
                    }
                } else {
                    native
                },
                name,
                shown: shown.trim().to_owned(),
                code,
                can_dub,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let glossary = match value.get("glossary") {
        None | Some(Value::Null) => None,
        Some(words) => Some((
            strings_in(words, "protected", MAX_VOICES).map_err(|_| bad("glossary"))?,
            strings_in(words, "ignored", MAX_VOICES).map_err(|_| bad("glossary"))?,
        )),
    };
    let ready = value.get("ready").ok_or_else(|| bad("ready"))?;
    let ready = (
        bool_in(ready, "ok").map_err(|_| bad("ready.ok"))?,
        optional_string(ready, "text").map_err(|_| bad("ready.text"))?,
    );
    let busy = match value.get("busy") {
        None | Some(Value::Null) => None,
        Some(busy) => Some((
            optional_string(busy, "text").map_err(|_| bad("busy.text"))?,
            fraction_in(busy, "fraction").map_err(|_| bad("busy.fraction"))?,
        )),
    };
    let optional_list = |field: &str| match value.get(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(_) => strings_in(value, field, MAX_LANGUAGES),
    };
    let names_in = optional_string(value, "namesIn")?;
    let dub = match value.get("dub") {
        None | Some(Value::Null) => None,
        Some(flag) => Some(flag.as_bool().ok_or_else(|| bad("dub"))?),
    };
    let paid = match value.get("paid") {
        None | Some(Value::Null) => None,
        Some(paid) => {
            let name = string_in(paid, "name").map_err(|_| bad("paid.name"))?;
            let characters = paid
                .get("characters")
                .and_then(Value::as_u64)
                .ok_or_else(|| bad("paid.characters"))?;
            Some((name, characters))
        }
    };
    Ok(Options {
        names_in,
        dub,
        paid,
        tabs: tabs_in(value)?,
        languages,
        dubbing: value
            .get("dubbing")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        have: optional_list("have")?,
        pending: optional_list("pending")?,
        picked: optional_list("picked")?,
        voices: voice_map_in(value, "voices")?,
        glossary,
        model: model_in(value)?,
        ready,
        busy,
    })
}

/// A `host.languages` message: the project folder it is for, and what it
/// says. Refused with `unknown kind` or `bad message: <field>`.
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
            tabs: tabs_in(params)?,
        },
        "options" => Message::Options {
            re: re_in(params)?,
            options: Box::new(options_in(params)?),
        },
        "voices" => {
            let list = params
                .get("voices")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("voices"))?;
            if list.len() > MAX_VOICES {
                return Err(bad("voices"));
            }
            let list = list
                .iter()
                .map(|voice| {
                    let id = string_in(voice, "id").map_err(|_| bad("voices.id"))?;
                    let label = optional_string(voice, "label").map_err(|_| bad("voices.label"))?;
                    let ready = match voice.get("ready") {
                        None | Some(Value::Null) => true,
                        Some(flag) => flag.as_bool().ok_or_else(|| bad("voices.ready"))?,
                    };
                    Ok(Voice {
                        label: if label.is_empty() { id.clone() } else { label },
                        id,
                        ready,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            let default = optional_string(params, "default")?;
            Message::Voices {
                re: re_in(params)?,
                language: string_in(params, "language")?,
                voices: Voices {
                    list,
                    default: (!default.is_empty()).then_some(default),
                    message: optional_string(params, "message")?,
                },
            }
        }
        "glossary" => Message::Glossary {
            re: re_in(params)?,
            protected: strings_in(params, "protected", MAX_VOICES)?,
            ignored: strings_in(params, "ignored", MAX_VOICES)?,
        },
        "model" => {
            let (state, model) = model_in(params)?;
            Message::Model {
                re: re_in(params)?,
                state,
                model,
            }
        }
        "accepted" => {
            if let Some(languages) = params.get("languages")
                && !languages.is_null()
            {
                strings_in(params, "languages", MAX_LANGUAGES)?;
            }
            Message::Accepted { re: re_in(params)? }
        }
        "progress" => Message::Progress {
            text: optional_string(params, "text")?,
            fraction: fraction_in(params, "fraction")?,
        },
        "done" => Message::Done {
            added: strings_in(params, "added", MAX_LANGUAGES)?,
        },
        "failed" => Message::Failed {
            re: match params.get("re") {
                None | Some(Value::Null) => None,
                Some(_) => Some(re_in(params)?),
            },
            text: optional_string(params, "text")?,
            retry: params
                .get("retry")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        _ => return Err("unknown kind".to_owned()),
    };
    Ok((project, message))
}

/// Where Make stands.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) enum Making {
    /// Nothing asked.
    #[default]
    Idle,
    /// Asked; the host has not taken it yet.
    Asking,
    /// The host is making the tabs: its words and how far, when it says.
    Working { text: String, fraction: Option<f32> },
}

/// The page's state, apart from the window: what the rows, the switches
/// and the lines show.
#[derive(Clone, Debug, Default)]
pub(crate) struct Page {
    /// The host offers the page for the open project.
    pub offered: bool,
    /// The page is on screen.
    pub shown: bool,
    /// The options have come at least once.
    pub loaded: bool,
    pub languages: Vec<Language>,
    pub dubbing: bool,
    pub have: Vec<String>,
    pub pending: Vec<String>,
    /// The ticked languages, in the order they were ticked.
    pub picked: Vec<String>,
    /// The voice chosen per language.
    pub voice: HashMap<String, String>,
    pub dub: bool,
    /// A language's voices: `None` while they are asked for.
    pub voices: HashMap<String, Option<Voices>>,
    pub glossary: Option<(Vec<String>, Vec<String>)>,
    pub model: Option<(ModelState, String)>,
    pub installing: bool,
    pub ready: (bool, String),
    pub making: Making,
    /// The codes of the languages the last make added. Their own names
    /// are worked out when the page is drawn, because `done` can come
    /// before the options that name them (a reopened editor).
    pub added_codes: Vec<String>,
    /// What went wrong last, and whether Try again makes sense.
    pub error: Option<(String, bool)>,
    /// Bumped when the Library should turn to this page.
    pub jump: i32,
    /// The locale the host's `shown` names are in.
    pub names_in: String,
    /// The project's language tabs, by timeline id, as the host last said.
    pub tabs: HashMap<String, String>,
    /// A dub's paid service and the characters one language sends.
    pub paid: Option<(String, u64)>,
}

impl Page {
    fn language(&self, code: &str) -> Option<&Language> {
        self.languages.iter().find(|language| language.code == code)
    }

    /// A language that already has a tab, or is being added.
    pub fn locked(&self, code: &str) -> bool {
        self.have.iter().any(|held| held == code) || self.pending.iter().any(|held| held == code)
    }

    /// The ticked languages that would get a tab: on the list and without one.
    pub fn new_picks(&self) -> Vec<String> {
        self.picked
            .iter()
            .filter(|code| self.language(code).is_some() && !self.locked(code))
            .cloned()
            .collect()
    }

    /// A make is asked or under way: the controls wait.
    pub fn busy(&self) -> bool {
        self.making != Making::Idle
    }

    /// What Make language tabs will make, said beside it: every ticked
    /// language without a tab, also those ticked in an earlier session
    /// and scrolled out of sight, so nothing hidden is made by surprise;
    /// with a paid dub, about how many characters it sends (ux:voice-2).
    /// Empty with nothing ticked.
    pub fn makes(&self, ui: &str) -> String {
        let picks = self.new_picks();
        if picks.is_empty() {
            return String::new();
        }
        let names: Vec<String> = picks
            .iter()
            .map(|code| self.plain_label(ui, code))
            .collect();
        let mut words = crate::i18n::tf("kitty.languages.makes", &[&names.join(", ")]);
        if let Some((service, characters)) = &self.paid
            && self.dub
            && self.dubbing
        {
            let dubbed = picks
                .iter()
                .filter(|code| self.language(code).is_some_and(|language| language.can_dub))
                .count() as u64;
            if dubbed > 0 && *characters > 0 {
                words = format!(
                    "{words} {}",
                    crate::i18n::tf(
                        "kitty.languages.makesPaid",
                        &[service, &thousands(characters * dubbed)],
                    )
                );
            }
        }
        words
    }

    /// Make can be pressed.
    pub fn can_make(&self) -> bool {
        self.offered && self.loaded && self.ready.0 && !self.busy() && !self.new_picks().is_empty()
    }

    /// The voice a dubbed language gets: the chosen one while it is on the
    /// list (or the list is not in yet), else the list's default.
    pub fn shown_voice(&self, code: &str) -> String {
        let mine = self.voice.get(code).cloned().unwrap_or_default();
        match self.voices.get(code) {
            Some(Some(voices)) => {
                if !mine.is_empty() && voices.list.iter().any(|voice| voice.id == mine) {
                    mine
                } else {
                    voices.default.clone().unwrap_or_default()
                }
            }
            _ => mine,
        }
    }

    /// The Voice list of a language: its labels (with "Default voice"
    /// first when the host named no default, as `offset` 1), which rows
    /// cannot be picked, and the row shown.
    pub fn voice_choices(&self, code: &str) -> (Vec<String>, Vec<bool>, i32, usize) {
        let Some(Some(voices)) = self.voices.get(code) else {
            return (Vec::new(), Vec::new(), -1, 0);
        };
        let offset = usize::from(voices.default.is_none());
        let mut labels = Vec::with_capacity(voices.list.len() + offset);
        let mut off = Vec::with_capacity(voices.list.len() + offset);
        if offset == 1 {
            labels.push(crate::i18n::t("kitty.languages.defaultVoice"));
            off.push(false);
        }
        for voice in &voices.list {
            labels.push(voice.label.clone());
            off.push(!voice.ready);
        }
        let shown = self.shown_voice(code);
        let current = voices
            .list
            .iter()
            .position(|voice| voice.id == shown)
            .map(|at| (at + offset) as i32)
            .unwrap_or(if offset == 1 { 0 } else { -1 });
        (labels, off, current, offset)
    }

    /// Make's params: only the new languages; voices only when dubbing,
    /// only for languages with a voice, only when one is set.
    pub fn make_params(&self) -> Value {
        let languages = self.new_picks();
        let dub = self.dub && self.dubbing;
        let mut voices = serde_json::Map::new();
        if dub {
            for code in &languages {
                if self.language(code).is_some_and(|language| language.can_dub) {
                    let voice = self.shown_voice(code);
                    if !voice.is_empty() {
                        voices.insert(code.clone(), Value::String(voice));
                    }
                }
            }
        }
        // The name each new tab gets: its label as the page showed it,
        // without the marks (PATCHES.md, section 13).
        let ui = crate::i18n::current();
        let names: serde_json::Map<String, Value> = languages
            .iter()
            .map(|code| (code.clone(), Value::String(self.plain_label(&ui, code))))
            .collect();
        let mut params = json!({ "languages": languages, "dub": dub, "names": names });
        if dub {
            params["voices"] = Value::Object(voices);
        }
        params
    }

    /// The two names of `code` as the editor lists it in interface
    /// language `ui`, plain: the shown name, and the own name when it
    /// differs (PATCHES.md, section 13). The host's names when they are in
    /// `ui`; else the editor's table; else the host's English name with
    /// its own. Never the own name alone, unless nothing else is known.
    fn label_parts(&self, ui: &str, code: &str) -> (String, String) {
        let host = self.language(code);
        if let Some(language) = host
            && !language.shown.is_empty()
            && same_locale(&self.names_in, ui)
        {
            return (language.shown.clone(), language.native.clone());
        }
        if let Some(shown) = crate::language_names::shown(ui, code) {
            let own = crate::language_names::own(code)
                .map(str::to_owned)
                .or_else(|| host.map(|language| language.native.clone()))
                .unwrap_or_default();
            return (shown.to_owned(), own);
        }
        match host {
            Some(language) if !language.name.is_empty() => {
                (language.name.clone(), language.native.clone())
            }
            Some(language) => (language.native.clone(), String::new()),
            None => (code.to_owned(), String::new()),
        }
    }

    /// `code`'s label as the page draws it: each part isolated.
    pub fn label(&self, ui: &str, code: &str) -> String {
        let (shown, own) = self.label_parts(ui, code);
        crate::language_names::label_of(&shown, &own)
    }

    /// `code`'s label without the marks: a tab's name.
    pub fn plain_label(&self, ui: &str, code: &str) -> String {
        let (shown, own) = self.label_parts(ui, code);
        crate::language_names::plain_label_of(&shown, &own)
    }

    /// The labels of `codes` in interface language `ui`, for "Added: ...".
    pub fn names(&self, ui: &str, codes: &[String]) -> Vec<String> {
        codes.iter().map(|code| self.label(ui, code)).collect()
    }
}

/// One ask still waiting for its answer.
#[derive(Clone, Debug, PartialEq)]
struct Waiting {
    re: u64,
    kind: &'static str,
    /// When the page gives up on it; `None` never (an install).
    until: Option<Instant>,
    /// The language a `voices` ask is for.
    language: Option<String>,
}

/// The asks and the page, for the life of the process.
#[derive(Debug, Default)]
pub(crate) struct Langs {
    pub page: Page,
    asks: VecDeque<Ask>,
    seq: u64,
    waiting: Vec<Waiting>,
    /// When the picks are due to be remembered.
    remember_at: Option<Instant>,
    /// The project of the last ask, to remember the picks for it when the
    /// project changes before they were sent.
    last_project: Option<String>,
    /// The languages a make just added, for a notice; taken by
    /// [`Langs::take_announce`].
    announce: Option<Vec<String>>,
}

impl Langs {
    /// The asks `host.state` lists, oldest first.
    pub fn asks(&self) -> impl Iterator<Item = &Ask> {
        self.asks.iter()
    }

    fn ask(
        &mut self,
        project: &str,
        kind: &'static str,
        params: Value,
        wait: Option<(Instant, Duration)>,
        language: Option<String>,
    ) -> u64 {
        self.seq += 1;
        let seq = self.seq;
        log::info!("kitty languages: ask {seq}, {kind}");
        self.asks.push_back(Ask {
            seq,
            project: project.to_owned(),
            kind,
            params,
        });
        while self.asks.len() > ASKS_KEPT {
            self.asks.pop_front();
        }
        if kind != "remember" {
            self.waiting.push(Waiting {
                re: seq,
                kind,
                until: wait.map(|(now, wait)| now + wait),
                language,
            });
        }
        self.last_project = Some(project.to_owned());
        seq
    }

    /// Clips Kitty: an ask of another page (Animations, kitty_anim.rs) in
    /// the same list and numbering, so the host reads one list in order.
    /// That page waits for its own answers.
    pub fn push_shared(&mut self, project: &str, kind: &'static str, params: Value) -> u64 {
        self.seq += 1;
        let seq = self.seq;
        self.asks.push_back(Ask {
            seq,
            project: project.to_owned(),
            kind,
            params,
        });
        while self.asks.len() > ASKS_KEPT {
            self.asks.pop_front();
        }
        seq
    }

    /// The languages a make just added, once: what the notice names.
    pub fn take_announce(&mut self) -> Option<Vec<String>> {
        self.announce.take()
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
        if !self.page.offered || self.waiting_for("languages.options") {
            return;
        }
        self.flush_remember(Some(project));
        // The page's interface language, so the host names the
        // languages in it (PATCHES.md, section 13).
        self.ask(
            project,
            "languages.options",
            json!({ "locale": crate::i18n::current() }),
            Some((now, ANSWER_WAIT)),
            None,
        );
    }

    fn ask_voices(&mut self, code: &str, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        let wanted = self.page.dub
            && self.page.dubbing
            && self.page.picked.iter().any(|held| held == code)
            && !self.page.locked(code)
            && self
                .page
                .language(code)
                .is_some_and(|language| language.can_dub)
            && !self.page.voices.contains_key(code);
        if !wanted {
            return;
        }
        self.page.voices.insert(code.to_owned(), None);
        self.ask(
            project,
            "languages.voices",
            json!({ "language": code }),
            Some((now, ANSWER_WAIT)),
            Some(code.to_owned()),
        );
    }

    fn ask_all_voices(&mut self, project: Option<&str>, now: Instant) {
        for code in self.page.picked.clone() {
            self.ask_voices(&code, project, now);
        }
    }

    /// The picks are handed to the host now if a remember was due.
    fn flush_remember(&mut self, project: Option<&str>) {
        if self.remember_at.take().is_none() {
            return;
        }
        let Some(project) = project
            .map(str::to_owned)
            .or_else(|| self.last_project.clone())
        else {
            return;
        };
        let voices: serde_json::Map<String, Value> = self
            .page
            .voice
            .iter()
            .map(|(code, voice)| (code.clone(), Value::String(voice.clone())))
            .collect();
        let params = json!({
            "languages": self.page.picked,
            "voices": voices,
            "dub": self.page.dub,
        });
        self.ask(&project, "languages.remember", params, None, None);
    }

    /// The page came into view, or went out of it.
    pub fn shown(&mut self, shown: bool, project: Option<&str>, now: Instant) {
        self.page.shown = shown;
        if shown {
            self.refresh_voices();
            self.ask_options(project, now);
        }
    }

    /// The Voice lists asked again after the next options: the usual voice
    /// or the ElevenLabs key may have changed in Settings > Voice since
    /// (ux:voice-2: ElevenLabs' voices showed only after the clip was
    /// reopened). Asked when the page is shown or the host says its offer
    /// again, never on a clock: a paid service's list is not polled.
    fn refresh_voices(&mut self) {
        if !self.page.busy() {
            self.page.voices.clear();
            self.waiting
                .retain(|waiting| waiting.kind != "languages.voices");
        }
    }

    /// A language's box was ticked or cleared.
    pub fn toggled(&mut self, code: &str, on: bool, project: Option<&str>, now: Instant) {
        if self.page.busy() || self.page.locked(code) || self.page.language(code).is_none() {
            return;
        }
        let held = self.page.picked.iter().position(|held| held == code);
        match (on, held) {
            (true, None) => self.page.picked.push(code.to_owned()),
            (false, Some(at)) => {
                self.page.picked.remove(at);
            }
            _ => return,
        }
        self.page.added_codes.clear();
        self.remember_at = Some(now + REMEMBER_AFTER);
        if on {
            self.ask_voices(code, project, now);
        }
    }

    /// "Dub the voice" was switched.
    pub fn dub_toggled(&mut self, on: bool, project: Option<&str>, now: Instant) {
        if self.page.busy() || !self.page.dubbing {
            return;
        }
        self.page.dub = on;
        // Remembered with the picks, so it is as it was at the next open.
        self.remember_at = Some(now + REMEMBER_AFTER);
        if on {
            self.ask_all_voices(project, now);
        }
    }

    /// A voice was picked for a language, by its row in the Voice list.
    pub fn voice_changed(&mut self, code: &str, index: i32, now: Instant) {
        if self.page.busy() || index < 0 {
            return;
        }
        let (_, _, _, offset) = self.page.voice_choices(code);
        let Some(Some(voices)) = self.page.voices.get(code) else {
            return;
        };
        let index = index as usize;
        if index < offset {
            self.page.voice.remove(code);
        } else {
            let Some(voice) = voices.list.get(index - offset) else {
                return;
            };
            if !voice.ready {
                return;
            }
            let id = voice.id.clone();
            self.page.voice.insert(code.to_owned(), id);
        }
        self.remember_at = Some(now + REMEMBER_AFTER);
    }

    /// A word kept, let be, or handed back to the translator: `rule` is
    /// `protect`, `ignore` or `auto`.
    pub fn glossary(&mut self, term: &str, rule: &str, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        let term: String = term.trim().chars().take(MAX_TERM).collect();
        if term.is_empty()
            || self.page.busy()
            || self.page.glossary.is_none()
            || !matches!(rule, "protect" | "ignore" | "auto")
        {
            return;
        }
        self.ask(
            project,
            "languages.glossary",
            json!({ "term": term, "rule": rule }),
            Some((now, ANSWER_WAIT)),
            None,
        );
    }

    /// The model line's button: `use`, `clipping` or `install`.
    pub fn model(&mut self, action: &str, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        if self.page.busy() || self.page.installing || self.waiting_for("languages.model") {
            return;
        }
        let name = self
            .page
            .model
            .as_ref()
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        let (params, wait) = match action {
            "use" => (
                json!({ "action": "use", "model": name }),
                Some((now, ANSWER_WAIT)),
            ),
            "clipping" => (json!({ "action": "clipping" }), Some((now, ANSWER_WAIT))),
            "install" => {
                self.page.installing = true;
                (json!({ "action": "install", "model": name }), None)
            }
            _ => return,
        };
        self.page.error = None;
        self.ask(project, "languages.model", params, wait, None);
    }

    /// Make language tabs.
    pub fn make(&mut self, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        if !self.page.can_make() {
            return;
        }
        self.flush_remember(Some(project));
        let params = self.page.make_params();
        self.page.making = Making::Asking;
        self.page.error = None;
        self.page.added_codes.clear();
        self.ask(
            project,
            "languages.make",
            params,
            Some((now, MAKE_WAIT)),
            None,
        );
    }

    /// Try again: the options are asked afresh. A make is not resent; the
    /// person presses Make again.
    pub fn try_again(&mut self, project: Option<&str>, now: Instant) {
        self.page.error = None;
        self.ask_options(project, now);
    }

    /// The clock moved: a due remember is sent, and an ask past its time
    /// gives up. True when the page changed.
    pub fn tick(&mut self, project: Option<&str>, now: Instant) -> bool {
        if self.remember_at.is_some_and(|due| due <= now) {
            self.flush_remember(project);
        }
        let (late, kept): (Vec<Waiting>, Vec<Waiting>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|waiting| waiting.until.is_some_and(|until| until <= now));
        self.waiting = kept;
        if late.is_empty() {
            return false;
        }
        for waiting in late {
            log::warn!(
                "kitty languages: ask {} ({}) had no answer in time",
                waiting.re,
                waiting.kind
            );
            self.gave_up(&waiting);
        }
        self.page.error = Some((crate::i18n::t("kitty.languages.noAnswer"), true));
        true
    }

    /// What an ask that failed, or had no answer, leaves behind.
    fn gave_up(&mut self, waiting: &Waiting) {
        match waiting.kind {
            "languages.make" => self.page.making = Making::Idle,
            "languages.model" => self.page.installing = false,
            "languages.voices" => {
                if let Some(language) = &waiting.language {
                    self.page.voices.remove(language);
                }
            }
            _ => {}
        }
    }

    /// A message from the host, already parsed and found to be for the
    /// open project. True when the page changed.
    pub fn answer(&mut self, message: Message, project: Option<&str>, now: Instant) -> bool {
        match message {
            Message::Offer { available, tabs } => {
                let tabs_changed = tabs.as_ref().is_some_and(|tabs| *tabs != self.page.tabs);
                if let Some(tabs) = tabs {
                    self.page.tabs = tabs;
                }
                if self.page.offered == available {
                    // Said again (the app's Editor page shown again, after a
                    // visit to Settings > Voice perhaps): the Voice lists are
                    // asked afresh while the page shows (ux:voice-2).
                    if available && self.page.shown && !self.page.busy() {
                        self.refresh_voices();
                        self.ask_options(project, now);
                        return true;
                    }
                    return tabs_changed;
                }
                self.page.offered = available;
                if available && self.page.shown {
                    self.ask_options(project, now);
                }
            }
            Message::Options { re, options } => {
                if self.take(re).is_none() {
                    return false;
                }
                self.options(*options, project, now);
            }
            Message::Voices {
                re,
                language,
                voices,
            } => {
                let Some(waiting) = self.take(re) else {
                    return false;
                };
                let language = waiting.language.unwrap_or(language);
                self.page.voices.insert(language, Some(voices));
            }
            Message::Glossary {
                re,
                protected,
                ignored,
            } => {
                if self.take(re).is_none() {
                    return false;
                }
                self.page.glossary = Some((protected, ignored));
            }
            Message::Model { re, state, model } => {
                if self.take(re).is_none() {
                    return false;
                }
                self.page.model = Some((state, model));
                self.page.installing = false;
            }
            Message::Accepted { re } => {
                if self.take(re).is_none() {
                    return false;
                }
                if self.page.making == Making::Asking {
                    self.page.making = Making::Working {
                        text: String::new(),
                        fraction: None,
                    };
                }
            }
            Message::Progress { text, fraction } => {
                self.drop_waiting("languages.make");
                self.page.making = Making::Working { text, fraction };
                self.page.error = None;
            }
            Message::Done { added } => {
                self.drop_waiting("languages.make");
                self.page.making = Making::Idle;
                self.page.error = None;
                self.page.added_codes = added.clone();
                // Also said in a notice: a reopened editor shows the page
                // only once the Library turns to it.
                self.announce = Some(added.clone());
                for code in &added {
                    if !self.page.have.contains(code) {
                        self.page.have.push(code.clone());
                    }
                }
                self.page.pending.retain(|code| !added.contains(code));
                self.page.picked.retain(|code| !added.contains(code));
                self.page.jump += 1;
                self.ask_options(project, now);
            }
            Message::Failed { re, text, retry } => match re {
                Some(re) => {
                    let Some(waiting) = self.take(re) else {
                        return false;
                    };
                    self.gave_up(&waiting);
                    self.page.error = Some((text, retry));
                }
                None => {
                    self.drop_waiting("languages.make");
                    self.page.making = Making::Idle;
                    self.page.error = Some((text, retry));
                }
            },
        }
        true
    }

    fn drop_waiting(&mut self, kind: &str) {
        self.waiting.retain(|waiting| waiting.kind != kind);
    }

    fn options(&mut self, options: Options, project: Option<&str>, now: Instant) {
        let Options {
            languages,
            dubbing,
            have,
            pending,
            picked,
            voices,
            glossary,
            model,
            ready,
            busy,
            names_in,
            dub,
            tabs,
            paid,
        } = options;
        let page = &mut self.page;
        page.paid = paid;
        page.languages = languages;
        page.names_in = names_in;
        if let Some(tabs) = tabs {
            page.tabs = tabs;
        }
        page.dubbing = dubbing;
        // The remembered "Dub the voice", unless a change of the person's
        // own is still to be handed over.
        if let Some(dub) = dub
            && self.remember_at.is_none()
        {
            page.dub = dub;
        }
        if !dubbing {
            page.dub = false;
        }
        page.have = have;
        page.pending = pending;
        // While a remember is due, the person's own picks are newer than
        // what the host remembered.
        if self.remember_at.is_none() {
            let mut kept = Vec::new();
            for code in picked {
                if page.language(&code).is_some() && !page.locked(&code) && !kept.contains(&code) {
                    kept.push(code);
                }
            }
            page.picked = kept;
            page.voice = voices
                .into_iter()
                .filter(|(code, voice)| page.language(code).is_some() && !voice.is_empty())
                .collect();
        }
        page.glossary = glossary;
        page.model = Some(model);
        page.ready = ready;
        page.loaded = true;
        match busy {
            Some((text, fraction)) => page.making = Making::Working { text, fraction },
            None => {
                if matches!(page.making, Making::Working { .. }) {
                    page.making = Making::Idle;
                }
            }
        }
        self.ask_all_voices(project, now);
    }

    /// The editor opened another project: the page is offered no more
    /// until the host says so, and starts afresh. Picks not yet handed to
    /// the host are handed over for the project they were made in.
    pub fn switched(&mut self) {
        self.flush_remember(None);
        let jump = self.page.jump;
        self.page = Page {
            jump,
            ..Page::default()
        };
        self.waiting.clear();
        self.remember_at = None;
    }
}

/// A count with a comma between thousands, as the app writes it (1,234).
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn langs() -> MutexGuard<'static, Langs> {
    static LANGS: OnceLock<Mutex<Langs>> = OnceLock::new();
    LANGS
        .get_or_init(|| Mutex::new(Langs::default()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The asks, as `host.state` lists them.
pub(crate) fn asks_json(langs: &Langs) -> Vec<Value> {
    langs
        .asks()
        .map(|ask| {
            json!({
                "seq": ask.seq,
                "project": ask.project,
                "kind": ask.kind,
                "params": ask.params,
            })
        })
        .collect()
}

/// Two locale codes are the same for naming: equal, ignoring case and
/// whether `-` or `_` joins the parts. An empty code (an older host's)
/// matches nothing.
fn same_locale(a: &str, b: &str) -> bool {
    let norm = |code: &str| code.trim().replace('_', "-").to_ascii_lowercase();
    !a.trim().is_empty() && norm(a) == norm(b)
}

/// Clips Kitty: the language of a timeline that is one of the project's
/// language tabs, `None` for any other: as the host said (`tabs`), else,
/// when the host did not say, by the tab's name, which a language tab is
/// given from its language's names. The Export sheet says where such a
/// tab's file goes (panes/export.rs).
pub(crate) fn tab_language(id: &str, name: &str) -> Option<String> {
    tab_language_in(&langs().page, id, name)
}

/// [`tab_language`] against `page`.
pub(crate) fn tab_language_in(page: &Page, id: &str, name: &str) -> Option<String> {
    if !page.tabs.is_empty() {
        return page.tabs.get(id).cloned();
    }
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let ui = crate::i18n::current();
    page.have
        .iter()
        .find(|code| {
            page.plain_label(&ui, code) == name
                || page
                    .language(code)
                    .is_some_and(|language| language.name == name)
        })
        .cloned()
}

/// Clips Kitty: an ask of the Animations page (kitty_anim.rs), put in the
/// process's list; its `seq`.
pub(crate) fn push_ask(project: &str, kind: &'static str, params: Value) -> u64 {
    langs().push_shared(project, kind, params)
}

/// The process's asks, for `host.state`.
pub(crate) fn state_asks() -> Vec<Value> {
    asks_json(&langs())
}

/// A `host.languages` call against `langs`: checked, matched to the open
/// project (`is_open` says whether a folder is it), and applied. Answers
/// `{}`, or the refusal. The bool says whether the page changed.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn receive(
    langs: &mut Langs,
    params: &Value,
    is_open: impl Fn(&str) -> bool,
    project: Option<&str>,
    now: Instant,
) -> Result<(Value, bool), String> {
    let (folder, message) = parse(params)?;
    if !is_open(&folder) {
        return Err("not the open project".to_owned());
    }
    let changed = langs.answer(message, project, now);
    Ok((json!({}), changed))
}

/// `host.languages`, on the API's thread.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn host_message(params: &Value) -> Result<Value, String> {
    let project = crate::embed::open_folder();
    let (answer, changed, retold, notice) = {
        let mut langs = langs();
        let tabs = langs.page.tabs.clone();
        let (answer, changed) = receive(
            &mut langs,
            params,
            crate::embed::is_open_folder,
            project.as_deref(),
            Instant::now(),
        )?;
        let notice = langs.take_announce().map(|added| {
            let ui = crate::i18n::current();
            crate::i18n::tf(
                "kitty.languages.added",
                &[&langs.page.names(&ui, &added).join(", ")],
            )
        });
        (answer, changed, langs.page.tabs != tabs, notice)
    };
    if changed || notice.is_some() {
        let _ = slint::invoke_from_event_loop(move || {
            crate::host::Shell::with(|shell, app| {
                push(&app);
                // Clips Kitty: "Added: ..." as a notice too, so it is seen
                // on whatever page the reopened editor shows.
                if let Some(notice) = &notice {
                    shell.studio.borrow_mut().notify(notice, false);
                }
                // Which tabs are languages is also what the top bar and the
                // Export sheet say Save or Export by.
                if retold || notice.is_some() {
                    shell.studio.borrow().publish(&app, &shell.models);
                }
            });
        });
    }
    Ok(answer)
}

/// The editor opened another project (embed.rs).
pub(crate) fn project_switched() {
    langs().switched();
    let _ = slint::invoke_from_event_loop(|| {
        crate::host::Shell::with(|_, app| push(&app));
    });
}

fn strings(list: Vec<String>) -> slint::ModelRc<slint::SharedString> {
    slint::ModelRc::new(slint::VecModel::from(
        list.into_iter()
            .map(slint::SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

/// The page as the window draws it.
pub(crate) fn data(page: &Page) -> crate::ui::KittyLangsData {
    use crate::ui::{KittyLangRow, KittyLangsData};
    let dubbing = page.dub && page.dubbing;
    let ui = crate::i18n::current();
    let rows: Vec<KittyLangRow> = page
        .languages
        .iter()
        .map(|language| {
            let code = language.code.as_str();
            let has_tab = page.have.iter().any(|held| held == code);
            let being_added = !has_tab && page.pending.iter().any(|held| held == code);
            let picked = page.picked.iter().any(|held| held == code);
            let fresh = picked && !has_tab && !being_added;
            let (labels, off, current, _) = page.voice_choices(code);
            let asking = matches!(page.voices.get(code), Some(None));
            let message = match page.voices.get(code) {
                Some(Some(voices)) => voices.message.clone(),
                _ => String::new(),
            };
            KittyLangRow {
                code: code.into(),
                label: page.label(&ui, code).into(),
                checked: picked || has_tab || being_added,
                has_tab,
                being_added,
                dub_row: dubbing && fresh && language.can_dub,
                no_voice: dubbing && fresh && !language.can_dub,
                finding: dubbing && fresh && language.can_dub && asking,
                voices: strings(labels),
                voices_off: slint::ModelRc::new(slint::VecModel::from(off)),
                voice: current,
                message: if dubbing && fresh {
                    message.into()
                } else {
                    Default::default()
                },
            }
        })
        .collect();
    let (protected, ignored) = page.glossary.clone().unwrap_or_default();
    let (model_state, model) = match &page.model {
        Some((ModelState::Using, name)) => (1, name.clone()),
        Some((ModelState::QwenInstalled, name)) => (2, name.clone()),
        Some((ModelState::Suggest, name)) => (3, name.clone()),
        _ => (0, String::new()),
    };
    let (status, fraction) = match &page.making {
        Making::Working { text, fraction } => (text.clone(), fraction.unwrap_or(-1.0)),
        _ => (String::new(), -1.0),
    };
    let (error, retry) = page.error.clone().unwrap_or_default();
    KittyLangsData {
        loading: !page.loaded,
        rows: slint::ModelRc::new(slint::VecModel::from(rows)),
        dubbing: page.dubbing,
        dub: page.dub && page.dubbing,
        glossary: page.glossary.is_some(),
        protected: strings(protected),
        ignored: strings(ignored),
        model_state,
        model: model.into(),
        installing: page.installing,
        ready: page.ready.0,
        ready_text: page.ready.1.as_str().into(),
        busy: page.busy(),
        asking: page.making == Making::Asking,
        status: status.into(),
        fraction,
        added: page.names(&ui, &page.added_codes).join(", ").into(),
        error: error.into(),
        retry,
        has_new: !page.new_picks().is_empty(),
        makes: page.makes(&ui).into(),
    }
}

/// Puts the page on the window. On the event loop's thread. The state is
/// read and let go before the window is touched, so a callback the window
/// runs on the way cannot find it held.
pub(crate) fn push(app: &crate::ui::App) {
    use slint::ComponentHandle;
    let (offered, page, jump) = {
        let langs = langs();
        (langs.page.offered, data(&langs.page), langs.page.jump)
    };
    let editor = app.global::<crate::ui::Editor>();
    editor.set_kitty_langs_offered(offered);
    editor.set_kitty_langs(page);
    if editor.get_kitty_langs_jump_token() != jump {
        editor.set_kitty_langs_jump_token(jump);
    }
}

/// Runs one of the page's events against the process's state, then puts
/// the page on the window.
fn event(app: &slint::Weak<crate::ui::App>, body: impl FnOnce(&mut Langs, Option<&str>, Instant)) {
    let project = crate::embed::open_folder();
    {
        let mut langs = langs();
        body(&mut langs, project.as_deref(), Instant::now());
    }
    if let Some(app) = app.upgrade() {
        push(&app);
    }
}

thread_local! {
    /// The clock of the page's waits, while embedded.
    static TICK: slint::Timer = slint::Timer::default();
}

/// Connects the page's callbacks, and while embedded starts the clock
/// that sends a due remember and gives up on unanswered asks.
pub(crate) fn wire(app: &crate::ui::App) {
    use slint::ComponentHandle;
    let editor = app.global::<crate::ui::Editor>();
    let weak = app.as_weak();
    editor.on_kitty_langs_shown({
        let weak = weak.clone();
        move |shown| {
            event(&weak, |langs, project, now| {
                langs.shown(shown, project, now)
            })
        }
    });
    editor.on_kitty_langs_toggled({
        let weak = weak.clone();
        move |code, on| {
            event(&weak, |langs, project, now| {
                langs.toggled(&code, on, project, now)
            })
        }
    });
    editor.on_kitty_langs_dub_toggled({
        let weak = weak.clone();
        move |on| {
            event(&weak, |langs, project, now| {
                langs.dub_toggled(on, project, now)
            })
        }
    });
    editor.on_kitty_langs_voice_changed({
        let weak = weak.clone();
        move |code, index| {
            event(&weak, |langs, _, now| {
                langs.voice_changed(&code, index, now)
            })
        }
    });
    editor.on_kitty_langs_glossary({
        let weak = weak.clone();
        move |term, rule| {
            event(&weak, |langs, project, now| {
                langs.glossary(&term, &rule, project, now)
            })
        }
    });
    editor.on_kitty_langs_model({
        let weak = weak.clone();
        move |action| {
            event(&weak, |langs, project, now| {
                langs.model(&action, project, now)
            })
        }
    });
    editor.on_kitty_langs_make({
        let weak = weak.clone();
        move || event(&weak, |langs, project, now| langs.make(project, now))
    });
    editor.on_kitty_langs_try_again({
        let weak = weak.clone();
        move || event(&weak, |langs, project, now| langs.try_again(project, now))
    });
    push(app);
    if crate::embed::active() {
        TICK.with(|timer| {
            timer.start(
                slint::TimerMode::Repeated,
                Duration::from_millis(250),
                move || {
                    let project = crate::embed::open_folder();
                    let changed = langs().tick(project.as_deref(), Instant::now());
                    if changed && let Some(app) = weak.upgrade() {
                        push(&app);
                    }
                },
            );
        });
    }
}
