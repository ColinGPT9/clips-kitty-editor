// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Linked clips (Clips Kitty): clips that take edits together.
//!
//! Two optional string keys on a clip, kept in [`Clip::extra`] so the
//! document round-trips through any build:
//!
//! - [`TIME_LINK`] (`kittyTimeLink`): clips with the same value on the same
//!   timeline take timing edits together - delete, speed, trim, split and
//!   move. A gaming clip's split layout is one picture cut into sections,
//!   each section its own lane; the pieces of one column share a link, so
//!   cutting the gameplay cuts the webcam and the game UI with it.
//! - [`LOOK_LINK`] (`kittyLookLink`): titles with the same value share
//!   their look - wrap width, size, style and position - the way a
//!   phone editor's captions do. Each keeps its own words.
//!
//! Missing, empty or non-string means no link, and a project without links
//! behaves exactly as before. Expansion happens once, at the top of
//! [`crate::commands::apply`]: the command is replaced by a batch of itself
//! and its partners' copies, so the whole edit is one undo step, and the
//! commands the batch runs are never expanded again.

use std::cell::RefCell;
use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::commands::{
    ClipMove, ClipPatch, Command, CommandError, IdMint, Outcome, TrimEdge, apply,
};
use crate::model::{Clip, ClipKind, Project, TextStyle, Timeline};

/// The time link's key on a clip.
pub const TIME_LINK: &str = "kittyTimeLink";
/// The look link's key on a clip.
pub const LOOK_LINK: &str = "kittyLookLink";

fn link<'a>(clip: &'a Clip, key: &str) -> Option<&'a str> {
    clip.extra
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

/// The clip's time link, if it has one.
pub fn time_link(clip: &Clip) -> Option<&str> {
    link(clip, TIME_LINK)
}

/// The clip's look link, if it has one.
pub fn look_link(clip: &Clip) -> Option<&str> {
    link(clip, LOOK_LINK)
}

/// Every clip id on `timeline` sharing `key`'s value with `id`, `id`
/// included, in timeline order. Just `id` when it has no link; empty when
/// it is not on the timeline.
fn group(timeline: &Timeline, id: &str, key: &str) -> Vec<String> {
    let Some(clip) = timeline.clip(id) else {
        return Vec::new();
    };
    let Some(value) = link(clip, key) else {
        return vec![id.to_owned()];
    };
    timeline
        .clips
        .iter()
        .filter(|other| link(other, key) == Some(value))
        .map(|other| other.id.clone())
        .collect()
}

/// What a command does to its clips, for the batch's naming.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Op {
    Remove,
    Speed,
    Trim,
    Split,
    Move,
    LookText,
    LookTransform,
}

#[derive(Default)]
struct Scope {
    /// Inside [`apply_linked`]: what it runs is never expanded again.
    expanding: bool,
    /// Inside a top-level batch: `named` is in use.
    batching: bool,
    /// Clips the batch already edits per op, so a partner is edited once.
    named: HashSet<(Op, String)>,
    /// Lanes that take a linked edit by their own command, so the main
    /// lane's linkage must not move them a second time.
    held: HashSet<String>,
    /// Captions the linked edit places itself, which the main lane's
    /// linkage must not move or remove as well.
    held_clips: HashSet<String>,
}

thread_local! {
    static SCOPE: RefCell<Scope> = RefCell::new(Scope::default());
}

/// Whether `follow_main` must leave `clip` alone: its lane holds a member
/// of the linked edit running now, which moves that lane itself, or it is
/// a caption that edit places itself.
pub(crate) fn held(clip: &Clip) -> bool {
    SCOPE.with(|scope| {
        let scope = scope.borrow();
        scope.held.contains(&clip.track_id) || scope.held_clips.contains(&clip.id)
    })
}

fn expanding() -> bool {
    SCOPE.with(|scope| scope.borrow().expanding)
}

/// Whether a partner may be added for `op`: not when the batch already
/// edits it. Inside a batch, an added partner is named, so a later command
/// of the batch does not add it again.
fn claim(op: Op, id: &str) -> bool {
    SCOPE.with(|scope| {
        let mut scope = scope.borrow_mut();
        let key = (op, id.to_owned());
        if scope.named.contains(&key) {
            return false;
        }
        if scope.batching {
            scope.named.insert(key);
        }
        true
    })
}

