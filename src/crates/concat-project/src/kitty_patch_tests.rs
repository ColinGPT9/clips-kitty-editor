// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! `kittyPatch` through the editor, so undo is real (kitty_patch.rs).

use std::sync::Arc;

use serde_json::{Value, json};

use crate::commands::NewMedia;
use crate::doc::DocumentSettings;
use crate::kitty_patch::names_patch;
use crate::links::{LOOK_LINK, TIME_LINK};
use crate::model::{Clip, ClipKind, MediaKind, TextStyle, Track};
use crate::{Command, CommandError, Editor, to_document};

fn file(path: &str) -> NewMedia {
    NewMedia {
        path: path.to_owned(),
        name: path.trim_start_matches('/').to_owned(),
        duration: Some(100.0),
        kind: MediaKind::Video,
        width: Some(1920),
        height: Some(1080),
        frame_rate: Some(30.0),
        frame_rate_fraction: Some("30/1".to_owned()),
        video_codec: Some("h264".to_owned()),
        audio_codec: Some("aac".to_owned()),
        has_audio: true,
        audio_tracks: Vec::new(),
        origin: None,
        color_space: Default::default(),
    }
}

fn settings() -> DocumentSettings {
    DocumentSettings {
        name: "patch".to_owned(),
        width: 1080,
        height: 1920,
        rate_num: 30,
        rate_den: 1,
        canvas: [0, 0, 0, 255],
    }
}

/// A gaming clip in small: the main lane T1, a section lane T2 tagged
/// `cam` whose pieces are time-linked to the main pieces, and a caption
/// lane T3 whose captions share a look link.
fn fixture() -> Editor {
    let mut editor = Editor::new();
    let media = editor
        .apply(Command::AddMedia {
            item: file("/game.mp4"),
        })
        .unwrap()
        .created_id
        .unwrap();
    let mut project = editor.project().clone();
    let timeline = project.active_mut();
    timeline.tracks = Vec::new();
    for id in ["T1", "T2", "T3"] {
        let mut track = Track {
            id: id.to_owned(),
            ..Track::default()
        };
        if id == "T2" {
            track
                .extra
                .insert("kittyRole".to_owned(), Value::String("cam".to_owned()));
        }
        timeline.tracks.push(track);
    }
    timeline.clips = Vec::new();
    for column in 0..2 {
        let start = column as f64 * 2.0;
        for (lane, track) in ["T1", "T2"].iter().enumerate() {
            let mut clip = Clip::blank(
                format!("c{}", 100 + lane * 10 + column),
                *track,
                ClipKind::Video,
                "game",
                start,
                2.0,
            );
            clip.media_id = media.clone();
            clip.source_start = 10.0 + start;
            clip.extra.insert(
                TIME_LINK.to_owned(),
                Value::String(format!("c{}", 100 + column)),
            );
            timeline.clips.push(Arc::new(clip));
        }
        let mut caption = Clip::blank(
            format!("c{}", 200 + column),
            "T3",
            ClipKind::Text,
            "words",
            start + 0.5,
            1.0,
        );
        caption.text = Some(TextStyle {
            content: format!("words {column}"),
            ..TextStyle::default()
        });
        caption
            .extra
            .insert(LOOK_LINK.to_owned(), Value::String("captions".to_owned()));
        timeline.clips.push(Arc::new(caption));
    }
    Editor::from_document(&to_document(&settings(), &project)).unwrap()
}

fn document(editor: &Editor) -> Value {
    to_document(&settings(), editor.project())
}

fn patch(value: Value) -> Command {
    serde_json::from_value(value).expect("a kittyPatch reads")
}

fn timeline_id(editor: &Editor) -> String {
    editor.project().active().id.clone()
}

fn clip_json(editor: &Editor, id: &str) -> Value {
    serde_json::to_value(editor.project().active().clip(id).unwrap()).unwrap()
}

