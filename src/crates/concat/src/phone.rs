// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors
//! Clips Kitty's Phone preview: TikTok's, Instagram Reels' or YouTube
//! Shorts' interface drawn over the monitor's stage, so a caption, a title
//! or a webcam is not placed under the app's buttons and words.
//!
//! What each app draws, and its safe zone, is Clips Kitty's: it writes
//! [`FILE`] in the editor's settings folder before it starts the editor
//! (its `ui/src/main/editorPlatforms.ts`, from the same data the app's own
//! preview and its caption placement use). This module reads that file;
//! it holds no second copy of the numbers. Without the file - a standalone
//! run that Clips Kitty never started - the picker is greyed and says why.
//!
//! The drawing is Slint's, on the stage only (`ui/workspace/phone-layer.slint`).
//! Nothing here reaches the engine, so no export and no saved frame has it.

use std::path::Path;

use concat_doc::model::ids::Residual;

use crate::doc_view::Kind;
use serde_json::{Map, Value};

use crate::i18n::{t, tf};
use crate::ui::{PhoneLookData, PhoneShapeData};

/// The file Clips Kitty places beside the editor's `settings.json`.
pub const FILE: &str = "clips-kitty-platforms.json";
/// Its `format`, and the one major `version` this build reads.
pub const FORMAT: &str = "clips-kitty-platforms";
pub const VERSION: u64 = 1;
/// The project key Clips Kitty sets on a clip's project: the app its
/// caption style was made for, the picker's first choice until one is
/// picked (see [`resolve`]).
pub const HINT: &str = "kittyPhonePreview";
/// The tag Clips Kitty's gaming sections carry (its kitty_editor/sections.py).
pub const ROLE: &str = "kittyRole";

/// The key that links a title to the captions' look.
pub const LOOK_LINK: &str = "kittyLookLink";

/// The monitor's output picker's names, `OUTPUTS` in studio.rs row for row,
/// for the greyed picker's reason.
const RATIO_NAMES: [&str; 8] = [
    "16:9", "16:9 4K", "9:16", "1:1", "4:5", "3:4", "4:3", "21:9",
];

/// An app's safe zone, in pixels of the file's canvas: how far its
/// interface reaches in from each edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Safe {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

/// The same, in fractions of the frame: `top` and `bottom` of its height,
/// `left` and `right` of its width, each measured from its own edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

/// One app the file describes.
#[derive(Clone, Debug)]
pub struct Platform {
    /// "tiktok", "reels", "shorts".
    pub id: String,
    /// Its name as the picker shows it: a product's name, not translated.
    pub label: String,
    pub safe: Safe,
    pub area: Area,
    /// The file's canvas, whose pixel is the warning's tolerance.
    pub canvas: (f64, f64),
    /// What it draws, ready for the stage.
    pub shapes: Vec<PhoneShapeData>,
}

/// The file, read and checked.
#[derive(Clone, Debug)]
pub struct Doc {
    /// The canvas the numbers are on: 1080 x 1920.
    pub canvas: (f64, f64),
    pub look: PhoneLookData,
    /// In the file's `order`.
    pub platforms: Vec<Platform>,
}

/// What the window holds: the file as last read, and the open project's
/// hint.
#[derive(Default)]
pub struct Phone {
    pub doc: Option<Doc>,
    pub hint: Option<String>,
}

impl Phone {
    /// Reads the file in the settings folder `config`.
    pub fn load(config: &Path) -> Self {
        Phone {
            doc: Doc::load(config),
            hint: None,
        }
    }

    /// Reads the file again - Clips Kitty may have written a newer one
    /// since the window started - and takes the opened project's hint.
    pub fn reload(&mut self, config: &Path, project: &Residual) {
        self.doc = Doc::load(config);
        self.hint = concat_doc::kitty::get_str(project, HINT);
    }

    /// The apps offered, by id, in the picker's order.
    pub fn offered(&self) -> Vec<String> {
        self.doc
            .as_ref()
            .map(|doc| doc.platforms.iter().map(|p| p.id.clone()).collect())
            .unwrap_or_default()
    }