fn name_targets(command: &Command, named: &mut HashSet<(Op, String)>) {
    if let Command::Batch { commands } = command {
        for command in commands {
            name_targets(command, named);
        }
        return;
    }
    let (op, ids): (Op, Vec<&String>) = match command {
        Command::RemoveClips { clip_ids, .. } => (Op::Remove, clip_ids.iter().collect()),
        Command::SplitClips { clip_ids, .. } => (Op::Split, clip_ids.iter().collect()),
        Command::SetClipSpeed { clip_id, .. } | Command::SetClipSpeedCurve { clip_id, .. } => {
            (Op::Speed, vec![clip_id])
        }
        Command::TrimClip { clip_id, .. } => (Op::Trim, vec![clip_id]),
        Command::MoveClips { moves } => (Op::Move, moves.iter().map(|m| &m.clip_id).collect()),
        Command::UpdateClip { clip_id, patch } if patch.text.is_some() => {
            (Op::LookText, vec![clip_id])
        }
        Command::SetClipTransform { clip_id, .. } => (Op::LookTransform, vec![clip_id]),
        _ => return,
    };
    for id in ids {
        named.insert((op, id.clone()));
    }
}

/// Clears the batch's naming when the outermost batch ends, error or not.
pub(crate) struct BatchGuard;

impl Drop for BatchGuard {
    fn drop(&mut self) {
        SCOPE.with(|scope| {
            let mut scope = scope.borrow_mut();
            scope.batching = false;
            scope.named.clear();
        });
    }
}

/// Names every target of a (nested) batch before it runs, so a linked
/// partner the batch also names is edited once. Only the outermost batch,
/// outside an expansion, sets it.
pub(crate) fn name_batch(commands: &[Command]) -> Option<BatchGuard> {
    SCOPE.with(|scope| {
        let mut scope = scope.borrow_mut();
        if scope.expanding || scope.batching {
            return None;
        }
        scope.batching = true;
        for command in commands {
            name_targets(command, &mut scope.named);
        }
        Some(BatchGuard)
    })
}

/// A command with its linked partners added.
pub(crate) struct Linked {
    commands: Vec<Command>,
    held: HashSet<String>,
    split: Option<SplitRelink>,
    unlink_new: Option<HashSet<String>>,
    /// What the edit does to the captions over the column, read before it.
    follow: Option<Follow>,
    /// The captions that follow it, held from the main lane's linkage.
    captions: HashSet<String>,
    /// Selected captions a linked delete takes out itself, after the
    /// others are placed, so their lane is not closed twice.
    doomed: HashSet<String>,
}

/// What a split needs to give the tails a link of their own.
struct SplitRelink {
    before: HashSet<String>,
    links: Vec<String>,
}

fn lanes(timeline: &Timeline, ids: &[String]) -> HashSet<String> {
    ids.iter()
        .filter_map(|id| timeline.clip(id))
        .map(|clip| clip.track_id.clone())
        .collect()
}

/// The union of the time groups of `ids`, the named ids first, partners the
/// batch does not already edit for `op` after; and the lanes of every
/// member of a group with more than one. None when no id is linked.
fn union(timeline: &Timeline, ids: &[String], op: Op) -> Option<(Vec<String>, HashSet<String>)> {
    let mut all: Vec<String> = ids.to_vec();
    let mut seen: HashSet<String> = ids.iter().cloned().collect();
    let mut held = HashSet::new();
    let mut linked = false;
    for id in ids {
        let members = group(timeline, id, TIME_LINK);
        if members.len() < 2 {
            continue;
        }
        linked = true;
        held.extend(lanes(timeline, &members));
        for member in members {
            if !seen.contains(&member) && claim(op, &member) {
                seen.insert(member.clone());
                all.push(member);
            }
        }
    }
    linked.then_some((all, held))
}

/// One command per member of `clip_id`'s time group, made by `make`, the
/// named clip's own first. None when it has no partner.
fn per_member(
    timeline: &Timeline,
    clip_id: &str,
    op: Op,
    original: Command,
    make: impl Fn(String) -> Command,
) -> Option<Linked> {
    let members = group(timeline, clip_id, TIME_LINK);
    if members.len() < 2 {
        return None;
    }
    let held = lanes(timeline, &members);
    let mut commands = vec![original];
    for member in members {
        if member != clip_id && claim(op, &member) {
            commands.push(make(member));
        }
    }
    Some(Linked {
        commands,
        held,
        split: None,
        unlink_new: None,
        follow: None,
        captions: HashSet::new(),
        doomed: HashSet::new(),
    })
}

