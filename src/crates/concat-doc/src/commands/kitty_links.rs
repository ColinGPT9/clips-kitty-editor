// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Linked clips (Clips Kitty, PATCHES.md section 10): the pieces of one
//! column of a split layout take timing edits together.
//!
//! A gaming clip is one picture cut into sections (gameplay, webcam, game
//! UI), each its own lane, all copies of the main piece. The app gives the
//! pieces of one column the same `kittyTimeLink` (in the item's residual,
//! see [`crate::kitty`]); clips with the same value in one sequence are a
//! column. Missing, empty or non-string is no link, and a project without
//! links behaves exactly as upstream.
//!
//! [`expand`] runs once, at the top of [`super::apply`], before the
//! command: a delete, a speed or speed curve change, a trim, a split or a
//! move of one piece is made on every piece of its column, in the same
//! step, so one undo takes it all back. Picture edits stay per clip.
//!
//! - A ripple on the sequence's main lane moves the other lanes after it
//!   (the sequence's linkage); a lane holding a piece of the column moves
//!   by its own piece's edit instead, so nothing moves twice ([`Ed::held`]).
//! - An edge dragged with several clips selected is one batch of trims:
//!   each trim in a batch reaches its own column, and a piece the batch
//!   trims itself is trimmed once, by its own trim.
//! - A split's tails get a new link of their own, so later edits on either
//!   side still pair up.
//! - A copy (Duplicate, and Paste, which duplicates) loses the link, so it
//!   does not join its source's column.
//!
//! Titles with the same `kittyLookLink` (every caption of a clip, both
//! speakers' groups) share their look: a style change on one (`updateClip`
//! with a title) lays the fields it changed over each partner's own, so a
//! second speaker's colour stays unless the colour is what changed; the
//! words and per-word looks stay per title. A placement change
//! (`setClipTransform`) sets the same values on all of them.
//!
//! Captions follow the column through upstream's heard captions: a 3.0
//! project's captions are heard in the main piece under them when it is
//! converted ([`crate::kitty::hear_captions`]).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{ClipMove, Command, CommandError, Ed, Edge};
use crate::kitty;
use crate::model::{Content, ItemId, LaneId, Model, Title};

/// The time link's key on an item.
pub const TIME_LINK: &str = "kittyTimeLink";

/// An item's time link, if it has one.
pub fn time_link(m: &Model, id: ItemId) -> Option<String> {
    let item = m.items.get(id)?;
    kitty::get_str(&item.residual, TIME_LINK).filter(|link| !link.is_empty())
}

/// Every item of `id`'s sequence sharing its time link, `id` first; just
/// `id` without one.
fn column(m: &Model, id: ItemId) -> Vec<ItemId> {
    let Some(link) = time_link(m, id) else {
        return vec![id];
    };
    let Some(sequence) = m
        .items
        .get(id)
        .and_then(|item| m.lanes.get(item.lane))
        .map(|lane| lane.sequence)
    else {
        return vec![id];
    };
    let mut out = vec![id];
    for (other, item) in m.items.iter() {
        if other != id
            && m.lanes
                .get(item.lane)
                .is_some_and(|l| l.sequence == sequence)
            && kitty::get_str(&item.residual, TIME_LINK).as_deref() == Some(link.as_str())
        {
            out.push(other);
        }
    }
    out
}

/// `items` with every column partner added, once each, in order.
fn with_partners(m: &Model, items: &[ItemId]) -> Vec<ItemId> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for id in items {
        for member in column(m, *id) {
            if seen.insert(member) {
                out.push(member);
            }
        }
    }
    out
}

/// What [`expand`] found: the command to run, and the lanes the main
/// lane's linkage must leave alone.
pub(crate) struct Plan {
    pub(crate) command: Command,
    pub(crate) held: BTreeSet<LaneId>,
}

/// The lanes of the pieces of `items` other than the sequence's main
/// lane: they move by their own piece's edit.
fn held_lanes(m: &Model, items: &[ItemId]) -> BTreeSet<LaneId> {
    let mut held = BTreeSet::new();
    for id in items {
        let Some(item) = m.items.get(*id) else {
            continue;
        };
        let Some(lane) = m.lanes.get(item.lane) else {
            continue;
        };
        let main = super::place::lanes(m, lane.sequence).first().copied();
        if main != Some(item.lane) {
            held.insert(item.lane);
        }
    }
    held
}

