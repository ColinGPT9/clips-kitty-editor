// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Linked clips through the editor (so undo is real): a gaming clip's split
//! layout, four lanes of copies with each column time-linked, and a caption
//! lane over it; see `links.rs`.

use std::sync::Arc;

use serde_json::Value;

use crate::commands::{ClipMove, ClipPatch, NewMedia, TrimEdge};
use crate::doc::DocumentSettings;
use crate::links::{LOOK_LINK, TIME_LINK, look_link, time_link};
use crate::model::{Clip, ClipKind, MediaKind, TextStyle, Track};
use crate::{Command, Editor, from_document, to_document};

const TIGHT: f64 = 1e-9;
/// The picture lanes: the main lane first (lowest), three sections above.
const LANES: [&str; 4] = ["T1", "T2", "T3", "T4"];
const CAPTIONS: &str = "T5";

fn footage() -> NewMedia {
    NewMedia {
        path: "/game.mp4".to_owned(),
        name: "game.mp4".to_owned(),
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
        name: "links".to_owned(),
        width: 1080,
        height: 1920,
        rate_num: 30,
        rate_den: 1,
        canvas: [0, 0, 0, 255],
    }
}

/// The piece of `column` on lane `lane` (0 is the main lane).
fn piece(lane: usize, column: usize) -> String {
    format!("c{}", 100 + lane * 10 + column)
}

fn caption(column: usize) -> String {
    format!("c{}", 200 + column)
}

/// Three two-second pieces per lane at 0, 2 and 4, each column sharing a
/// time link (the main piece's id) when `time` is set, and a caption at
/// 0.5 s into each column, sharing a look link when `look` is set.
fn fixture(time: bool, look: bool) -> Editor {
    let mut editor = Editor::new();
    let media = editor
        .apply(Command::AddMedia { item: footage() })
        .unwrap()
        .created_id
        .unwrap();
    let mut project = editor.project().clone();
    let timeline = project.active_mut();
    timeline.tracks.push(Track {
        id: CAPTIONS.to_owned(),
        ..Track::default()
    });
    for (lane, track) in LANES.iter().enumerate() {
        for column in 0..3 {
            let start = column as f64 * 2.0;
            let mut clip = Clip::blank(
                piece(lane, column),
                *track,
                ClipKind::Video,
                "game",
                start,
                2.0,
            );
            clip.media_id = media.clone();
            clip.source_start = 10.0 + start;
            if time {
                clip.extra
                    .insert(TIME_LINK.to_owned(), Value::String(piece(0, column)));
            }
            timeline.clips.push(Arc::new(clip));
        }
    }
    for column in 0..3 {
        let start = column as f64 * 2.0 + 0.5;
        let mut clip = Clip::blank(
            caption(column),
            CAPTIONS,
            ClipKind::Text,
            "words",
            start,
            1.0,
        );
        clip.text = Some(TextStyle {
            content: format!("words {column}"),
            ..TextStyle::default()
        });
        if look {
            clip.extra
                .insert(LOOK_LINK.to_owned(), Value::String("captions".to_owned()));
        }
        timeline.clips.push(Arc::new(clip));
    }
    let editor = Editor::from_document(&to_document(&settings(), &project)).unwrap();
    assert_eq!(editor.project().active().background_lane(), Some("T1"));
    editor
}

fn get(editor: &Editor, id: &str) -> Clip {
    editor.project().active().clip(id).unwrap().clone()
}

fn has(editor: &Editor, id: &str) -> bool {
    editor.project().active().clip(id).is_some()
}

/// A lane's pieces as (start, duration), in time order.
fn lane(editor: &Editor, track: &str) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = editor
        .project()
        .active()
        .clips
        .iter()
        .filter(|clip| clip.track_id == track)
        .map(|clip| (clip.start, clip.duration))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    spans
}

fn same(a: &[(f64, f64)], b: &[(f64, f64)]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| (x.0 - y.0).abs() < 1e-6 && (x.1 - y.1).abs() < 1e-6)
}

/// Every picture lane equals the main lane, and none has overlapping
/// pieces.
fn aligned(editor: &Editor) -> Vec<(f64, f64)> {
    let main = lane(editor, LANES[0]);
    for track in LANES {
        let spans = lane(editor, track);
        assert!(same(&spans, &main), "{track}: {spans:?} vs main {main:?}");
        for pair in spans.windows(2) {
            assert!(
                pair[0].0 + pair[0].1 <= pair[1].0 + 1e-6,
                "{track} overlaps: {spans:?}"
            );
        }
    }
    main
}

