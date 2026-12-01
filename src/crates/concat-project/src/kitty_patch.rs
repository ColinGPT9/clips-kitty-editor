// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Clips Kitty: `kittyPatch`, a structural change to a project as one
//! command, so one undo step (PATCHES.md, section 16).
//!
//! Clips Kitty changes a clip's layout (its section lanes) and its
//! animation layers by rebuilding lanes and pieces that carry the app's own
//! `kitty*` keys. None of the editor's commands writes those keys, and a
//! batch cannot name an id minted earlier in the same batch, so the
//! rebuild cannot be spelled as a chain of the editor's own commands. A
//! patch is the result itself:
//!
//! - `media`: files for the bin, each under a `new:` ref. A path already in
//!   the bin is that item (as `addMedia` treats it).
//! - per timeline, `tracks` and `clips`, each with `remove` (ids taken off)
//!   and `put` (whole lanes and whole pieces, as the document stores them).
//!   A put naming an existing id replaces it in place; one naming a `new:`
//!   ref is minted here (lanes "t", pieces "c"). A lane put carries `index`,
//!   its place in the timeline's lane list once the patch is done.
//!
//! `new:` refs are resolved in a lane's or piece's `id`, a piece's
//! `trackId` and `mediaId`, and a medium's `ref`, and nowhere else.
//!
//! Order: the media, then the removals (pieces, then lanes), then the lane
//! puts by ascending `index`, then the piece puts. All or nothing, on a
//! staged copy, like `batch`. There is no link expansion (`links.rs`): the
//! patch is the whole result, so a removal never reaches a partner or a
//! caption. Each put piece is settled the way the document reader settles
//! one, and the editor tidies it as it tidies any piece a command wrote.
//!
//! Only for the app's own layout and animation changes, sent to the
//! project on screen through `host.live_apply`: the API's `edit.apply`
//! refuses it (`names_patch`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::commands::{Command, CommandError, IdMint, NewMedia, Outcome};
use crate::model::{Clip, Project, Track};

/// The prefix of a ref the patch mints an id for.
pub const NEW: &str = "new:";

/// The one `kitty*` key a lane may carry: its role in a split layout.
pub const LANE_ROLE: &str = "kittyRole";

/// A file for the bin, under the ref the rest of the patch names it by.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PatchMedia {
    /// The `new:` ref the patch's pieces name it by in `mediaId`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The probed file.
    pub item: NewMedia,
}

/// What a patch changes on one timeline.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct PatchTimeline {
    /// The timeline's id.
    pub id: String,
    /// Its lanes taken off and put.
    #[serde(default)]
    pub tracks: PatchPart,
    /// Its pieces taken off and put.
    #[serde(default)]
    pub clips: PatchPart,
}

/// Ids taken off, and whole items put.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct PatchPart {
    /// The ids taken off.
    #[serde(default)]
    pub remove: Vec<String>,
    /// The items put, each whole, as the document stores it (a lane also
    /// with its `index`).
    #[serde(default)]
    pub put: Vec<Value>,
}

/// Whether `command` is a patch, or a batch holding one at any depth.
pub fn names_patch(command: &Command) -> bool {
    match command {
        Command::KittyPatch { .. } => true,
        Command::Batch { commands } => commands.iter().any(names_patch),
        _ => false,
    }
}

fn refused(reason: impl Into<String>) -> CommandError {
    CommandError::Patch {
        reason: reason.into(),
    }
}

/// Whether two paths name one file, as the bin compares them: the same
/// text, or on Windows the same once case and separators are set aside.
fn same_file(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let fold = |byte: u8| match byte {
        b'\\' => b'/',
        other => other.to_ascii_lowercase(),
    };
    cfg!(windows) && a.len() == b.len() && a.bytes().zip(b.bytes()).all(|(x, y)| fold(x) == fold(y))
}

/// Applies a patch; see the module.
pub(crate) fn apply(
    project: &mut Project,
    mint: &mut IdMint,
    media: Vec<PatchMedia>,
    timelines: Vec<PatchTimeline>,
) -> Result<Outcome, CommandError> {
    let mut staged = project.clone();
    let mut refs: HashMap<String, String> = HashMap::new();
    let mut applied = false;
    for entry in media {
        if !entry.reference.starts_with(NEW) || refs.contains_key(&entry.reference) {
            return Err(refused(format!(
                "A new file needs a ref of its own starting with \"{NEW}\"."
            )));
        }
        let known = staged
            .media
            .iter()
            .find(|item| same_file(&item.path, &entry.item.path))
            .map(|item| item.id.clone());
        let id = match known {
            Some(id) => id,
            None => {
                let outcome = crate::commands::apply(
                    &mut staged,
                    mint,
                    Command::AddMedia { item: entry.item },
                )?;
                applied = true;
                outcome
                    .created_id
                    .ok_or_else(|| refused("A new file did not go into the bin."))?
            }
        };
        refs.insert(entry.reference, id);
    }
    for entry in timelines {
        applied |= patch_timeline(&mut staged, mint, &mut refs, entry)?;
    }
    *project = staged;
    Ok(Outcome {
        created_id: None,
        applied,
    })
}

