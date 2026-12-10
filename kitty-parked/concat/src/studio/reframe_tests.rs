// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Reframing (Clips Kitty) on an editor alone, so undo is real; see
//! `reframe.rs`. A 1920x1080 file on a 1080x1920 timeline:
//!
//! - lane T1: three Fill pieces; c1 and c2 are camera shot "picture-1" and
//!   ride the automatic path, c3 is shot "picture-2" and still;
//! - lane T2: two pieces of the bottom box of a two-box split, cropped,
//!   shots "picture2-1" and "picture2-2";
//! - lane T3: one untagged picture.

use std::sync::Arc;

use concat_project::commands::NewMedia;
use concat_project::model::{Clip, ClipKey, ClipKind, Crop, KeyEase, KeyProperty, MediaKind};
use concat_project::{Command, DocumentSettings, Editor, to_document};
use serde_json::{Value, json};

use super::Footprint;
use super::reframe::{self, Axes, By, KEY, Tag};

/// Fill for 16:9 in 9:16: the picture is this many frames wide.
const FILL: f64 = 3.160_493_827_160_494;
/// Half of what overhangs either side at Fill.
const HALF: f64 = (FILL - 1.0) / 2.0;
const BOX: Crop = Crop {
    left: 0.47,
    top: 0.06,
    right: 0.02,
    bottom: 0.14,
};

fn footage() -> NewMedia {
    NewMedia {
        path: "/wide.mp4".to_owned(),
        name: "wide.mp4".to_owned(),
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
        name: "reframe".to_owned(),
        width: 1080,
        height: 1920,
        rate_num: 30,
        rate_den: 1,
        canvas: [0, 0, 0, 255],
    }
}

/// The automatic path of shot "picture-1", in source seconds.
fn path() -> Value {
    json!([
        {"t": 10.0, "v": 0.2},
        {"t": 11.0, "v": 0.1},
        {"t": 13.0, "v": -0.1},
        {"t": 14.0, "v": -0.1}
    ])
}

fn key(at: f64, value: f64) -> ClipKey {
    ClipKey {
        property: KeyProperty::OffsetX,
        at,
        value,
        ease: KeyEase::LINEAR,
    }
}

fn crop_json(crop: Crop) -> Value {
    json!({"left": crop.left, "top": crop.top, "right": crop.right, "bottom": crop.bottom})
}

fn fixture() -> Editor {
    let mut editor = Editor::new();
    let media = editor
        .apply(Command::AddMedia { item: footage() })
        .unwrap()
        .created_id
        .unwrap();
    let mut project = editor.project().clone();
    let timeline = project.active_mut();
    let picture = |id: &str, track: &str, start: f64| {
        let mut clip = Clip::blank(id, track, ClipKind::Video, "wide", start, 2.0);
        clip.media_id = media.clone();
        clip.source_start = 10.0 + start;
        clip
    };
    // Shot 1: two pieces riding the path, as the app writes them.
    let shot1 = [
        ("c1", 0.0, vec![key(0.0, 0.2), key(0.5, 0.1), key(1.0, 0.0)]),
        (
            "c2",
            2.0,
            vec![key(0.0, 0.0), key(0.5, -0.1), key(1.0, -0.1)],
        ),
    ];
    for (id, start, keys) in shot1 {
        let mut clip = picture(id, "T1", start);
        clip.scale = FILL;
        clip.offset_x = keys[0].value;
        clip.keys = keys;
        clip.extra.insert(
            KEY.to_owned(),
            json!({"v": 1, "by": "offset", "axes": "x", "shot": "picture-1",
                   "auto": {"scale": FILL, "offsetX": 0.2, "offsetY": 0.0, "keys": path()}}),
        );
        timeline.clips.push(Arc::new(clip));
    }
    let mut still = picture("c3", "T1", 4.0);
    still.scale = FILL;
    still.offset_x = -0.4;
    still.extra.insert(
        KEY.to_owned(),
        json!({"v": 1, "by": "offset", "axes": "x", "shot": "picture-2",
               "auto": {"scale": FILL, "offsetX": -0.4, "offsetY": 0.0, "keys": []}}),
    );
    timeline.clips.push(Arc::new(still));
    for (n, (id, start)) in [("d1", 0.0), ("d2", 2.0)].into_iter().enumerate() {
        let mut clip = picture(id, "T2", start);
        clip.crop = Some(BOX);
        clip.extra.insert(
            KEY.to_owned(),
            json!({"v": 1, "by": "crop", "axes": "x", "shot": format!("picture2-{}", n + 1),
                   "auto": {"crop": crop_json(BOX)}}),
        );
        timeline.clips.push(Arc::new(clip));
    }
    timeline.clips.push(Arc::new(picture("u1", "T3", 0.0)));
    Editor::from_document(&to_document(&settings(), &project)).unwrap()
}

