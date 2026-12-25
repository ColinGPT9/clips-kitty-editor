// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! A 3.0 gaming clip, converted, keeps its columns together (PATCHES.md
//! section 10): a delete, a trim, a speed change, a split and a move of
//! one section's piece reach the other sections of its column, the
//! captions follow, and a copy joins no column.

use concat_doc::commands::{self, ClipMove, Command, Edge, TIME_LINK, time_link};
use concat_doc::model::{ItemId, Model, Speed};
use concat_doc::time::{TICKS_PER_SECOND, Tick, TickDur};
use concat_doc::{Document, kitty};
use serde_json::json;

const S: i64 = TICKS_PER_SECOND;

/// Two columns (0-5 s and 5-10 s) of a gameplay section on the lowest
/// lane and a webcam section above it, and a caption over each column.
fn gaming() -> String {
    let piece = |id: &str, track: &str, role: &str, start: f64, from: f64, link: &str| {
        json!({"id": id, "kind": "video", "trackId": track, "mediaId": "m1",
               "start": start, "duration": 5.0, "sourceStart": from, "speed": 1.0,
               "kittyRole": role, "kittyTimeLink": link})
    };
    let caption = |id: &str, start: f64, color: &str| {
        json!({"id": id, "kind": "text", "trackId": "t3", "start": start, "duration": 1.0,
               "text": {"content": id, "color": color}, "kittyLookLink": "captions"})
    };
    json!({
        "concat": "0.1.0", "version": 2, "name": "clip",
        "media": [{"id": "m1", "kind": "video", "name": "v.mp4", "path": "v.mp4",
                   "duration": 600.0, "width": 1920, "height": 1080, "frameRate": 60.0,
                   "hasAudio": true}],
        "activeTimelineId": "tl",
        "timelines": [{
            "id": "tl", "name": "Main",
            "video": {"width": 1080, "height": 1920, "rateNum": 60, "rateDen": 1},
            "tracks": [{"id": "T4", "kittyRole": "game"}, {"id": "t5", "kittyRole": "cam"},
                       {"id": "t3"}],
            "clips": [
                piece("a1", "T4", "game", 0.0, 100.0, "a"),
                piece("a2", "t5", "cam", 0.0, 100.0, "a"),
                piece("b1", "T4", "game", 5.0, 200.0, "b"),
                piece("b2", "t5", "cam", 5.0, 200.0, "b"),
                caption("k1", 1.0, "#ffffff"),
                caption("k2", 6.0, "#ffd700")
            ]
        }]
    })
    .to_string()
}

struct Bench {
    doc: Document<Model>,
    ids: std::collections::BTreeMap<String, ItemId>,
}

impl Bench {
    fn new() -> Bench {
        let imported = crate::import(&gaming()).expect("imports");
        let ids = imported
            .items
            .iter()
            .map(|((_, old), id)| (old.clone(), *id))
            .collect();
        Bench {
            doc: imported.document,
            ids,
        }
    }

    fn id(&self, old: &str) -> ItemId {
        self.ids[old]
    }

    fn m(&self) -> &Model {
        self.doc.tables()
    }

    fn run(&mut self, command: Command) -> commands::Applied {
        let (after, applied) = commands::made(&self.doc, &command).expect("applies");
        self.doc = after;
        applied
    }

    fn has(&self, old: &str) -> bool {
        self.m().items.get(self.id(old)).is_some()
    }

    /// Start and length, in seconds (rounded to a millisecond).
    fn at(&self, old: &str) -> (f64, f64) {
        self.span(self.id(old))
    }

    fn span(&self, id: ItemId) -> (f64, f64) {
        let item = self.m().items.get(id).expect("there");
        let secs = |t: i64| ((t as f64 / S as f64) * 1000.0).round() / 1000.0;
        (secs(item.start.get()), secs(item.len.get()))
    }
}

#[test]
fn converted_captions_are_heard_in_the_main_piece_under_them() {
    let bench = Bench::new();
    for (caption, piece) in [("k1", "a1"), ("k2", "b1")] {
        let item = bench.m().items.get(bench.id(caption)).expect("a caption");
        assert_eq!(item.heard.map(|h| h.clip), Some(bench.id(piece)));
    }
    assert_eq!(time_link(bench.m(), bench.id("a2")).as_deref(), Some("a"));
}

#[test]
fn a_ripple_delete_takes_the_column_and_its_caption() {
    let mut bench = Bench::new();
    bench.run(Command::RemoveClips {
        items: vec![bench.id("a1")],
        ripple: true,
    });
    assert!(!bench.has("a2"), "the webcam piece goes with the gameplay");
    assert!(!bench.has("k1"), "the caption over it goes");
    assert_eq!(bench.at("b1"), (0.0, 5.0));
    assert_eq!(bench.at("b2"), (0.0, 5.0));
    assert_eq!(bench.at("k2"), (1.0, 1.0), "the next caption follows");
}