    /// The app drawn over a frame of `frame`'s size, with the setting
    /// `picked`; None while nothing is.
    pub fn shown(&self, picked: Option<&str>, frame: (u32, u32)) -> Option<&Platform> {
        let doc = self.doc.as_ref()?;
        let index = resolve(
            &self.offered(),
            is_tall(frame),
            picked,
            self.hint.as_deref(),
        )?;
        doc.platforms.get(index)
    }
}

impl Doc {
    /// The file in `config`, or None: missing, unreadable, or not a version
    /// this build reads. Never an error a person sees; one log line.
    pub fn load(config: &Path) -> Option<Doc> {
        let path = config.join(FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                log::debug!("phone preview: no {FILE} (the editor was not started by Clips Kitty)");
                return None;
            }
            Err(error) => {
                log::info!(
                    "phone preview: {} did not read ({error}); the picker is off",
                    path.display()
                );
                return None;
            }
        };
        match Doc::parse(&text) {
            Ok(doc) => Some(doc),
            Err(why) => {
                log::info!(
                    "phone preview: {} is not used: {why}; the picker is off",
                    path.display()
                );
                None
            }
        }
    }

    /// The file's text, checked. A platform that does not hold together
    /// is dropped and the rest kept; a shape this build does not know is
    /// skipped. Fields it does not know are ignored.
    pub fn parse(text: &str) -> Result<Doc, String> {
        let root: Value =
            serde_json::from_str(text).map_err(|error| format!("not JSON ({error})"))?;
        let root = root.as_object().ok_or("not a JSON object")?;
        if root.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(format!("its format is not {FORMAT:?}"));
        }
        let version = root.get("version").and_then(Value::as_u64);
        if version != Some(VERSION) {
            return Err(format!("version {version:?} is not {VERSION}"));
        }
        let canvas = match root
            .get("canvas")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        {
            Some([w, h]) => match (w.as_f64(), h.as_f64()) {
                (Some(w), Some(h)) if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 => {
                    (w, h)
                }
                _ => return Err("its canvas is not two sizes".to_owned()),
            },
            _ => return Err("its canvas is not two sizes".to_owned()),
        };
        let empty = Map::new();
        let look = root
            .get("look")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let style = Style::read(look, canvas);
        let icons = root
            .get("icons")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let platforms_in = root
            .get("platforms")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let order: Vec<&str> = root
            .get("order")
            .and_then(Value::as_array)
            .map(|order| order.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut platforms: Vec<Platform> = Vec::new();
        for id in order {
            if platforms.iter().any(|held| held.id == id) {
                continue;
            }
            let Some(entry) = platforms_in.get(id).and_then(Value::as_object) else {
                log::info!("phone preview: {id} is in the order and not described; left out");
                continue;
            };
            match Platform::read(id, entry, icons, &style, canvas) {
                Ok(platform) => platforms.push(platform),
                Err(why) => log::info!("phone preview: {id} left out: {why}"),
            }
        }
        if platforms.is_empty() {
            return Err("it offers no app".to_owned());
        }
        Ok(Doc {
            canvas,
            look: style.look.clone(),
            platforms,
        })
    }
}

impl Platform {
    fn read(
        id: &str,
        entry: &Map<String, Value>,
        icons: &Map<String, Value>,
        style: &Style,
        canvas: (f64, f64),
    ) -> Result<Platform, String> {
        let safe = entry
            .get("safe")
            .and_then(Value::as_object)
            .ok_or("no safe zone")?;
        let edge = |key: &str| -> Result<f64, String> {
            match safe.get(key).and_then(Value::as_f64) {
                Some(value) if value.is_finite() && value >= 0.0 => Ok(value),
                _ => Err(format!("its safe zone's {key} is not a size")),
            }
        };
        let safe = Safe {
            top: edge("top")?,
            bottom: edge("bottom")?,
            left: edge("left")?,
            right: edge("right")?,
        };
        if safe.top + safe.bottom >= canvas.1 || safe.left + safe.right >= canvas.0 {
            return Err("its safe zone leaves nothing of the frame".to_owned());
        }
        let label = entry
            .get("label")
            .and_then(Value::as_str)
            .filter(|label| !label.trim().is_empty())
            .unwrap_or(id)
            .to_owned();
        let mut shapes = Vec::new();
        for shape in entry
            .get("shapes")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            if let Some(shape) = shape.as_object() {
                style.shape(shape, icons, &mut shapes);
            }
        }
        Ok(Platform {
            id: id.to_owned(),
            label,
            safe,
            canvas,
            area: Area {
                top: safe.top / canvas.1,
                bottom: safe.bottom / canvas.1,
                left: safe.left / canvas.0,
                right: safe.right / canvas.0,
            },
            shapes,
        })
    }
}