fn get(editor: &Editor, id: &str) -> Clip {
    editor.project().active().clip(id).unwrap().clone()
}

fn close(actual: f64, expected: f64, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "{what}: got {actual}, expected {expected}"
    );
}

fn offset_keys(clip: &Clip) -> Vec<(f64, f64)> {
    clip.keys_on(KeyProperty::OffsetX)
        .map(|key| (key.at, key.value))
        .collect()
}

fn same_keys(actual: &[(f64, f64)], expected: &[(f64, f64)], what: &str) {
    assert_eq!(
        actual.len(),
        expected.len(),
        "{what}: {actual:?} vs {expected:?}"
    );
    for (a, e) in actual.iter().zip(expected) {
        close(a.0, e.0, what);
        close(a.1, e.1, what);
    }
}

/// What the stage's slide does to shot `id` at `value`, committed the way
/// its release commits it.
fn slide(editor: &mut Editor, id: &str, value: f64) {
    let members = reframe::group(editor.project().active(), id);
    let mut after = editor.project().clone();
    for member in &members {
        let clip = after.active_mut().clip_mut(member).unwrap();
        reframe::hold_offset(clip, Some(value), None);
    }
    let commands = reframe::release(editor.project(), &after, &members);
    assert!(!commands.is_empty());
    editor.apply(Command::Batch { commands }).unwrap();
}

fn tagged(extra: Value) -> Clip {
    let mut clip = Clip::blank("x", "T1", ClipKind::Video, "x", 0.0, 1.0);
    clip.extra.insert(KEY.to_owned(), extra);
    clip
}

// 1
#[test]
fn a_tag_is_read_and_anything_else_is_untagged() {
    let tag = Tag::of(&tagged(
        json!({"v": 1, "by": "crop", "axes": "xy", "shot": "cam-0",
        "auto": {"crop": crop_json(BOX), "keys": [{"t": 2.0, "v": 1.0}, {"t": 1.0, "v": 0.5}]}}),
    ))
    .expect("a valid tag");
    assert_eq!(tag.by, By::Crop);
    assert_eq!(tag.axes, Axes { x: true, y: true });
    assert_eq!(tag.shot, "cam-0");
    assert_eq!(tag.auto.crop, Some(BOX));
    assert_eq!(tag.auto.keys.len(), 2);
    assert!(
        tag.auto.keys[0].t < tag.auto.keys[1].t,
        "keys sorted by time"
    );
    let plain = Tag::of(&tagged(
        json!({"v": 1, "by": "offset", "shot": "picture-1"}),
    ))
    .unwrap();
    assert_eq!(plain.axes, Axes { x: true, y: false }, "x when unsaid");
    for bad in [
        json!({"v": 2, "by": "offset", "shot": "s"}),
        json!({"by": "offset", "shot": "s"}),
        json!({"v": 1, "by": "zoom", "shot": "s"}),
        json!({"v": 1, "by": "offset", "shot": ""}),
        json!({"v": 1, "by": "offset"}),
        json!({"v": 1, "by": "offset", "axes": "z", "shot": "s"}),
        json!("picture-1"),
        json!(7),
    ] {
        assert!(Tag::of(&tagged(bad.clone())).is_none(), "{bad}");
    }
    let bare = Clip::blank("y", "T1", ClipKind::Video, "y", 0.0, 1.0);
    assert!(Tag::of(&bare).is_none());
}

// 2
#[test]
fn an_offset_slide_stops_at_the_source_edges() {
    close(reframe::slide_offset(0.0, 5.0, FILL), HALF, "right edge");
    close(reframe::slide_offset(0.0, -5.0, FILL), -HALF, "left edge");
    close(HALF, 1.080_246_913_580_247, "the 16:9 overhang");
    close(reframe::slide_offset(0.3, 0.2, FILL), 0.5, "inside");
    // A picture no wider than the frame has nothing to slide into.
    close(reframe::slide_offset(0.1, 0.4, 0.8), 0.1, "narrow");
    close(reframe::slide_offset(0.0, 0.4, 1.0), 0.0, "exact");
}

