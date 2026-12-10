// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Animations by hand (Clips Kitty): the Library's Animations tab, where a
//! person picks one of HyperFrames' ready-made blocks (or one of Clips
//! Kitty's own, the GG pop first), fills its settings, and adds it as a
//! layer of its own at the playhead. No AI anywhere on this page.
//!
//! The editor does none of the work, as with Other languages
//! (kitty_langs.rs): it draws the page, keeps its state and asks the host.
//! Its asks go in the same `host.state` `asks` list, numbered by the same
//! `seq` ([`crate::kitty_langs::push_ask`]); the host answers through the
//! `host.animations` method. The host renders the block and puts the layer
//! in the project on screen through `host.live_apply` (kitty_live.rs), so
//! an Add, an Update or a Delete is one undo step.
//!
//! Three parts, as kitty_langs.rs:
//! - [`parse`]: the host's messages, checked;
//! - [`Anim`]: the asks and the page's state, a plain reducer with the
//!   clock and the timeline ([`Ctx`]) passed in, tested without a window
//!   (`kitty_anim_tests.rs`);
//! - [`wire`], [`push`] and [`host_message`]: the window and the API's
//!   thread, around one process-wide [`Anim`].
//!
//! The bridge is described in PATCHES.md, section 19.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::kitty_langs::Ask;

/// How many asks a page made apart from the shared list keeps (tests).
const LOCAL_ASKS_KEPT: usize = crate::kitty_langs::ASKS_KEPT;
/// How long a quick ask (a block's settings, a layer) waits for its answer.
pub(crate) const ANSWER_WAIT: Duration = Duration::from_secs(15);
/// How long the catalog, a preview, a delete, and the host's taking of an
/// add or an update, may take.
pub(crate) const LONG_WAIT: Duration = Duration::from_secs(30);
/// The longest string a host message may carry, in characters.
pub(crate) const MAX_TEXT: usize = 2000;
/// The most blocks a catalog may list.
pub(crate) const MAX_ITEMS: usize = 300;
/// The most settings a block may have.
pub(crate) const MAX_VARIABLES: usize = 64;
/// The most tags, options or preview frames in one list.
pub(crate) const MAX_LIST: usize = 64;
/// The longest text setting, as the engine's `check_pick` cuts it.
pub(crate) const MAX_FIELD: usize = 120;
/// The longest animation layer, in seconds (the engine's `LONGEST_S`).
pub(crate) const LONGEST_S: f64 = 120.0;
/// The shortest one.
pub(crate) const SHORTEST_S: f64 = 0.1;

/// Every `kind` the host may send.
pub(crate) const MESSAGE_KINDS: [&str; 9] = [
    "offer", "catalog", "preview", "effect", "layer", "accepted", "progress", "done", "failed",
];

/// The page's groups, in the order the sidebar lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    /// Clips Kitty's own templates, the GG pop first.
    Kitty = 0,
    /// Blocks made to go over the video.
    Over = 1,
    /// Blocks with words to type.
    Text = 2,
    /// Every other block that can be added.
    Other = 3,
    /// Blocks that cannot be added, each with its reason.
    Off = 4,
}

pub(crate) const GROUPS: [Group; 5] = [
    Group::Kitty,
    Group::Over,
    Group::Text,
    Group::Other,
    Group::Off,
];

impl Group {
    /// The group the host named, by its id or its English name; else
    /// worked out from the block (a template is ours, a block with words is
    /// a text block). A block that cannot be added is always `Off`.
    fn of(named: &str, kind: &str, addable: bool, text: bool) -> Group {
        if !addable {
            return Group::Off;
        }
        match named.trim().to_ascii_lowercase().as_str() {
            "kitty" | "clips kitty" | "clips-kitty" | "clipskitty" => Group::Kitty,
            "over" | "over the video" | "over-the-video" | "over_footage" | "overlay" => {
                Group::Over
            }
            "text" | "text and cards" | "text-and-cards" | "cards" => Group::Text,
            "other" | "other blocks" | "other-blocks" => Group::Other,
            "off" | "can't be added" | "cannot be added" => Group::Off,
            _ if kind == "template" => Group::Kitty,
            _ if text => Group::Text,
            _ => Group::Other,
        }
    }

    pub fn label(self) -> String {
        match self {
            Group::Kitty => crate::i18n::t("kitty.anim.groupKitty"),
            Group::Over => crate::i18n::t("kitty.anim.groupOver"),
            Group::Text => crate::i18n::t("kitty.anim.groupText"),
            Group::Other => crate::i18n::t("kitty.anim.groupOther"),
            Group::Off => crate::i18n::t("kitty.anim.groupOff"),
        }
    }
}

/// One block of the catalog, or one of Clips Kitty's templates.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Block {
    pub name: String,
    /// `template` (ours) or `block` (HyperFrames' catalog).
    pub kind: String,
    pub group: Group,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    /// Its own length in seconds, when it has one.
    pub duration: Option<f64>,
    /// It covers the whole clip by default (rain, snow).
    pub whole: bool,
    pub addable: bool,
    /// Why it cannot be added.
    pub reason: String,
    /// It has words to type.
    pub text: bool,
    pub has_preview: bool,
    /// A picture of it on this computer, under the app's data folder, or
    /// empty.
    pub poster: String,
}

impl Block {
    /// Whether the search `words` (lower case, split) all find it.
    fn matches(&self, words: &[String]) -> bool {
        let hay = format!(
            "{} {} {} {}",
            self.name,
            self.title,
            self.tags.join(" "),
            self.description
        )
        .to_lowercase();
        words.iter().all(|word| hay.contains(word.as_str()))
    }
}

/// What kind of setting a variable is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VarKind {
    Text = 0,
    Colour = 1,
    Number = 2,
    Choice = 3,
    Switch = 4,
    /// A picture: not set from this page; the block keeps its own.
    Picture = 5,
}

/// One of a block's settings, typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Variable {
    pub id: String,
    pub kind: VarKind,
    pub label: String,
    pub description: String,
    pub default: Value,
    /// A choice's options: the value sent, and the words shown.
    pub options: Vec<(Value, String)>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// The most characters a text setting takes.
    pub max_len: usize,
}

/// A block's settings and length, as the host answered.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Effect {
    pub variables: Vec<Variable>,
    pub duration: Option<f64>,
    pub whole: bool,
}

/// The selected animation layer, as the host answered.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layer {
    pub file: String,
    /// Made from a block or a template whose settings are known.
    pub editable: bool,
    pub effect: String,
    pub title: String,
    pub values: Map<String, Value>,
    /// The layer's place as the editor has it now (a drag is respected).
    pub start: f64,
    pub duration: f64,
}

/// A block's preview, as the page shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Preview {
    /// Asked for.
    Asking,
    /// A poster, and frames to play as a loop (either may be missing).
    Shown { poster: String, frames: Vec<String> },
    /// The block has none.
    Missing,
    /// It could not be got (offline).
    Failed,
}

/// Where a make stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Add,
    Update,
    Delete,
}

/// The steps of a make, worded by the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Ready = 0,
    Checking = 1,
    Rendering = 2,
    Result = 3,
    Placing = 4,
}

impl Stage {
    fn of(stage: &str) -> Stage {
        match stage {
            "lint" | "check" | "validate" | "checking" => Stage::Checking,
            "render" | "rendering" | "encode" => Stage::Rendering,
            "gate" | "verify" | "visibility" | "result" => Stage::Result,
            "apply" | "place" | "placing" | "done" | "layer" => Stage::Placing,
            _ => Stage::Ready,
        }
    }

