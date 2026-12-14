// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Reframing (Clips Kitty) on a document alone; see `reframe.rs`. A wide
//! file laid three times on the main lane: the first two pieces are camera
//! shot "picture-1" and ride an automatic path, the third is shot
//! "picture-2" and still. A fourth, untagged piece sits on another lane.

use concat_doc::Origin;
use concat_doc::commands::{Command, KeyProperty};
use concat_doc::model::{Crop, Ease, Item, ItemId, MediaKind, Model};
use serde_json::{Value, json};

use super::Footprint;
use super::reframe::{self, Axes, By, KEY, Tag};
use crate::doc_view::{self, bench::Bench};

/// How close two numbers must be to be the same here.
const CLOSE: f64 = 1e-6;

const BOX: Crop = Crop {
    left: 0.47,
    top: 0.06,
    right: 0.02,
    bottom: 0.14,
};

struct Shots {
    bench: Bench,
    c1: ItemId,
    c2: ItemId,
    c3: ItemId,
    plain: ItemId,
}

/// The automatic path of shot "picture-1", in source seconds.
fn path() -> Value {
    json!([
        {"t": 0.0, "v": 0.2},
        {"t": 4.0, "v": 0.1},
        {"t": 8.0, "v": -0.1},
        {"t": 10.0, "v": -0.1}
    ])
}

fn tagged(shot: &str, keys: Value) -> Value {
    json!({
        "v": 1, "by": "offset", "axes": "x", "shot": shot,
        "auto": {"scale": 1.0, "offsetX": 0.2, "offsetY": 0.0, "keys": keys}
    })
}

/// `value` as the item's `kittyReframe`, put straight into the document,
/// as a converted 3.0 project holds it.
fn tag(bench: &mut Bench, id: ItemId, value: &Value) {
    let mut draft = bench.document.begin("tag", Origin(0));
    draft
        .tables_mut()
        .items
        .update(id, |item| {
            concat_doc::kitty::set(&mut item.residual, KEY, Some(value));
        })
        .expect("the item is there");
    bench.document = draft.commit().expect("commits").into_document();
}

impl Shots {
    fn new() -> Shots {
        let mut bench = Bench::new();
        let media = bench.add_media("wide.mp4", MediaKind::Video, 10.0);
        let main = bench.main_lane();
        let c1 = bench.add_clip(media, main, 0.0);
        let c2 = bench.add_clip(media, main, 10.0);
        let c3 = bench.add_clip(media, main, 20.0);
        let other = bench.lane(0);
        let plain = bench.add_clip(media, other, 0.0);
        for id in [c1, c2] {
            tag(&mut bench, id, &tagged("picture-1", path()));
        }
        tag(&mut bench, c3, &tagged("picture-2", json!([])));
        let mut shots = Shots {
            bench,
            c1,
            c2,
            c3,
            plain,
        };
        // Every piece where the automatic framing puts it.
        for id in [c1, c2, c3] {
            let command = reframe::automatic(shots.doc(), &text(id), &|_| false)
                .expect("a tagged piece has an automatic framing");
            shots.bench.apply(&command);
        }
        shots
    }

    fn doc(&self) -> &Model {
        self.bench.doc()
    }

    fn item(&self, id: ItemId) -> Item {
        doc_view::item(self.doc(), id).expect("there").clone()
    }
}

fn text(id: ItemId) -> String {
    doc_view::text(id).to_string()
}

fn with_tag(value: Value) -> Option<Tag> {
    let shots = Shots::new();
    let mut item = shots.item(shots.plain);
    concat_doc::kitty::set(&mut item.residual, KEY, Some(&value));
    Tag::of(&item)
}

#[test]
fn reframe_tag_reads_the_3_0_key_and_nothing_else() {
    let tag = with_tag(tagged("picture-1", path())).expect("read");
    assert_eq!(tag.by, By::Offset);
    assert_eq!(tag.axes, Axes { x: true, y: false });
    assert_eq!(tag.shot, "picture-1");
    assert_eq!(tag.auto.keys.len(), 4);
    assert_eq!(tag.auto.offset_x, Some(0.2));
    let crop = with_tag(json!({"v": 1, "by": "crop", "axes": "xy", "shot": "g1",
        "auto": {"crop": {"left": 0.47, "top": 0.06, "right": 0.02, "bottom": 0.14}}}))
    .expect("a crop tag");
    assert_eq!(crop.by, By::Crop);
    assert_eq!(crop.axes, Axes { x: true, y: true });
    assert_eq!(crop.auto.crop, Some(BOX));
    for odd in [
        json!({"v": 2, "by": "offset", "shot": "a"}),
        json!({"v": 1, "by": "zoom", "shot": "a"}),
        json!({"v": 1, "by": "offset", "shot": ""}),
        json!({"v": 1, "by": "offset", "axes": "z", "shot": "a"}),
        json!("picture-1"),
    ] {
        assert!(with_tag(odd.clone()).is_none(), "{odd}");
    }
    let shots = Shots::new();
    assert!(Tag::of(&shots.item(shots.plain)).is_none());
}

