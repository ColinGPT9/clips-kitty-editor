// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Clips Kitty's settling of an imported 3.0 project (PATCHES.md, "The
//! project model"). Run once by [`crate::import`], on the new model before
//! it becomes a document, so every path that converts an earlier edit (the
//! window, `--embed`, the headless API, the MCP server) gives the same
//! result.
//!
//! 1. Every `kitty*` key the importer kept under `imported` is lifted to
//!    the record's top level, with the value it had in 3.0
//!    (`concat_doc::kitty::lift`). Upstream fields stay under `imported`.
//! 2. Each sequence is stamped `kittyWas: "<its timeline's id in the
//!    earlier file>"`, so Clips Kitty can move the ids it stored (a
//!    language's tab, the source tab) onto the new ones.
//! 3. Every caption is made heard in the piece under it
//!    (`concat_doc::commands::hear_captions`), so it follows its column
//!    through cuts, deletes, trims, speed changes and moves (section 10).
//! 4. The notes that only said a `kitty*` key was kept are dropped, and a
//!    note naming ours among others names the others only: the
//!    earlier-project notice counts real approximations.
//!
//! The overflow lanes the importer makes for clips that overlapped on one
//! track get that track's `kitty*` keys too (a hook in `timeline.rs` that
//! calls [`ours_only`]).

use std::collections::BTreeMap;

use concat_doc::file::Note;
use concat_doc::kitty;
use concat_doc::model::{Raw, Residual, SequenceId};
use serde_json::Value;

use crate::build::Build;

/// The key a sequence carries its earlier timeline's id under.
pub const WAS: &str = "kittyWas";

/// The end of the importer's note for kept fields.
const KEPT_TAIL: &str = ", which this version has no place for";
const KEPT_HEAD: &str = "kept ";

/// Settles the model of an imported project; see the module's docs.
pub(crate) fn settle(build: &mut Build, sequences: &BTreeMap<String, SequenceId>) {
    let model = &mut build.model;
    let ids: Vec<_> = model.items.ids().collect();
    for id in ids {
        let _ = model.items.update(id, |item| {
            kitty::lift(&mut item.residual);
        });
    }
    let ids: Vec<_> = model.lanes.ids().collect();
    for id in ids {
        let _ = model.lanes.update(id, |lane| {
            kitty::lift(&mut lane.residual);
        });
    }
    let ids: Vec<_> = model.media.ids().collect();
    for id in ids {
        let _ = model.media.update(id, |media| {
            kitty::lift(&mut media.residual);
        });
    }
    kitty::lift(&mut model.residual);
    for (old, sequence) in sequences {
        let raw = build.raw(&Value::String(old.clone()));
        let _ = build.model.sequences.update(*sequence, |s| {
            kitty::lift(&mut s.residual);
            s.residual.fields.retain(|(name, _)| name != WAS);
            s.residual.fields.push((WAS.to_owned(), raw));
        });
    }
    concat_doc::commands::hear_captions(&mut build.model);
    build.notes = settle_notes(std::mem::take(&mut build.notes));
}

/// The notes without what they said of Clips Kitty's own keys.
fn settle_notes(notes: Vec<Note>) -> Vec<Note> {
    notes
        .into_iter()
        .filter_map(|note| {
            let Some(names) = note
                .what
                .strip_prefix(KEPT_HEAD)
                .and_then(|rest| rest.strip_suffix(KEPT_TAIL))
            else {
                return Some(note);
            };
            let others: Vec<&str> = names
                .split(", ")
                .filter(|name| !kitty::is_kitty(name))
                .collect();
            if others.is_empty() {
                None
            } else {
                Some(Note {
                    place: note.place,
                    what: format!("{KEPT_HEAD}{}{KEPT_TAIL}", others.join(", ")),
                })
            }
        })
        .collect()
}