fn close(actual: f64, expected: f64, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "{what}: got {actual}, expected {expected}"
    );
}

fn speed(editor: &mut Editor, id: &str, speed: f64) {
    editor
        .apply(Command::SetClipSpeed {
            clip_id: id.to_owned(),
            speed,
            ripple: true,
        })
        .unwrap();
}

// 1
#[test]
fn deleting_the_main_piece_deletes_its_column_once_and_undoes_as_one() {
    let mut editor = fixture(true, false);
    let before = editor.project().clone();
    editor
        .apply(Command::RemoveClips {
            clip_ids: vec![piece(0, 1)],
            ripple: true,
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(same(&main, &[(0.0, 2.0), (2.0, 2.0)]), "{main:?}");
    // The caption over the deleted column went with it; the next one moved
    // back once, by two seconds, not four.
    assert!(!has(&editor, &caption(1)));
    close(get(&editor, &caption(2)).start, 2.5, "caption 2");
    close(get(&editor, &caption(0)).start, 0.5, "caption 0");
    assert!(editor.undo());
    assert_eq!(editor.project().active().clips, before.active().clips);
}

// 2
#[test]
fn deleting_the_whole_column_shifts_each_lane_once() {
    let mut editor = fixture(true, false);
    editor
        .apply(Command::RemoveClips {
            clip_ids: (0..4).map(|lane| piece(lane, 1)).collect(),
            ripple: true,
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(same(&main, &[(0.0, 2.0), (2.0, 2.0)]), "{main:?}");
    close(get(&editor, &caption(2)).start, 2.5, "caption 2");
}

// 3
#[test]
fn speeding_the_main_piece_speeds_its_column() {
    let mut editor = fixture(true, false);
    speed(&mut editor, &piece(0, 1), 2.0);
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 1.0), (3.0, 2.0)]),
        "{main:?}"
    );
    close(get(&editor, &caption(2)).start, 3.5, "caption 2 after 2x");
    speed(&mut editor, &piece(0, 1), 0.5);
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 4.0), (6.0, 2.0)]),
        "{main:?}"
    );
    close(get(&editor, &caption(2)).start, 6.5, "caption 2 after 0.5x");
    for lane in 0..4 {
        close(get(&editor, &piece(lane, 1)).speed, 0.5, "speed");
    }
    // One undo step per edit.
    assert!(editor.undo());
    let main = aligned(&editor);
    assert!(same(&main, &[(0.0, 2.0), (2.0, 1.0), (3.0, 2.0)]));
}

// 4
#[test]
fn a_batch_speeding_the_whole_column_is_aligned() {
    let mut editor = fixture(true, false);
    let commands = (0..4)
        .map(|lane| Command::SetClipSpeed {
            clip_id: piece(lane, 1),
            speed: 2.0,
            ripple: true,
        })
        .collect();
    editor.apply(Command::Batch { commands }).unwrap();
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 1.0), (3.0, 2.0)]),
        "{main:?}"
    );
    close(get(&editor, &caption(2)).start, 3.5, "caption 2");

    // Slowed down, the old way moved the section lanes twice.
    let mut editor = fixture(true, false);
    let commands = (0..4)
        .map(|lane| Command::SetClipSpeed {
            clip_id: piece(lane, 1),
            speed: 0.5,
            ripple: true,
        })
        .collect();
    editor.apply(Command::Batch { commands }).unwrap();
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 4.0), (6.0, 2.0)]),
        "{main:?}"
    );
    close(get(&editor, &caption(2)).start, 6.5, "caption 2 slowed");
}

#[test]
fn a_speed_curve_on_a_section_piece_reaches_the_column() {
    let mut editor = fixture(true, false);
    editor
        .apply(Command::SetClipSpeedCurve {
            clip_id: piece(2, 0),
            curve: Some(vec![
                crate::model::SpeedPoint {
                    at: 0.0,
                    speed: 2.0,
                    slope: None,
                },
                crate::model::SpeedPoint {
                    at: 1.0,
                    speed: 2.0,
                    slope: None,
                },
            ]),
            ripple: true,
        })
        .unwrap();
    let main = aligned(&editor);
    close(main[0].1, 1.0, "curved length");
    close(main[1].0, 1.0, "next column");
}