/// commands::apply's hook: the command with its linked partners added, or
/// None when nothing is linked or an expansion is already running.
pub(crate) fn linked(project: &Project, command: &Command) -> Option<Linked> {
    if expanding() {
        return None;
    }
    let timeline = project.active();
    match command {
        Command::RemoveClips { clip_ids, ripple } => {
            let (ids, held) = union(timeline, clip_ids, Op::Remove)?;
            // The captions over what goes go with it: the spans of the
            // columns whose main piece this delete takes. Captions selected
            // with the column are not handed to the delete: its ripple
            // would close their lane, and the main lane's linkage would
            // then move it again. Their lane follows the column like any
            // other, and they go after it is placed.
            let going: HashSet<&String> = ids.iter().collect();
            let mut spans = Vec::new();
            let mut seen = HashSet::new();
            for id in clip_ids {
                let members = group(timeline, id, TIME_LINK);
                if members.len() < 2 {
                    continue;
                }
                if let Some(main) = reference(timeline, &members)
                    && going.contains(&main.id)
                    && seen.insert(main.id.clone())
                {
                    spans.push((main.start, main.start + main.duration));
                }
            }
            let picked: HashSet<String> = ids
                .iter()
                .filter(|id| {
                    timeline.clip(id).is_some_and(|clip| {
                        clip.kind == ClipKind::Text
                            && look_link(clip).is_some()
                            && !held.contains(&clip.track_id)
                    })
                })
                .cloned()
                .collect();
            let rest: Vec<String> = ids
                .iter()
                .filter(|id| !picked.contains(*id))
                .cloned()
                .collect();
            let mut skip = held.clone();
            skip.extend(lanes(timeline, &rest));
            let captions = followers(timeline, &skip);
            let follow = (!spans.is_empty() && !captions.is_empty()).then_some(Follow::Cut {
                spans,
                ripple: *ripple,
            });
            let (clip_ids, captions, doomed) = if follow.is_some() {
                let doomed: HashSet<String> = picked
                    .into_iter()
                    .filter(|id| captions.contains(id))
                    .collect();
                let clip_ids: Vec<String> =
                    ids.into_iter().filter(|id| !doomed.contains(id)).collect();
                (clip_ids, captions, doomed)
            } else {
                (ids, HashSet::new(), HashSet::new())
            };
            Some(Linked {
                commands: vec![Command::RemoveClips {
                    clip_ids,
                    ripple: *ripple,
                }],
                held,
                split: None,
                unlink_new: None,
                captions,
                follow,
                doomed,
            })
        }
        Command::SetClipSpeed {
            clip_id,
            speed,
            ripple,
        } => per_member(timeline, clip_id, Op::Speed, command.clone(), |id| {
            Command::SetClipSpeed {
                clip_id: id,
                speed: *speed,
                ripple: *ripple,
            }
        })
        .map(|linked| linked.retimes(timeline, clip_id, *ripple)),
        Command::SetClipSpeedCurve {
            clip_id,
            curve,
            ripple,
        } => per_member(timeline, clip_id, Op::Speed, command.clone(), |id| {
            Command::SetClipSpeedCurve {
                clip_id: id,
                curve: curve.clone(),
                ripple: *ripple,
            }
        })
        .map(|linked| linked.retimes(timeline, clip_id, *ripple)),
        Command::TrimClip {
            clip_id,
            edge,
            delta,
            ripple,
        } => per_member(timeline, clip_id, Op::Trim, command.clone(), |id| {
            Command::TrimClip {
                clip_id: id,
                edge: *edge,
                delta: *delta,
                ripple: *ripple,
            }
        })
        .map(|linked| linked.trims(timeline, clip_id, *edge, *ripple)),
        Command::SplitClips { clip_ids, time } => {
            // Any time link at all: a tail is a clone of its head, so even
            // a link with one member would otherwise join the two.
            let links: Vec<String> = clip_ids
                .iter()
                .filter_map(|id| timeline.clip(id))
                .filter_map(time_link)
                .map(str::to_owned)
                .collect();
            if links.is_empty() {
                return None;
            }
            let ids = union(timeline, clip_ids, Op::Split)
                .map(|(ids, _)| ids)
                .unwrap_or_else(|| clip_ids.clone());
            let mut distinct = Vec::new();
            for value in links {
                if !distinct.contains(&value) {
                    distinct.push(value);
                }
            }
            Some(Linked {
                commands: vec![Command::SplitClips {
                    clip_ids: ids,
                    time: *time,
                }],
                held: HashSet::new(),
                split: Some(SplitRelink {
                    before: timeline.clips.iter().map(|clip| clip.id.clone()).collect(),
                    links: distinct,
                }),
                unlink_new: None,
                follow: None,
                captions: HashSet::new(),
                doomed: HashSet::new(),
            })
        }
        Command::MoveClips { moves } => {
            let mut taken: HashSet<String> = moves.iter().map(|m| m.clip_id.clone()).collect();
            let mut all = moves.clone();
            // The columns that move, by their main piece, for the
            // captions over them.
            let mut pieces = Vec::new();
            let mut skip = HashSet::new();
            for wanted in moves {
                let Some(clip) = timeline.clip(&wanted.clip_id) else {
                    continue;
                };
                let members = group(timeline, &wanted.clip_id, TIME_LINK);
                if members.len() < 2 {
                    continue;
                }
                skip.extend(lanes(timeline, &members));
                if let Some(main) = reference(timeline, &members)
                    && !pieces.iter().any(|piece: &Piece| piece.id == main.id)
                {
                    pieces.push(Piece::of(main));
                }
                let dt = wanted.start - clip.start;
                for member in members {
                    if taken.contains(&member) || !claim(Op::Move, &member) {
                        continue;
                    }
                    let Some(partner) = timeline.clip(&member) else {
                        continue;
                    };
                    all.push(ClipMove {
                        clip_id: member.clone(),
                        start: partner.start + dt,
                        track_id: partner.track_id.clone(),
                    });
                    taken.insert(member);
                }
            }
            if pieces.is_empty() {
                return None;
            }
            let named: Vec<String> = all.iter().map(|m| m.clip_id.clone()).collect();
            skip.extend(lanes(timeline, &named));
            let captions = followers(timeline, &skip);
            let follow = (!captions.is_empty()).then_some(Follow::Move { pieces });
            Some(Linked {
                commands: vec![Command::MoveClips { moves: all }],
                held: HashSet::new(),
                split: None,
                unlink_new: None,
                follow,
                captions,
                doomed: HashSet::new(),
            })
        }
        Command::UpdateClip { clip_id, patch } => {
            let Some(Some(style)) = &patch.text else {
                return None;
            };
            let partners = look_text(timeline, clip_id, style)?;
            look(command.clone(), partners)
        }
        Command::SetClipTransform {
            clip_id,
            scale,
            offset_x,
            offset_y,
            rotation,
            stretch_x,
            stretch_y,
        } => {
            let target = look_target(timeline, clip_id)?;
            let changed = |value: &Option<f64>, current: f64| (*value).filter(|v| *v != current);
            let scale = changed(scale, target.scale);
            let offset_x = changed(offset_x, target.offset_x);
            let offset_y = changed(offset_y, target.offset_y);
            let rotation = changed(rotation, target.rotation);
            let stretch_x = changed(stretch_x, target.stretch_x);
            let stretch_y = changed(stretch_y, target.stretch_y);
            if [scale, offset_x, offset_y, rotation, stretch_x, stretch_y]
                .iter()
                .all(Option::is_none)
            {
                return None;
            }
            let partners = look_partners(timeline, clip_id, Op::LookTransform)
                .into_iter()
                .map(|partner| Command::SetClipTransform {
                    clip_id: partner.id.clone(),
                    scale,
                    offset_x,
                    offset_y,
                    rotation,
                    stretch_x,
                    stretch_y,
                })
                .collect();
            look(command.clone(), partners)
        }
        // A freeze and a detach clone their clip: the copies are new clips,
        // not members of its column.
        Command::FreezeFrame { clip_id, .. } | Command::DetachAudio { clip_id } => {
            timeline.clip(clip_id).and_then(time_link)?;
            Some(Linked {
                commands: vec![command.clone()],
                held: HashSet::new(),
                split: None,
                unlink_new: Some(timeline.clips.iter().map(|clip| clip.id.clone()).collect()),
                follow: None,
                captions: HashSet::new(),
                doomed: HashSet::new(),
            })
        }
        _ => None,
    }
}