/// The lanes a trim of `item` leaves to the trims of its partners; none
/// without a link. Worked out per trim, since one batch can hold trims of
/// several columns and of clips with no link.
pub(crate) fn held_by_trim(m: &Model, item: ItemId) -> BTreeSet<LaneId> {
    let members = column(m, item);
    if members.len() < 2 {
        return BTreeSet::new();
    }
    held_lanes(m, &members)
}

/// The edges trimmed by the trims of a batch, the batches in it included.
fn trimmed_edges(commands: &[Command], out: &mut BTreeSet<(ItemId, bool)>) {
    for command in commands {
        match command {
            Command::TrimClip { item, edge, .. } => {
                out.insert((*item, *edge == Edge::Head));
            }
            Command::Batch { commands } => trimmed_edges(commands, out),
            _ => {}
        }
    }
}

/// A batch's commands with each trim followed by the same trim of the
/// column partners the batch does not trim itself. `reached` says for
/// which clip a partner was added, so two selected pieces of one column
/// do not both trim a third.
fn trims_with_partners(
    m: &Model,
    commands: &[Command],
    named: &BTreeSet<(ItemId, bool)>,
    reached: &mut BTreeMap<(ItemId, bool), ItemId>,
) -> Vec<Command> {
    let mut out = Vec::with_capacity(commands.len());
    for command in commands {
        match command {
            Command::Batch { commands } => out.push(Command::Batch {
                commands: trims_with_partners(m, commands, named, reached),
            }),
            Command::TrimClip {
                item,
                edge,
                delta,
                ripple,
            } => {
                out.push(command.clone());
                for partner in column(m, *item).into_iter().skip(1) {
                    let key = (partner, *edge == Edge::Head);
                    if named.contains(&key) || *reached.entry(key).or_insert(*item) != *item {
                        continue;
                    }
                    out.push(Command::TrimClip {
                        item: partner,
                        edge: *edge,
                        delta: *delta,
                        ripple: *ripple,
                    });
                }
            }
            _ => out.push(command.clone()),
        }
    }
    out
}

/// The same command for each piece of `item`'s column.
fn per_piece(m: &Model, item: ItemId, make: impl Fn(ItemId) -> Command) -> Option<Plan> {
    let members = column(m, item);
    if members.len() < 2 {
        return None;
    }
    let held = held_lanes(m, &members);
    Some(Plan {
        command: Command::Batch {
            commands: members.into_iter().map(make).collect(),
        },
        held,
    })
}

