// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! kittyPatch (PATCHES section 10): a caption lane's restyle keeps the
//! height its captions were dragged to.

use concat_doc::Tick;
use concat_doc::commands::Command;
use concat_doc::model::ItemId;

use super::restyle_offset_y;
use crate::doc_view::bench::Bench;

fn title_at(bench: &mut Bench, second: i64, offset_y: f64) -> String {
    let id = bench
        .apply(&Command::AddTextClip {
            start: Tick::from_whole_seconds(second).unwrap(),
            len: None,
            lane: None,
            above: false,
            offset_y: Some(offset_y),
            title: None,
        })
        .created
        .and_then(|id| id.typed::<ItemId>())
        .expect("a title was made");
    id.to_string()
}

#[test]
fn captions_dragged_together_keep_their_new_height() {
    let mut bench = Bench::new();
    let ids = [
        title_at(&mut bench, 0, -0.1),
        title_at(&mut bench, 10, -0.1),
    ];
    assert!((restyle_offset_y(bench.doc(), &ids, 0.3) + 0.1).abs() < 1e-9);
}

#[test]
fn captions_at_different_heights_take_the_lane_height() {
    let mut bench = Bench::new();
    let ids = [title_at(&mut bench, 0, -0.1), title_at(&mut bench, 10, 0.2)];
    assert!((restyle_offset_y(bench.doc(), &ids, 0.3) - 0.3).abs() < 1e-9);
}

#[test]
fn no_captions_take_the_lane_height() {
    let bench = Bench::new();
    assert!((restyle_offset_y(bench.doc(), &[], 0.3) - 0.3).abs() < 1e-9);
}