// 5
#[test]
fn trimming_a_section_piece_trims_its_column() {
    let mut editor = fixture(true, false);
    editor
        .apply(Command::TrimClip {
            clip_id: piece(2, 1),
            edge: TrimEdge::End,
            delta: -0.5,
            ripple: true,
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 1.5), (3.5, 2.0)]),
        "{main:?}"
    );
    close(get(&editor, &caption(2)).start, 4.0, "caption 2");

    editor
        .apply(Command::TrimClip {
            clip_id: piece(3, 2),
            edge: TrimEdge::Start,
            delta: 0.3,
            ripple: false,
        })
        .unwrap();
    let main = aligned(&editor);
    close(main[2].0, 3.8, "plain head trim start");
    close(main[2].1, 1.7, "plain head trim length");

    editor
        .apply(Command::TrimClip {
            clip_id: piece(1, 0),
            edge: TrimEdge::Start,
            delta: 0.25,
            ripple: true,
        })
        .unwrap();
    let main = aligned(&editor);
    close(main[0].1, 1.75, "ripple head trim length");
    close(get(&editor, &piece(3, 0)).source_start, 10.25, "in-point");
}

#[test]
fn a_batch_of_trims_on_two_members_trims_each_clip_once() {
    let mut editor = fixture(true, false);
    editor
        .apply(Command::Batch {
            commands: [piece(0, 1), piece(1, 1)]
                .into_iter()
                .map(|clip_id| Command::TrimClip {
                    clip_id,
                    edge: TrimEdge::End,
                    delta: -0.2,
                    ripple: true,
                })
                .collect(),
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 1.8), (3.8, 2.0)]),
        "{main:?}"
    );
    close(get(&editor, &caption(2)).start, 4.3, "caption 2");
}

// 6
#[test]
fn a_split_gives_the_tails_their_own_link() {
    let mut editor = fixture(true, false);
    let tail = editor
        .apply(Command::SplitClips {
            clip_ids: vec![piece(0, 1)],
            time: 3.0,
        })
        .unwrap();
    assert!(tail.applied);
    let timeline = editor.project().active();
    let tails: Vec<&Clip> = timeline
        .clips
        .iter()
        .map(|clip| &**clip)
        .filter(|clip| clip.kind == ClipKind::Video && (clip.start - 3.0).abs() < TIGHT)
        .collect();
    assert_eq!(tails.len(), 4, "a tail on every lane");
    let main_tail = tails.iter().find(|clip| clip.track_id == "T1").unwrap();
    for clip in &tails {
        assert_eq!(time_link(clip), Some(main_tail.id.as_str()));
    }
    for lane in 0..4 {
        assert_eq!(
            time_link(&get(&editor, &piece(lane, 1))),
            Some(piece(0, 1).as_str()),
            "the heads keep the column's link"
        );
    }
    let main_tail = main_tail.id.clone();
    editor
        .apply(Command::RemoveClips {
            clip_ids: vec![main_tail],
            ripple: true,
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 1.0), (3.0, 2.0)]),
        "{main:?}"
    );
    for lane in 0..4 {
        assert!(has(&editor, &piece(lane, 1)), "head {lane} stays");
    }
}

#[test]
fn a_split_of_an_unpartnered_linked_clip_does_not_join_head_and_tail() {
    // Only the main piece of column 0 has a link.
    let editor = fixture(false, false);
    let mut project = editor.project().clone();
    for clip in project.active_mut().clips.iter_mut() {
        if clip.id == piece(0, 0) {
            Arc::make_mut(clip)
                .extra
                .insert(TIME_LINK.to_owned(), Value::String(piece(0, 0)));
        }
    }
    let mut editor = Editor::from_document(&to_document(&settings(), &project)).unwrap();
    editor
        .apply(Command::SplitClips {
            clip_ids: vec![piece(0, 0)],
            time: 1.0,
        })
        .unwrap();
    let tail = editor
        .project()
        .active()
        .clips
        .iter()
        .find(|clip| clip.track_id == "T1" && (clip.start - 1.0).abs() < TIGHT)
        .unwrap()
        .as_ref()
        .clone();
    assert_eq!(time_link(&tail), Some(tail.id.as_str()));
    editor
        .apply(Command::RemoveClips {
            clip_ids: vec![piece(0, 0)],
            ripple: false,
        })
        .unwrap();
    assert!(has(&editor, &tail.id));
}