#[test]
fn kitty_patch_reads_as_a_command_and_writes_back_the_same() {
    let command = patch(json!({
        "op": "kittyPatch",
        "media": [{"ref": "new:m1", "item": serde_json::to_value(file("/cam.mp4")).unwrap()}],
        "timelines": [{"id": "TL1", "tracks": {"remove": ["T2"]}, "clips": {"put": []}}]
    }));
    let Command::KittyPatch { media, timelines } = &command else {
        panic!("not a patch: {command:?}");
    };
    assert_eq!(media[0].reference, "new:m1");
    assert_eq!(timelines[0].tracks.remove, vec!["T2".to_owned()]);
    let again: Command =
        serde_json::from_value(serde_json::to_value(&command).unwrap()).expect("round trip");
    assert_eq!(again, command);
    // Both parts may be left out.
    patch(json!({"op": "kittyPatch"}));
}

#[test]
fn kitty_patch_refs_are_minted_and_resolved() {
    let mut editor = fixture();
    let tl = timeline_id(&editor);
    let mut piece = clip_json(&editor, "c110");
    piece["id"] = json!("new:c1");
    piece["trackId"] = json!("new:t1");
    piece["mediaId"] = json!("new:m1");
    piece["start"] = json!(7.0);
    piece["kittyTimeLink"] = json!("c100");
    let outcome = editor
        .apply(patch(json!({
            "op": "kittyPatch",
            "media": [{"ref": "new:m1", "item": serde_json::to_value(file("/cam.mp4")).unwrap()}],
            "timelines": [{"id": tl,
                "tracks": {"put": [{"id": "new:t1", "index": 1, "visible": true, "muted": false, "kittyRole": "cam2"}]},
                "clips": {"put": [piece]}}]
        })))
        .expect("applies");
    assert!(outcome.applied);
    let project = editor.project();
    let added = project
        .media
        .iter()
        .find(|item| item.path == "/cam.mp4")
        .expect("the new file is in the bin");
    assert!(!added.id.starts_with("new:"));
    let timeline = project.active();
    let lane = &timeline.tracks[1];
    assert!(!lane.id.starts_with("new:"), "the lane got a real id");
    assert_eq!(lane.extra.get("kittyRole"), Some(&json!("cam2")));
    assert_eq!(timeline.tracks.len(), 4);
    let new_piece = timeline
        .clips
        .iter()
        .find(|clip| clip.start == 7.0)
        .expect("the new piece is on the timeline");
    assert!(new_piece.id.starts_with('c') && !new_piece.id.starts_with("new:"));
    assert_eq!(new_piece.track_id, lane.id);
    assert_eq!(new_piece.media_id, added.id);
    assert_eq!(new_piece.extra.get(TIME_LINK), Some(&json!("c100")));
}

#[test]
fn kitty_patch_lanes_land_at_their_index_in_order() {
    let mut editor = fixture();
    let tl = timeline_id(&editor);
    editor
        .apply(patch(json!({
            "op": "kittyPatch",
            "timelines": [{"id": tl,
                "tracks": {"remove": [], "put": [
                    {"id": "new:b", "index": 3, "kittyRole": "game"},
                    {"id": "new:a", "index": 1, "kittyRole": "cam"}
                ]}}]
        })))
        .expect("applies");
    let roles: Vec<Option<&Value>> = editor
        .project()
        .active()
        .tracks
        .iter()
        .map(|track| track.extra.get("kittyRole"))
        .collect();
    assert_eq!(
        roles,
        vec![
            None,
            Some(&json!("cam")),
            Some(&json!("cam")),
            Some(&json!("game")),
            None
        ]
    );
}

#[test]
fn kitty_patch_put_by_id_replaces_a_piece_whole() {
    let mut editor = fixture();
    let tl = timeline_id(&editor);
    let before = editor.project().active().clip("c111").unwrap().clone();
    let mut piece = clip_json(&editor, "c110");
    piece["start"] = json!(9.0);
    piece["opacity"] = json!(0.5);
    piece.as_object_mut().unwrap().remove(TIME_LINK);
    editor
        .apply(patch(json!({
            "op": "kittyPatch",
            "timelines": [{"id": tl, "clips": {"put": [piece]}}]
        })))
        .expect("applies");
    let timeline = editor.project().active();
    let replaced = timeline.clip("c110").unwrap();
    assert_eq!(replaced.start, 9.0);
    assert_eq!(replaced.opacity, 0.5);
    assert!(
        replaced.extra.get(TIME_LINK).is_none(),
        "whole: a key left out is gone"
    );
    assert_eq!(
        timeline
            .clips
            .iter()
            .filter(|clip| clip.id == "c110")
            .count(),
        1
    );
    assert_eq!(timeline.clip("c111").unwrap(), &before, "others untouched");
}

