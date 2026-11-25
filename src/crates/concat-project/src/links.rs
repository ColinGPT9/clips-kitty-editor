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

use crate::commands::{ClipMove, ClipPatch, Command, CommandError, IdMint, Outcome, apply};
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
}

thread_local! {
    static SCOPE: RefCell<Scope> = RefCell::new(Scope::default());
}

/// Whether `follow_main` must leave `track_id` alone: it holds a member of
/// the linked edit running now, which moves that lane itself.
pub(crate) fn held(track_id: &str) -> bool {
    SCOPE.with(|scope| scope.borrow().held.contains(track_id))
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
            Some(Linked {
                commands: vec![Command::RemoveClips {
                    clip_ids: ids,
                    ripple: *ripple,
                }],
                held,
                split: None,
                unlink_new: None,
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
        }),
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
        }),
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
        }),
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
            })
        }
        Command::MoveClips { moves } => {
            let mut taken: HashSet<String> = moves.iter().map(|m| m.clip_id.clone()).collect();
            let mut all = moves.clone();
            for wanted in moves {
                let Some(clip) = timeline.clip(&wanted.clip_id) else {
                    continue;
                };
                let members = group(timeline, &wanted.clip_id, TIME_LINK);
                if members.len() < 2 {
                    continue;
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
            if all.len() == moves.len() {
                return None;
            }
            Some(Linked {
                commands: vec![Command::MoveClips { moves: all }],
                held: HashSet::new(),
                split: None,
                unlink_new: None,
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

/// Restores the scope an expansion changed, error or not.
struct ExpandGuard {
    expanding: bool,
    held: HashSet<String>,
}

impl Drop for ExpandGuard {
    fn drop(&mut self) {
        SCOPE.with(|scope| {
            let mut scope = scope.borrow_mut();
            scope.expanding = self.expanding;
            scope.held = std::mem::take(&mut self.held);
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