fn look(original: Command, partners: Vec<Command>) -> Option<Linked> {
    if partners.is_empty() {
        return None;
    }
    let mut commands = vec![original];
    commands.extend(partners);
    Some(Linked {
        commands,
        held: HashSet::new(),
        split: None,
        unlink_new: None,
        follow: None,
        captions: HashSet::new(),
        doomed: HashSet::new(),
    })
}

/// The title `clip_id` names, when it has a look link.
fn look_target<'a>(timeline: &'a Timeline, clip_id: &str) -> Option<&'a Clip> {
    timeline
        .clip(clip_id)
        .filter(|clip| clip.kind == ClipKind::Text && clip.text.is_some())
        .filter(|clip| look_link(clip).is_some())
}

/// The other titles of `clip_id`'s look group the batch does not already
/// edit for `op`.
fn look_partners<'a>(timeline: &'a Timeline, clip_id: &str, op: Op) -> Vec<&'a Clip> {
    group(timeline, clip_id, LOOK_LINK)
        .into_iter()
        .filter(|id| id != clip_id)
        .filter_map(|id| timeline.clip(&id))
        .filter(|clip| clip.kind == ClipKind::Text && clip.text.is_some())
        .filter(|clip| claim(op, &clip.id))
        .collect()
}

fn as_object(style: &TextStyle) -> Option<Map<String, Value>> {
    match serde_json::to_value(style).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// The partners' `UpdateClip`s for a title restyled to `style`: the keys
/// that changed, but the words (`content`) and per-word looks (`runs`),
/// laid over each partner's own style. None for a words-only edit.
fn look_text(timeline: &Timeline, clip_id: &str, style: &TextStyle) -> Option<Vec<Command>> {
    let target = look_target(timeline, clip_id)?;
    let old = as_object(target.text.as_ref()?)?;
    let new = as_object(style)?;
    let mut changed: Vec<&String> = Vec::new();
    for key in old.keys().chain(new.keys()) {
        if key != "content"
            && key != "runs"
            && old.get(key.as_str()) != new.get(key.as_str())
            && !changed.contains(&key)
        {
            changed.push(key);
        }
    }
    if changed.is_empty() {
        return None;
    }
    let mut commands = Vec::new();
    for partner in look_partners(timeline, clip_id, Op::LookText) {
        let Some(own) = partner.text.as_ref() else {
            continue;
        };
        let Some(mut merged) = as_object(own) else {
            continue;
        };
        for key in &changed {
            match new.get(key.as_str()) {
                Some(value) => {
                    merged.insert((*key).clone(), value.clone());
                }
                None => {
                    merged.remove(key.as_str());
                }
            }
        }
        let Ok(merged) = serde_json::from_value::<TextStyle>(Value::Object(merged)) else {
            continue;
        };
        if merged != *own {
            commands.push(Command::UpdateClip {
                clip_id: partner.id.clone(),
                patch: ClipPatch {
                    text: Some(Some(merged)),
                    ..ClipPatch::default()
                },
            });
        }
    }
    Some(commands)
}

// Captions follow the column (Clips Kitty).
//
// A gaming clip's captions sit on their own lane over the sections. When a
// linked edit changes a column's time, the captions over it follow in the
// same undo step, the way a phone editor's auto captions follow their clip:
// a caption wholly inside a deleted span goes, one partly inside is
// trimmed, a ripple shifts the ones after, a speed change retimes the ones
// over the piece by the same factor, and a move takes them along. Captions
// are the titles with a look link (the app writes one on every caption,
// never on the hook or the watermark). They are held from the main lane's
// linkage during the edit, so nothing moves them twice. With linkage off
// they stay, as before.

/// A column's main piece as it stood before the edit.
struct Piece {
    id: String,
    start: f64,
    end: f64,
}

impl Piece {
    fn of(clip: &Clip) -> Self {
        Self {
            id: clip.id.clone(),
            start: clip.start,
            end: clip.start + clip.duration,
        }
    }
}

/// What a linked time edit does to the captions over its column, read
/// before the edit; [`follow_captions`] reads the result after it.
enum Follow {
    /// These spans went; a ripple closes them.
    Cut {
        spans: Vec<(f64, f64)>,
        ripple: bool,
    },
    /// The piece was trimmed at `edge`.
    Trim {
        piece: Piece,
        edge: TrimEdge,
        ripple: bool,
    },
    /// The piece's speed changed. `next` is the clip after it on its lane
    /// and where it started, to tell whether the lane behind moved.
    Retime {
        piece: Piece,
        next: Option<(String, f64)>,
        ripple: bool,
    },
    /// The pieces moved.
    Move { pieces: Vec<Piece> },
}

/// The member that stands for a column: the one on the main lane, or else
/// the first. Every member is a copy of it, so its times are the column's.
fn reference<'a>(timeline: &'a Timeline, members: &[String]) -> Option<&'a Clip> {
    let main = timeline.background_lane();
    let clips: Vec<&Clip> = members.iter().filter_map(|id| timeline.clip(id)).collect();
    clips
        .iter()
        .find(|clip| Some(clip.track_id.as_str()) == main)
        .or(clips.first())
        .copied()
}

