// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors
//
// The outside of the frame dimmed at 65%, a slide clamped to the picture's
// edges, and one locked position per camera shot in place of its tracked
// path. Written for Clips Kitty Editor; the change is described in
// PATCHES.md, section 11.

//! Reframing (Clips Kitty): a clip opened from a wide source in a tall
//! frame, each camera shot placed where the automatic framing put it.
//!
//! One key on an item, [`KEY`] (`kittyReframe`), kept in its residual by
//! the same name and JSON as in a 3.0 project (`concat_doc::kitty`), so the
//! document round-trips through any build and upstream ignores it:
//!
//! ```json
//! "kittyReframe": {"v": 1, "by": "offset", "axes": "x", "shot": "picture-3",
//!                  "auto": {"scale": 3.16, "offsetX": 0.21, "offsetY": 0.0,
//!                           "keys": [{"t": 815.4, "v": 0.21}, {"t": 817.2, "v": 0.16}]}}
//! ```
//!
//! - `by` is what a slide changes: `offset` moves a Fill picture
//!   (`picture.offset_x`/`offset_y`), `crop` shifts the window the picture
//!   shows and leaves its box where it is (a two-box split, a gaming
//!   section).
//! - `axes` is `x`, `y` or `xy`: the axes a slide moves on.
//! - `shot` groups the pieces of one camera shot: a slide and "Automatic
//!   framing" reach every piece of it.
//! - `auto` is the automatic placement, its keys in source seconds so they
//!   survive a razor and a trim; laid on a piece through its in-point and
//!   its speed, at content ticks.
//!
//! Missing, malformed or another `v` is an untagged item, and everything
//! stays as upstream has it. Everything here is pure: the gesture lives in
//! `stage.rs`, the faded outside in `ghost.rs`.

use concat_doc::Tick;
use concat_doc::commands::{Command, ItemPatch, KeyProperty};
use concat_doc::model::{Crop, Ease, Item, ItemId, Model};
use serde_json::{Map, Value};

use super::{Footprint, key_commands};
use crate::doc_view;

/// The item key.
pub const KEY: &str = "kittyReframe";

/// How far a live value may sit from the automatic one and still count as
/// the same.
const SAME: f64 = 1e-4;

/// The offsets a command takes; see `SetClipTransform`.
const MAX_OFFSET: f64 = 3.0;

/// Two keys closer than this share of a piece are one (the app's
/// `KEY_EPSILON`, kitty_editor/reframe.py).
const KEY_EPSILON: f64 = 0.002;

/// What a slide changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The picture's position: a Fill picture overhanging the frame.
    Offset,
    /// The crop window: the box stays, what it shows moves.
    Crop,
}

/// The axes a slide moves on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Axes {
    pub x: bool,
    pub y: bool,
}

/// One key of the automatic path: source seconds and `offsetX`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoKey {
    pub t: f64,
    pub v: f64,
}

/// The automatic placement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Auto {
    pub scale: Option<f64>,
    pub offset_x: Option<f64>,
    pub offset_y: Option<f64>,
    /// Sorted by `t`.
    pub keys: Vec<AutoKey>,
    pub crop: Option<Crop>,
}

/// An item's `kittyReframe`, read.
#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub by: By,
    pub axes: Axes,
    pub shot: String,
    pub auto: Auto,
}