/// The look's numbers, read once, with the app's own as the fallback for
/// any the file leaves out.
struct Style {
    look: PhoneLookData,
    canvas: (f64, f64),
    ink: slint::Color,
    chip: slint::Color,
    pill_ink: slint::Color,
    label_size: f64,
    label_weight: i32,
    pill_text_size: f64,
    pill_text_weight: i32,
    pill_text_dy: f64,
    text_weight: i32,
    bold_weight: i32,
    ring_width: f64,
    square_border: f64,
    square_radius: f64,
}

fn number(map: &Map<String, Value>, key: &str) -> Option<f64> {
    map.get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

fn colour(map: &Map<String, Value>, key: &str, fallback: slint::Color) -> slint::Color {
    map.get(key)
        .and_then(Value::as_str)
        .and_then(hex)
        .unwrap_or(fallback)
}

/// "#rrggbb" as a colour.
fn hex(text: &str) -> Option<slint::Color> {
    let digits = text.trim().strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some(slint::Color::from_rgb_u8(part(0)?, part(2)?, part(4)?))
}

fn black(alpha: f64) -> slint::Color {
    slint::Color::from_argb_f32(alpha.clamp(0.0, 1.0) as f32, 0.0, 0.0, 0.0)
}

impl Style {
    fn read(look: &Map<String, Value>, canvas: (f64, f64)) -> Style {
        let (w, h) = canvas;
        let empty = Map::new();
        let part = |key: &str| look.get(key).and_then(Value::as_object).unwrap_or(&empty);
        let top = part("topScrim");
        let bottom = part("bottomScrim");
        let shadow = part("shadow");
        let ink = colour(look, "ink", slint::Color::from_rgb_u8(0xff, 0xff, 0xff));
        let top_y = number(top, "top").unwrap_or(0.0);
        let bottom_y = number(bottom, "top").unwrap_or(1450.0);
        Style {
            look: PhoneLookData {
                top_y: (top_y / h) as f32,
                top_h: (number(top, "height").unwrap_or(300.0) / h) as f32,
                top_from: black(number(top, "from").unwrap_or(0.35)),
                top_to: black(number(top, "to").unwrap_or(0.0)),
                bottom_y: (bottom_y / h) as f32,
                bottom_h: (number(bottom, "height").unwrap_or(h - bottom_y) / h) as f32,
                bottom_from: black(number(bottom, "from").unwrap_or(0.0)),
                bottom_to: black(number(bottom, "to").unwrap_or(0.45)),
                opacity: number(look, "opacity").unwrap_or(0.92).clamp(0.0, 1.0) as f32,
                edge: ink,
                shadow_dy: (number(shadow, "dy").unwrap_or(2.0) / h) as f32,
                shadow_opacity: number(shadow, "opacity").unwrap_or(0.55).clamp(0.0, 1.0) as f32,
                dim: number(look, "dim").unwrap_or(0.6).clamp(0.0, 1.0) as f32,
                icon_stroke: number(look, "iconStroke").unwrap_or(2.0).max(0.0) as f32,
            },
            canvas: (w, h),
            ink,
            chip: colour(look, "chip", slint::Color::from_rgb_u8(0x3a, 0x3a, 0x3a)),
            pill_ink: colour(look, "pillInk", slint::Color::from_rgb_u8(0x0f, 0x0f, 0x0f)),
            label_size: number(look, "labelSize").unwrap_or(26.0),
            label_weight: number(look, "labelWeight").unwrap_or(600.0) as i32,
            pill_text_size: number(look, "pillTextSize").unwrap_or(32.0),
            pill_text_weight: number(look, "pillTextWeight").unwrap_or(600.0) as i32,
            pill_text_dy: number(look, "pillTextDy").unwrap_or(11.0),
            text_weight: number(look, "textWeight").unwrap_or(400.0) as i32,
            bold_weight: number(look, "boldWeight").unwrap_or(700.0) as i32,
            ring_width: number(look, "ringWidth").unwrap_or(4.0),
            square_border: number(look, "squareBorder").unwrap_or(3.0),
            square_radius: number(look, "squareRadius").unwrap_or(12.0),
        }
    }

    /// Words whose baseline is at `y` on the canvas: a box from a little
    /// above the letters to a little below, as tall as a line of them.
    #[allow(clippy::too_many_arguments)]
    fn words(
        &self,
        x: f64,
        y: f64,
        size: f64,
        text: &str,
        weight: i32,
        dim: bool,
        centred: bool,
        ink: slint::Color,
    ) -> PhoneShapeData {
        let (w, h) = self.canvas;
        PhoneShapeData {
            kind: 1,
            x: (x / w) as f32,
            y: ((y - 0.8 * size) / h) as f32,
            w: 0.0,
            h: ((1.2 * size) / h) as f32,
            text: text.into(),
            size: (size / h) as f32,
            weight,
            dim,
            centred,
            ink,
            ..Default::default()
        }
    }

    /// One shape of the file's, as the stage draws it; an icon's label is
    /// a shape of its own after it, and so is the pill's word. A shape
    /// whose kind or icon this build does not know adds nothing.
    fn shape(
        &self,
        shape: &Map<String, Value>,
        icons: &Map<String, Value>,
        out: &mut Vec<PhoneShapeData>,
    ) {
        let (w, h) = self.canvas;
        let num = |key: &str| number(shape, key);
        let Some(kind) = shape.get("k").and_then(Value::as_str) else {
            return;
        };
        let (Some(x), Some(y)) = (num("x"), num("y")) else {
            return;
        };
        match kind {
            "icon" => {
                let (Some(name), Some(size)) =
                    (shape.get("icon").and_then(Value::as_str), num("s"))
                else {
                    return;
                };
                let Some(glyph) = icons.get(name).and_then(Value::as_object) else {
                    log::debug!("phone preview: no icon {name}; skipped");
                    return;
                };
                let Some(commands) = icon_commands(glyph) else {
                    return;
                };
                out.push(PhoneShapeData {
                    kind: 0,
                    x: ((x - size / 2.0) / w) as f32,
                    y: ((y - size / 2.0) / h) as f32,
                    w: (size / w) as f32,
                    h: (size / h) as f32,
                    commands: commands.into(),
                    stroke: glyph
                        .get("stroke")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    ink: self.ink,
                    ..Default::default()
                });
                if let (Some(label), Some(at)) =
                    (shape.get("label").and_then(Value::as_str), num("labelY"))
                {
                    out.push(self.words(
                        x,
                        at,
                        self.label_size,
                        label,
                        self.label_weight,
                        false,
                        true,
                        self.ink,
                    ));
                }
            }
            "text" => {
                let (Some(size), Some(text)) =
                    (num("size"), shape.get("text").and_then(Value::as_str))
                else {
                    return;
                };
                let flag = |key: &str| shape.get(key).and_then(Value::as_bool).unwrap_or(false);
                let weight = if flag("bold") {
                    self.bold_weight
                } else {
                    self.text_weight
                };
                let centred = shape.get("anchor").and_then(Value::as_str) == Some("middle");
                out.push(self.words(x, y, size, text, weight, flag("dim"), centred, self.ink));
            }
            "circle" => {
                let Some(r) = num("r") else {
                    return;
                };
                let ring = shape.get("ring").and_then(Value::as_bool).unwrap_or(false);
                out.push(PhoneShapeData {
                    kind: 2,
                    x: ((x - r) / w) as f32,
                    y: ((y - r) / h) as f32,
                    w: (2.0 * r / w) as f32,
                    h: (2.0 * r / h) as f32,
                    border: if ring {
                        (self.ring_width / w) as f32
                    } else {
                        0.0
                    },
                    radius: 0.5,
                    ink: self.chip,
                    ..Default::default()
                });
            }
            "square" => {
                let Some(size) = num("s").filter(|size| *size > 0.0) else {
                    return;
                };
                out.push(PhoneShapeData {
                    kind: 3,
                    x: ((x - size / 2.0) / w) as f32,
                    y: ((y - size / 2.0) / h) as f32,
                    w: (size / w) as f32,
                    h: (size / h) as f32,
                    border: (self.square_border / w) as f32,
                    radius: (self.square_radius / size) as f32,
                    ink: self.chip,
                    ..Default::default()
                });
            }
            "pill" => {
                let (Some(pw), Some(ph)) =
                    (num("w").filter(|v| *v > 0.0), num("h").filter(|v| *v > 0.0))
                else {
                    return;
                };
                out.push(PhoneShapeData {
                    kind: 4,
                    x: (x / w) as f32,
                    y: (y / h) as f32,
                    w: (pw / w) as f32,
                    h: (ph / h) as f32,
                    radius: (ph / 2.0 / pw) as f32,
                    ink: self.ink,
                    ..Default::default()
                });
                if let Some(text) = shape.get("text").and_then(Value::as_str) {
                    out.push(self.words(
                        x + pw / 2.0,
                        y + ph / 2.0 + self.pill_text_dy,
                        self.pill_text_size,
                        text,
                        self.pill_text_weight,
                        false,
                        true,
                        self.pill_ink,
                    ));
                }
            }
            _ => log::debug!("phone preview: no shape {kind:?}; skipped"),
        }
    }
}

/// An icon's drawing as one path on its 24-unit box: its paths, then its
/// circles as two arcs each, mirrored when the icon is (`flip`).
fn icon_commands(glyph: &Map<String, Value>) -> Option<String> {
    let mut parts: Vec<String> = glyph
        .get("d")
        .and_then(Value::as_array)
        .map(|paths| {
            paths
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    for circle in glyph
        .get("circles")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let numbers: Vec<f64> = circle
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        if let [cx, cy, r] = numbers[..] {
            parts.push(circle_path(cx, cy, r));
        }
    }
    if parts.is_empty() {
        return None;
    }
    let joined = parts.join(" ");
    if glyph.get("flip").and_then(Value::as_bool).unwrap_or(false) {
        mirror_path(&joined, 24.0)
    } else {
        Some(joined)
    }
}

/// A circle as path commands: two half-turns from its leftmost point.
pub fn circle_path(cx: f64, cy: f64, r: f64) -> String {
    format!(
        "M {} {} a {r} {r} 0 1 0 {} 0 a {r} {r} 0 1 0 {} 0 Z",
        cx - r,
        cy,
        2.0 * r,
        -2.0 * r
    )
}

/// How many numbers each path command takes.
fn arity(command: char) -> usize {
    match command {
        'M' | 'L' | 'T' => 2,
        'H' | 'V' => 1,
        'C' => 6,
        'S' | 'Q' => 4,
        'A' => 7,
        _ => 0,
    }
}

/// A number written short: to a millionth, with no trailing zeros.
fn short(value: f64) -> String {
    let rounded = (value * 1e6).round() / 1e6;
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    format!("{rounded}")
}

/// SVG path data mirrored left to right across a box `size` wide: every
/// x becomes `size - x` (a relative one changes sign), and an arc turns
/// the other way. None for data it cannot read.
pub fn mirror_path(data: &str, size: f64) -> Option<String> {
    let bytes = data.as_bytes();
    let mut at = 0;
    let mut out: Vec<String> = Vec::new();
    let mut command: Option<char> = None;
    let mut slot = 0usize;
    while at < bytes.len() {
        let byte = bytes[at];
        if byte.is_ascii_whitespace() || byte == b',' {
            at += 1;
            continue;
        }
        if byte.is_ascii_alphabetic() && byte != b'e' && byte != b'E' {
            let letter = byte as char;
            if !letter.eq_ignore_ascii_case(&'Z') && arity(letter.to_ascii_uppercase()) == 0 {
                return None;
            }
            command = Some(letter);
            slot = 0;
            out.push(letter.to_string());
            at += 1;
            continue;
        }
        let letter = command?;
        let upper = letter.to_ascii_uppercase();
        let count = arity(upper);
        if count == 0 {
            return None;
        }
        let place = slot % count;
        let value = if upper == 'A' && (place == 3 || place == 4) {
            // A flag is one digit, and may run straight into the next.
            let flag = match byte {
                b'0' => 0.0,
                b'1' => 1.0,
                _ => return None,
            };
            at += 1;
            flag
        } else {
            let start = at;
            if bytes[at] == b'+' || bytes[at] == b'-' {
                at += 1;
            }
            let mut digits = false;
            let mut dot = false;
            while at < bytes.len() {
                match bytes[at] {
                    b'0'..=b'9' => {
                        digits = true;
                        at += 1;
                    }
                    b'.' if !dot => {
                        dot = true;
                        at += 1;
                    }
                    _ => break,
                }
            }
            if !digits {
                return None;
            }
            if at < bytes.len() && (bytes[at] == b'e' || bytes[at] == b'E') {
                let mark = at;
                at += 1;
                if at < bytes.len() && (bytes[at] == b'+' || bytes[at] == b'-') {
                    at += 1;
                }
                if at < bytes.len() && bytes[at].is_ascii_digit() {
                    while at < bytes.len() && bytes[at].is_ascii_digit() {
                        at += 1;
                    }
                } else {
                    at = mark;
                }
            }
            data[start..at].parse::<f64>().ok()?
        };
        let relative = letter.is_ascii_lowercase();
        let across = |value: f64| if relative { -value } else { size - value };
        let mirrored = match (upper, place) {
            ('M' | 'L' | 'T' | 'H', 0) => across(value),
            ('C', 0 | 2 | 4) | ('S' | 'Q', 0 | 2) => across(value),
            ('A', 2) => -value,
            ('A', 4) => 1.0 - value,
            ('A', 5) => across(value),
            _ => value,
        };
        out.push(short(mirrored));
        slot += 1;
    }
    Some(out.join(" "))
}

/// Whether the output is a 9:16 frame: 1080 x 1920 and 720 x 1280 are,
/// 1080 x 1350 and the wide ones are not.
pub fn is_tall(frame: (u32, u32)) -> bool {
    let (w, h) = frame;
    h > 0 && (f64::from(w) / f64::from(h) - 9.0 / 16.0).abs() <= 0.005
}

/// Which of the `offered` apps is drawn, by index; None for none.
///
/// Nothing while there is no data or the output is not 9:16. Otherwise the
/// app picked in the tray (`picked`, the editor's own setting) whatever the
/// project says; "off" or an app no longer offered is none. Until one has
/// ever been picked, the project's `hint` - the app its captions were
/// styled for - when it is offered.
pub fn resolve(
    offered: &[String],
    tall: bool,
    picked: Option<&str>,
    hint: Option<&str>,
) -> Option<usize> {
    if offered.is_empty() || !tall {
        return None;
    }
    let find = |id: &str| offered.iter().position(|held| held == id);
    match picked {
        Some(id) => find(id),
        None => hint.and_then(find),
    }
}

/// What a picture on the stage is, for the warning; None for what is
/// never warned about (the gameplay, a background, pictures and shapes
/// with no part in Clips Kitty's layout).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Caption,
    Title,
    Webcam,
    Webcam2,
    GameUi,
}

impl Item {
    /// What `clip` is, by what is on it: a title linked to the captions'
    /// look is a caption and any other title a title; a gaming section by
    /// its role.
    pub fn of(kind: Kind, residual: &Residual) -> Option<Item> {
        let extra: Map<String, Value> = [ROLE, LOOK_LINK]
            .into_iter()
            .filter_map(|key| {
                concat_doc::kitty::get_str(residual, key)
                    .map(|value| (key.to_owned(), Value::String(value)))
            })
            .collect();
        Item::from_parts(kind, &extra)
    }

    pub fn from_parts(kind: Kind, extra: &Map<String, Value>) -> Option<Item> {
        if kind == Kind::Text {
            let caption = extra.get(LOOK_LINK).and_then(Value::as_str) == Some("captions");
            return Some(if caption { Item::Caption } else { Item::Title });
        }
        if !kind.is_visual() {
            return None;
        }
        match extra.get(ROLE).and_then(Value::as_str) {
            Some("cam") => Some(Item::Webcam),
            Some("cam2") => Some(Item::Webcam2),
            Some("ui") => Some(Item::GameUi),
            _ => None,
        }
    }

    /// A gaming section, which may run full bleed off an edge.
    fn section(self) -> bool {
        matches!(self, Item::Webcam | Item::Webcam2 | Item::GameUi)
    }

    /// The word for it, in the interface's language.
    pub fn noun(self) -> String {
        match self {
            Item::Caption => t("kitty.phone.caption"),
            Item::Title => t("kitty.phone.title"),
            Item::Webcam => t("kitty.phone.webcam"),
            Item::Webcam2 => t("kitty.phone.webcam2"),
            Item::GameUi => t("kitty.phone.gameUi"),
        }
    }

    /// Its name in `host.state`.
    pub fn id(self) -> &'static str {
        match self {
            Item::Caption => "caption",
            Item::Title => "title",
            Item::Webcam => "webcam",
            Item::Webcam2 => "webcam2",
            Item::GameUi => "gameUi",
        }
    }
}