// 7
#[test]
fn moving_the_main_piece_moves_its_column_on_their_own_lanes() {
    let mut editor = fixture(true, false);
    editor
        .apply(Command::MoveClips {
            moves: vec![ClipMove {
                clip_id: piece(0, 2),
                start: 7.0,
                track_id: "T1".to_owned(),
            }],
        })
        .unwrap();
    for (lane, track) in LANES.iter().enumerate() {
        let clip = get(&editor, &piece(lane, 2));
        close(clip.start, 7.0, "moved");
        assert_eq!(clip.track_id, *track);
    }
    aligned(&editor);
}

// 8
#[test]
fn stretching_one_caption_stretches_them_all() {
    let mut editor = fixture(true, true);
    let before = editor.project().clone();
    let mut style = get(&editor, &caption(0)).text.unwrap();
    style.max_width = 0.9;
    style.font_size *= 1.2;
    let size = style.font_size;
    editor
        .apply(Command::UpdateClip {
            clip_id: caption(0),
            patch: ClipPatch {
                text: Some(Some(style)),
                ..ClipPatch::default()
            },
        })
        .unwrap();
    for column in 0..3 {
        let text = get(&editor, &caption(column)).text.unwrap();
        close(text.max_width, 0.9, "maxWidth");
        close(text.font_size, size, "fontSize");
        assert_eq!(text.content, format!("words {column}"));
    }
    assert!(editor.undo());
    assert_eq!(editor.project().active().clips, before.active().clips);

    editor
        .apply(Command::SetClipTransform {
            clip_id: caption(1),
            scale: None,
            offset_x: None,
            offset_y: Some(0.3),
            rotation: None,
            stretch_x: None,
            stretch_y: None,
        })
        .unwrap();
    for column in 0..3 {
        close(get(&editor, &caption(column)).offset_y, 0.3, "offsetY");
    }

    let mut words = get(&editor, &caption(2)).text.unwrap();
    words.content = "new words".to_owned();
    editor
        .apply(Command::UpdateClip {
            clip_id: caption(2),
            patch: ClipPatch {
                text: Some(Some(words)),
                ..ClipPatch::default()
            },
        })
        .unwrap();
    assert_eq!(get(&editor, &caption(2)).text.unwrap().content, "new words");
    assert_eq!(get(&editor, &caption(1)).text.unwrap().content, "words 1");
    assert_eq!(get(&editor, &caption(0)).text.unwrap().content, "words 0");
}

#[test]
fn unlinked_captions_keep_their_own_look() {
    let mut editor = fixture(true, false);
    let mut style = get(&editor, &caption(0)).text.unwrap();
    style.max_width = 0.9;
    editor
        .apply(Command::UpdateClip {
            clip_id: caption(0),
            patch: ClipPatch {
                text: Some(Some(style)),
                ..ClipPatch::default()
            },
        })
        .unwrap();
    close(
        get(&editor, &caption(0)).text.unwrap().max_width,
        0.9,
        "own",
    );
    assert!(get(&editor, &caption(1)).text.unwrap().max_width != 0.9);
}

// 9
#[test]
fn without_links_the_edits_behave_as_before() {
    // Delete the main piece: the main lane closes, the other lanes follow
    // it once, and the section pieces of the column stay (the old result).
    let mut editor = fixture(false, false);
    editor
        .apply(Command::RemoveClips {
            clip_ids: vec![piece(0, 1)],
            ripple: true,
        })
        .unwrap();
    assert!(same(&lane(&editor, "T1"), &[(0.0, 2.0), (2.0, 2.0)]));
    for track in &LANES[1..] {
        assert!(
            same(&lane(&editor, track), &[(0.0, 2.0), (2.0, 2.0), (2.0, 2.0)]),
            "{track}: {:?}",
            lane(&editor, track)
        );
    }

    // Slow the whole column down as a batch: the section lanes move twice.
    let mut editor = fixture(false, false);
    let commands = (0..4)
        .map(|lane| Command::SetClipSpeed {
            clip_id: piece(lane, 1),
            speed: 0.5,
            ripple: true,
        })
        .collect();
    editor.apply(Command::Batch { commands }).unwrap();
    assert!(same(
        &lane(&editor, "T1"),
        &[(0.0, 2.0), (2.0, 4.0), (6.0, 2.0)]
    ));
    assert!(
        same(&lane(&editor, "T2"), &[(0.0, 2.0), (2.0, 4.0), (8.0, 2.0)]),
        "{:?}",
        lane(&editor, "T2")
    );

    // Move and split touch only what they name.
    let mut editor = fixture(false, false);
    editor
        .apply(Command::MoveClips {
            moves: vec![ClipMove {
                clip_id: piece(0, 2),
                start: 7.0,
                track_id: "T1".to_owned(),
            }],
        })
        .unwrap();
    close(
        get(&editor, &piece(1, 2)).start,
        4.0,
        "unlinked partner stays",
    );
    let count = editor.project().active().clips.len();
    editor
        .apply(Command::SplitClips {
            clip_ids: vec![piece(0, 1)],
            time: 3.0,
        })
        .unwrap();
    assert_eq!(editor.project().active().clips.len(), count + 1);
}