/// The id a put gives its item: a `new:` ref minted (and remembered), or
/// the existing id it names. The second value says whether it was minted.
fn own_id(
    fields: &mut Map<String, Value>,
    prefix: &str,
    mint: &mut IdMint,
    refs: &mut HashMap<String, String>,
) -> Result<(String, bool), CommandError> {
    let given = match fields.get("id") {
        Some(Value::String(given)) if !given.is_empty() => given.clone(),
        _ => return Err(refused("Every lane and piece in a lane change has an id.")),
    };
    if !given.starts_with(NEW) {
        return Ok((given, false));
    }
    if refs.contains_key(&given) {
        return Err(refused(format!("{given} is put twice.")));
    }
    let id = mint.next(prefix);
    refs.insert(given, id.clone());
    fields.insert("id".to_owned(), Value::String(id.clone()));
    Ok((id, true))
}

/// A piece's `trackId` or `mediaId` given as a `new:` ref, made the id it
/// was minted as.
fn resolve(
    fields: &mut Map<String, Value>,
    key: &str,
    refs: &HashMap<String, String>,
) -> Result<(), CommandError> {
    if let Some(Value::String(given)) = fields.get(key)
        && given.starts_with(NEW)
    {
        let id = refs
            .get(given)
            .ok_or_else(|| refused(format!("{given} is not put in this change.")))?
            .clone();
        fields.insert(key.to_owned(), Value::String(id));
    }
    Ok(())
}

fn object(value: Value) -> Result<Map<String, Value>, CommandError> {
    match value {
        Value::Object(fields) => Ok(fields),
        _ => Err(refused(
            "Every lane and piece in a lane change is an object.",
        )),
    }
}

/// One timeline's part of a patch, on the staged project. Whether it
/// changed anything.
fn patch_timeline(
    project: &mut Project,
    mint: &mut IdMint,
    refs: &mut HashMap<String, String>,
    entry: PatchTimeline,
) -> Result<bool, CommandError> {
    let media: HashSet<String> = project.media.iter().map(|item| item.id.clone()).collect();
    let index = project
        .timelines
        .iter()
        .position(|timeline| timeline.id == entry.id)
        .ok_or_else(|| refused(format!("Timeline {} no longer exists.", entry.id)))?;
    let timeline = Arc::make_mut(&mut project.timelines[index]);
    let mut changed = false;

    for id in &entry.clips.remove {
        let at = timeline
            .clips
            .iter()
            .position(|clip| &clip.id == id)
            .ok_or_else(|| refused(format!("Clip {id} is no longer on the timeline.")))?;
        timeline.clips.remove(at);
        changed = true;
    }
    for id in &entry.tracks.remove {
        let at = timeline
            .tracks
            .iter()
            .position(|track| &track.id == id)
            .ok_or_else(|| refused(format!("Lane {id} no longer exists.")))?;
        timeline.tracks.remove(at);
        changed = true;
    }

    let mut lanes = Vec::with_capacity(entry.tracks.put.len());
    for value in entry.tracks.put {
        let mut fields = object(value)?;
        let index = match fields.remove("index") {
            None | Some(Value::Null) => usize::MAX,
            Some(value) => value
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .ok_or_else(|| refused("A lane's index is a whole number."))?,
        };
        if fields
            .keys()
            .any(|key| key.starts_with("kitty") && key != LANE_ROLE)
        {
            return Err(refused("A lane carries only its role."));
        }
        lanes.push((index, fields));
    }
    // Stable: lanes given the same index keep the order they were given in.
    lanes.sort_by_key(|(index, _)| *index);
    for (index, mut fields) in lanes {
        let (id, minted) = own_id(&mut fields, "t", mint, refs)?;
        let track: Track = serde_json::from_value(Value::Object(fields))
            .map_err(|error| refused(format!("Lane {id} could not be read: {error}")))?;
        match timeline.tracks.iter().position(|track| track.id == id) {
            Some(at) => {
                timeline.tracks.remove(at);
            }
            None if !minted => return Err(refused(format!("Lane {id} no longer exists."))),
            None => {}
        }
        let at = index.min(timeline.tracks.len());
        timeline.tracks.insert(at, track);
        changed = true;
    }

    for value in entry.clips.put {
        let mut fields = object(value)?;
        let (id, minted) = own_id(&mut fields, "c", mint, refs)?;
        resolve(&mut fields, "trackId", refs)?;
        resolve(&mut fields, "mediaId", refs)?;
        let clip: Clip = serde_json::from_value(Value::Object(fields))
            .map_err(|error| refused(format!("Clip {id} could not be read: {error}")))?;
        let clip = crate::doc::settle_clip(clip);
        if !timeline
            .tracks
            .iter()
            .any(|track| track.id == clip.track_id)
        {
            return Err(CommandError::TrackGone);
        }
        if !clip.media_id.is_empty() && !media.contains(&clip.media_id) {
            return Err(CommandError::MediaGone);
        }
        match timeline.clips.iter().position(|clip| clip.id == id) {
            Some(at) => timeline.clips[at] = Arc::new(clip),
            None if minted => timeline.clips.push(Arc::new(clip)),
            None => {
                return Err(refused(format!("Clip {id} is no longer on the timeline.")));
            }
        }
        changed = true;
    }

    if timeline.tracks.is_empty() {
        return Err(CommandError::LastTrack);
    }
    if let Some(left) = timeline.clips.iter().find(|clip| {
        !timeline
            .tracks
            .iter()
            .any(|track| track.id == clip.track_id)
    }) {
        return Err(refused(format!(
            "Clip {} would be left on a lane that is gone.",
            left.id
        )));
    }
    Ok(changed)
}