/// The captions a linked edit carries along: titles with a look link on a
/// lane the edit does not touch itself. None with linkage off.
fn followers(timeline: &Timeline, skip: &HashSet<String>) -> HashSet<String> {
    if !timeline.linkage {
        return HashSet::new();
    }
    timeline
        .clips
        .iter()
        .filter(|clip| clip.kind == ClipKind::Text && look_link(clip).is_some())
        .filter(|clip| !skip.contains(&clip.track_id))
        .map(|clip| clip.id.clone())
        .collect()
}

impl Linked {
    /// Adds the captions' part in a speed change of `clip_id`'s column.
    fn retimes(self, timeline: &Timeline, clip_id: &str, ripple: bool) -> Self {
        self.following(timeline, clip_id, |main| {
            let next = timeline
                .clips
                .iter()
                .filter(|clip| {
                    clip.id != main.id
                        && clip.track_id == main.track_id
                        && clip.start >= main.start + main.duration - crate::placement::TOUCH
                })
                .min_by(|a, b| a.start.total_cmp(&b.start))
                .map(|clip| (clip.id.clone(), clip.start));
            Follow::Retime {
                piece: Piece::of(main),
                next,
                ripple,
            }
        })
    }

    /// Adds the captions' part in a trim of `clip_id`'s column.
    fn trims(self, timeline: &Timeline, clip_id: &str, edge: TrimEdge, ripple: bool) -> Self {
        self.following(timeline, clip_id, |main| Follow::Trim {
            piece: Piece::of(main),
            edge,
            ripple,
        })
    }