// 10
#[test]
fn links_round_trip_and_a_pasted_copy_is_not_linked() {
    let editor = fixture(true, true);
    let document = to_document(&settings(), editor.project());
    let again = from_document(&document).unwrap();
    let main = again.active().clip(&piece(0, 1)).unwrap();
    assert_eq!(time_link(main), Some(piece(0, 1).as_str()));
    let words = again.active().clip(&caption(1)).unwrap();
    assert_eq!(look_link(words), Some("captions"));
    assert_eq!(again.active().clips, editor.project().active().clips);

    // A paste lands a fresh clip, then makes it like the source.
    let mut editor = fixture(true, false);
    let pasted = editor
        .apply(Command::AddClip {
            media_id: get(&editor, &piece(0, 0)).media_id,
            track_id: "T1".to_owned(),
            start: 20.0,
            ripple: false,
        })
        .unwrap()
        .created_id
        .unwrap();
    editor
        .apply(Command::MatchClip {
            clip_id: pasted.clone(),
            like: Box::new(get(&editor, &piece(0, 0))),
        })
        .unwrap();
    assert_eq!(time_link(&get(&editor, &pasted)), None);
    editor
        .apply(Command::RemoveClips {
            clip_ids: vec![pasted],
            ripple: false,
        })
        .unwrap();
    assert!(has(&editor, &piece(1, 0)), "the source's column stays");
}

#[test]
fn a_detached_sound_is_not_a_member_of_the_column() {
    let mut editor = fixture(true, false);
    let sound = editor
        .apply(Command::DetachAudio {
            clip_id: piece(0, 0),
        })
        .unwrap()
        .created_id;
    if let Some(sound) = sound {
        assert_eq!(time_link(&get(&editor, &sound)), None);
    }
}