#[test]
fn kitty_patch_unknown_media_lanes_and_refs_are_refused() {
    let tl = timeline_id(&fixture());
    let cases = [
        (json!({"mediaId": "m999"}), "media"),
        (json!({"trackId": "T9"}), "lane"),
        (json!({"trackId": "new:t404"}), "ref"),
    ];
    for (change, what) in cases {
        let mut editor = fixture();
        let before = document(&editor);
        let mut piece = clip_json(&editor, "c110");
        piece["id"] = json!("new:c1");
        for (key, value) in change.as_object().unwrap() {
            piece[key] = value.clone();
        }
        let refused = editor
            .apply(patch(json!({
                "op": "kittyPatch",
                "timelines": [{"id": tl, "clips": {"put": [piece]}}]
            })))
            .expect_err(what);
        match what {
            "media" => assert_eq!(refused, CommandError::MediaGone),
            "lane" => assert_eq!(refused, CommandError::TrackGone),
            _ => assert!(matches!(refused, CommandError::Patch { .. })),
        }
        assert_eq!(document(&editor), before, "{what}: nothing changed");
        assert!(!editor.can_undo());
    }
    let mut editor = fixture();
    for bad in [
        json!({"op": "kittyPatch", "timelines": [{"id": "tl404"}]}),
        json!({"op": "kittyPatch", "timelines": [{"id": tl, "clips": {"remove": ["c999"]}}]}),
        json!({"op": "kittyPatch", "timelines": [{"id": tl, "tracks": {"remove": ["T9"]}}]}),
        json!({"op": "kittyPatch", "timelines": [{"id": tl, "tracks": {"put": [{"id": "T9", "index": 0}]}}]}),
        json!({"op": "kittyPatch", "timelines": [{"id": tl, "clips": {"put": [{"id": "c999", "trackId": "T1"}]}}]}),
        json!({"op": "kittyPatch", "timelines": [{"id": tl, "clips": {"put": [{"trackId": "T1"}]}}]}),
        json!({"op": "kittyPatch", "timelines": [{"id": tl, "tracks": {"put": [{"id": "new:t", "index": -1}]}}]}),
        json!({"op": "kittyPatch", "media": [{"ref": "m5", "item": serde_json::to_value(file("/x.mp4")).unwrap()}]}),
    ] {
        let before = document(&editor);
        let refused = editor.apply(patch(bad.clone()));
        assert!(refused.is_err(), "refused: {bad}");
        assert_eq!(document(&editor), before);
    }
}

#[test]
fn kitty_patch_a_lane_carries_only_its_role() {
    let mut editor = fixture();
    let tl = timeline_id(&editor);
    let refused = editor
        .apply(patch(json!({
            "op": "kittyPatch",
            "timelines": [{"id": tl, "tracks": {"put": [
                {"id": "new:t1", "index": 0, "kittyRole": "cam", "kittyAnimation": "x"}
            ]}}]
        })))
        .expect_err("refused");
    assert!(matches!(refused, CommandError::Patch { .. }));
}

#[test]
fn kitty_patch_is_all_or_nothing() {
    let mut editor = fixture();
    let tl = timeline_id(&editor);
    let before = document(&editor);
    // The removal is fine, the second timeline entry is not: neither lands.
    let refused = editor.apply(patch(json!({
        "op": "kittyPatch",
        "media": [{"ref": "new:m1", "item": serde_json::to_value(file("/cam.mp4")).unwrap()}],
        "timelines": [
            {"id": tl, "clips": {"remove": ["c110", "c111"]}, "tracks": {"remove": ["T2"]}},
            {"id": "tl404"}
        ]
    })));
    assert!(refused.is_err());
    assert_eq!(document(&editor), before);
}