// 3
#[test]
fn a_slide_holds_the_whole_shot_at_one_position_and_undoes_as_one() {
    let mut editor = fixture();
    let before = editor.project().clone();
    assert_eq!(
        reframe::group(editor.project().active(), "c1"),
        ["c1", "c2"]
    );
    slide(&mut editor, "c1", 0.75);
    for id in ["c1", "c2"] {
        let clip = get(&editor, id);
        assert!(offset_keys(&clip).is_empty(), "{id} keeps no path");
        close(clip.offset_x, 0.75, id);
        close(clip.scale, FILL, id);
        assert!(reframe::adjusted(&clip), "{id} is adjusted");
    }
    for id in ["c3", "d1", "d2", "u1"] {
        assert_eq!(
            get(&editor, id),
            *before.active().clip(id).unwrap(),
            "{id} untouched"
        );
    }
    assert!(editor.undo());
    for id in ["c1", "c2"] {
        assert_eq!(get(&editor, id), *before.active().clip(id).unwrap(), "{id}");
        assert!(!reframe::adjusted(&get(&editor, id)), "{id} is automatic");
    }
}

// 4
#[test]
fn a_crop_slide_keeps_the_box_and_stops_at_the_source_edges() {
    let x = Axes { x: true, y: false };
    let moved = reframe::slide_crop(BOX, (0.1, 0.3), (0.5, 0.25), x);
    close(moved.left + moved.right, BOX.left + BOX.right, "same width");
    // The pointer went right, so the window went left: more of the left.
    close(moved.left, BOX.left - 0.1 * 0.51 / 0.5, "left");
    close(moved.top, BOX.top, "top kept on x");
    close(moved.bottom, BOX.bottom, "bottom kept on x");
    let far_right = reframe::slide_crop(BOX, (5.0, 0.0), (0.5, 0.25), x);
    close(far_right.left, 0.0, "left edge");
    close(far_right.right, 0.49, "all of it on the right");
    let far_left = reframe::slide_crop(BOX, (-5.0, 0.0), (0.5, 0.25), x);
    close(far_left.left, 0.49, "all of it on the left");
    close(far_left.right, 0.0, "right edge");
    let y = reframe::slide_crop(BOX, (0.0, 0.01), (0.5, 0.25), Axes { x: false, y: true });
    close(y.left, BOX.left, "left kept on y");
    close(y.top + y.bottom, BOX.top + BOX.bottom, "same height");
    close(y.top, BOX.top - 0.01 * 0.8 / 0.25, "top");

    // Through the release, on its shot only, as one step.
    let mut editor = fixture();
    let before = editor.project().clone();
    let members = reframe::group(editor.project().active(), "d1");
    assert_eq!(members, ["d1"]);
    let mut after = editor.project().clone();
    after.active_mut().clip_mut("d1").unwrap().crop = Some(moved);
    let commands = reframe::release(editor.project(), &after, &members);
    editor.apply(Command::Batch { commands }).unwrap();
    assert_eq!(get(&editor, "d1").crop, Some(moved));
    assert!(reframe::adjusted(&get(&editor, "d1")));
    assert_eq!(get(&editor, "d2"), *before.active().clip("d2").unwrap());
    assert!(editor.undo());
    assert_eq!(get(&editor, "d1"), *before.active().clip("d1").unwrap());
    assert!(!reframe::adjusted(&get(&editor, "d1")));
}

// 5
#[test]
fn automatic_puts_the_path_back_on_every_piece_of_the_shot() {
    let mut editor = fixture();
    let auto1 = offset_keys(&get(&editor, "c1"));
    let auto2 = offset_keys(&get(&editor, "c2"));
    slide(&mut editor, "c1", -0.6);
    let slid = editor.project().clone();
    let none = |_: &Clip| false;
    let command = reframe::automatic(editor.project().active(), "c2", &none).unwrap();
    editor.apply(command).unwrap();
    same_keys(&offset_keys(&get(&editor, "c1")), &auto1, "c1");
    same_keys(&offset_keys(&get(&editor, "c2")), &auto2, "c2");
    for id in ["c1", "c2"] {
        assert!(!reframe::adjusted(&get(&editor, id)), "{id}");
    }
    assert_eq!(get(&editor, "c3"), *slid.active().clip("c3").unwrap());
    assert!(editor.undo());
    for id in ["c1", "c2"] {
        assert_eq!(get(&editor, id), *slid.active().clip(id).unwrap(), "{id}");
    }

    // A piece cut in two: each half gets the path of its own span.
    editor
        .apply(Command::SplitClips {
            clip_ids: vec!["c1".to_owned()],
            time: 1.0,
        })
        .unwrap();
    let tail = editor
        .project()
        .active()
        .clips
        .iter()
        .find(|clip| clip.track_id == "T1" && (clip.start - 1.0).abs() < 1e-9)
        .map(|clip| clip.id.clone())
        .expect("the tail");
    let mut shot = reframe::group(editor.project().active(), "c1");
    shot.sort();
    let mut expected = ["c1".to_owned(), "c2".to_owned(), tail.clone()];
    expected.sort();
    assert_eq!(shot, expected, "the tail stays in the shot");
    let command = reframe::automatic(editor.project().active(), &tail, &none).unwrap();
    editor.apply(command).unwrap();
    // Head: source 10 to 11, the path from 0.2 to 0.1.
    same_keys(
        &offset_keys(&get(&editor, "c1")),
        &[(0.0, 0.2), (1.0, 0.1)],
        "head",
    );
    // Tail: source 11 to 12, from 0.1 to 0.0.
    same_keys(
        &offset_keys(&get(&editor, &tail)),
        &[(0.0, 0.1), (1.0, 0.0)],
        "tail",
    );
    same_keys(&offset_keys(&get(&editor, "c2")), &auto2, "c2");
    let split = editor.project().clone();
    assert!(editor.undo());
    assert_ne!(
        get(&editor, "c1"),
        *split.active().clip("c1").unwrap(),
        "one undo takes the whole shot back"
    );
    assert!(offset_keys(&get(&editor, &tail)).is_empty());
}