    pub fn words(self) -> String {
        match self {
            Stage::Ready => crate::i18n::t("kitty.anim.stageReady"),
            Stage::Checking => crate::i18n::t("kitty.anim.stageChecking"),
            Stage::Rendering => crate::i18n::t("kitty.anim.stageRendering"),
            Stage::Result => crate::i18n::t("kitty.anim.stageResult"),
            Stage::Placing => crate::i18n::t("kitty.anim.stagePlacing"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) enum Making {
    #[default]
    Idle,
    /// Asked; the host has not taken it yet.
    Asking { re: u64, action: Action },
    /// The host is at it.
    Working {
        re: u64,
        action: Action,
        stage: Stage,
        fraction: Option<f32>,
        eta: Option<f64>,
    },
}

/// One message from the host, through `host.animations`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Message {
    Offer {
        available: bool,
        ready: Option<(bool, String)>,
    },
    Catalog {
        re: u64,
        blocks: Vec<Block>,
    },
    Preview {
        re: u64,
        name: String,
        poster: String,
        frames: Vec<String>,
        error: Option<String>,
    },
    Effect {
        re: u64,
        name: String,
        effect: Effect,
    },
    Layer {
        re: u64,
        layer: Layer,
        variables: Option<Vec<Variable>>,
    },
    Accepted {
        re: u64,
    },
    Progress {
        re: Option<u64>,
        stage: String,
        fraction: Option<f32>,
        eta: Option<f64>,
    },
    Done {
        re: u64,
        action: Option<Action>,
        file: String,
        name: String,
        start: Option<f64>,
    },
    Failed {
        re: Option<u64>,
        text: String,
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

fn strings_in(value: &Value, field: &str) -> Result<Vec<String>, String> {
    let list = match value.get(field) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(list) => list.as_array().ok_or_else(|| bad(field))?,
    };
    if list.len() > MAX_LIST {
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

/// `default_length`: "whole" covers the clip; a number is a length.
fn length_in(value: &Value) -> Result<(Option<f64>, bool), String> {
    let duration = number_in(value, "duration")?.filter(|length| *length > 0.0);
    match value.get("default_length") {
        None | Some(Value::Null) => Ok((duration, false)),
        Some(Value::String(word)) => Ok((duration, word == "whole")),
        Some(number) => {
            let length = number
                .as_f64()
                .filter(|length| length.is_finite() && *length > 0.0)
                .ok_or_else(|| bad("default_length"))?;
            Ok((Some(length), false))
        }
    }
}

fn block_in(item: &Value) -> Result<Block, String> {
    let name = string_in(item, "name").map_err(|_| bad("items.name"))?;
    if name.is_empty() {
        return Err(bad("items.name"));
    }
    let kind = optional_string(item, "kind").map_err(|_| bad("items.kind"))?;
    let addable = optional_bool(item, "addable", true).map_err(|_| bad("items.addable"))?;
    // `text`: a flag, or the ids of its text settings.
    let text = match item.get("text") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Array(list)) => !list.is_empty(),
        Some(_) => return Err(bad("items.text")),
    };
    let named = optional_string(item, "group").map_err(|_| bad("items.group"))?;
    let (duration, whole) = length_in(item).map_err(|_| bad("items.duration"))?;
    let title = optional_string(item, "title").map_err(|_| bad("items.title"))?;
    Ok(Block {
        group: Group::of(&named, &kind, addable, text),
        title: if title.trim().is_empty() {
            name.clone()
        } else {
            title
        },
        description: optional_string(item, "description").map_err(|_| bad("items.description"))?,
        tags: strings_in(item, "tags").map_err(|_| bad("items.tags"))?,
        duration,
        whole,
        reason: optional_string(item, "reason").map_err(|_| bad("items.reason"))?,
        has_preview: optional_bool(item, "has_preview", false)
            .map_err(|_| bad("items.has_preview"))?,
        poster: optional_string(item, "poster").map_err(|_| bad("items.poster"))?,
        name,
        kind,
        addable,
        text,
    })
}

fn variables_in(value: &Value, field: &str) -> Result<Vec<Variable>, String> {
    let list = value
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| bad(field))?;
    if list.len() > MAX_VARIABLES {
        return Err(bad(field));
    }
    list.iter()
        .map(|var| {
            let id = string_in(var, "id").map_err(|_| bad("variables.id"))?;
            if id.is_empty() {
                return Err(bad("variables.id"));
            }
            let kind = match optional_string(var, "type")
                .map_err(|_| bad("variables.type"))?
                .as_str()
            {
                "" | "string" | "text" => VarKind::Text,
                "color" | "colour" => VarKind::Colour,
                "number" | "integer" | "float" => VarKind::Number,
                "enum" | "select" | "choice" => VarKind::Choice,
                "boolean" | "bool" => VarKind::Switch,
                _ => VarKind::Picture,
            };
            let options = match var.get("options") {
                None | Some(Value::Null) => Vec::new(),
                Some(list) => {
                    let list = list.as_array().ok_or_else(|| bad("variables.options"))?;
                    if list.len() > MAX_LIST {
                        return Err(bad("variables.options"));
                    }
                    list.iter()
                        .map(|option| {
                            let (value, label) = match option {
                                Value::Object(_) => (
                                    option.get("value").cloned().unwrap_or(Value::Null),
                                    optional_string(option, "label")
                                        .map_err(|_| bad("variables.options"))?,
                                ),
                                other => (other.clone(), String::new()),
                            };
                            if value.is_null() || value.is_object() || value.is_array() {
                                return Err(bad("variables.options"));
                            }
                            let label = if label.is_empty() {
                                match &value {
                                    Value::String(text) => text.clone(),
                                    other => other.to_string(),
                                }
                            } else {
                                label
                            };
                            if label.chars().count() > MAX_TEXT {
                                return Err(bad("variables.options"));
                            }
                            Ok((value, label))
                        })
                        .collect::<Result<Vec<_>, String>>()?
                }
            };
            let label = optional_string(var, "label").map_err(|_| bad("variables.label"))?;
            let max_len = number_in(var, "maxLength")
                .map_err(|_| bad("variables.maxLength"))?
                .map(|most| (most.max(1.0) as usize).min(MAX_FIELD))
                .unwrap_or(MAX_FIELD);
            let default = var.get("default").cloned().unwrap_or(Value::Null);
            if let Value::String(text) = &default
                && text.chars().count() > MAX_TEXT
            {
                return Err(bad("variables.default"));
            }
            Ok(Variable {
                label: if label.trim().is_empty() {
                    id.clone()
                } else {
                    label
                },
                description: optional_string(var, "description")
                    .map_err(|_| bad("variables.description"))?,
                min: number_in(var, "min").map_err(|_| bad("variables.min"))?,
                max: number_in(var, "max").map_err(|_| bad("variables.max"))?,
                id,
                kind,
                default,
                options,
                max_len,
            })
        })
        .collect()
}

/// A `values` map: strings, numbers and flags only, short enough.
fn values_in(value: &Value) -> Result<Map<String, Value>, String> {
    let map = match value.get("values") {
        None | Some(Value::Null) => return Ok(Map::new()),
        Some(map) => map.as_object().ok_or_else(|| bad("values"))?,
    };
    if map.len() > MAX_VARIABLES {
        return Err(bad("values"));
    }
    for (key, item) in map {
        let fine = key.chars().count() <= MAX_TEXT
            && match item {
                Value::String(text) => text.chars().count() <= MAX_TEXT,
                Value::Number(_) | Value::Bool(_) | Value::Null => true,
                _ => false,
            };
        if !fine {
            return Err(bad("values"));
        }
    }
    Ok(map.clone())
}

fn action_in(value: &Value) -> Result<Option<Action>, String> {
    match value.get("action") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(word)) => match word.as_str() {
            "add" => Ok(Some(Action::Add)),
            "update" => Ok(Some(Action::Update)),
            "delete" => Ok(Some(Action::Delete)),
            _ => Err(bad("action")),
        },
        Some(_) => Err(bad("action")),
    }
}

/// A `host.animations` message: the project folder it is for, and what it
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
            ready: match params.get("ready") {
                None | Some(Value::Null) => None,
                Some(ready) => Some((
                    bool_in(ready, "ok").map_err(|_| bad("ready.ok"))?,
                    optional_string(ready, "text").map_err(|_| bad("ready.text"))?,
                )),
            },
        },
        "catalog" => {
            let list = params
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("items"))?;
            if list.len() > MAX_ITEMS {
                return Err(bad("items"));
            }
            Message::Catalog {
                re: re_in(params)?,
                blocks: list.iter().map(block_in).collect::<Result<Vec<_>, _>>()?,
            }
        }
        "preview" => {
            let error = optional_string(params, "error")?;
            Message::Preview {
                re: re_in(params)?,
                name: optional_string(params, "name")?,
                poster: optional_string(params, "poster")?,
                frames: strings_in(params, "frames")?,
                error: (!error.is_empty()).then_some(error),
            }
        }
        "effect" => {
            let (duration, whole) = length_in(params)?;
            Message::Effect {
                re: re_in(params)?,
                name: optional_string(params, "name")?,
                effect: Effect {
                    variables: variables_in(params, "variables")?,
                    duration,
                    whole,
                },
            }
        }
        "layer" => {
            let file = string_in(params, "file")?;
            let variables = match params.get("variables") {
                None | Some(Value::Null) => None,
                Some(_) => Some(variables_in(params, "variables")?),
            };
            let effect = optional_string(params, "effect")?;
            Message::Layer {
                re: re_in(params)?,
                layer: Layer {
                    editable: optional_bool(params, "editable", false)? && !effect.is_empty(),
                    title: optional_string(params, "title")?,
                    values: values_in(params)?,
                    start: number_in(params, "start")?.unwrap_or(0.0).max(0.0),
                    duration: number_in(params, "duration")?.unwrap_or(0.0).max(0.0),
                    effect,
                    file,
                },
                variables,
            }
        }
        "accepted" => Message::Accepted { re: re_in(params)? },
        "progress" => Message::Progress {
            re: optional_re(params)?,
            stage: optional_string(params, "stage")?,
            fraction: number_in(params, "fraction")?
                .map(|fraction| fraction.clamp(0.0, 1.0) as f32),
            eta: number_in(params, "eta_s")?.map(|left| left.max(0.0)),
        },
        "done" => Message::Done {
            re: re_in(params)?,
            action: action_in(params)?,
            file: optional_string(params, "file")?,
            name: optional_string(params, "name")?,
            start: number_in(params, "start")?,
        },
        "failed" => Message::Failed {
            re: optional_re(params)?,
            text: optional_string(params, "text")?,
        },
        _ => return Err("unknown kind".to_owned()),
    };
    Ok((project, message))
}