// 11
#[test]
fn with_linkage_off_the_sections_still_follow_and_the_captions_stay() {
    let mut editor = fixture(true, false);
    let timeline_id = editor.project().active().id.clone();
    editor
        .apply(Command::SetTimelineLinkage {
            timeline_id,
            on: false,
        })
        .unwrap();
    editor
        .apply(Command::RemoveClips {
            clip_ids: vec![piece(0, 1)],
            ripple: true,
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(same(&main, &[(0.0, 2.0), (2.0, 2.0)]), "{main:?}");
    assert!(has(&editor, &caption(1)));
    close(get(&editor, &caption(2)).start, 4.5, "caption 2 stays");
}

// Captions follow the column.

const HOOK: &str = "T6";
const HOOK_ID: &str = "c299";

/// The linked fixture with look-linked captions at `spans` instead (ids
/// c200, c201, ...), and an unlinked hook title over the whole clip on its
/// own lane, as the app writes them.
fn captioned(spans: &[(f64, f64)]) -> Editor {
    let editor = fixture(true, true);
    let mut project = editor.project().clone();
    let timeline = project.active_mut();
    let template = timeline.clip(&caption(0)).unwrap().clone();
    timeline.clips.retain(|clip| clip.track_id != CAPTIONS);
    for (index, &(start, end)) in spans.iter().enumerate() {
        let mut clip = template.clone();
        clip.id = caption(index);
        clip.start = start;
        clip.duration = end - start;
        if let Some(text) = clip.text.as_mut() {
            text.content = format!("words {index}");
        }
        timeline.clips.push(Arc::new(clip));
    }
    timeline.tracks.push(Track {
        id: HOOK.to_owned(),
        ..Track::default()
    });
    let mut hook = Clip::blank(HOOK_ID, HOOK, ClipKind::Text, "hook", 0.0, 6.0);
    hook.text = Some(TextStyle {
        content: "the hook".to_owned(),
        ..TextStyle::default()
    });
    timeline.clips.push(Arc::new(hook));
    let editor = Editor::from_document(&to_document(&settings(), &project)).unwrap();
    assert_eq!(editor.project().active().background_lane(), Some("T1"));
    editor
}

/// A clip's (start, end).
fn span(editor: &Editor, id: &str) -> (f64, f64) {
    let clip = get(editor, id);
    (clip.start, clip.start + clip.duration)
}

fn at(editor: &Editor, id: &str, expected: (f64, f64)) {
    let (start, end) = span(editor, id);
    assert!(
        (start - expected.0).abs() < 1e-6 && (end - expected.1).abs() < 1e-6,
        "{id}: got ({start}, {end}), expected {expected:?}"
    );
}

fn remove(editor: &mut Editor, id: String, ripple: bool) {
    editor
        .apply(Command::RemoveClips {
            clip_ids: vec![id],
            ripple,
        })
        .unwrap();
}

fn trim(editor: &mut Editor, id: String, edge: TrimEdge, delta: f64, ripple: bool) {
    editor
        .apply(Command::TrimClip {
            clip_id: id,
            edge,
            delta,
            ripple,
        })
        .unwrap();
}

#[test]
fn a_plain_delete_takes_the_captions_over_the_column() {
    let spans = [(0.5, 1.5), (1.5, 2.5), (2.6, 3.4), (3.5, 4.5), (4.6, 5.4)];
    let mut editor = captioned(&spans);
    let before = editor.project().clone();
    // A section piece, as a person selects the gameplay and presses Delete.
    remove(&mut editor, piece(2, 1), false);
    let main = aligned(&editor);
    assert!(same(&main, &[(0.0, 2.0), (4.0, 2.0)]), "{main:?}");
    at(&editor, &caption(0), (0.5, 1.5));
    at(&editor, &caption(1), (1.5, 2.0));
    assert!(!has(&editor, &caption(2)), "wholly inside: it goes");
    at(&editor, &caption(3), (4.0, 4.5));
    at(&editor, &caption(4), (4.6, 5.4));
    at(&editor, HOOK_ID, (0.0, 6.0));
    assert!(editor.undo());
    assert_eq!(editor.project().active().clips, before.active().clips);
}

#[test]
fn a_ripple_delete_closes_the_captions_up_with_the_column() {
    let spans = [(0.5, 1.5), (1.5, 2.5), (2.6, 3.4), (3.5, 4.5), (4.6, 5.4)];
    let mut editor = captioned(&spans);
    remove(&mut editor, piece(0, 1), true);
    let main = aligned(&editor);
    assert!(same(&main, &[(0.0, 2.0), (2.0, 2.0)]), "{main:?}");
    at(&editor, &caption(0), (0.5, 1.5));
    at(&editor, &caption(1), (1.5, 2.0));
    assert!(!has(&editor, &caption(2)));
    at(&editor, &caption(3), (2.0, 2.5));
    at(&editor, &caption(4), (2.6, 3.4));
    // The hook runs across the cut, so linkage leaves it, as before.
    at(&editor, HOOK_ID, (0.0, 6.0));

    // The whole column at once: each caption moves once.
    let mut editor = captioned(&spans);
    editor
        .apply(Command::RemoveClips {
            clip_ids: (0..4).map(|lane| piece(lane, 1)).collect(),
            ripple: true,
        })
        .unwrap();
    at(&editor, &caption(3), (2.0, 2.5));
    at(&editor, &caption(4), (2.6, 3.4));
}

#[test]
fn a_ripple_delete_with_captions_selected_moves_their_lane_once() {
    // The column and one caption partly over it, deleted with ripple.
    let spans = [(0.5, 1.5), (1.5, 2.5), (2.6, 3.4), (3.5, 4.5), (4.6, 5.4)];
    let mut editor = captioned(&spans);
    let before = editor.project().clone();
    editor
        .apply(Command::RemoveClips {
            clip_ids: vec![piece(0, 1), caption(3)],
            ripple: true,
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(same(&main, &[(0.0, 2.0), (2.0, 2.0)]), "{main:?}");
    at(&editor, &caption(0), (0.5, 1.5));
    at(&editor, &caption(1), (1.5, 2.0));
    assert!(!has(&editor, &caption(2)), "wholly inside: it goes");
    assert!(!has(&editor, &caption(3)), "selected: it goes");
    at(&editor, &caption(4), (2.6, 3.4));
    at(&editor, HOOK_ID, (0.0, 6.0));
    let words = lane(&editor, CAPTIONS);
    for pair in words.windows(2) {
        assert!(pair[0].0 + pair[0].1 <= pair[1].0 + 1e-6, "{words:?}");
    }
    assert!(editor.undo());
    assert_eq!(editor.project().active().clips, before.active().clips);

    // A whole-column razor at 2 and 4 s, then the whole column with its
    // caption pieces, deleted with ripple: the tails stay and nothing
    // after it moves twice.
    let spans = [
        (0.5, 1.5),
        (1.5, 2.0),
        (2.0, 2.5),
        (2.6, 3.4),
        (3.5, 4.0),
        (4.0, 4.5),
        (4.6, 5.4),
    ];
    let mut editor = captioned(&spans);
    let before = editor.project().clone();
    let mut clip_ids: Vec<String> = (0..4).map(|lane| piece(lane, 1)).collect();
    clip_ids.extend((2..5).map(caption));
    editor
        .apply(Command::RemoveClips {
            clip_ids,
            ripple: true,
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(same(&main, &[(0.0, 2.0), (2.0, 2.0)]), "{main:?}");
    at(&editor, &caption(0), (0.5, 1.5));
    at(&editor, &caption(1), (1.5, 2.0));
    for gone in 2..5 {
        assert!(!has(&editor, &caption(gone)), "c{} goes", 200 + gone);
    }
    at(&editor, &caption(5), (2.0, 2.5));
    at(&editor, &caption(6), (2.6, 3.4));
    at(&editor, HOOK_ID, (0.0, 6.0));
    assert!(editor.undo());
    assert_eq!(editor.project().active().clips, before.active().clips);
}

#[test]
fn a_faster_column_retimes_its_captions_by_the_same_factor() {
    let spans = [(0.5, 1.5), (1.5, 2.5), (2.6, 3.4), (3.5, 4.5), (4.6, 5.4)];
    let mut editor = captioned(&spans);
    let before = editor.project().clone();
    speed(&mut editor, &piece(1, 1), 2.0);
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 1.0), (3.0, 2.0)]),
        "{main:?}"
    );
    at(&editor, &caption(0), (0.5, 1.5));
    at(&editor, &caption(1), (1.5, 2.25));
    at(&editor, &caption(2), (2.3, 2.7));
    at(&editor, &caption(3), (2.75, 3.5));
    at(&editor, &caption(4), (3.6, 4.4));
    assert!(editor.undo(), "one undo step");
    assert_eq!(editor.project().active().clips, before.active().clips);

    // Without ripple the lane keeps its gap, and so do the captions after.
    let mut editor = captioned(&spans);
    editor
        .apply(Command::SetClipSpeed {
            clip_id: piece(0, 1),
            speed: 2.0,
            ripple: false,
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 1.0), (4.0, 2.0)]),
        "{main:?}"
    );
    at(&editor, &caption(2), (2.3, 2.7));
    at(&editor, &caption(4), (4.6, 5.4));
}