/// A part of an app's interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// Across the top, down to the safe zone's top.
    TopBar,
    /// The column down the right, between the bars.
    Buttons,
    /// Across the bottom: the name, the caption and the sound.
    Caption,
}

impl Zone {
    /// Its name in `host.state`.
    pub fn id(self) -> &'static str {
        match self {
            Zone::TopBar => "topBar",
            Zone::Buttons => "buttons",
            Zone::Caption => "caption",
        }
    }

    /// "Under TikTok's buttons", in the interface's language.
    pub fn line(self, label: &str) -> String {
        let text = match self {
            Zone::TopBar => tf("kitty.phone.underTopBar", &[&label]),
            Zone::Buttons => tf("kitty.phone.underButtons", &[&label]),
            Zone::Caption => tf("kitty.phone.underCaption", &[&label]),
        };
        // English: a name ending in s takes the apostrophe alone
        // ("Instagram Reels' buttons", not "Reels's").
        if label.ends_with('s') {
            text.replace(&format!("{label}'s "), &format!("{label}' "))
        } else {
            text
        }
    }
}

/// The parts of the app's interface `item` runs under, in the order top
/// bar, buttons, caption area. `bounds` is its upright box (rotation
/// included) as `[left, top, right, bottom]` in fractions of the frame,
/// and `canvas` the file's canvas, whose pixel is the tolerance.
///
/// Under means overlapping by more than a pixel on both axes. A gaming
/// section's side that runs to the frame's edge (within a pixel) does not
/// count for the part on that edge: a webcam across the top of a stacked
/// layout is meant to run under the top bar. A caption or a title gets no
/// such pass.
pub fn under(item: Item, bounds: [f64; 4], area: Area, canvas: (f64, f64)) -> Vec<Zone> {
    let (px, py) = (1.0 / canvas.0, 1.0 / canvas.1);
    let [left, top, right, bottom] = [
        bounds[0].clamp(0.0, 1.0),
        bounds[1].clamp(0.0, 1.0),
        bounds[2].clamp(0.0, 1.0),
        bounds[3].clamp(0.0, 1.0),
    ];
    if right <= left || bottom <= top {
        return Vec::new();
    }
    let overlaps = |zone: [f64; 4]| {
        let across = right.min(zone[2]) - left.max(zone[0]);
        let down = bottom.min(zone[3]) - top.max(zone[1]);
        across > px && down > py
    };
    let bleed = item.section();
    let mut zones = Vec::new();
    if overlaps([0.0, 0.0, 1.0, area.top]) && !(bleed && top <= py) {
        zones.push(Zone::TopBar);
    }
    if overlaps([1.0 - area.right, area.top, 1.0, 1.0 - area.bottom])
        && !(bleed && right >= 1.0 - px)
    {
        zones.push(Zone::Buttons);
    }
    if overlaps([0.0, 1.0 - area.bottom, 1.0, 1.0]) && !(bleed && bottom >= 1.0 - py) {
        zones.push(Zone::Caption);
    }
    zones
}