/// What the timeline says when the page needs it: the playhead, where the
/// program ends (the last end of the clips that are not animation layers),
/// one frame's length, and the one animation layer selected, if any.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Ctx {
    pub playhead: f64,
    pub end: Option<f64>,
    pub frame: f64,
    /// The selected layer's file, start and length.
    pub selected: Option<(String, f64, f64)>,
}

impl Ctx {
    /// The latest a layer may start.
    fn last_start(&self) -> f64 {
        match self.end {
            Some(end) => (end - self.frame.max(0.0)).max(0.0),
            None => f64::MAX,
        }
    }

    /// The longest a layer starting at `start` may be.
    fn room(&self, start: f64) -> f64 {
        let left = match self.end {
            Some(end) => (end - start).max(0.0),
            None => LONGEST_S,
        };
        left.min(LONGEST_S)
    }
}

/// Two names for one layer file: the same, or the same file name.
pub(crate) fn same_file(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let base = |path: &str| {
        path.rsplit(['/', '\\'])
            .next()
            .unwrap_or(path)
            .to_ascii_lowercase()
    };
    a == b || base(a) == base(b)
}

/// The app's data folder for a project folder. Projects are kept under
/// `<data>/editor/projects/<id>` (or `<data>/clips/projects/<id>`), and the
/// Concat project itself sits deeper, in `<id>/p/<name>`: the data folder is
/// what comes before the last `editor/projects` (or `clips/projects`) pair.
/// `None` for a folder without that pair, an id after it, or that is not
/// plain.
pub(crate) fn data_root(project: &str) -> Option<String> {
    let norm = project.trim().replace('\\', "/");
    let norm = norm.trim_end_matches('/');
    let parts: Vec<&str> = norm.split('/').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || *part == ".." || *part == ".")
    {
        return None;
    }
    let at = (1..parts.len().saturating_sub(1)).rev().find(|&i| {
        parts[i].eq_ignore_ascii_case("projects")
            && (parts[i - 1].eq_ignore_ascii_case("editor")
                || parts[i - 1].eq_ignore_ascii_case("clips"))
    })?;
    if at < 3 {
        return None;
    }
    Some(parts[..at - 1].join("/"))
}

/// Whether `path` is a file under `root`, written plainly: absolute, with no
/// `..` or `.` part. Compared without case, `/` and `\` alike.
pub(crate) fn inside(root: &str, path: &str) -> bool {
    let norm = |text: &str| text.trim().replace('\\', "/").to_lowercase();
    let root = norm(root);
    let root = root.trim_end_matches('/');
    let path = norm(path);
    if root.is_empty() || path.split('/').any(|part| part == ".." || part == ".") {
        return false;
    }
    path.len() > root.len() + 1 && path.starts_with(root) && path[root.len()..].starts_with('/')
}

/// The page's state, apart from the window.
#[derive(Clone, Debug, Default)]
pub(crate) struct Page {
    /// The host offers the page for the open project.
    pub offered: bool,
    /// HyperFrames is ready, and what to say when it is not.
    pub ready: (bool, String),
    /// The page is on screen.
    pub shown: bool,
    /// The catalog has come.
    pub loaded: bool,
    pub blocks: Vec<Block>,
    /// The sidebar's group.
    pub group: usize,
    pub search: String,
    /// The block picked.
    pub picked: Option<String>,
    /// Blocks' settings, as answered; asked once per block.
    pub effects: HashMap<String, Effect>,
    /// Blocks' previews.
    pub previews: HashMap<String, Preview>,
    /// The preview loop plays.
    pub playing: bool,
    /// The form's values, by setting id.
    pub values: Map<String, Value>,
    pub start: f64,
    pub length: f64,
    /// The length runs to the end of the program.
    pub until_end: bool,
    /// The animation layer selected on the timeline, as last seen.
    pub selected: Option<String>,
    /// That layer, once the host answered for it.
    pub layer: Option<Layer>,
    pub making: Making,
    /// What the last make did, for the foot.
    pub status: String,
    /// What went wrong last, and whether Try again makes sense.
    pub error: Option<(String, bool)>,
    /// Bumped when the Library should turn to this page.
    pub jump: i32,
    /// The data folder images may come from.
    pub root: Option<String>,
}

impl Page {
    pub fn block(&self, name: &str) -> Option<&Block> {
        self.blocks.iter().find(|block| block.name == name)
    }

    pub fn picked_block(&self) -> Option<&Block> {
        self.picked.as_deref().and_then(|name| self.block(name))
    }

    /// The picked block's settings, once answered.
    pub fn effect(&self) -> Option<&Effect> {
        self.picked
            .as_deref()
            .and_then(|name| self.effects.get(name))
    }

    /// The blocks the list shows: the search's across every group, else the
    /// sidebar group's, in the catalog's order (the host lists the GG pop
    /// first).
    pub fn rows(&self) -> Vec<&Block> {
        let words: Vec<String> = self
            .search
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        if !words.is_empty() {
            return self
                .blocks
                .iter()
                .filter(|block| block.matches(&words))
                .collect();
        }
        let group = GROUPS.get(self.group).copied().unwrap_or(Group::Kitty);
        self.blocks
            .iter()
            .filter(|block| block.group == group)
            .collect()
    }

    pub fn count(&self, group: Group) -> usize {
        self.blocks
            .iter()
            .filter(|block| block.group == group)
            .count()
    }

    pub fn busy(&self) -> bool {
        self.making != Making::Idle
    }

    /// The selected layer is the picked block's, and can be changed here.
    pub fn editing(&self) -> bool {
        self.layer.as_ref().is_some_and(|layer| {
            layer.editable && self.picked.as_deref() == Some(layer.effect.as_str())
        })
    }

    /// Add can be pressed, or the reason it cannot.
    pub fn add_block(&self) -> Result<(), String> {
        if !self.offered {
            return Err(String::new());
        }
        if !self.ready.0 {
            return Err(self.ready.1.clone());
        }
        let Some(block) = self.picked_block() else {
            return Err(crate::i18n::t("kitty.anim.pickOne"));
        };
        if !block.addable {
            return Err(block.reason.clone());
        }
        if self.busy() {
            return Err(crate::i18n::t("kitty.anim.waitTip"));
        }
        if self.effect().is_none() {
            return Err(crate::i18n::t("kitty.anim.loadingSettings"));
        }
        Ok(())
    }

    pub fn can_add(&self) -> bool {
        self.add_block().is_ok()
    }

    /// The settings as the engine takes them: every setting but pictures,
    /// with its value or its default. Every text is sent, its default too,
    /// because the engine leaves a text it is not sent empty.
    pub fn variables(&self) -> Map<String, Value> {
        let mut out = Map::new();
        if let Some(effect) = self.effect() {
            for var in &effect.variables {
                if var.kind == VarKind::Picture {
                    continue;
                }
                let value = self
                    .values
                    .get(&var.id)
                    .cloned()
                    .unwrap_or_else(|| var.default.clone());
                if !value.is_null() {
                    out.insert(var.id.clone(), value);
                }
            }
        }
        out
    }

    /// Add's params.
    pub fn add_params(&self) -> Value {
        json!({
            "effect": self.picked.clone().unwrap_or_default(),
            "variables": Value::Object(self.variables()),
            "start": round2(self.start),
            "duration": round2(self.length),
        })
    }

    /// Update's params: the layer's file and only what changed, or `None`
    /// when nothing did.
    pub fn update_params(&self) -> Option<Value> {
        let layer = self.layer.as_ref().filter(|_| self.editing())?;
        let mut params = Map::new();
        params.insert("file".to_owned(), Value::String(layer.file.clone()));
        if (self.start - layer.start).abs() > 0.005 {
            params.insert("start".to_owned(), json!(round2(self.start)));
        }
        if (self.length - layer.duration).abs() > 0.005 {
            params.insert("duration".to_owned(), json!(round2(self.length)));
        }
        let variables = self.variables();
        let changed = variables
            .iter()
            .any(|(key, value)| !same_value(layer.values.get(key), value));
        if changed {
            params.insert("variables".to_owned(), Value::Object(variables));
        }
        (params.len() > 1).then_some(Value::Object(params))
    }

