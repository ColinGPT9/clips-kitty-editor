// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors
//
// Behaviour after OpenShorts' ReframeEditor.jsx and reframe_v2.py
// (https://github.com/mutonby/openshorts, MIT, Copyright (c) 2024
// OpenShorts): the outside of the frame dimmed at 65%, a slide clamped to the
// picture's edges, and one locked position per camera shot in place of its
// tracked path. Rewritten here in Rust; the licence is in
// THIRD_PARTY_NOTICES.md and the change is described in PATCHES.md.

//! Reframing (Clips Kitty): a clip opened from a wide source in a tall
//! frame, each camera shot placed where the automatic framing put it.
//!
//! One clip key, [`KEY`] (`kittyReframe`), kept in [`Clip::extra`] so the
//! document round-trips through any build and upstream ignores it:
//!
//! ```json
//! "kittyReframe": {"v": 1, "by": "offset", "axes": "x", "shot": "picture-3",
//!                  "auto": {"scale": 3.16, "offsetX": 0.21, "offsetY": 0.0,
//!                           "keys": [{"t": 815.4, "v": 0.21}, {"t": 817.2, "v": 0.16}]}}
//! ```
//!
//! - `by` is what a slide changes: `offset` moves a Fill picture
//!   (`offsetX`/`offsetY`), `crop` shifts the window the picture shows and
//!   leaves its box where it is (a two-box split, a gaming section).
//! - `axes` is `x`, `y` or `xy`: the axes a slide moves on.
//! - `shot` groups the pieces of one camera shot: a slide and "Automatic
//!   framing" reach every piece of it.
//! - `auto` is the automatic placement, its keys in source seconds so they
//!   survive a razor and a trim.
//!
//! Missing, malformed or another `v` is an untagged clip, and everything
//! stays as upstream has it. Everything here is pure: the gesture lives in
//! `stage.rs`, the faded outside in `monitor.rs`.

use concat_project::Command;
use concat_project::commands::ClipPatch;
use concat_project::model::{Clip, Crop, KEY_EPSILON, KeyEase, KeyProperty, Project, Timeline};
use serde_json::{Map, Value};

use super::{Footprint, key_commands};

/// The clip key.
pub const KEY: &str = "kittyReframe";

/// How far a live value may sit from the automatic one and still count as
/// the same.
const SAME: f64 = 1e-4;

/// The offsets a command takes; see `SetClipTransform`.
const MAX_OFFSET: f64 = 3.0;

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

/// A clip's `kittyReframe`, read.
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

fn crop_of(value: &Value) -> Option<Crop> {
    let object = value.as_object()?;
    Some(
        Crop {
            left: number(object, "left")?,
            top: number(object, "top")?,
            right: number(object, "right")?,
            bottom: number(object, "bottom")?,
        }
        .tidy(),
    )
}