/// Only Clips Kitty's keys of a residual, at the top level: what an
/// overflow lane of a track takes from the track's first lane.
pub(crate) fn ours_only(residual: &Residual) -> Residual {
    Residual {
        fields: kitty::all(residual)
            .into_iter()
            .map(|(name, value)| (name, Raw(value.to_string())))
            .collect(),
        derived: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn note(place: &str, what: &str) -> Note {
        Note {
            place: place.to_owned(),
            what: what.to_owned(),
        }
    }

    #[test]
    fn notes_of_our_keys_alone_go_and_mixed_ones_name_the_rest() {
        let kept = settle_notes(vec![
            note(
                "clip c1",
                "kept kittyRole, kittyTimeLink, which this version has no place for",
            ),
            note(
                "clip c2",
                "kept glow, kittyBlend, which this version has no place for",
            ),
            note("clip c3", "its speed was rounded"),
        ]);
        assert_eq!(kept.len(), 2);
        assert_eq!(
            kept[0].what,
            "kept glow, which this version has no place for"
        );
        assert_eq!(kept[1].what, "its speed was rounded");
    }

    /// A 3.0 project as the app and the 3.0 editor wrote it: our keys on
    /// the document, a track, clips (two overlapping on one track) and two
    /// timelines.
    fn three_oh() -> String {
        json!({
            "concat": "0.1.0", "version": 2, "name": "clip",
            "kittyPhonePreview": true,
            "media": [],
            "activeTimelineId": "tl_main",
            "timelines": [
                {"id": "tl_main", "name": "Main",
                 "video": {"width": 1080, "height": 1920, "rateNum": 30, "rateDen": 1},
                 "tracks": [{"id": "T1", "kittyRole": "main"}, {"id": "T2", "kittyRole": "anim"}],
                 "clips": [
                    {"id": "c1", "trackId": "T2", "kind": "text", "start": 0.0, "duration": 2.0,
                     "text": {"content": "a"}, "kittyAnimation": {"id": "x"}, "kittyBlend": "display"},
                    {"id": "c2", "trackId": "T2", "kind": "text", "start": 1.0, "duration": 2.0,
                     "text": {"content": "b"}, "kittyTimeLink": "s1"}
                 ]},
                {"id": "tl_es", "name": "Spanish",
                 "video": {"width": 1080, "height": 1920, "rateNum": 30, "rateDen": 1},
                 "tracks": [{"id": "T1"}], "clips": []}
            ]
        })
        .to_string()
    }

    #[test]
    fn a_3_0_project_keeps_every_key_at_the_top_and_its_tab_ids() {
        let imported = crate::import(&three_oh()).expect("imports");
        let model = imported.document.tables();
        assert_eq!(
            kitty::get(&model.residual, "kittyPhonePreview"),
            Some(json!(true))
        );
        assert!(model.residual.fields.iter().all(|(n, _)| n != "imported"));
        for (old, id) in &imported.sequences {
            let s = model.sequences.get(*id).expect("a sequence");
            assert_eq!(
                kitty::get_str(&s.residual, WAS).as_deref(),
                Some(old.as_str())
            );
        }
        let mut blends = 0;
        let mut links = 0;
        for (_, item) in model.items.iter() {
            if kitty::get_str(&item.residual, "kittyBlend").as_deref() == Some("display") {
                assert_eq!(
                    kitty::get(&item.residual, "kittyAnimation"),
                    Some(json!({"id": "x"}))
                );
                assert!(item.residual.fields.iter().any(|(n, _)| n == "kittyBlend"));
                blends += 1;
            }
            if kitty::get_str(&item.residual, "kittyTimeLink").as_deref() == Some("s1") {
                links += 1;
            }
        }
        assert_eq!((blends, links), (1, 1));
        // The two overlapping clips of T2 are on two lanes; both say "anim".
        let anim = model
            .lanes
            .iter()
            .filter(|(_, lane)| {
                kitty::get_str(&lane.residual, "kittyRole").as_deref() == Some("anim")
            })
            .count();
        assert_eq!(anim, 2, "the overflow lane keeps the track's role");
        assert!(
            imported.notes.iter().all(|n| !n.what.contains("kitty")),
            "{:?}",
            imported.notes
        );
    }
}