    pub fn can_update(&self) -> bool {
        self.offered && self.ready.0 && !self.busy() && self.update_params().is_some()
    }

    pub fn can_delete(&self) -> bool {
        self.offered && !self.busy() && self.layer.is_some()
    }

    /// The default length of the picked block at `start`.
    fn own_length(&self, ctx: &Ctx, start: f64) -> f64 {
        let room = ctx.room(start);
        let effect = self.effect();
        let block = self.picked_block();
        let whole =
            effect.is_some_and(|effect| effect.whole) || block.is_some_and(|block| block.whole);
        let own = effect
            .and_then(|effect| effect.duration)
            .or_else(|| block.and_then(|block| block.duration));
        let wanted = if whole { room } else { own.unwrap_or(2.0) };
        wanted.min(room).max(SHORTEST_S.min(room))
    }

    /// Fills the values the form has not got with the settings' defaults.
    fn fill_defaults(&mut self) {
        let Some(variables) = self.effect().map(|effect| effect.variables.clone()) else {
            return;
        };
        for var in variables {
            if var.kind == VarKind::Picture || self.values.contains_key(&var.id) {
                continue;
            }
            if !var.default.is_null() {
                self.values.insert(var.id.clone(), var.default.clone());
            }
        }
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Two setting values are the same: equal, or equal numbers, or the same
/// colour in any case.
fn same_value(old: Option<&Value>, new: &Value) -> bool {
    match (old, new) {
        (None, _) => false,
        (Some(Value::Number(a)), Value::Number(b)) => {
            (a.as_f64().unwrap_or(0.0) - b.as_f64().unwrap_or(0.0)).abs() < 1e-9
        }
        (Some(Value::String(a)), Value::String(b)) => {
            a == b || (a.starts_with('#') && a.eq_ignore_ascii_case(b))
        }
        (Some(a), b) => a == b,
    }
}

/// One ask still waiting for its answer.
#[derive(Clone, Debug, PartialEq)]
struct Waiting {
    re: u64,
    kind: &'static str,
    until: Option<Instant>,
    /// The block or the file it is about.
    about: String,
}

/// The asks and the page, for the life of the process.
#[derive(Debug, Default)]
pub(crate) struct Anim {
    pub page: Page,
    /// The asks go in kitty_langs.rs's list, which `host.state` shows; a
    /// reducer of its own (the tests') keeps them here.
    shared: bool,
    local: VecDeque<Ask>,
    seq: u64,
    waiting: Vec<Waiting>,
    /// A clip to select on the timeline: the layer an add or an update
    /// just made. Taken by [`Anim::take_select`].
    select: Option<String>,
}

impl Anim {
    fn shared() -> Anim {
        Anim {
            shared: true,
            ..Anim::default()
        }
    }

    /// The asks this reducer kept (not the shared list's).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn asks(&self) -> impl Iterator<Item = &Ask> {
        self.local.iter()
    }

    pub fn take_select(&mut self) -> Option<String> {
        self.select.take()
    }

    fn ask(
        &mut self,
        project: &str,
        kind: &'static str,
        params: Value,
        wait: Option<(Instant, Duration)>,
        about: &str,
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
        log::info!("kitty animations: ask {seq}, {kind}");
        self.waiting.push(Waiting {
            re: seq,
            kind,
            until: wait.map(|(now, wait)| now + wait),
            about: about.to_owned(),
        });
        seq
    }

    fn waiting_for(&self, kind: &str, about: &str) -> bool {
        self.waiting
            .iter()
            .any(|waiting| waiting.kind == kind && waiting.about == about)
    }

    fn take(&mut self, re: u64) -> Option<Waiting> {
        let at = self.waiting.iter().position(|waiting| waiting.re == re)?;
        Some(self.waiting.remove(at))
    }

    fn ask_catalog(&mut self, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        if !self.page.offered || self.waiting_for("animations.catalog", "") {
            return;
        }
        self.ask(
            project,
            "animations.catalog",
            json!({ "locale": crate::i18n::current() }),
            Some((now, LONG_WAIT)),
            "",
        );
    }

    fn ask_effect(&mut self, name: &str, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        if self.page.effects.contains_key(name) || self.waiting_for("animations.effect", name) {
            return;
        }
        self.ask(
            project,
            "animations.effect",
            json!({ "name": name }),
            Some((now, ANSWER_WAIT)),
            name,
        );
    }

    fn ask_preview(&mut self, name: &str, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        let wanted = self
            .page
            .block(name)
            .is_some_and(|block| block.has_preview || block.kind == "template");
        if !wanted {
            self.page.previews.insert(name.to_owned(), Preview::Missing);
            return;
        }
        if matches!(
            self.page.previews.get(name),
            Some(Preview::Shown { .. } | Preview::Missing | Preview::Asking)
        ) {
            return;
        }
        self.page.previews.insert(name.to_owned(), Preview::Asking);
        self.ask(
            project,
            "animations.preview",
            json!({ "name": name }),
            Some((now, LONG_WAIT)),
            name,
        );
    }

    /// The page came into view, or went out of it.
    pub fn shown(&mut self, shown: bool, project: Option<&str>, now: Instant) {
        self.page.shown = shown;
        if shown && !self.page.loaded {
            self.ask_catalog(project, now);
        }
    }

    /// A sidebar group was picked.
    pub fn group(&mut self, index: i32) {
        if index >= 0 && (index as usize) < GROUPS.len() {
            self.page.group = index as usize;
            self.page.search.clear();
        }
    }

    pub fn search(&mut self, text: &str) {
        self.page.search = text.chars().take(MAX_FIELD).collect();
    }

    /// A block was picked in the list: its settings and preview are asked
    /// for, the start is the playhead and the length its own.
    pub fn pick(&mut self, name: &str, ctx: &Ctx, project: Option<&str>, now: Instant) {
        if self.page.block(name).is_none() || self.page.picked.as_deref() == Some(name) {
            return;
        }
        self.page.picked = Some(name.to_owned());
        self.page.values.clear();
        self.page.status.clear();
        self.page.playing = true;
        self.page.start = ctx.playhead.clamp(0.0, ctx.last_start());
        self.page.until_end = self.page.block(name).is_some_and(|block| block.whole);
        self.page.length = self.page.own_length(ctx, self.page.start);
        self.page.fill_defaults();
        self.ask_effect(name, project, now);
        self.ask_preview(name, project, now);
    }

    /// Up or Down in the list: the next or the previous row is picked.
    pub fn step(&mut self, by: i32, ctx: &Ctx, project: Option<&str>, now: Instant) {
        let rows: Vec<String> = self
            .page
            .rows()
            .iter()
            .map(|block| block.name.clone())
            .collect();
        if rows.is_empty() {
            return;
        }
        let at = self
            .page
            .picked
            .as_deref()
            .and_then(|name| rows.iter().position(|row| row == name));
        let next = match at {
            None => 0,
            Some(at) => (at as i64 + i64::from(by)).clamp(0, rows.len() as i64 - 1) as usize,
        };
        let name = rows[next].clone();
        self.pick(&name, ctx, project, now);
    }

    fn var(&self, id: &str) -> Option<Variable> {
        self.page
            .effect()
            .and_then(|effect| effect.variables.iter().find(|var| var.id == id).cloned())
    }

    pub fn set_text(&mut self, id: &str, text: &str) {
        if let Some(var) = self.var(id).filter(|var| var.kind == VarKind::Text) {
            let text: String = text.chars().take(var.max_len).collect();
            self.page.values.insert(var.id, Value::String(text));
        }
    }

    /// A colour as `#rrggbb`.
    pub fn set_colour(&mut self, id: &str, hex: &str) {
        let hex = hex.trim().to_ascii_lowercase();
        let fine = hex.len() == 7
            && hex.starts_with('#')
            && hex[1..].chars().all(|c| c.is_ascii_hexdigit());
        if fine && let Some(var) = self.var(id).filter(|var| var.kind == VarKind::Colour) {
            self.page.values.insert(var.id, Value::String(hex));
        }
    }

    pub fn set_number(&mut self, id: &str, number: f64) {
        if !number.is_finite() {
            return;
        }
        if let Some(var) = self.var(id).filter(|var| var.kind == VarKind::Number) {
            let mut number = number;
            if let Some(min) = var.min {
                number = number.max(min);
            }
            if let Some(max) = var.max {
                number = number.min(max);
            }
            self.page.values.insert(var.id, json!(number));
        }
    }

    pub fn set_choice(&mut self, id: &str, index: i32) {
        if let Some(var) = self.var(id).filter(|var| var.kind == VarKind::Choice)
            && index >= 0
            && let Some((value, _)) = var.options.get(index as usize)
        {
            self.page.values.insert(var.id.clone(), value.clone());
        }
    }

    pub fn set_switch(&mut self, id: &str, on: bool) {
        if let Some(var) = self.var(id).filter(|var| var.kind == VarKind::Switch) {
            self.page.values.insert(var.id, Value::Bool(on));
        }
    }

    /// Every setting back to the block's own.
    pub fn reset(&mut self) {
        self.page.values.clear();
        self.page.fill_defaults();
    }

    /// The start was typed: held inside the program; the length follows
    /// when it runs to the end or would pass it.
    pub fn set_start(&mut self, start: f64, ctx: &Ctx) {
        if !start.is_finite() {
            return;
        }
        self.page.start = start.clamp(0.0, ctx.last_start());
        self.hold_length(ctx);
    }

    pub fn use_playhead(&mut self, ctx: &Ctx) {
        self.set_start(ctx.playhead, ctx);
    }

    pub fn set_length(&mut self, length: f64, ctx: &Ctx) {
        if !length.is_finite() {
            return;
        }
        self.page.until_end = false;
        let room = ctx.room(self.page.start);
        self.page.length = length.min(room).max(SHORTEST_S.min(room));
    }

    pub fn set_until_end(&mut self, on: bool, ctx: &Ctx) {
        self.page.until_end = on;
        if on {
            self.page.length = ctx.room(self.page.start);
        } else {
            self.page.length = self.page.own_length(ctx, self.page.start);
        }
    }

    fn hold_length(&mut self, ctx: &Ctx) {
        let room = ctx.room(self.page.start);
        if self.page.until_end {
            self.page.length = room;
        } else {
            self.page.length = self.page.length.min(room).max(SHORTEST_S.min(room));
        }
    }

    pub fn play(&mut self, on: bool) {
        self.page.playing = on;
    }

    /// Add: renders the block with the settings and adds it as a layer.
    pub fn add(&mut self, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        if !self.page.can_add() {
            return;
        }
        let params = self.page.add_params();
        self.page.error = None;
        self.page.status.clear();
        let re = self.ask(
            project,
            "animations.add",
            params,
            Some((now, LONG_WAIT)),
            "",
        );
        self.page.making = Making::Asking {
            re,
            action: Action::Add,
        };
    }

    /// Update: the selected layer re-made or re-timed in place.
    pub fn update(&mut self, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        if !self.page.can_update() {
            return;
        }
        let Some(params) = self.page.update_params() else {
            return;
        };
        self.page.error = None;
        self.page.status.clear();
        let re = self.ask(
            project,
            "animations.update",
            params,
            Some((now, LONG_WAIT)),
            "",
        );
        self.page.making = Making::Asking {
            re,
            action: Action::Update,
        };
    }

    /// Delete: only the selected layer goes.
    pub fn delete(&mut self, project: Option<&str>, now: Instant) {
        let Some(project) = project else {
            return;
        };
        if !self.page.can_delete() {
            return;
        }
        let Some(file) = self.page.layer.as_ref().map(|layer| layer.file.clone()) else {
            return;
        };
        self.page.error = None;
        self.page.status.clear();
        let re = self.ask(
            project,
            "animations.delete",
            json!({ "file": file }),
            Some((now, LONG_WAIT)),
            "",
        );
        self.page.making = Making::Asking {
            re,
            action: Action::Delete,
        };
    }

    /// Try again: the catalog is asked afresh when it never came; a
    /// picked block's settings and preview too.
    pub fn try_again(&mut self, project: Option<&str>, now: Instant) {
        self.page.error = None;
        if !self.page.loaded {
            self.ask_catalog(project, now);
        }
        if let Some(name) = self.page.picked.clone() {
            if matches!(self.page.previews.get(&name), Some(Preview::Failed)) {
                self.page.previews.remove(&name);
            }
            self.ask_effect(&name, project, now);
            self.ask_preview(&name, project, now);
        }
    }

    /// The timeline's selection as last seen: one animation layer, or not.
    /// A new layer is asked for; none clears the band. True when the page
    /// changed.
    pub fn selection(&mut self, ctx: &Ctx, project: Option<&str>, now: Instant) -> bool {
        let file = ctx.selected.as_ref().map(|(file, _, _)| file.clone());
        if file == self.page.selected {
            // The same layer, perhaps dragged: its place follows.
            if let (Some(layer), Some((_, start, duration))) = (&mut self.page.layer, &ctx.selected)
                && ((layer.start - start).abs() > 1e-6 || (layer.duration - duration).abs() > 1e-6)
            {
                let moved_start = (self.page.start - layer.start).abs() < 0.005;
                let moved_length = (self.page.length - layer.duration).abs() < 0.005;
                layer.start = *start;
                layer.duration = *duration;
                if moved_start {
                    self.page.start = *start;
                }
                if moved_length {
                    self.page.length = *duration;
                }
                return true;
            }
            return false;
        }
        self.page.selected = file.clone();
        self.page.layer = None;
        self.waiting
            .retain(|waiting| waiting.kind != "animations.layer");
        if let (Some(file), Some(project)) = (file, project) {
            self.ask(
                project,
                "animations.layer",
                json!({ "file": file }),
                Some((now, ANSWER_WAIT)),
                &file,
            );
        }
        true
    }

    /// The clock moved: an ask past its time gives up. True when the page
    /// changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let (late, kept): (Vec<Waiting>, Vec<Waiting>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|waiting| waiting.until.is_some_and(|until| until <= now));
        self.waiting = kept;
        if late.is_empty() {
            return false;
        }
        for waiting in &late {
            log::warn!(
                "kitty animations: ask {} ({}) had no answer in time",
                waiting.re,
                waiting.kind
            );
            self.gave_up(waiting);
        }
        self.page.error = Some((crate::i18n::t("kitty.anim.noAnswer"), true));
        true
    }