/// The tooltip for a picture under `zones` of the app `label`.
pub fn under_text(zones: &[Zone], label: &str) -> String {
    zones
        .iter()
        .map(|zone| zone.line(label))
        .collect::<Vec<_>>()
        .join(". ")
}

/// The snap lines a stage drag pulls to: the frame's edges and middle,
/// then, with an app shown, its safe zone's four edges.
pub fn frame_lines(area: Option<Area>) -> (Vec<f64>, Vec<f64>) {
    let mut xs = vec![0.0, 0.5, 1.0];
    let mut ys = vec![0.0, 0.5, 1.0];
    if let Some(area) = area {
        xs.extend([area.left, 1.0 - area.right]);
        ys.extend([area.top, 1.0 - area.bottom]);
    }
    (xs, ys)
}

/// The output's name for the greyed picker: its row's in the monitor's
/// picker, else its size.
pub fn ratio_name(frame: (u32, u32)) -> String {
    crate::studio::OUTPUTS
        .iter()
        .position(|size| *size == (frame.0 as i32, frame.1 as i32))
        .map(|index| RATIO_NAMES[index].to_owned())
        .unwrap_or_else(|| format!("{} × {}", frame.0, frame.1))
}

/// The picker as the tray shows it.
pub struct Picker {
    pub options: Vec<slint::SharedString>,
    pub index: i32,
    pub allowed: bool,
    pub tip: String,
    pub warn: bool,
}