    fn following(
        mut self,
        timeline: &Timeline,
        clip_id: &str,
        make: impl FnOnce(&Clip) -> Follow,
    ) -> Self {
        let members = group(timeline, clip_id, TIME_LINK);
        let Some(main) = reference(timeline, &members) else {
            return self;
        };
        let captions = followers(timeline, &self.held);
        if captions.is_empty() {
            return self;
        }
        self.follow = Some(make(main));
        self.captions = captions;
        self
    }
}

const EPSILON: f64 = 1e-6;
const MIN_CAPTION: f64 = crate::model::ranges::MIN_CLIP_DURATION;

/// `spans` sorted and merged, so what they share counts once.
fn merged(spans: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut sorted: Vec<(f64, f64)> = spans.iter().copied().filter(|(s, e)| e > s).collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (start, end) in sorted {
        let len = out.len();
        if len > 0 && start <= out[len - 1].1 {
            out[len - 1].1 = out[len - 1].1.max(end);
        } else {
            out.push((start, end));
        }
    }
    out
}

/// Where `t` lands once the (merged) `spans` close.
fn closed(spans: &[(f64, f64)], t: f64) -> f64 {
    let gone: f64 = spans
        .iter()
        .filter(|(start, _)| *start < t)
        .map(|&(start, end)| end.min(t) - start)
        .sum();
    (t - gone).max(0.0)
}

/// What is left of `a..b` with the (merged) `spans` taken out.
fn left(a: f64, b: f64, spans: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut from = a;
    for &(start, end) in spans {
        if end <= from || start >= b {
            continue;
        }
        if start > from {
            out.push((from, start));
        }
        from = from.max(end);
    }
    if from < b {
        out.push((from, b));
    }
    out
}

/// Where a caption at `a..b` goes.
#[derive(Debug, PartialEq)]
enum Placed {
    /// Untouched by the edit.
    Stays,
    /// Over nothing now: it goes.
    Gone,
    /// To `start..end`. `window` is the part of its old self it keeps, in
    /// its own seconds, when that is one stretch of it.
    At {
        start: f64,
        end: f64,
        window: Option<(f64, f64)>,
    },
}

fn placed(start: f64, end: f64, window: Option<(f64, f64)>) -> Placed {
    if end - start < MIN_CAPTION {
        Placed::Gone
    } else {
        Placed::At { start, end, window }
    }
}

/// A plain cut: the caption keeps its longest stretch outside `spans`.
fn cut_plain(a: f64, b: f64, spans: &[(f64, f64)]) -> Placed {
    let pieces = left(a, b, spans);
    if let [(x, y)] = pieces.as_slice()
        && (x - a).abs() < EPSILON
        && (y - b).abs() < EPSILON
    {
        return Placed::Stays;
    }
    match pieces
        .into_iter()
        .max_by(|p, q| (p.1 - p.0).total_cmp(&(q.1 - q.0)))
    {
        Some((start, end)) => placed(start, end, Some((start - a, end - a))),
        None => Placed::Gone,
    }
}

/// A magnetic cut: the spans close, and the caption loses what was in them.
fn cut_ripple(a: f64, b: f64, spans: &[(f64, f64)]) -> Placed {
    let (start, end) = (closed(spans, a), closed(spans, b));
    if (start - a).abs() < EPSILON && (end - b).abs() < EPSILON {
        return Placed::Stays;
    }
    let window = match left(a, b, spans).as_slice() {
        [(x, y)] => Some((x - a, y - a)),
        _ => None,
    };
    placed(start, end, window)
}

/// An edit's effect on time, as the captions see it.
enum Rule {
    Cut {
        spans: Vec<(f64, f64)>,
        ripple: bool,
    },
    Insert {
        at: f64,
        length: f64,
    },
    Retime {
        start: f64,
        old_end: f64,
        new_end: f64,
        shifted: bool,
    },
    /// `(old start, old end, how far)` per piece.
    Move {
        pieces: Vec<(f64, f64, f64)>,
    },
}