#[test]
fn a_slower_column_stretches_its_captions() {
    let spans = [(0.5, 1.5), (1.5, 2.5), (2.6, 3.4), (3.5, 4.5), (4.6, 5.4)];
    let mut editor = captioned(&spans);
    // Plain, but slower it would cover the next column, so the lane moves.
    editor
        .apply(Command::SetClipSpeed {
            clip_id: piece(0, 1),
            speed: 0.5,
            ripple: false,
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 4.0), (6.0, 2.0)]),
        "{main:?}"
    );
    at(&editor, &caption(1), (1.5, 3.0));
    at(&editor, &caption(2), (3.2, 4.8));
    at(&editor, &caption(3), (5.0, 6.5));
    at(&editor, &caption(4), (6.6, 7.4));
}

#[test]
fn a_batch_speeding_the_whole_column_moves_each_caption_once() {
    let mut editor = fixture(true, true);
    let commands = (0..4)
        .map(|lane| Command::SetClipSpeed {
            clip_id: piece(lane, 1),
            speed: 2.0,
            ripple: true,
        })
        .collect();
    editor.apply(Command::Batch { commands }).unwrap();
    aligned(&editor);
    at(&editor, &caption(0), (0.5, 1.5));
    at(&editor, &caption(1), (2.25, 2.75));
    at(&editor, &caption(2), (3.5, 4.5));
}