/// The picker for `phone`'s data, the setting `picked`, an output of
/// `frame`'s size, and the nouns of what is under the shown app.
pub fn picker(phone: &Phone, picked: Option<&str>, frame: (u32, u32), under: &[Item]) -> Picker {
    let mut options: Vec<slint::SharedString> = vec![t("kitty.phone.off").into()];
    let Some(doc) = phone.doc.as_ref() else {
        return Picker {
            options,
            index: 0,
            allowed: false,
            tip: t("kitty.phone.noData"),
            warn: false,
        };
    };
    options.extend(
        doc.platforms
            .iter()
            .map(|platform| platform.label.as_str().into()),
    );
    if !is_tall(frame) {
        return Picker {
            options,
            index: 0,
            allowed: false,
            tip: tf("kitty.phone.notTall", &[&ratio_name(frame)]),
            warn: false,
        };
    }
    let shown = phone.shown(picked, frame);
    let index = shown
        .and_then(|platform| doc.platforms.iter().position(|held| held.id == platform.id))
        .map_or(0, |index| index as i32 + 1);
    let mut tip = t("kitty.phone.tip");
    let mut nouns: Vec<String> = Vec::new();
    for item in under {
        let noun = item.noun();
        if !nouns.contains(&noun) {
            nouns.push(noun);
        }
    }
    let warn = shown.is_some() && !nouns.is_empty();
    if let (true, Some(platform)) = (warn, shown) {
        tip.push(' ');
        tip.push_str(&tf(
            "kitty.phone.summary",
            &[&platform.label, &nouns.join(", ")],
        ));
    }
    Picker {
        options,
        index,
        allowed: true,
        tip,
        warn,
    }
}