#[test]
fn reframe_group_is_the_camera_shot_on_its_sequence() {
    let shots = Shots::new();
    let doc = shots.doc();
    assert_eq!(
        reframe::group(doc, &text(shots.c2)),
        vec![text(shots.c1), text(shots.c2)]
    );
    assert_eq!(reframe::group(doc, &text(shots.c3)), vec![text(shots.c3)]);
    assert_eq!(
        reframe::group(doc, &text(shots.plain)),
        vec![text(shots.plain)]
    );
    assert!(reframe::group(doc, "nothing").is_empty());
}

#[test]
fn reframe_slides_stop_at_the_source_s_edges() {
    // A picture 3.16 frames wide overhangs 1.08 frames either side.
    let half = (3.16 - 1.0) / 2.0;
    assert!((reframe::slide_offset(0.0, 0.5, 3.16) - 0.5).abs() < CLOSE);
    assert!((reframe::slide_offset(0.0, 5.0, 3.16) - half).abs() < CLOSE);
    assert!((reframe::slide_offset(0.0, -5.0, 3.16) + half).abs() < CLOSE);
    assert_eq!(
        reframe::slide_offset(0.3, 0.5, 1.0),
        0.3,
        "no bigger than the frame"
    );
    let slid = reframe::slide_crop(BOX, (0.1, 0.0), (0.5, 0.8), Axes { x: true, y: false });
    assert!(
        (slid.left + slid.right - (BOX.left + BOX.right)).abs() < CLOSE,
        "same size"
    );
    assert!(slid.left < BOX.left, "the window moves against the pointer");
    assert_eq!((slid.top, slid.bottom), (BOX.top, BOX.bottom), "x only");
    let far = reframe::slide_crop(BOX, (-9.0, 0.0), (0.5, 0.8), Axes { x: true, y: false });
    assert!(
        (far.right).abs() < CLOSE && (far.left - 0.49).abs() < CLOSE,
        "held at the edge"
    );
}

#[test]
fn reframe_the_ghost_is_the_whole_source() {
    let footprint = Footprint {
        cx: 0.5,
        cy: 0.5,
        w: 0.5,
        h: 0.8,
        rotation: 0.0,
    };
    let whole = reframe::ghost_rect(&footprint, Some(BOX));
    assert!((whole.w - 0.5 / 0.51).abs() < CLOSE);
    assert!((whole.h - 0.8 / 0.8).abs() < CLOSE);
    assert!(
        whole.cx < 0.5,
        "more is cut on the left, so the source reaches further left"
    );
    assert_eq!(reframe::ghost_rect(&footprint, None), footprint);
}

#[test]
fn reframe_the_automatic_path_lands_at_content_ticks() {
    let shots = Shots::new();
    let c1 = shots.item(shots.c1);
    let tag = Tag::of(&c1).expect("tagged");
    let keys = reframe::mapped_keys(&c1, &tag.auto.keys);
    assert_eq!(keys.first().map(|key| key.0), Some(0.0));
    assert_eq!(keys.last().map(|key| key.0), Some(1.0));
    assert!(
        keys.iter()
            .any(|(at, value)| (at - 0.4).abs() < 1e-3 && (value - 0.1).abs() < CLOSE)
    );
    // Laid on the piece: keys on offsetX, riding the path.
    assert!(!c1.picture.offset_x.keys.is_empty());
    let middle = doc_view::value_at(&c1.picture.offset_x, doc_view::at_share(&c1, 0.6));
    assert!((middle - 0.0).abs() < 1e-3, "{middle}");
    // A still shot is one value.
    let c3 = shots.item(shots.c3);
    assert!(c3.picture.offset_x.keys.is_empty());
    assert!((c3.picture.offset_x.value - 0.2).abs() < CLOSE);
    for id in [shots.c1, shots.c2, shots.c3] {
        assert!(
            !reframe::adjusted(&shots.item(id)),
            "untouched shots keep auto"
        );
    }
}