/// The linked form of `command`, or `None` when it reaches no partner and
/// runs as it is.
pub(crate) fn expand(m: &Model, command: &Command) -> Option<Plan> {
    use Command as C;
    match command {
        C::RemoveClips { items, ripple } => {
            let all = with_partners(m, items);
            (all.len() > items.len()).then(|| Plan {
                command: C::RemoveClips {
                    items: all,
                    ripple: *ripple,
                },
                held: BTreeSet::new(),
            })
        }
        C::SplitClips { items, at } => {
            let all = with_partners(m, items);
            (all.len() > items.len()).then(|| Plan {
                command: C::SplitClips {
                    items: all,
                    at: *at,
                },
                held: BTreeSet::new(),
            })
        }
        C::TrimClip {
            item,
            edge,
            delta,
            ripple,
        } => per_piece(m, *item, |id| C::TrimClip {
            item: id,
            edge: *edge,
            delta: *delta,
            ripple: *ripple,
        }),
        C::Batch { commands } => {
            let mut named = BTreeSet::new();
            trimmed_edges(commands, &mut named);
            let mut reached = BTreeMap::new();
            let commands = trims_with_partners(m, commands, &named, &mut reached);
            (!reached.is_empty()).then_some(Plan {
                command: C::Batch { commands },
                held: BTreeSet::new(),
            })
        }
        C::SetClipSpeed {
            item,
            speed,
            ripple,
        } => per_piece(m, *item, |id| C::SetClipSpeed {
            item: id,
            speed: *speed,
            ripple: *ripple,
        }),
        C::SetClipSpeedCurve {
            item,
            curve,
            ripple,
        } => per_piece(m, *item, |id| C::SetClipSpeedCurve {
            item: id,
            curve: curve.clone(),
            ripple: *ripple,
        }),
        C::MoveClips { moves } => {
            let named: BTreeSet<ItemId> = moves.iter().map(|step| step.item).collect();
            let mut added = Vec::new();
            let mut seen = named.clone();
            for step in moves {
                let Some(item) = m.items.get(step.item) else {
                    continue;
                };
                let by = step.start - item.start;
                for partner in column(m, step.item).into_iter().skip(1) {
                    if !seen.insert(partner) {
                        continue;
                    }
                    if let Some(other) = m.items.get(partner) {
                        added.push(ClipMove {
                            item: partner,
                            start: other.start + by,
                            lane: None,
                        });
                    }
                }
            }
            if added.is_empty() {
                return None;
            }
            let mut all = moves.clone();
            all.extend(added);
            Some(Plan {
                command: C::MoveClips { moves: all },
                held: BTreeSet::new(),
            })
        }
        C::UpdateClip { item, patch } => {
            let new = patch.title.as_ref()?;
            let old = title_of(m, *item)?;
            let partners = look_partners(m, *item);
            if partners.is_empty() || !look_differs(old, new) {
                return None;
            }
            let mut commands = vec![command.clone()];
            for partner in partners {
                let Some(theirs) = title_of(m, partner) else {
                    continue;
                };
                let mut title = theirs.clone();
                lay_look(old, new, &mut title);
                if &title != theirs {
                    commands.push(C::UpdateClip {
                        item: partner,
                        patch: super::ItemPatch {
                            title: Some(title),
                            ..Default::default()
                        },
                    });
                }
            }
            Some(Plan {
                command: C::Batch { commands },
                held: BTreeSet::new(),
            })
        }
        C::SetClipTransform {
            item,
            offset_x,
            offset_y,
            rotation,
            scale,
            stretch_x,
            stretch_y,
        } => {
            let partners = look_partners(m, *item);
            if partners.is_empty() {
                return None;
            }
            let mut commands = vec![command.clone()];
            commands.extend(partners.into_iter().map(|partner| C::SetClipTransform {
                item: partner,
                offset_x: *offset_x,
                offset_y: *offset_y,
                rotation: *rotation,
                scale: *scale,
                stretch_x: *stretch_x,
                stretch_y: *stretch_y,
            }));
            Some(Plan {
                command: C::Batch { commands },
                held: BTreeSet::new(),
            })
        }
        _ => None,
    }
}

/// The look link's key on a title.
pub const LOOK_LINK: &str = "kittyLookLink";

/// A title's words and look, when the item is a title.
fn title_of(m: &Model, id: ItemId) -> Option<&Title> {
    match &m.items.get(id)?.content {
        Content::Title(title) => Some(title),
        _ => None,
    }
}

/// The other titles of `id`'s sequence sharing its look link; none
/// without one.
fn look_partners(m: &Model, id: ItemId) -> Vec<ItemId> {
    let Some(item) = m.items.get(id) else {
        return Vec::new();
    };
    if title_of(m, id).is_none() {
        return Vec::new();
    }
    let Some(link) = kitty::get_str(&item.residual, LOOK_LINK).filter(|l| !l.is_empty()) else {
        return Vec::new();
    };
    let Some(sequence) = m.lanes.get(item.lane).map(|lane| lane.sequence) else {
        return Vec::new();
    };
    m.items
        .iter()
        .filter(|(other, theirs)| {
            *other != id
                && matches!(theirs.content, Content::Title(_))
                && m.lanes
                    .get(theirs.lane)
                    .is_some_and(|l| l.sequence == sequence)
                && kitty::get_str(&theirs.residual, LOOK_LINK).as_deref() == Some(link.as_str())
        })
        .map(|(other, _)| other)
        .collect()
}

/// Every field of a title's look, by name: all but its words (`content`,
/// `words`) and its per-word looks (`runs`), which stay per title.
macro_rules! look_fields {
    ($each:ident) => {
        $each!(
            font_family,
            font_size,
            font_weight,
            italic,
            underline,
            strikethrough,
            color,
            opacity,
            align,
            case,
            line_height,
            tracking,
            max_width,
            max_height,
            stroke_color,
            stroke_width,
            shadow,
            plate,
            plate_padding_x,
            plate_padding_y,
            plate_radius,
            word_looks
        )
    };
}

/// Whether `new` changes any field of `old`'s look.
fn look_differs(old: &Title, new: &Title) -> bool {
    macro_rules! any {
        ($($field:ident),*) => { false $(|| old.$field != new.$field)* };
    }
    look_fields!(any)
}