impl Tag {
    /// The clip's tag; None for an untagged clip.
    pub fn of(clip: &Clip) -> Option<Tag> {
        let object = clip.extra.get(KEY)?.as_object()?;
        if number(object, "v") != Some(1.0) {
            return None;
        }
        let by = match object.get("by")?.as_str()? {
            "offset" => By::Offset,
            "crop" => By::Crop,
            _ => return None,
        };
        let axes = match object.get("axes").map(Value::as_str) {
            None => Axes { x: true, y: false },
            Some(Some("x")) => Axes { x: true, y: false },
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

/// Every clip of `id`'s shot on `timeline`, `id` included, in timeline
/// order. Just `id` when it is untagged; empty when it is not there.
pub fn group(timeline: &Timeline, id: &str) -> Vec<String> {
    let Some(clip) = timeline.clip(id) else {
        return Vec::new();
    };
    let Some(tag) = Tag::of(clip) else {
        return vec![id.to_owned()];
    };
    timeline
        .clips
        .iter()
        .filter(|other| {
            other.id == id
                || Tag::of(other)
                    .is_some_and(|theirs| theirs.shot == tag.shot && theirs.by == tag.by)
        })
        .map(|other| other.id.clone())
        .collect()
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

/// Where the whole of the clip's source lands in the frame: its footprint
/// widened by what the crop cuts away, so the source's edges sit where they
/// would if nothing were cut. For an uncropped clip, the footprint.
pub fn ghost_rect(footprint: &Footprint, crop: Option<Crop>) -> Footprint {
    let crop = crop.unwrap_or_default();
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
/// one value for the whole shot, as a slide in OpenShorts locks a scene.
pub fn hold_offset(clip: &mut Clip, x: Option<f64>, y: Option<f64>) {
    if let Some(x) = x {
        clip.keys.retain(|key| key.property != KeyProperty::OffsetX);
        clip.offset_x = x;
    }
    if let Some(y) = y {
        clip.keys.retain(|key| key.property != KeyProperty::OffsetY);
        clip.offset_y = y;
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

/// The automatic path laid on `clip`: `(at, value)` keys with one at each
/// end, mapped from source seconds by the clip's start in its source and
/// its speed; empty when the path is still over the clip, which is then
/// one constant (see [`automatic_offset`]).
pub fn mapped_keys(clip: &Clip, keys: &[AutoKey]) -> Vec<(f64, f64)> {
    if keys.is_empty() || clip.duration <= 0.0 {
        return Vec::new();
    }
    let speed = if clip.speed > 0.0 { clip.speed } else { 1.0 };
    let start = clip.source_start;
    let end = start + clip.duration * speed;
    let (Some(first), Some(last)) = (path_at(keys, start), path_at(keys, end)) else {
        return Vec::new();
    };
    let mut out = vec![(0.0, first)];
    for key in keys {
        let at = (key.t - start) / speed / clip.duration;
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

/// The automatic `offsetX` of `clip` where its path is still, or at its
/// start: the tag's constant when there is no path.
pub fn automatic_offset(clip: &Clip, auto: &Auto) -> f64 {
    if auto.keys.is_empty() {
        return auto.offset_x.unwrap_or(clip.offset_x);
    }
    path_at(&auto.keys, clip.source_start).unwrap_or(clip.offset_x)
}

/// `(at, value)` keys read as a straight-line ride, held at either end.
fn ride_at(keys: &[(f64, f64)], at: f64) -> f64 {
    let path: Vec<AutoKey> = keys.iter().map(|&(t, v)| AutoKey { t, v }).collect();
    path_at(&path, at).unwrap_or_default()
}

/// Whether the clip's framing is not the automatic one any more: what
/// greys "Automatic framing" out when it is.
pub fn adjusted(clip: &Clip) -> bool {
    let Some(tag) = Tag::of(clip) else {
        return false;
    };
    match tag.by {
        By::Crop => tag.auto.crop.is_some_and(|auto| {
            let live = clip.crop.unwrap_or_default();
            (live.left - auto.left).abs() > SAME
                || (live.top - auto.top).abs() > SAME
                || (live.right - auto.right).abs() > SAME
                || (live.bottom - auto.bottom).abs() > SAME
        }),
        By::Offset => {
            let differs = |property: KeyProperty, auto: Option<f64>| {
                auto.is_some_and(|auto| {
                    clip.is_keyed(property) || (clip.constant(property) - auto).abs() > SAME
                })
            };
            if differs(KeyProperty::Scale, tag.auto.scale)
                || differs(KeyProperty::OffsetY, tag.auto.offset_y)
            {
                return true;
            }
            let keys = mapped_keys(clip, &tag.auto.keys);
            let constant = automatic_offset(clip, &tag.auto);
            let expected = |at: f64| {
                if keys.is_empty() {
                    constant
                } else {
                    ride_at(&keys, at)
                }
            };
            let mut ats: Vec<f64> = vec![0.0, 0.5, 1.0];
            ats.extend(keys.iter().map(|(at, _)| *at));
            ats.extend(clip.keys_on(KeyProperty::OffsetX).map(|key| key.at));
            ats.into_iter().any(|at| {
                (clip.value_at(KeyProperty::OffsetX, at.clamp(0.0, 1.0)) - expected(at)).abs()
                    > SAME
            })
        }
    }
}

/// The commands that put one clip back to its automatic framing.
fn automatic_for(clip: &Clip, tag: &Tag) -> Vec<Command> {
    let clip_id = clip.id.clone();
    match tag.by {
        By::Crop => tag
            .auto
            .crop
            .map(|crop| Command::UpdateClip {
                clip_id,
                patch: ClipPatch {
                    crop: Some(Some(crop)),
                    ..Default::default()
                },
            })
            .into_iter()
            .collect(),
        By::Offset => {
            let keys = mapped_keys(clip, &tag.auto.keys);
            let offset_x = keys
                .first()
                .map_or_else(|| automatic_offset(clip, &tag.auto), |(_, value)| *value);
            let mut commands = Vec::new();
            if clip.is_keyed(KeyProperty::OffsetX) {
                commands.push(Command::ClearClipKeys {
                    clip_id: clip_id.clone(),
                    property: KeyProperty::OffsetX,
                });
            }
            if tag.auto.offset_y.is_some() && clip.is_keyed(KeyProperty::OffsetY) {
                commands.push(Command::ClearClipKeys {
                    clip_id: clip_id.clone(),
                    property: KeyProperty::OffsetY,
                });
            }
            if tag.auto.scale.is_some() && clip.is_keyed(KeyProperty::Scale) {
                commands.push(Command::ClearClipKeys {
                    clip_id: clip_id.clone(),
                    property: KeyProperty::Scale,
                });
            }
            commands.push(Command::SetClipTransform {
                clip_id: clip_id.clone(),
                scale: tag.auto.scale,
                offset_x: Some(offset_x),
                offset_y: tag.auto.offset_y,
                rotation: None,
                stretch_x: None,
                stretch_y: None,
            });
            for (at, value) in keys {
                commands.push(Command::SetClipKey {
                    clip_id: clip_id.clone(),
                    property: KeyProperty::OffsetX,
                    at,
                    value,
                    ease: KeyEase::LINEAR,
                });
            }
            commands
        }
    }
}

/// "Automatic framing" on `id`: every clip of its shot back to the
/// automatic placement, as one batch and so one undo step. `skip` leaves a
/// clip alone (one on a locked lane). None when `id` is untagged or
/// nothing would be sent.
pub fn automatic(timeline: &Timeline, id: &str, skip: &dyn Fn(&Clip) -> bool) -> Option<Command> {
    Tag::of(timeline.clip(id)?)?;
    let mut commands = Vec::new();
    for member in group(timeline, id) {
        let Some(clip) = timeline.clip(&member) else {
            continue;
        };
        if skip(clip) {
            continue;
        }
        if let Some(tag) = Tag::of(clip) {
            commands.extend(automatic_for(clip, &tag));
        }
    }
    (!commands.is_empty()).then_some(Command::Batch { commands })
}

/// What a reframing slide commits: for each clip of the shot, its new
/// placement, the keys it lost, and its new crop. Read off the echo the
/// slide moved (`after`) against the document (`before`).
pub fn release(before: &Project, after: &Project, members: &[String]) -> Vec<Command> {
    let mut commands = Vec::new();
    for id in members {
        let (Some(after), Some(before)) = (after.active().clip(id), before.active().clip(id))
        else {
            continue;
        };
        if after.scale != before.scale
            || after.offset_x != before.offset_x
            || after.offset_y != before.offset_y
            || after.rotation != before.rotation
            || after.stretch_x != before.stretch_x
            || after.stretch_y != before.stretch_y
        {
            commands.push(Command::SetClipTransform {
                clip_id: id.clone(),
                scale: Some(after.scale),
                offset_x: Some(after.offset_x),
                offset_y: Some(after.offset_y),
                rotation: Some(after.rotation),
                stretch_x: Some(after.stretch_x),
                stretch_y: Some(after.stretch_y),
            });
        }
        commands.extend(key_commands(id, before, after));
        if after.crop != before.crop {
            commands.push(Command::UpdateClip {
                clip_id: id.clone(),
                patch: ClipPatch {
                    crop: Some(after.crop),
                    ..Default::default()
                },
            });
        }
    }
    commands
}