#[test]
fn kitty_patch_leaves_no_piece_on_a_lane_that_is_gone() {
    let mut editor = fixture();
    let tl = timeline_id(&editor);
    let refused = editor
        .apply(patch(json!({
            "op": "kittyPatch",
            "timelines": [{"id": tl, "tracks": {"remove": ["T2"]}}]
        })))
        .expect_err("c110 and c111 would be left behind");
    assert!(matches!(refused, CommandError::Patch { .. }));
}

#[test]
fn kitty_patch_is_one_undo_step_and_undo_gives_the_document_back() {
    let mut editor = fixture();
    let tl = timeline_id(&editor);
    let before = serde_json::to_string(&document(&editor)).unwrap();
    let mut piece = clip_json(&editor, "c110");
    piece["id"] = json!("new:c1");
    piece["trackId"] = json!("new:t1");
    editor
        .apply(patch(json!({
            "op": "kittyPatch",
            "media": [{"ref": "new:m1", "item": serde_json::to_value(file("/cam.mp4")).unwrap()}],
            "timelines": [{"id": tl,
                "clips": {"remove": ["c110", "c111"], "put": [piece]},
                "tracks": {"remove": ["T2"], "put": [{"id": "new:t1", "index": 1, "kittyRole": "game"}]}}]
        })))
        .expect("applies");
    let after = serde_json::to_string(&document(&editor)).unwrap();
    assert_ne!(after, before);
    assert!(editor.undo(), "one step back");
    assert_eq!(
        serde_json::to_string(&document(&editor)).unwrap(),
        before,
        "byte for byte"
    );
    assert!(!editor.can_undo(), "it was one step");
    assert!(editor.redo());
    assert_eq!(serde_json::to_string(&document(&editor)).unwrap(), after);
}

#[test]
fn kitty_patch_removal_on_a_linked_piece_leaves_partners_and_captions() {
    let mut editor = fixture();
    let tl = timeline_id(&editor);
    let partner = editor.project().active().clip("c110").unwrap().clone();
    let caption = editor.project().active().clip("c200").unwrap().clone();
    editor
        .apply(patch(json!({
            "op": "kittyPatch",
            "timelines": [{"id": tl, "clips": {"remove": ["c100"]}}]
        })))
        .expect("applies");
    let timeline = editor.project().active();
    assert!(timeline.clip("c100").is_none());
    assert_eq!(
        timeline.clip("c110").unwrap(),
        &partner,
        "no link expansion"
    );
    assert_eq!(timeline.clip("c200").unwrap(), &caption);
}

#[test]
fn kitty_patch_a_file_already_in_the_bin_is_that_item() {
    let mut editor = fixture();
    let tl = timeline_id(&editor);
    let known = editor.project().media[0].id.clone();
    let mut piece = clip_json(&editor, "c110");
    piece["id"] = json!("new:c1");
    piece["mediaId"] = json!("new:m1");
    piece["start"] = json!(20.0);
    editor
        .apply(patch(json!({
            "op": "kittyPatch",
            "media": [{"ref": "new:m1", "item": serde_json::to_value(file("/game.mp4")).unwrap()}],
            "timelines": [{"id": tl, "clips": {"put": [piece]}}]
        })))
        .expect("applies");
    assert_eq!(editor.project().media.len(), 1, "no second item");
    let added = editor
        .project()
        .active()
        .clips
        .iter()
        .find(|clip| clip.start == 20.0)
        .unwrap()
        .clone();
    assert_eq!(added.media_id, known);
}

#[test]
fn kitty_patch_is_found_inside_batches() {
    let inner = patch(json!({"op": "kittyPatch"}));
    assert!(names_patch(&inner));
    let nested = Command::Batch {
        commands: vec![Command::Batch {
            commands: vec![inner],
        }],
    };
    assert!(names_patch(&nested));
    assert!(!names_patch(&Command::AddTrack { bottom: false }));
}