#[test]
fn a_ripple_trim_reaches_every_section_once() {
    let mut bench = Bench::new();
    bench.run(Command::TrimClip {
        item: bench.id("a2"),
        edge: Edge::Tail,
        delta: TickDur::new(-S),
        ripple: true,
    });
    assert_eq!(bench.at("a1"), (0.0, 4.0));
    assert_eq!(bench.at("a2"), (0.0, 4.0));
    assert_eq!(bench.at("b1"), (4.0, 5.0));
    assert_eq!(bench.at("b2"), (4.0, 5.0), "moved once, not twice");
    assert_eq!(bench.at("k2"), (5.0, 1.0));
}

/// The batch the window sends for an edge dragged with `pieces` selected.
fn trims(bench: &Bench, pieces: &[&str], edge: Edge, seconds: i64, ripple: bool) -> Command {
    Command::Batch {
        commands: pieces
            .iter()
            .map(|old| Command::TrimClip {
                item: bench.id(old),
                edge,
                delta: TickDur::new(seconds * S),
                ripple,
            })
            .collect(),
    }
}

#[test]
fn a_trim_of_several_selected_pieces_reaches_every_section_once() {
    // The gameplay alone, the sections mixed, the webcam alone, and the
    // columns selected whole: the same clip each time.
    let selections: [&[&str]; 4] = [
        &["b1", "a1"],
        &["a1", "b2"],
        &["a2", "b2"],
        &["a1", "a2", "b1", "b2"],
    ];
    for pieces in selections {
        let mut bench = Bench::new();
        bench.run(trims(&bench, pieces, Edge::Tail, -2, false));
        for (piece, at) in [("a1", 0.0), ("a2", 0.0), ("b1", 5.0), ("b2", 5.0)] {
            assert_eq!(bench.at(piece), (at, 3.0), "{piece}, {pieces:?}");
        }

        let mut bench = Bench::new();
        bench.run(trims(&bench, pieces, Edge::Tail, -2, true));
        for (piece, at) in [("a1", 0.0), ("a2", 0.0), ("b1", 3.0), ("b2", 3.0)] {
            assert_eq!(bench.at(piece), (at, 3.0), "magnetic, {piece}, {pieces:?}");
        }
        assert_eq!(bench.at("k2"), (4.0, 1.0), "the caption follows once");

        let mut bench = Bench::new();
        bench.run(trims(&bench, pieces, Edge::Head, 2, false));
        for (piece, at) in [("a1", 2.0), ("a2", 2.0), ("b1", 7.0), ("b2", 7.0)] {
            assert_eq!(bench.at(piece), (at, 3.0), "head, {piece}, {pieces:?}");
        }
    }
}

#[test]
fn a_trim_with_a_caption_selected_reaches_every_section_in_a_batch_in_a_batch() {
    // A trim that strands a transition is sent with the removal, one
    // batch inside another.
    let mut bench = Bench::new();
    let inner = trims(&bench, &["a1", "k2"], Edge::Tail, -1, false);
    bench.run(Command::Batch {
        commands: vec![
            inner,
            Command::RemoveClips {
                items: Vec::new(),
                ripple: false,
            },
        ],
    });
    assert_eq!(bench.at("a1"), (0.0, 4.0));
    assert_eq!(bench.at("a2"), (0.0, 4.0));
    assert_eq!(bench.at("b1"), (5.0, 5.0), "not selected, not trimmed");
    assert_eq!(bench.at("b2"), (5.0, 5.0));
}

#[test]
fn both_edges_of_one_piece_in_a_batch_reach_every_section() {
    let mut bench = Bench::new();
    let commands = vec![
        trims(&bench, &["a1"], Edge::Head, 1, false),
        trims(&bench, &["a1"], Edge::Tail, -1, false),
        trims(&bench, &["a1"], Edge::Tail, -1, false),
    ];
    bench.run(Command::Batch { commands });
    assert_eq!(bench.at("a1"), (1.0, 2.0));
    assert_eq!(bench.at("a2"), (1.0, 2.0));
}

#[test]
fn a_speed_change_reaches_every_section() {
    let mut bench = Bench::new();
    bench.run(Command::SetClipSpeed {
        item: bench.id("a1"),
        speed: Speed::new(2, 1).expect("a speed"),
        ripple: true,
    });
    assert_eq!(bench.at("a1"), (0.0, 2.5));
    assert_eq!(bench.at("a2"), (0.0, 2.5));
    assert_eq!(bench.at("b1").0, 2.5);
    assert_eq!(bench.at("b2").0, 2.5);
    assert_eq!(bench.at("k1"), (0.5, 0.5), "the caption is retimed");
}