// 5, the still shot and the box
#[test]
fn automatic_on_a_still_shot_and_a_box() {
    let mut editor = fixture();
    let none = |_: &Clip| false;
    slide(&mut editor, "c3", 0.9);
    let command = reframe::automatic(editor.project().active(), "c3", &none).unwrap();
    editor.apply(command).unwrap();
    let still = get(&editor, "c3");
    assert!(offset_keys(&still).is_empty());
    close(still.offset_x, -0.4, "c3");

    let mut after = editor.project().clone();
    after.active_mut().clip_mut("d2").unwrap().crop = Some(Crop {
        left: 0.0,
        right: 0.49,
        ..BOX
    });
    let members = ["d2".to_owned()];
    let commands = reframe::release(editor.project(), &after, &members);
    editor.apply(Command::Batch { commands }).unwrap();
    let command = reframe::automatic(editor.project().active(), "d2", &none).unwrap();
    editor.apply(command).unwrap();
    assert_eq!(get(&editor, "d2").crop, Some(BOX));
    // A locked lane is left alone.
    let skip = |clip: &Clip| clip.track_id == "T1";
    assert!(reframe::automatic(editor.project().active(), "c1", &skip).is_none());
}

// 6
#[test]
fn the_ghost_covers_the_whole_source() {
    let fill = Footprint {
        cx: 0.62,
        cy: 0.5,
        w: FILL,
        h: 1.0,
        rotation: 0.0,
    };
    assert_eq!(reframe::ghost_rect(&fill, None), fill);
    let cam = Footprint {
        cx: 0.5,
        cy: 0.25,
        w: 1.0,
        h: 0.5,
        rotation: 0.0,
    };
    let ghost = reframe::ghost_rect(&cam, Some(BOX));
    let kept = 1.0 - BOX.left - BOX.right;
    close(ghost.w, cam.w / kept, "width");
    // Source x = 0 lands left of the box by what the crop cut on the left.
    let source_left = cam.cx - cam.w / 2.0 - BOX.left * ghost.w;
    close(ghost.cx - ghost.w / 2.0, source_left, "left edge");
    let source_right = cam.cx + cam.w / 2.0 + BOX.right * ghost.w;
    close(ghost.cx + ghost.w / 2.0, source_right, "right edge");
    let source_top = cam.cy - cam.h / 2.0 - BOX.top * ghost.h;
    close(ghost.cy - ghost.h / 2.0, source_top, "top edge");
}

// 7
#[test]
fn an_untagged_picture_is_left_as_it_was() {
    let editor = fixture();
    let timeline = editor.project().active();
    assert_eq!(reframe::group(timeline, "u1"), ["u1"]);
    assert!(reframe::group(timeline, "gone").is_empty());
    assert!(reframe::automatic(timeline, "u1", &|_: &Clip| false).is_none());
    assert!(!reframe::adjusted(timeline.clip("u1").unwrap()));
    // Nothing differs from the automatic framing to begin with.
    for id in ["c1", "c2", "c3", "d1", "d2"] {
        assert!(!reframe::adjusted(timeline.clip(id).unwrap()), "{id}");
    }
}

// 8
#[test]
fn the_tag_round_trips() {
    let editor = fixture();
    let again = Editor::from_document(&to_document(&settings(), editor.project())).unwrap();
    for id in ["c1", "c3", "d1"] {
        assert_eq!(
            get(&again, id).extra.get(KEY),
            get(&editor, id).extra.get(KEY),
            "{id}"
        );
        assert_eq!(Tag::of(&get(&again, id)), Tag::of(&get(&editor, id)));
    }
}