#[test]
fn reframe_a_slide_is_one_step_for_the_whole_shot() {
    let mut shots = Shots::new();
    let before = shots.doc().clone();
    let members = reframe::group(&before, &text(shots.c1));
    // What the gesture's echo holds at the release.
    let mut after = before.clone();
    for member in &members {
        let id = doc_view::parse::<ItemId>(member).expect("an id");
        after
            .items
            .update(id, |item| reframe::hold_offset(item, Some(-0.5), None))
            .expect("there");
    }
    let commands = reframe::release(&before, &after, &members);
    assert!(!commands.is_empty());
    let untouched = shots.item(shots.c3);
    shots.bench.apply(&Command::Batch { commands });
    for id in [shots.c1, shots.c2] {
        let item = shots.item(id);
        assert!(
            item.picture.offset_x.keys.is_empty(),
            "one position for the shot"
        );
        assert!((item.picture.offset_x.value + 0.5).abs() < CLOSE);
        assert!(reframe::adjusted(&item));
    }
    assert_eq!(
        shots.item(shots.c3),
        untouched,
        "another shot is left alone"
    );
    // Automatic framing puts the whole shot back, as one batch.
    let back = reframe::automatic(shots.doc(), &text(shots.c2), &|_| false).expect("a batch");
    assert!(matches!(back, Command::Batch { .. }));
    shots.bench.apply(&back);
    for id in [shots.c1, shots.c2] {
        assert!(!reframe::adjusted(&shots.item(id)), "back on its path");
    }
}

#[test]
fn reframe_automatic_skips_a_locked_piece_and_crops_come_back() {
    let mut shots = Shots::new();
    let crop_tag = json!({"v": 1, "by": "crop", "axes": "x", "shot": "g1",
        "auto": {"crop": {"left": 0.47, "top": 0.06, "right": 0.02, "bottom": 0.14}}});
    tag(&mut shots.bench, shots.plain, &crop_tag);
    let id = text(shots.plain);
    let back = reframe::automatic(shots.doc(), &id, &|_| false).expect("a crop back");
    shots.bench.apply(&back);
    assert_eq!(shots.item(shots.plain).picture.crop, Some(BOX));
    assert!(!reframe::adjusted(&shots.item(shots.plain)));
    let slid = reframe::slide_crop(BOX, (0.1, 0.0), (0.5, 0.8), Axes { x: true, y: false });
    let before = shots.doc().clone();
    let mut after = before.clone();
    after
        .items
        .update(shots.plain, |item| item.picture.crop = Some(slid))
        .expect("there");
    let commands = reframe::release(&before, &after, std::slice::from_ref(&id));
    assert_eq!(commands.len(), 1, "the crop alone");
    shots.bench.apply(&Command::Batch { commands });
    assert!(reframe::adjusted(&shots.item(shots.plain)));
    assert!(
        reframe::automatic(shots.doc(), &id, &|_| true).is_none(),
        "locked"
    );
}

#[test]
fn reframe_a_razor_keeps_the_shot_on_both_pieces() {
    let mut shots = Shots::new();
    let tail = shots
        .bench
        .apply(&Command::SplitClips {
            items: vec![shots.c3],
            at: doc_view::tick(25.0),
        })
        .created
        .and_then(|id| id.typed::<ItemId>())
        .expect("a second piece");
    let tag = Tag::of(&shots.item(tail)).expect("the tail keeps the tag");
    assert_eq!(tag.shot, "picture-2");
    assert_eq!(
        reframe::group(shots.doc(), &text(shots.c3)),
        vec![text(shots.c3), text(tail)]
    );
    // A key on the piece is its own: Automatic framing clears it.
    shots.bench.apply(&Command::SetClipKey {
        item: tail,
        property: KeyProperty::OffsetX,
        at: doc_view::at_share(&shots.item(tail), 0.5),
        value: 0.7,
        ease: Ease::LINEAR,
    });
    assert!(reframe::adjusted(&shots.item(tail)));
    let back = reframe::automatic(shots.doc(), &text(tail), &|_| false).expect("a batch");
    shots.bench.apply(&back);
    assert!(shots.item(tail).picture.offset_x.keys.is_empty());
    assert!(!reframe::adjusted(&shots.item(tail)));
}