#[test]
fn a_trimmed_column_trims_its_captions() {
    // The end, magnetic: what came off goes, the rest closes up.
    let mut editor = captioned(&[(2.6, 3.4), (3.6, 3.9), (3.95, 4.5), (4.6, 5.4)]);
    trim(&mut editor, piece(2, 1), TrimEdge::End, -0.5, true);
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 1.5), (3.5, 2.0)]),
        "{main:?}"
    );
    at(&editor, &caption(0), (2.6, 3.4));
    assert!(!has(&editor, &caption(1)));
    at(&editor, &caption(2), (3.5, 4.0));
    at(&editor, &caption(3), (4.1, 4.9));

    // The head, plain: the gap stays, nothing after moves.
    let mut editor = captioned(&[(1.0, 1.8), (2.1, 2.4), (2.45, 2.9), (3.0, 3.8)]);
    trim(&mut editor, piece(3, 1), TrimEdge::Start, 0.5, false);
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.5, 1.5), (4.0, 2.0)]),
        "{main:?}"
    );
    at(&editor, &caption(0), (1.0, 1.8));
    assert!(!has(&editor, &caption(1)));
    at(&editor, &caption(2), (2.5, 2.9));
    at(&editor, &caption(3), (3.0, 3.8));

    // The head, magnetic: the clip stays put and the lane closes behind it.
    trim(&mut editor, piece(1, 0), TrimEdge::Start, 0.25, true);
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 1.75), (2.25, 1.5), (3.75, 2.0)]),
        "{main:?}"
    );
    at(&editor, &caption(0), (0.75, 1.55));
    at(&editor, &caption(2), (2.25, 2.65));
    at(&editor, &caption(3), (2.75, 3.55));

    // The end pulled out, magnetic: the captions after make room.
    trim(&mut editor, piece(0, 0), TrimEdge::End, 0.5, true);
    let main = aligned(&editor);
    close(main[0].1, 2.25, "pulled out");
    at(&editor, &caption(0), (0.75, 1.55));
    at(&editor, &caption(2), (2.75, 3.15));
    at(&editor, &caption(3), (3.25, 4.05));
}

#[test]
fn a_moved_column_takes_its_captions() {
    let mut editor = captioned(&[(3.5, 4.5), (4.6, 5.4), (5.5, 6.5), (7.2, 7.4)]);
    let before = editor.project().clone();
    editor
        .apply(Command::MoveClips {
            moves: vec![ClipMove {
                clip_id: piece(1, 2),
                start: 7.0,
                track_id: "T2".to_owned(),
            }],
        })
        .unwrap();
    let main = aligned(&editor);
    assert!(
        same(&main, &[(0.0, 2.0), (2.0, 2.0), (7.0, 2.0)]),
        "{main:?}"
    );
    // Runs into the piece: it keeps what stays behind.
    at(&editor, &caption(0), (3.5, 4.0));
    // Over the piece: along with it, and cut at its end.
    at(&editor, &caption(1), (7.6, 8.4));
    at(&editor, &caption(2), (8.5, 9.0));
    // Where the piece landed, over nothing before: it clears the way.
    assert!(!has(&editor, &caption(3)));
    at(&editor, HOOK_ID, (0.0, 6.0));
    assert!(editor.undo());
    assert_eq!(editor.project().active().clips, before.active().clips);
}

#[test]
fn captions_over_unlinked_clips_behave_as_before() {
    // Look links but no time links: not a gaming clip's sections.
    let mut editor = fixture(false, true);
    remove(&mut editor, piece(0, 1), false);
    at(&editor, &caption(1), (2.5, 3.5));

    let mut editor = fixture(false, true);
    speed(&mut editor, &piece(0, 1), 2.0);
    // The old linkage: the one after moves back, the one over the piece
    // stays where it was.
    at(&editor, &caption(1), (2.5, 3.5));
    at(&editor, &caption(2), (3.5, 4.5));

    // Linked sections, with linkage off: the captions stay.
    let mut editor = fixture(true, true);
    let timeline_id = editor.project().active().id.clone();
    editor
        .apply(Command::SetTimelineLinkage {
            timeline_id,
            on: false,
        })
        .unwrap();
    remove(&mut editor, piece(0, 1), false);
    at(&editor, &caption(1), (2.5, 3.5));
    speed(&mut editor, &piece(0, 0), 2.0);
    at(&editor, &caption(0), (0.5, 1.5));
}