#[test]
fn a_move_takes_the_column_along_on_its_own_lanes() {
    let mut bench = Bench::new();
    let before = bench.m().items.get(bench.id("b2")).expect("b2").lane;
    bench.run(Command::MoveClips {
        moves: vec![ClipMove {
            item: bench.id("b1"),
            start: Tick::new(7 * S),
            lane: None,
        }],
    });
    assert_eq!(bench.at("b1"), (7.0, 5.0));
    assert_eq!(bench.at("b2"), (7.0, 5.0));
    assert_eq!(
        bench.m().items.get(bench.id("b2")).expect("b2").lane,
        before
    );
    assert_eq!(bench.at("k2"), (8.0, 1.0));
}

#[test]
fn a_split_makes_two_columns_that_still_pair_up() {
    let mut bench = Bench::new();
    bench.run(Command::SplitClips {
        items: vec![bench.id("a1")],
        at: Tick::new(S * 5 / 2),
    });
    assert_eq!(bench.at("a2"), (0.0, 2.5), "the webcam piece is cut too");
    let tails: Vec<ItemId> = bench
        .m()
        .items
        .iter()
        .filter(|(_, item)| item.start.get() == S * 5 / 2)
        .map(|(id, _)| id)
        .collect();
    assert_eq!(tails.len(), 2);
    let links: Vec<Option<String>> = tails.iter().map(|id| time_link(bench.m(), *id)).collect();
    assert_eq!(links[0], links[1], "the tails are one column");
    assert_ne!(links[0].as_deref(), Some("a"), "and not the heads' column");
    bench.run(Command::RemoveClips {
        items: vec![tails[0]],
        ripple: false,
    });
    assert!(
        bench.m().items.get(tails[1]).is_none(),
        "the tails go together"
    );
    assert!(bench.has("a1") && bench.has("a2"), "the heads stay");
}

#[test]
fn a_copy_joins_no_column() {
    let mut bench = Bench::new();
    let applied = bench.run(Command::DuplicateClips {
        items: vec![bench.id("b1")],
    });
    let copy = applied.selection.expect("a copy")[0];
    assert_eq!(time_link(bench.m(), copy), None);
    let item = bench.m().items.get(copy).expect("the copy");
    assert_eq!(kitty::get(&item.residual, TIME_LINK), None);
    bench.run(Command::RemoveClips {
        items: vec![copy],
        ripple: false,
    });
    assert!(
        bench.has("b1") && bench.has("b2"),
        "removing the copy leaves the column"
    );
}

#[test]
fn an_unlinked_project_edits_as_upstream() {
    let text = gaming().replace("kittyTimeLink", "other");
    let imported = crate::import(&text).expect("imports");
    let a1 = imported.items[&("tl".to_owned(), "a1".to_owned())];
    let a2 = imported.items[&("tl".to_owned(), "a2".to_owned())];
    let (after, _) = commands::made(
        &imported.document,
        &Command::RemoveClips {
            items: vec![a1],
            ripple: false,
        },
    )
    .expect("applies");
    assert!(after.tables().items.get(a2).is_some());
}

fn title(bench: &Bench, old: &str) -> concat_doc::model::Title {
    match &bench.m().items.get(bench.id(old)).expect("a title").content {
        concat_doc::model::Content::Title(title) => title.clone(),
        _ => panic!("not a title"),
    }
}

#[test]
fn a_caption_restyle_reaches_every_caption_and_keeps_their_own_colour_and_words() {
    let mut bench = Bench::new();
    let second = title(&bench, "k2").color;
    assert_ne!(title(&bench, "k1").color, second);
    let mut new = title(&bench, "k1");
    new.font_size *= 2.0;
    new.shadow = !new.shadow;
    bench.run(Command::UpdateClip {
        item: bench.id("k1"),
        patch: commands::ItemPatch {
            title: Some(new.clone()),
            ..Default::default()
        },
    });
    let other = title(&bench, "k2");
    assert_eq!(other.font_size, new.font_size);
    assert_eq!(other.shadow, new.shadow);
    assert_eq!(other.color, second, "the second speaker keeps its colour");
    assert_eq!(other.content, "k2", "and its words");
    let mut words = title(&bench, "k1");
    words.content = "new words".to_owned();
    bench.run(Command::UpdateClip {
        item: bench.id("k1"),
        patch: commands::ItemPatch {
            title: Some(words),
            ..Default::default()
        },
    });
    assert_eq!(
        title(&bench, "k2").content,
        "k2",
        "a words edit stays its own"
    );
}

#[test]
fn a_caption_placement_reaches_every_caption() {
    let mut bench = Bench::new();
    bench.run(Command::SetClipTransform {
        item: bench.id("k2"),
        offset_x: Some(0.1),
        offset_y: Some(0.25),
        rotation: None,
        scale: Some(1.5),
        stretch_x: None,
        stretch_y: None,
    });
    for old in ["k1", "k2"] {
        let item = bench.m().items.get(bench.id(old)).expect("a caption");
        assert_eq!(item.picture.offset_y.value, 0.25, "{old}");
        assert_eq!(item.picture.scale.value, 1.5, "{old}");
    }
}