impl Rule {
    fn place(&self, a: f64, b: f64) -> Placed {
        match self {
            Rule::Cut { spans, ripple } => {
                if *ripple {
                    cut_ripple(a, b, spans)
                } else {
                    cut_plain(a, b, spans)
                }
            }
            Rule::Insert { at, length } => {
                if a >= at - EPSILON {
                    placed(a + length, b + length, None)
                } else {
                    // Across the insertion: it stays, as linkage keeps a
                    // clip that runs across an edit.
                    Placed::Stays
                }
            }
            Rule::Retime {
                start,
                old_end,
                new_end,
                shifted,
            } => {
                if b <= start + EPSILON || (a >= old_end - EPSILON && !shifted) {
                    return Placed::Stays;
                }
                let factor = (new_end - start) / (old_end - start).max(MIN_CAPTION);
                let map = |t: f64| {
                    if t <= *start {
                        t
                    } else if t <= *old_end {
                        start + (t - start) * factor
                    } else if *shifted {
                        t + (new_end - old_end)
                    } else {
                        t
                    }
                };
                // Over the piece, a caption keeps its share of it, so its
                // keys (held as shares of its length) need no change.
                let end = map(b).max(map(b.min(*old_end)));
                placed(map(a), end, None)
            }
            Rule::Move { pieces } => {
                for &(start, end, dt) in pieces {
                    if (start - EPSILON..end - EPSILON).contains(&a) {
                        // Over the piece: it goes with it, cut at its end.
                        let stop = b.min(end);
                        return placed(a + dt, stop + dt, Some((0.0, stop - a)));
                    }
                    if a < start - EPSILON && b > start + EPSILON {
                        // Runs into the piece: it keeps what stays behind.
                        return placed(a, start, Some((0.0, start - a)));
                    }
                }
                Placed::Stays
            }
        }
    }
}

/// The edit's rule, its result read off `timeline`, and the spans that now
/// hold footage a caption that stays must clear.
fn rule(timeline: &Timeline, follow: &Follow) -> Option<(Rule, Vec<(f64, f64)>)> {
    let after = |piece: &Piece| {
        timeline
            .clip(&piece.id)
            .map(|clip| (clip.start, clip.start + clip.duration))
    };
    Some(match follow {
        Follow::Cut { spans, ripple } => (
            Rule::Cut {
                spans: merged(spans),
                ripple: *ripple,
            },
            Vec::new(),
        ),
        Follow::Trim {
            piece,
            edge,
            ripple,
        } => {
            let (start, end) = after(piece)?;
            let (old, new) = (piece.end - piece.start, end - start);
            let rule = match (edge, ripple) {
                (TrimEdge::End, _) if end < piece.end - EPSILON => Rule::Cut {
                    spans: vec![(end, piece.end)],
                    ripple: *ripple,
                },
                (TrimEdge::End, true) if end > piece.end + EPSILON => Rule::Insert {
                    at: piece.end,
                    length: end - piece.end,
                },
                // A magnetic head trim keeps the clip where it is: what came
                // off the head closes up behind it.
                (TrimEdge::Start, true) if new < old - EPSILON => Rule::Cut {
                    spans: vec![(piece.start, piece.start + old - new)],
                    ripple: true,
                },
                (TrimEdge::Start, true) if new > old + EPSILON => Rule::Insert {
                    at: piece.start,
                    length: new - old,
                },
                (TrimEdge::Start, false) if start > piece.start + EPSILON => Rule::Cut {
                    spans: vec![(piece.start, start)],
                    ripple: false,
                },
                _ => return None,
            };
            (rule, Vec::new())
        }
        Follow::Retime {
            piece,
            next,
            ripple,
        } => {
            let (start, end) = after(piece)?;
            if (end - piece.end).abs() < EPSILON {
                return None;
            }
            // The lane behind moved with the end on a magnetic edit, and
            // on a plain one when the slower piece would have covered it.
            let shifted = *ripple
                || next.as_ref().is_some_and(|(id, was)| {
                    timeline
                        .clip(id)
                        .is_some_and(|clip| (clip.start - was).abs() > EPSILON)
                });
            let cover = if !shifted && end > piece.end {
                vec![(piece.end, end)]
            } else {
                Vec::new()
            };
            (
                Rule::Retime {
                    start,
                    old_end: piece.end,
                    new_end: end,
                    shifted,
                },
                cover,
            )
        }
        Follow::Move { pieces } => {
            let mut moved = Vec::new();
            let mut cover = Vec::new();
            for piece in pieces {
                let Some((start, end)) = after(piece) else {
                    continue;
                };
                let dt = start - piece.start;
                if dt.abs() < EPSILON {
                    continue;
                }
                moved.push((piece.start, piece.end, dt));
                cover.push((start, end));
            }
            if moved.is_empty() {
                return None;
            }
            (Rule::Move { pieces: moved }, merged(&cover))
        }
    })
}