/// The fields `new` changed from `old`, laid over `title`: a second
/// speaker's own colour stays unless the colour itself was changed.
fn lay_look(old: &Title, new: &Title, title: &mut Title) {
    macro_rules! lay {
        ($($field:ident),*) => {
            $(if old.$field != new.$field {
                title.$field.clone_from(&new.$field);
            })*
        };
    }
    look_fields!(lay);
}

impl Ed<'_> {
    /// After a split, each tail (an item the split made that carries a
    /// time link) gets a new link, shared by the tails of its column, so
    /// the halves are two columns. A copy (`duplicateClips`, which Paste
    /// uses too) and a freeze frame's new pieces lose the link, so they
    /// join no column. Every other command, the app's `kittyPatch`
    /// included, leaves links as they are.
    pub(crate) fn kitty_relink(&mut self, command: &Command) -> Result<(), CommandError> {
        let split = match command {
            Command::SplitClips { .. } => true,
            Command::DuplicateClips { .. } | Command::FreezeFrame { .. } => false,
            _ => return Ok(()),
        };
        let made: Vec<ItemId> = self
            .out
            .minted
            .iter()
            .filter_map(|id| id.typed::<ItemId>())
            .filter(|id| self.d.items.contains(*id))
            .collect();
        for id in made {
            let Some(link) = time_link(self.d, id) else {
                continue;
            };
            let value = split.then(|| {
                let at = self.d.items.get(id).map_or(0, |item| item.start.get());
                Value::String(format!("{link}@{at}"))
            });
            self.update(id, |item| {
                kitty::set(&mut item.residual, TIME_LINK, value.as_ref())
            })?;
        }
        Ok(())
    }
}

/// The roles of a split layout's main section, the picture the others are
/// cut from (the app's `sections.py`).
const MAIN_ROLES: &[&str] = &["game", "picture"];

/// Makes every caption of a converted 3.0 project heard in the piece under
/// it, so it follows that piece through cuts, deletes, trims, speed
/// changes and moves as a 3.0 caption followed its column. A caption is a
/// title with a `kittyLookLink` (the app writes one on every caption,
/// never on the hook or the watermark); the piece is a time-linked cut of
/// a file in the same sequence that wholly covers it, a main section
/// (`kittyRole` game or picture) before any other, then the lowest lane.
/// A caption already heard, or that no one piece covers (one running
/// across a cut), is left as it is. Returns how many it made heard.
pub fn hear_captions(m: &mut Model) -> usize {
    let mut pieces: Vec<(ItemId, LaneId, i64, i64, bool, usize)> = Vec::new();
    let mut captions: Vec<(ItemId, LaneId, crate::time::Tick, crate::time::TickLen)> = Vec::new();
    for (id, item) in m.items.iter() {
        match &item.content {
            Content::Media(_) if time_link(m, id).is_some() => {
                let Some(end) = item.end() else { continue };
                let Some(lane) = m.lanes.get(item.lane) else {
                    continue;
                };
                let order = super::place::lanes(m, lane.sequence)
                    .iter()
                    .position(|l| *l == item.lane)
                    .unwrap_or(usize::MAX);
                let main = kitty::get_str(&item.residual, "kittyRole")
                    .is_some_and(|role| MAIN_ROLES.contains(&role.as_str()));
                pieces.push((id, item.lane, item.start.get(), end.get(), main, order));
            }
            Content::Title(_)
                if item.heard.is_none()
                    && kitty::get_str(&item.residual, "kittyLookLink")
                        .is_some_and(|link| !link.is_empty()) =>
            {
                captions.push((id, item.lane, item.start, item.len));
            }
            _ => {}
        }
    }
    let mut made = 0;
    for (caption, lane, start, len) in captions {
        let end = start.get() + len.get();
        let sequence = m.lanes.get(lane).map(|l| l.sequence);
        let best = pieces
            .iter()
            .filter(|(_, piece_lane, from, to, _, _)| {
                *from <= start.get()
                    && *to >= end
                    && m.lanes.get(*piece_lane).map(|l| l.sequence) == sequence
            })
            .min_by_key(|(_, _, _, _, main, order)| (!*main, *order))
            .map(|(id, ..)| *id);
        let Some(piece) = best else { continue };
        let Some(heard) = super::heard::heard_at(m, piece, lane, start, len) else {
            continue;
        };
        if m.items
            .update(caption, |item| item.heard = Some(heard))
            .is_ok()
        {
            made += 1;
        }
    }
    made
}