    fn gave_up(&mut self, waiting: &Waiting) {
        match waiting.kind {
            "animations.add" | "animations.update" | "animations.delete" => {
                if self.making_re() == Some(waiting.re) {
                    self.page.making = Making::Idle;
                }
            }
            "animations.preview" => {
                self.page.previews.remove(&waiting.about);
            }
            _ => {}
        }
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
    /// project. True when the page changed.
    pub fn answer(
        &mut self,
        message: Message,
        ctx: &Ctx,
        project: Option<&str>,
        now: Instant,
    ) -> bool {
        match message {
            Message::Offer { available, ready } => {
                let before = (self.page.offered, self.page.ready.clone());
                self.page.offered = available;
                if let Some(ready) = ready {
                    self.page.ready = ready;
                } else if available {
                    self.page.ready = (true, String::new());
                }
                if available && self.page.shown && !self.page.loaded {
                    self.ask_catalog(project, now);
                }
                return before != (self.page.offered, self.page.ready.clone());
            }
            Message::Catalog { re, blocks } => {
                if self.take(re).is_none() {
                    return false;
                }
                self.page.blocks = blocks;
                self.page.loaded = true;
                if self
                    .page
                    .picked
                    .as_deref()
                    .is_some_and(|name| self.page.block(name).is_none())
                {
                    self.page.picked = None;
                }
            }
            Message::Preview {
                re,
                name,
                poster,
                frames,
                error,
            } => {
                let Some(waiting) = self.take(re) else {
                    return false;
                };
                let name = if waiting.about.is_empty() {
                    name
                } else {
                    waiting.about
                };
                let root = self.page.root.clone().unwrap_or_default();
                let keep = |path: &String| inside(&root, path);
                let preview = if error.is_some() {
                    Preview::Failed
                } else {
                    let poster = if keep(&poster) { poster } else { String::new() };
                    let frames: Vec<String> =
                        frames.into_iter().filter(|path| keep(path)).collect();
                    if poster.is_empty() && frames.is_empty() {
                        Preview::Missing
                    } else {
                        Preview::Shown { poster, frames }
                    }
                };
                self.page.previews.insert(name, preview);
            }
            Message::Effect { re, name, effect } => {
                let Some(waiting) = self.take(re) else {
                    return false;
                };
                let name = if waiting.about.is_empty() {
                    name
                } else {
                    waiting.about
                };
                let fresh = self.page.picked.as_deref() == Some(name.as_str())
                    && !self.page.effects.contains_key(&name);
                self.page.effects.insert(name, effect);
                if fresh {
                    self.page.fill_defaults();
                    if !self.page.editing() {
                        if self.page.effect().is_some_and(|effect| effect.whole) {
                            self.page.until_end = true;
                        }
                        self.page.length = if self.page.until_end {
                            ctx.room(self.page.start)
                        } else {
                            self.page.own_length(ctx, self.page.start)
                        };
                    }
                }
            }
            Message::Layer {
                re,
                layer,
                variables,
            } => {
                let Some(waiting) = self.take(re) else {
                    return false;
                };
                if self
                    .page
                    .selected
                    .as_deref()
                    .is_none_or(|file| !same_file(file, &waiting.about))
                {
                    return false;
                }
                let mut layer = layer;
                // The place as the editor has it now.
                if let Some((_, start, duration)) = &ctx.selected {
                    layer.start = *start;
                    layer.duration = *duration;
                }
                if let Some(variables) = variables
                    && layer.editable
                    && !variables.is_empty()
                    && !self.page.effects.contains_key(&layer.effect)
                {
                    let block = self.page.block(&layer.effect);
                    let effect = Effect {
                        variables,
                        duration: block.and_then(|block| block.duration),
                        whole: block.is_some_and(|block| block.whole),
                    };
                    self.page.effects.insert(layer.effect.clone(), effect);
                }
                if layer.editable {
                    let name = layer.effect.clone();
                    if let Some(block) = self.page.block(&name) {
                        let group = block.group as usize;
                        if self.page.search.is_empty() {
                            self.page.group = group;
                        }
                    }
                    self.page.picked = Some(name.clone());
                    self.page.values = layer.values.clone();
                    self.page.start = layer.start;
                    self.page.length = layer.duration;
                    self.page.until_end = false;
                    self.page.status.clear();
                    self.page.layer = Some(layer);
                    self.page.fill_defaults();
                    self.ask_effect(&name, project, now);
                    self.ask_preview(&name, project, now);
                } else {
                    self.page.layer = Some(layer);
                }
                self.page.jump += 1;
            }
            Message::Accepted { re } => {
                if self.take(re).is_none() {
                    return false;
                }
                if let Making::Asking { re: asked, action } = self.page.making
                    && asked == re
                {
                    self.page.making = Making::Working {
                        re,
                        action,
                        stage: Stage::Ready,
                        fraction: None,
                        eta: None,
                    };
                }
            }
            Message::Progress {
                re,
                stage,
                fraction,
                eta,
            } => {
                let Some(current) = self.making_re() else {
                    return false;
                };
                if re.is_some_and(|re| re != current) {
                    return false;
                }
                self.take(current);
                let action = self.making_action().unwrap_or(Action::Add);
                self.page.making = Making::Working {
                    re: current,
                    action,
                    stage: Stage::of(&stage),
                    fraction,
                    eta,
                };
            }
            Message::Done {
                re,
                action,
                file,
                name,
                start,
            } => {
                if self.making_re() != Some(re) {
                    return false;
                }
                self.take(re);
                let action = action.or(self.making_action()).unwrap_or(Action::Add);
                self.page.making = Making::Idle;
                self.page.error = None;
                let title = self
                    .page
                    .block(&name)
                    .or_else(|| self.page.picked_block())
                    .map(|block| block.title.clone())
                    .or_else(|| self.page.layer.as_ref().map(|layer| layer.title.clone()))
                    .unwrap_or(name);
                match action {
                    Action::Add => {
                        let at = format!("{:.2}", start.unwrap_or(self.page.start));
                        self.page.status = crate::i18n::tf("kitty.anim.added", &[&title, &at]);
                        if !file.is_empty() {
                            self.select = Some(file);
                        }
                    }
                    Action::Update => {
                        self.page.status = crate::i18n::tf("kitty.anim.updated", &[&title]);
                        if !file.is_empty() {
                            self.select = Some(file);
                        }
                    }
                    Action::Delete => {
                        self.page.status = crate::i18n::tf("kitty.anim.deleted", &[&title]);
                        self.page.layer = None;
                        self.page.selected = None;
                    }
                }
            }
            Message::Failed { re, text } => {
                let text = if text.trim().is_empty() {
                    crate::i18n::t("kitty.anim.failed")
                } else {
                    text
                };
                match re {
                    Some(re) => {
                        let current = self.making_re() == Some(re);
                        let Some(waiting) = self.take(re).or_else(|| {
                            current.then(|| Waiting {
                                re,
                                kind: "animations.add",
                                until: None,
                                about: String::new(),
                            })
                        }) else {
                            return false;
                        };
                        if current {
                            self.page.making = Making::Idle;
                        }
                        if waiting.kind == "animations.preview" {
                            self.page.previews.insert(waiting.about, Preview::Failed);
                            return true;
                        }
                        let retry =
                            matches!(waiting.kind, "animations.catalog" | "animations.effect");
                        self.page.error = Some((text, retry));
                    }
                    None => {
                        if self.page.busy() {
                            if let Some(re) = self.making_re() {
                                self.take(re);
                            }
                            self.page.making = Making::Idle;
                        }
                        self.page.error = Some((text, false));
                    }
                }
            }
        }
        true
    }

    /// The editor opened another project: the page is offered no more
    /// until the host says so, and starts afresh. The catalog is kept
    /// only if it came for this process's projects alike: it is the same
    /// catalog, but asked again to be sure of the new project's offer.
    pub fn switched(&mut self, project: Option<&str>) {
        let jump = self.page.jump;
        self.page = Page {
            jump,
            root: project.and_then(data_root),
            ..Page::default()
        };
        self.waiting.clear();
        self.select = None;
    }

    /// The project folder images may come from.
    pub fn set_root(&mut self, project: Option<&str>) {
        if self.page.root.is_none() {
            self.page.root = project.and_then(data_root);
        }
    }
}

fn anim() -> MutexGuard<'static, Anim> {
    static ANIM: OnceLock<Mutex<Anim>> = OnceLock::new();
    ANIM.get_or_init(|| Mutex::new(Anim::shared()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A `host.animations` call against `anim`: checked, matched to the open
/// project, and applied. Answers `{}`, or the refusal. The bool says whether
/// the page changed.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn receive(
    anim: &mut Anim,
    params: &Value,
    is_open: impl Fn(&str) -> bool,
    ctx: &Ctx,
    project: Option<&str>,
    now: Instant,
) -> Result<(Value, bool), String> {
    let (folder, message) = parse(params)?;
    if !is_open(&folder) {
        return Err("not the open project".to_owned());
    }
    anim.set_root(project.or(Some(folder.as_str())));
    let changed = anim.answer(message, ctx, project, now);
    Ok((json!({}), changed))
}

/// The residual key of an animation layer: the file it was made from.
const ANIMATION_KEY: &str = "kittyAnimation";

/// The animation file `item` is the layer of, when it is one.
fn animation_of(item: &concat_doc::model::Item) -> Option<String> {
    concat_doc::kitty::get_str(&item.residual, ANIMATION_KEY)
}

/// The timeline as the page needs it, from the studio.
#[cfg_attr(not(windows), allow(dead_code))]
fn ctx_of(studio: &crate::studio::Studio) -> Ctx {
    use crate::doc_view;
    let doc = studio.doc();
    let showing = doc_view::showing(doc);
    let items: Vec<_> = showing
        .map(|sequence| doc_view::items_of(doc, sequence))
        .unwrap_or_default();
    let selected = match studio.selection.as_slice() {
        [id] => doc_view::item_by(doc, id).and_then(|item| {
            animation_of(item).map(|file| (file, doc_view::start_s(item), doc_view::len_s(item)))
        }),
        _ => None,
    };
    // The program ends where the last piece that is not an animation
    // layer does.
    let end = items
        .iter()
        .filter(|(_, item)| animation_of(item).is_none())
        .map(|(_, item)| doc_view::end_s(item))
        .reduce(f64::max);
    let rate = f64::from(studio.frame_rate());
    Ctx {
        playhead: f64::from(studio.playhead).max(0.0),
        end,
        frame: if rate > 0.0 { 1.0 / rate } else { 1.0 / 30.0 },
        selected,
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

/// Selects the clip that is the layer `file`, when it is on the timeline.
#[cfg_attr(not(windows), allow(dead_code))]
fn select_layer(file: &str) {
    crate::host::Shell::with(|shell, app| {
        let id = {
            let Ok(studio) = shell.studio.try_borrow() else {
                return;
            };
            let doc = studio.doc();
            crate::doc_view::showing(doc)
                .map(|sequence| crate::doc_view::items_of(doc, sequence))
                .unwrap_or_default()
                .into_iter()
                .find(|(_, item)| animation_of(item).is_some_and(|held| same_file(&held, file)))
                .map(|(id, _)| id.to_string())
        };
        if let Some(id) = id
            && let Ok(mut studio) = shell.studio.try_borrow_mut()
        {
            studio.selection = vec![id];
            drop(studio);
            shell.studio.borrow().publish(&app, &shell.models);
        }
    });
}

/// `host.animations`, on the API's thread. The timeline is read on the
/// event loop's thread, so the message is applied there.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn host_message(params: &Value) -> Result<Value, String> {
    // Checked here, so a refusal is the call's answer.
    let (folder, _) = parse(params)?;
    if !crate::embed::is_open_folder(&folder) {
        return Err("not the open project".to_owned());
    }
    let params = params.clone();
    let _ = slint::invoke_from_event_loop(move || {
        let project = crate::embed::open_folder();
        let ctx = ctx_now();
        let (changed, select) = {
            let mut anim = anim();
            let changed = receive(
                &mut anim,
                &params,
                crate::embed::is_open_folder,
                &ctx,
                project.as_deref(),
                Instant::now(),
            )
            .map(|(_, changed)| changed)
            .unwrap_or(false);
            (changed, anim.take_select())
        };
        if let Some(file) = select {
            select_layer(&file);
        }
        if changed {
            crate::host::Shell::with(|_, app| push(&app));
        }
    });
    Ok(json!({}))
}

/// The editor opened another project (embed.rs).
pub(crate) fn project_switched() {
    let project = crate::embed::open_folder();
    anim().switched(project.as_deref());
    let _ = slint::invoke_from_event_loop(|| {
        crate::host::Shell::with(|_, app| push(&app));
    });
}

thread_local! {
    /// Pictures already read from disk, by path: the list is drawn again on
    /// every progress message.
    static IMAGES: std::cell::RefCell<HashMap<String, slint::Image>> =
        std::cell::RefCell::new(HashMap::new());
    /// The clock of the page's waits and of the selection watch.
    static TICK: slint::Timer = slint::Timer::default();
}

fn image(path: &str) -> Option<slint::Image> {
    if path.is_empty() {
        return None;
    }
    IMAGES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(image) = cache.get(path) {
            return Some(image.clone());
        }
        let image = slint::Image::load_from_path(std::path::Path::new(path)).ok()?;
        if cache.len() > 400 {
            cache.clear();
        }
        cache.insert(path.to_owned(), image.clone());
        Some(image)
    })
}

fn strings(list: Vec<String>) -> slint::ModelRc<slint::SharedString> {
    slint::ModelRc::new(slint::VecModel::from(
        list.into_iter()
            .map(slint::SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa` as a colour; grey otherwise.
pub(crate) fn colour_of(text: &str) -> (u8, u8, u8) {
    let hex = text.trim().trim_start_matches('#');
    let digits: String = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => hex[..6].to_owned(),
        _ => return (128, 128, 128),
    };
    let byte = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).unwrap_or(128);
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return (128, 128, 128);
    }
    (byte(0), byte(2), byte(4))
}

/// "About 12 s left" or "About 3 min left".
pub(crate) fn eta_words(eta: Option<f64>) -> String {
    match eta {
        None => String::new(),
        Some(left) if left < 60.0 => {
            let seconds = left.ceil().max(1.0) as u64;
            crate::i18n::tf("kitty.anim.secondsLeft", &[&seconds])
        }
        Some(left) => {
            let minutes = (left / 60.0).ceil() as u64;
            crate::i18n::tf("kitty.anim.minutesLeft", &[&minutes])
        }
    }
}

/// The page as the window draws it.
pub(crate) fn data(page: &Page) -> crate::ui::KittyAnimData {
    use crate::ui::{KittyAnimData, KittyAnimField, KittyAnimGroup, KittyAnimRow};
    let groups: Vec<KittyAnimGroup> = GROUPS
        .iter()
        .map(|group| KittyAnimGroup {
            label: group.label().into(),
            count: page.count(*group) as i32,
            off: *group == Group::Off,
        })
        .collect();
    let searching = !page.search.trim().is_empty();
    let rows: Vec<KittyAnimRow> = page
        .rows()
        .into_iter()
        .map(|block| {
            let poster = image(&block.poster);
            let group = block.group.label();
            let length = if block.whole {
                crate::i18n::t("kitty.anim.wholeClip")
            } else {
                block
                    .duration
                    .map(|length| crate::i18n::tf("kitty.anim.seconds", &[&format!("{length:.1}")]))
                    .unwrap_or_default()
            };
            let mut tip = block.description.clone();
            if !length.is_empty() {
                if !tip.is_empty() {
                    tip.push('\n');
                }
                tip.push_str(&length);
            }
            if !block.addable && !block.reason.is_empty() {
                if !tip.is_empty() {
                    tip.push('\n');
                }
                tip.push_str(&block.reason);
            }
            let label = if block.addable {
                format!("{}, {}", block.title, group)
            } else {
                crate::i18n::tf("kitty.anim.rowOff", &[&block.title, &group, &block.reason])
            };
            KittyAnimRow {
                name: block.name.as_str().into(),
                title: block.title.as_str().into(),
                group: if searching {
                    group.into()
                } else {
                    Default::default()
                },
                tip: tip.into(),
                addable: block.addable,
                text: block.text,
                has_poster: poster.is_some(),
                poster: poster.unwrap_or_default(),
                letter: block
                    .title
                    .chars()
                    .find(|c| c.is_alphanumeric())
                    .map(|c| c.to_uppercase().collect::<String>())
                    .unwrap_or_default()
                    .into(),
                picked: page.picked.as_deref() == Some(block.name.as_str()),
                label: label.into(),
            }
        })
        .collect();
    let picked = page.picked_block();
    let (preview_state, poster, frames) = match page
        .picked
        .as_deref()
        .and_then(|name| page.previews.get(name))
    {
        None => (0, None, Vec::new()),
        Some(Preview::Asking) => (1, None, Vec::new()),
        Some(Preview::Shown { poster, frames }) => {
            let frames: Vec<slint::Image> = frames.iter().filter_map(|path| image(path)).collect();
            let poster = image(poster);
            if frames.is_empty() && poster.is_none() {
                (3, None, Vec::new())
            } else {
                (2, poster, frames)
            }
        }
        Some(Preview::Missing) => (3, None, Vec::new()),
        Some(Preview::Failed) => (4, None, Vec::new()),
    };
    let fields: Vec<KittyAnimField> = page
        .effect()
        .map(|effect| {
            effect
                .variables
                .iter()
                .map(|var| {
                    let value = page.values.get(&var.id).unwrap_or(&var.default);
                    let text = match value {
                        Value::String(text) => text.clone(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    let number = value.as_f64().unwrap_or(0.0);
                    let minimum = var.min.unwrap_or(0.0_f64.min(number));
                    let maximum = var
                        .max
                        .unwrap_or_else(|| (number.abs() * 4.0).max(minimum + 100.0));
                    let (r, g, b) = colour_of(&text);
                    let option = var
                        .options
                        .iter()
                        .position(|(option, _)| same_value(Some(option), value))
                        .map(|at| at as i32)
                        .unwrap_or(-1);
                    KittyAnimField {
                        id: var.id.as_str().into(),
                        kind: var.kind as i32,
                        label: var.label.as_str().into(),
                        tip: var.description.as_str().into(),
                        text: text.as_str().into(),
                        max_length: var.max_len as i32,
                        colour: slint::Color::from_rgb_u8(r, g, b),
                        number: number as f32,
                        minimum: minimum as f32,
                        maximum: maximum as f32,
                        step: (((maximum - minimum) / 100.0).max(0.01)) as f32,
                        options: strings(
                            var.options.iter().map(|(_, label)| label.clone()).collect(),
                        ),
                        option,
                        on: value.as_bool().unwrap_or(false),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let (busy_words, fraction, eta) = match &page.making {
        Making::Idle => (String::new(), -1.0, String::new()),
        Making::Asking { action, .. } => (
            match action {
                Action::Delete => crate::i18n::t("kitty.anim.deleting"),
                _ => crate::i18n::t("kitty.anim.asking"),
            },
            -1.0,
            String::new(),
        ),
        Making::Working {
            action,
            stage,
            fraction,
            eta,
            ..
        } => (
            match action {
                Action::Delete => crate::i18n::t("kitty.anim.deleting"),
                _ => stage.words(),
            },
            fraction.unwrap_or(-1.0),
            eta_words(*eta),
        ),
    };
    let (error, retry) = page.error.clone().unwrap_or_default();
    let add_tip = match page.add_block() {
        Ok(()) => String::new(),
        Err(why) => why,
    };
    let layer = page.layer.as_ref();
    KittyAnimData {
        loading: !page.loaded,
        ready: page.ready.0,
        ready_text: page.ready.1.as_str().into(),
        groups: slint::ModelRc::new(slint::VecModel::from(groups)),
        group: page.group as i32,
        search: page.search.as_str().into(),
        no_match: page.loaded && rows.is_empty(),
        searching,
        rows: slint::ModelRc::new(slint::VecModel::from(rows)),
        picked: picked.is_some(),
        picked_title: picked
            .map(|block| block.title.clone())
            .unwrap_or_default()
            .into(),
        picked_description: picked
            .map(|block| block.description.clone())
            .unwrap_or_default()
            .into(),
        picked_reason: picked
            .filter(|block| !block.addable)
            .map(|block| block.reason.clone())
            .unwrap_or_default()
            .into(),
        preview_state,
        has_poster: poster.is_some(),
        poster: poster.unwrap_or_default(),
        frames: slint::ModelRc::new(slint::VecModel::from(frames)),
        playing: page.playing,
        fields_loading: picked.is_some() && page.effect().is_none(),
        fields: slint::ModelRc::new(slint::VecModel::from(fields)),
        has_picture: page.effect().is_some_and(|effect| {
            effect
                .variables
                .iter()
                .any(|var| var.kind == VarKind::Picture)
        }),
        start: format!("{:.2}", page.start).into(),
        length: format!("{:.2}", page.length).into(),
        until_end: page.until_end,
        layer: layer.is_some(),
        layer_title: layer
            .map(|layer| {
                if layer.title.is_empty() {
                    page.block(&layer.effect)
                        .map(|block| block.title.clone())
                        .unwrap_or_else(|| layer.file.clone())
                } else {
                    layer.title.clone()
                }
            })
            .unwrap_or_default()
            .into(),
        layer_editable: layer.is_some_and(|layer| layer.editable),
        editing: page.editing(),
        busy: page.busy(),
        stage: busy_words.into(),
        eta: eta.into(),
        fraction,
        status: page.status.as_str().into(),
        error: error.into(),
        retry,
        can_add: page.can_add(),
        add_tip: add_tip.into(),
        can_update: page.can_update(),
        can_delete: page.can_delete(),
    }
}

thread_local! {
    /// The settings model the window shows (Editor.kitty-anim-fields).
    static FIELDS: std::rc::Rc<slint::VecModel<crate::ui::KittyAnimField>> =
        std::rc::Rc::new(slint::VecModel::default());
}

/// Brings `model` to `fresh`: the same fields (ids and kinds, in order)
/// change only the rows that differ, in place; anything else replaces them.
pub(crate) fn sync_fields(
    model: &slint::VecModel<crate::ui::KittyAnimField>,
    fresh: Vec<crate::ui::KittyAnimField>,
) {
    use slint::Model;
    let same = model.row_count() == fresh.len()
        && fresh.iter().enumerate().all(|(row, field)| {
            model
                .row_data(row)
                .is_some_and(|old| old.id == field.id && old.kind == field.kind)
        });
    if !same {
        model.set_vec(fresh);
        return;
    }
    for (row, field) in fresh.into_iter().enumerate() {
        if model.row_data(row).as_ref() != Some(&field) {
            model.set_row_data(row, field);
        }
    }
}

/// Puts the page on the window. On the event loop's thread; the state is
/// read and let go before the window is touched.
pub(crate) fn push(app: &crate::ui::App) {
    use slint::ComponentHandle;
    let (offered, page, jump) = {
        let anim = anim();
        (anim.page.offered, data(&anim.page), anim.page.jump)
    };
    let editor = app.global::<crate::ui::Editor>();
    editor.set_kitty_anim_offered(offered);
    // The settings go to their own model, changed row by row: a new model
    // (or a new KittyAnimData read by the repeater) rebuilds every Field, and
    // the one being typed in loses its focus after one key.
    FIELDS.with(|model| {
        use slint::Model;
        let fresh: Vec<crate::ui::KittyAnimField> = page.fields.iter().collect();
        sync_fields(model, fresh);
        if editor.get_kitty_anim_fields().row_count() != model.row_count() {
            // Not this model yet (the first push): hand it over once.
            editor.set_kitty_anim_fields(slint::ModelRc::from(model.clone()));
        }
    });
    editor.set_kitty_anim(page);
    if editor.get_kitty_anim_jump_token() != jump {
        editor.set_kitty_anim_jump_token(jump);
    }
}

/// Runs one of the page's events against the process's state, then puts
/// the page on the window.
fn event(
    app: &slint::Weak<crate::ui::App>,
    body: impl FnOnce(&mut Anim, &Ctx, Option<&str>, Instant),
) {
    let project = crate::embed::open_folder();
    let ctx = ctx_now();
    {
        let mut anim = anim();
        anim.set_root(project.as_deref());
        body(&mut anim, &ctx, project.as_deref(), Instant::now());
    }
    if let Some(app) = app.upgrade() {
        push(&app);
    }
}

/// Connects the page's callbacks, and while embedded starts the clock that
/// gives up on unanswered asks and watches the timeline's selection.
pub(crate) fn wire(app: &crate::ui::App) {
    use slint::ComponentHandle;
    let editor = app.global::<crate::ui::Editor>();
    let weak = app.as_weak();
    editor.on_kitty_anim_shown({
        let weak = weak.clone();
        move |shown| {
            event(&weak, |anim, ctx, project, now| {
                anim.shown(shown, project, now);
                if shown {
                    anim.selection(ctx, project, now);
                }
            })
        }
    });
    editor.on_kitty_anim_group({
        let weak = weak.clone();
        move |index| event(&weak, |anim, _, _, _| anim.group(index))
    });
    editor.on_kitty_anim_search({
        let weak = weak.clone();
        move |text| event(&weak, |anim, _, _, _| anim.search(&text))
    });
    editor.on_kitty_anim_pick({
        let weak = weak.clone();
        move |name| {
            event(&weak, |anim, ctx, project, now| {
                anim.pick(&name, ctx, project, now)
            })
        }
    });
    editor.on_kitty_anim_step({
        let weak = weak.clone();
        move |by| {
            event(&weak, |anim, ctx, project, now| {
                anim.step(by, ctx, project, now)
            })
        }
    });
    editor.on_kitty_anim_text({
        let weak = weak.clone();
        move |id, text| event(&weak, |anim, _, _, _| anim.set_text(&id, &text))
    });
    editor.on_kitty_anim_colour({
        let weak = weak.clone();
        move |id, colour| {
            let hex = format!(
                "#{:02x}{:02x}{:02x}",
                colour.red(),
                colour.green(),
                colour.blue()
            );
            event(&weak, |anim, _, _, _| anim.set_colour(&id, &hex))
        }
    });
    editor.on_kitty_anim_number({
        let weak = weak.clone();
        move |id, text| {
            if let Ok(number) = text.trim().replace(',', ".").parse::<f64>() {
                event(&weak, |anim, _, _, _| anim.set_number(&id, number));
            }
        }
    });
    editor.on_kitty_anim_choice({
        let weak = weak.clone();
        move |id, index| event(&weak, |anim, _, _, _| anim.set_choice(&id, index))
    });
    editor.on_kitty_anim_switch({
        let weak = weak.clone();
        move |id, on| event(&weak, |anim, _, _, _| anim.set_switch(&id, on))
    });
    editor.on_kitty_anim_reset({
        let weak = weak.clone();
        move || event(&weak, |anim, _, _, _| anim.reset())
    });
    editor.on_kitty_anim_start({
        let weak = weak.clone();
        move |text| {
            if let Ok(start) = text.trim().replace(',', ".").parse::<f64>() {
                event(&weak, |anim, ctx, _, _| anim.set_start(start, ctx));
            }
        }
    });
    editor.on_kitty_anim_use_playhead({
        let weak = weak.clone();
        move || event(&weak, |anim, ctx, _, _| anim.use_playhead(ctx))
    });
    editor.on_kitty_anim_length({
        let weak = weak.clone();
        move |text| {
            if let Ok(length) = text.trim().replace(',', ".").parse::<f64>() {
                event(&weak, |anim, ctx, _, _| anim.set_length(length, ctx));
            }
        }
    });
    editor.on_kitty_anim_until_end({
        let weak = weak.clone();
        move |on| event(&weak, |anim, ctx, _, _| anim.set_until_end(on, ctx))
    });
    editor.on_kitty_anim_play({
        let weak = weak.clone();
        move |on| event(&weak, |anim, _, _, _| anim.play(on))
    });
    editor.on_kitty_anim_add({
        let weak = weak.clone();
        move || event(&weak, |anim, _, project, now| anim.add(project, now))
    });
    editor.on_kitty_anim_update({
        let weak = weak.clone();
        move || event(&weak, |anim, _, project, now| anim.update(project, now))
    });
    editor.on_kitty_anim_delete({
        let weak = weak.clone();
        move || event(&weak, |anim, _, project, now| anim.delete(project, now))
    });
    editor.on_kitty_anim_try_again({
        let weak = weak.clone();
        move || event(&weak, |anim, _, project, now| anim.try_again(project, now))
    });
    push(app);
    if crate::embed::active() {
        TICK.with(|timer| {
            timer.start(
                slint::TimerMode::Repeated,
                Duration::from_millis(250),
                move || {
                    let project = crate::embed::open_folder();
                    let changed = {
                        let mut anim = anim();
                        let mut changed = anim.tick(Instant::now());
                        // The selection is watched only while the page is
                        // up: then a click on a layer opens it here, and an
                        // undo that takes it away clears the band.
                        if anim.page.shown && anim.page.offered {
                            drop(anim);
                            let ctx = ctx_now();
                            let mut anim = self::anim();
                            changed |= anim.selection(&ctx, project.as_deref(), Instant::now());
                        }
                        changed
                    };
                    if changed && let Some(app) = weak.upgrade() {
                        push(&app);
                    }
                },
            );
        });
    }
}