fn number(object: &Map<String, Value>, key: &str) -> Option<f64> {
    object
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

/// A crop as the key spells it, each side held to 0 to below 1, with
/// something left between two opposite sides; None otherwise.
fn crop_of(value: &Value) -> Option<Crop> {
    let object = value.as_object()?;
    let side = |key: &str| number(object, key).map(|side| side.clamp(0.0, 0.99));
    let crop = Crop {
        left: side("left")?,
        top: side("top")?,
        right: side("right")?,
        bottom: side("bottom")?,
    };
    (crop.left + crop.right < 0.99 && crop.top + crop.bottom < 0.99).then_some(crop)
}

/// The crop as an item holds it, none being nothing cut.
fn crop_or_none(crop: Option<Crop>) -> Crop {
    crop.unwrap_or(Crop {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    })
}

impl Tag {
    /// The item's tag; None for an untagged item.
    pub fn of(item: &Item) -> Option<Tag> {
        let value = concat_doc::kitty::get(&item.residual, KEY)?;
        let object = value.as_object()?;
        if number(object, "v") != Some(1.0) {
            return None;
        }
        let by = match object.get("by")?.as_str()? {
            "offset" => By::Offset,
            "crop" => By::Crop,
            _ => return None,
        };
        let axes = match object.get("axes").map(Value::as_str) {
            None | Some(Some("x")) => Axes { x: true, y: false },
            Some(Some("y")) => Axes { x: false, y: true },
            Some(Some("xy" | "yx")) => Axes { x: true, y: true },
            Some(_) => return None,
        };
        let shot = object
            .get("shot")?
            .as_str()
            .filter(|shot| !shot.is_empty())?
            .to_owned();
        let mut auto = Auto::default();
        if let Some(found) = object.get("auto").and_then(Value::as_object) {
            auto.scale = number(found, "scale").filter(|scale| *scale > 0.0);
            auto.offset_x = number(found, "offsetX");
            auto.offset_y = number(found, "offsetY");
            auto.crop = found.get("crop").and_then(crop_of);
            auto.keys = found
                .get("keys")
                .and_then(Value::as_array)
                .map(|keys| {
                    keys.iter()
                        .filter_map(|key| {
                            let key = key.as_object()?;
                            Some(AutoKey {
                                t: number(key, "t")?,
                                v: number(key, "v")?,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            auto.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
        Some(Tag {
            by,
            axes,
            shot,
            auto,
        })
    }
}

/// Every item of `id`'s shot on its sequence, `id` included, as the
/// panels hold their ids. Just `id` when it is untagged; empty when it is
/// not there.
pub fn group(doc: &Model, id: &str) -> Vec<String> {
    let Some(item) = doc_view::item_by(doc, id) else {
        return Vec::new();
    };
    let Some(tag) = Tag::of(item) else {
        return vec![id.to_owned()];
    };
    let Some(sequence) = doc_view::sequence_of(doc, item) else {
        return vec![id.to_owned()];
    };
    let mut members: Vec<(Tick, String)> = doc_view::items_of(doc, sequence)
        .into_iter()
        .filter_map(|(other_id, other)| {
            let text = doc_view::text(other_id).to_string();
            let same = text == id
                || Tag::of(other)
                    .is_some_and(|theirs| theirs.shot == tag.shot && theirs.by == tag.by);
            same.then_some((other.start, text))
        })
        .collect();
    members.sort();
    members.into_iter().map(|(_, text)| text).collect()
}

/// A Fill picture's offset on one axis after a slide of `delta` from
/// `origin`, held so the picture never leaves the frame uncovered: half of
/// what overhangs it either way. `extent` is the picture's size on that
/// axis in frames. A picture no bigger than the frame does not move.
pub fn slide_offset(origin: f64, delta: f64, extent: f64) -> f64 {
    let half = ((extent - 1.0) / 2.0).min(MAX_OFFSET);
    if half <= 0.0 {
        return origin;
    }
    (origin + delta).clamp(-half, half)
}

/// A crop window after a slide of `delta` (frame fractions) on a box of
/// `extent` (frame fractions): what is shown moves with the pointer, so
/// the window moves the other way, by the share of the source a frame
/// fraction of the box is. The amount cut away on each axis stays the
/// same, so the box keeps its size, and the window stops at the source's
/// edges.
pub fn slide_crop(origin: Crop, delta: (f64, f64), extent: (f64, f64), axes: Axes) -> Crop {
    let mut out = origin;
    if axes.x && extent.0 > 0.0 {
        let cut = origin.left + origin.right;
        let shift = -delta.0 * (1.0 - cut) / extent.0;
        out.left = (origin.left + shift).clamp(0.0, cut);
        out.right = (cut - out.left).max(0.0);
    }
    if axes.y && extent.1 > 0.0 {
        let cut = origin.top + origin.bottom;
        let shift = -delta.1 * (1.0 - cut) / extent.1;
        out.top = (origin.top + shift).clamp(0.0, cut);
        out.bottom = (cut - out.top).max(0.0);
    }
    out
}

/// Where the whole of the item's source lands in the frame: its footprint
/// widened by what the crop cuts away, so the source's edges sit where they
/// would if nothing were cut. For an uncropped item, the footprint.
pub fn ghost_rect(footprint: &Footprint, crop: Option<Crop>) -> Footprint {
    let crop = crop_or_none(crop);
    let kept_w = (1.0 - crop.left - crop.right).max(0.1);
    let kept_h = (1.0 - crop.top - crop.bottom).max(0.1);
    let w = footprint.w / kept_w;
    let h = footprint.h / kept_h;
    Footprint {
        cx: footprint.cx + (crop.right - crop.left) / 2.0 * w,
        cy: footprint.cy + (crop.bottom - crop.top) / 2.0 * h,
        w,
        h,
        rotation: footprint.rotation,
    }
}

/// The picture held at one position on the axes given, its keys there gone:
/// one value for the whole shot.
pub fn hold_offset(item: &mut Item, x: Option<f64>, y: Option<f64>) {
    if let Some(x) = x {
        item.picture.offset_x.keys.clear();
        item.picture.offset_x.value = x;
    }
    if let Some(y) = y {
        item.picture.offset_y.keys.clear();
        item.picture.offset_y.value = y;
    }
}

/// The automatic path's `offsetX` at source second `t`: straight lines
/// between its keys, held at either end.
fn path_at(keys: &[AutoKey], t: f64) -> Option<f64> {
    let first = keys.first()?;
    let last = keys.last()?;
    if t <= first.t {
        return Some(first.v);
    }
    if t >= last.t {
        return Some(last.v);
    }
    keys.windows(2).find_map(|pair| {
        let (a, b) = (pair[0], pair[1]);
        (a.t <= t && t <= b.t).then(|| {
            if b.t - a.t <= f64::EPSILON {
                b.v
            } else {
                a.v + (b.v - a.v) * (t - a.t) / (b.t - a.t)
            }
        })
    })
}

/// The source seconds a piece shows: from its in-point, at its speed, for
/// its length. None for a piece with no length.
fn source_span(item: &Item) -> Option<(f64, f64, f64)> {
    let duration = doc_view::len_secs(item.len);
    if duration <= 0.0 {
        return None;
    }
    let speed = doc_view::speed(item);
    let speed = if speed > 0.0 { speed } else { 1.0 };
    Some((doc_view::in_point_s(item), speed, duration))
}

/// The automatic path laid on `item`: `(share, value)` keys with one at
/// each end, mapped from source seconds by the piece's in-point and its
/// speed; empty when the path is still over the piece, which is then one
/// constant (see [`automatic_offset`]).
pub fn mapped_keys(item: &Item, keys: &[AutoKey]) -> Vec<(f64, f64)> {
    let Some((start, speed, duration)) = source_span(item) else {
        return Vec::new();
    };
    if keys.is_empty() {
        return Vec::new();
    }
    let end = start + duration * speed;
    let (Some(first), Some(last)) = (path_at(keys, start), path_at(keys, end)) else {
        return Vec::new();
    };
    let mut out = vec![(0.0, first)];
    for key in keys {
        let at = (key.t - start) / speed / duration;
        if at > KEY_EPSILON && at < 1.0 - KEY_EPSILON {
            out.push((at, key.v));
        }
    }
    out.push((1.0, last));
    if out.iter().all(|(_, value)| (value - first).abs() <= 1e-9) {
        return Vec::new();
    }
    out
}

/// The automatic `offsetX` of `item` where its path is still, or at its
/// start: the tag's constant when there is no path.
pub fn automatic_offset(item: &Item, auto: &Auto) -> f64 {
    let held = item.picture.offset_x.value;
    if auto.keys.is_empty() {
        return auto.offset_x.unwrap_or(held);
    }
    path_at(&auto.keys, doc_view::in_point_s(item)).unwrap_or(held)
}

/// `(share, value)` keys read as a straight-line ride, held at either end.
fn ride_at(keys: &[(f64, f64)], at: f64) -> f64 {
    let path: Vec<AutoKey> = keys.iter().map(|&(t, v)| AutoKey { t, v }).collect();
    path_at(&path, at).unwrap_or_default()
}

/// Whether one of the picture's numbers is not `auto` any more: keyed, or
/// held somewhere else.
fn differs(item: &Item, property: KeyProperty, auto: Option<f64>) -> bool {
    auto.is_some_and(|auto| {
        let number = doc_view::animated(item, property);
        !number.keys.is_empty() || (number.value - auto).abs() > SAME
    })
}

/// Whether the item's framing is not the automatic one any more: what
/// greys "Automatic framing" out when it is.
pub fn adjusted(item: &Item) -> bool {
    let Some(tag) = Tag::of(item) else {
        return false;
    };
    match tag.by {
        By::Crop => tag.auto.crop.is_some_and(|auto| {
            let live = crop_or_none(item.picture.crop);
            (live.left - auto.left).abs() > SAME
                || (live.top - auto.top).abs() > SAME
                || (live.right - auto.right).abs() > SAME
                || (live.bottom - auto.bottom).abs() > SAME
        }),
        By::Offset => {
            if differs(item, KeyProperty::Scale, tag.auto.scale)
                || differs(item, KeyProperty::OffsetY, tag.auto.offset_y)
            {
                return true;
            }
            let keys = mapped_keys(item, &tag.auto.keys);
            let constant = automatic_offset(item, &tag.auto);
            let expected = |at: f64| {
                if keys.is_empty() {
                    constant
                } else {
                    ride_at(&keys, at)
                }
            };
            let offset_x = &item.picture.offset_x;
            let mut shares: Vec<f64> = vec![0.0, 0.5, 1.0];
            shares.extend(keys.iter().map(|(at, _)| *at));
            shares.extend(
                offset_x
                    .keys
                    .iter()
                    .map(|key| doc_view::share_of(item, key.at)),
            );
            shares.into_iter().any(|share| {
                let share = share.clamp(0.0, 1.0);
                let live = doc_view::value_at(offset_x, doc_view::at_share(item, share));
                (live - expected(share)).abs() > SAME
            })
        }
    }
}

/// The commands that put one item back to its automatic framing.
fn automatic_for(id: ItemId, item: &Item, tag: &Tag) -> Vec<Command> {
    match tag.by {
        By::Crop => tag
            .auto
            .crop
            .map(|crop| Command::UpdateClip {
                item: id,
                patch: ItemPatch {
                    crop: Some(Some(crop)),
                    ..Default::default()
                },
            })
            .into_iter()
            .collect(),
        By::Offset => {
            let keys = mapped_keys(item, &tag.auto.keys);
            let offset_x = keys
                .first()
                .map_or_else(|| automatic_offset(item, &tag.auto), |(_, value)| *value);
            let keyed = |property: KeyProperty| !doc_view::animated(item, property).keys.is_empty();
            let mut commands = Vec::new();
            if keyed(KeyProperty::OffsetX) {
                commands.push(Command::ClearClipKeys {
                    item: id,
                    property: KeyProperty::OffsetX,
                });
            }
            if tag.auto.offset_y.is_some() && keyed(KeyProperty::OffsetY) {
                commands.push(Command::ClearClipKeys {
                    item: id,
                    property: KeyProperty::OffsetY,
                });
            }
            if tag.auto.scale.is_some() && keyed(KeyProperty::Scale) {
                commands.push(Command::ClearClipKeys {
                    item: id,
                    property: KeyProperty::Scale,
                });
            }
            commands.push(Command::SetClipTransform {
                item: id,
                offset_x: Some(offset_x),
                offset_y: tag.auto.offset_y,
                rotation: None,
                scale: tag.auto.scale,
                stretch_x: None,
                stretch_y: None,
            });
            for (share, value) in keys {
                commands.push(Command::SetClipKey {
                    item: id,
                    property: KeyProperty::OffsetX,
                    at: doc_view::at_share(item, share),
                    value,
                    ease: Ease::LINEAR,
                });
            }
            commands
        }
    }
}

/// "Automatic framing" on `id`: every item of its shot back to the
/// automatic placement, as one batch and so one undo step. `skip` leaves
/// an item alone (one on a locked lane). None when `id` is untagged or
/// nothing would be sent.
pub fn automatic(doc: &Model, id: &str, skip: &dyn Fn(&Item) -> bool) -> Option<Command> {
    Tag::of(doc_view::item_by(doc, id)?)?;
    let mut commands = Vec::new();
    for member in group(doc, id) {
        let (Some(item_id), Some(item)) = (
            doc_view::parse::<ItemId>(&member),
            doc_view::item_by(doc, &member),
        ) else {
            continue;
        };
        if skip(item) {
            continue;
        }
        if let Some(tag) = Tag::of(item) {
            commands.extend(automatic_for(item_id, item, &tag));
        }
    }
    (!commands.is_empty()).then_some(Command::Batch { commands })
}

/// What a reframing slide commits: for each item of the shot, its new
/// placement, the keys it lost, and its new crop. Read off the echo the
/// slide moved (`after`) against the document (`before`).
pub fn release(before: &Model, after: &Model, members: &[String]) -> Vec<Command> {
    let mut commands = Vec::new();
    for id in members {
        let (Some(item), Some(now), Some(was)) = (
            doc_view::parse::<ItemId>(id),
            doc_view::item_by(after, id),
            doc_view::item_by(before, id),
        ) else {
            continue;
        };
        let (a, b) = (&now.picture, &was.picture);
        let moved = [
            (&a.scale, &b.scale),
            (&a.offset_x, &b.offset_x),
            (&a.offset_y, &b.offset_y),
            (&a.rotation, &b.rotation),
            (&a.stretch_x, &b.stretch_x),
            (&a.stretch_y, &b.stretch_y),
        ]
        .iter()
        .any(|(now, was)| now.value != was.value);
        if moved {
            commands.push(Command::SetClipTransform {
                item,
                offset_x: Some(a.offset_x.value),
                offset_y: Some(a.offset_y.value),
                rotation: Some(a.rotation.value),
                scale: Some(a.scale.value),
                stretch_x: Some(a.stretch_x.value),
                stretch_y: Some(a.stretch_y.value),
            });
        }
        commands.extend(key_commands(item, was, now));
        if a.crop != b.crop {
            commands.push(Command::UpdateClip {
                item,
                patch: ItemPatch {
                    crop: Some(a.crop),
                    ..Default::default()
                },
            });
        }
    }
    commands
}