/// Moves, trims or removes the captions of a linked edit after it ran.
fn follow_captions(timeline: &mut Timeline, follow: &Follow, captions: &HashSet<String>) {
    let Some((rule, cover)) = rule(timeline, follow) else {
        return;
    };
    let mut gone = HashSet::new();
    for clip in timeline.clips_where(|clip| captions.contains(&clip.id)) {
        let (a, b) = (clip.start, clip.start + clip.duration);
        let mut place = rule.place(a, b);
        if place == Placed::Stays && !cover.is_empty() {
            // A caption that stays where footage now lies that it was
            // never over clears it, as a plain cut would.
            place = cut_plain(a, b, &cover);
        }
        match place {
            Placed::Stays => {}
            Placed::Gone => {
                gone.insert(clip.id.clone());
            }
            Placed::At { start, end, window } => {
                let old = clip.duration;
                clip.start = start.max(0.0);
                clip.duration = end - start;
                if let Some((from, to)) = window
                    && (to - from - old).abs() > EPSILON
                {
                    clip.rewindow_keys(old, from, to);
                }
            }
        }
    }
    if !gone.is_empty() {
        timeline.clips.retain(|clip| !gone.contains(&clip.id));
    }
}

/// Restores the scope an expansion changed, error or not.
struct ExpandGuard {
    expanding: bool,
    held: HashSet<String>,
    held_clips: HashSet<String>,
}

impl Drop for ExpandGuard {
    fn drop(&mut self) {
        SCOPE.with(|scope| {
            let mut scope = scope.borrow_mut();
            scope.expanding = self.expanding;
            scope.held = std::mem::take(&mut self.held);
            scope.held_clips = std::mem::take(&mut self.held_clips);
        });
    }
}

/// Runs a linked edit as one all-or-nothing batch, with the lanes it moves
/// itself held from the main lane's linkage, then gives split tails and
/// copies their own links.
pub(crate) fn apply_linked(
    project: &mut Project,
    mint: &mut IdMint,
    linked: Linked,
) -> Result<Outcome, CommandError> {
    let _guard = SCOPE.with(|scope| {
        let mut scope = scope.borrow_mut();
        let guard = ExpandGuard {
            expanding: scope.expanding,
            held: std::mem::replace(&mut scope.held, linked.held),
            held_clips: std::mem::replace(&mut scope.held_clips, linked.captions.clone()),
        };
        scope.expanding = true;
        guard
    });
    let outcome = apply(
        project,
        mint,
        Command::Batch {
            commands: linked.commands,
        },
    )?;
    if let Some(follow) = &linked.follow {
        follow_captions(project.active_mut(), follow, &linked.captions);
    }
    if !linked.doomed.is_empty() {
        project
            .active_mut()
            .clips
            .retain(|clip| !linked.doomed.contains(&clip.id));
    }
    if let Some(split) = linked.split {
        relink_tails(project.active_mut(), &split);
    }
    if let Some(before) = linked.unlink_new {
        let timeline = project.active_mut();
        for clip in
            timeline.clips_where(|clip| !before.contains(&clip.id) && time_link(clip).is_some())
        {
            clip.extra.remove(TIME_LINK);
        }
    }
    Ok(outcome)
}

/// Orders clip ids by their number, then as text.
fn id_order(id: &str) -> (usize, &str) {
    (id.len(), id)
}

/// Gives each link's split tails one new link, the id of the tail on the
/// main lane, or else the lowest tail id. The heads keep the old link, so
/// either side's later edits still pair up.
fn relink_tails(timeline: &mut Timeline, split: &SplitRelink) {
    let main = timeline.background_lane().map(str::to_owned);
    for value in &split.links {
        let tails: Vec<&Clip> = timeline
            .clips
            .iter()
            .map(|clip| &**clip)
            .filter(|clip| !split.before.contains(&clip.id) && time_link(clip) == Some(value))
            .collect();
        let Some(lowest) = tails
            .iter()
            .min_by(|a, b| id_order(&a.id).cmp(&id_order(&b.id)))
        else {
            continue;
        };
        let chosen = tails
            .iter()
            .find(|clip| Some(clip.track_id.as_str()) == main.as_deref())
            .unwrap_or(lowest)
            .id
            .clone();
        let ids: HashSet<String> = tails.iter().map(|clip| clip.id.clone()).collect();
        for clip in timeline.clips_where(|clip| ids.contains(&clip.id)) {
            clip.extra
                .insert(TIME_LINK.to_owned(), Value::String(chosen.clone()));
        }
    }
}
