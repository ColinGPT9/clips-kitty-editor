// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! `kittyPatch` (Clips Kitty, PATCHES.md section 16): records put and taken
//! away in the file's own form, as one edit, all or nothing.

mod fixture;

use concat_doc::Origin;
use concat_doc::commands::{Command, run};
use concat_doc::kitty;
use concat_doc::model::{Content, Heard, Item, ItemId, TimedWord, Title};
use fixture::{at, cut, fixture, len, place};
use serde_json::{Value, json};

fn patch(value: Value) -> Command {
    Command::KittyPatch {
        patch: value,
        probed: Vec::new(),
    }
}

#[test]
fn new_records_are_made_with_their_references_and_our_keys() {
    let f = fixture();
    let p = json!({
        "op": "kittyPatch",
        "lanes": {"put": {"new:1": {"sequence": f.seq.to_string(), "order": "t", "kittyRole": "anim"}}},
        "items": {"put": {"new:1": {
            "lane": "new:1", "start": 0, "len": len(0.5).get(),
            "content": {"media": {"media": f.video.to_string()}},
            "kittyBlend": "display", "kittyAnimation": {"file": "a.mov"}
        }}},
        "document": {"kittyPhonePreview": "tiktok"}
    });
    let out = run(&f.doc, &patch(p.clone()), Origin(0)).expect("made");
    let doc = out.commit.expect("a change").into_document();
    let model = doc.tables();
    assert_eq!(out.applied.minted.len(), 2, "a lane, then an item");
    assert_eq!(
        concat_doc::file::kitty_patch::new_names(&p),
        vec![("lanes", "new:1".to_owned()), ("items", "new:1".to_owned())]
    );
    let lane = out.applied.minted[0].typed().expect("a lane id");
    let item = out.applied.minted[1].typed().expect("an item id");
    assert_eq!(out.applied.created, Some(out.applied.minted[1]));
    let lane_record = model.lanes.get(lane).expect("the lane");
    assert_eq!(
        kitty::get_str(&lane_record.residual, "kittyRole").as_deref(),
        Some("anim")
    );
    let item_record = model.items.get(item).expect("the item");
    assert_eq!(item_record.lane, lane);
    assert_eq!(
        kitty::get_str(&item_record.residual, "kittyBlend").as_deref(),
        Some("display")
    );
    assert_eq!(
        kitty::get(&item_record.residual, "kittyAnimation"),
        Some(json!({"file": "a.mov"}))
    );
    assert_eq!(
        kitty::get_str(&model.residual, "kittyPhonePreview").as_deref(),
        Some("tiktok")
    );
}

#[test]
fn a_patch_with_one_bad_record_changes_nothing() {
    let f = fixture();
    let p = json!({
        "op": "kittyPatch",
        "lanes": {"put": {"new:1": {"sequence": f.seq.to_string(), "order": "t"}}},
        "items": {"put": {"new:1": {"lane": "new:9", "start": 0, "len": 100}}}
    });
    assert!(
        run(&f.doc, &patch(p), Origin(0)).is_err(),
        "new:9 is made by nothing"
    );
    let p = json!({"op": "kittyPatch", "items": {"remove": ["c999"]}});
    assert!(run(&f.doc, &patch(p), Origin(0)).is_err(), "not there");
    let p = json!({"op": "kittyPatch", "document": {"glow": 1}});
    assert!(
        run(&f.doc, &patch(p), Origin(0)).is_err(),
        "not one of ours"
    );
    let mut doc = f.doc.clone();
    let piece = place(&mut doc, cut(f.low, 0.0, 2.0, f.video));
    let p = json!({"op": "kittyPatch", "lanes": {"remove": [f.low.to_string()]}});
    assert!(
        run(&doc, &patch(p), Origin(0)).is_err(),
        "a piece would be left on a lane taken away"
    );
    assert!(doc.tables().items.get(piece).is_some());
}

#[test]
fn a_piece_put_on_its_own_id_moves_and_keeps_what_was_heard_in_it() {
    let f = fixture();
    let mut doc = f.doc.clone();
    let piece = place(&mut doc, cut(f.low, 0.0, 4.0, f.video));
    let mut caption = Item::new(
        f.high,
        at(1.0),
        len(1.0),
        Content::Title(Title {
            content: "hello there".into(),
            ..Title::default()
        }),
    );
    caption.heard = Some(Heard {
        clip: piece,
        from: at(1.0),
        to: at(2.0),
    });
    let caption = place(&mut doc, caption);
    // The piece moved a second later, on its own id, as Clips Kitty puts
    // a changed piece.
    let written = concat_doc::file::write(&doc);
    let file: Value = serde_json::from_str(&written).expect("json");
    let mut record = file["items"][piece.to_string()].clone();
    record["start"] = json!(at(1.0).get());
    let p = json!({"op": "kittyPatch", "items": {"put": {piece.to_string(): record}}});
    let out = run(&doc, &patch(p), Origin(0)).expect("made");
    let after = out.commit.expect("a change").into_document();
    let heard = after
        .tables()
        .items
        .get(caption)
        .expect("the caption stays");
    assert!(heard.heard.is_some(), "still heard in its piece");
    assert_eq!(heard.start, at(2.0), "and gone with it");
}

#[test]
fn a_piece_taken_away_leaves_what_was_heard_in_it() {
    let f = fixture();
    let mut doc = f.doc.clone();
    let piece = place(&mut doc, cut(f.low, 0.0, 4.0, f.video));
    let mut caption = Item::new(
        f.high,
        at(1.0),
        len(1.0),
        Content::Title(Title {
            content: "hello there".into(),
            ..Title::default()
        }),
    );
    caption.heard = Some(Heard {
        clip: piece,
        from: at(1.0),
        to: at(2.0),
    });
    let caption = place(&mut doc, caption);
    let p = json!({"op": "kittyPatch", "items": {"remove": [piece.to_string()]}});
    let out = run(&doc, &patch(p), Origin(0)).expect("made");
    let after = out.commit.expect("a change").into_document();
    assert!(after.tables().items.get(piece).is_none());
    let kept = after
        .tables()
        .items
        .get(caption)
        .expect("upstream would take it away with its piece; Clips Kitty keeps it");
    assert!(kept.heard.is_none(), "no longer heard");
    assert_eq!(kept.start, at(1.0), "where it was");
}

#[test]
fn an_effect_named_by_clips_kittys_own_writer_is_put_and_the_count_goes_past_it() {
    use concat_doc::TypedId;
    use concat_doc::model::EffectId;
    let f = fixture();
    let put = |id: &str, order: &str| {
        json!({
            "op": "kittyPatch",
            "lanes": {"put": {"new:1": {"sequence": f.seq.to_string(), "order": order}}},
            "items": {"put": {"new:1": {
                "lane": "new:1", "start": at(0.0).get(), "len": len(1.0).get(),
                "content": {"media": {"media": f.video.to_string()}},
                "effects": [{"id": id, "package": "blur"}]
            }}}
        })
    };
    let out = run(&f.doc, &patch(put("fx7.1", "t")), Origin(0)).expect("an fx7 id is made");
    let doc = out.commit.expect("a change").into_document();
    let first: EffectId = "fx7.1".parse().expect("an effect id");
    assert!(doc.mint().covers(first.raw()), "the count went past fx7.1");
    let out = run(&doc, &patch(put("fx7.2", "u")), Origin(0)).expect("and the next one");
    let doc = out.commit.expect("a change").into_document();
    let second: EffectId = "fx7.2".parse().expect("an effect id");
    assert!(doc.mint().covers(second.raw()));
    let effects: usize = doc
        .tables()
        .items
        .iter()
        .map(|(_, i)| i.effects.len())
        .sum();
    assert_eq!(effects, 2);
}

/// A voice-over line (PATCHES.md section 22) goes in as one patch: its sound
/// piece and its caption, both new, the caption heard in the new piece by
/// its `new:` name, its timed words kept, and Clips Kitty's `kittyVoice` on
/// both.
#[test]
fn a_voice_over_line_goes_in_as_one_patch_with_its_words_heard_in_its_piece() {
    let f = fixture();
    // The two records, in the file's own form, from a draft of them.
    let mut drawn = f.doc.clone();
    let piece = place(&mut drawn, cut(f.low, 0.0, 4.0, f.video));
    let mut caption = Item::new(
        f.high,
        at(1.0),
        len(1.0),
        Content::Title(Title {
            content: "hello there".into(),
            words: vec![
                TimedWord {
                    start: 0.0,
                    end: 0.4,
                    from: 0,
                    to: 5,
                    keyword: false,
                },
                TimedWord {
                    start: 0.5,
                    end: 0.9,
                    from: 6,
                    to: 11,
                    keyword: false,
                },
            ],
            ..Title::default()
        }),
    );
    caption.heard = Some(Heard {
        clip: piece,
        from: at(1.0),
        to: at(2.0),
    });
    let caption = place(&mut drawn, caption);
    let file: Value = serde_json::from_str(&concat_doc::file::write(&drawn)).expect("json");
    let voice =
        json!({"take": "t1", "line": "l1", "text": "hello there", "voice": "kokoro:af_heart"});
    let mut sound = file["items"][piece.to_string()].clone();
    sound["kittyVoice"] = voice.clone();
    let mut words = file["items"][caption.to_string()].clone();
    words["kittyVoice"] = voice.clone();
    words["heard"]["clip"] = json!("new:1");
    let p = json!({"op": "kittyPatch", "items": {"put": {"new:1": sound, "new:2": words}}});
    let out = run(&f.doc, &patch(p), Origin(0)).expect("made");
    assert_eq!(out.applied.minted.len(), 2, "the piece, then its caption");
    let sound_id: ItemId = out.applied.minted[0].typed().expect("an item id");
    let words_id: ItemId = out.applied.minted[1].typed().expect("an item id");
    let doc = out.commit.expect("a change").into_document();
    let model = doc.tables();
    let made = model.items.get(words_id).expect("the caption");
    assert_eq!(
        made.heard.map(|heard| heard.clip),
        Some(sound_id),
        "heard in the new piece"
    );
    let Content::Title(title) = &made.content else {
        panic!("a title");
    };
    assert_eq!(title.words.len(), 2, "the timed words are kept");
    assert_eq!((title.words[1].from, title.words[1].to), (6, 11));
    assert!((title.words[1].start - 0.5).abs() < 1e-9);
    assert_eq!(
        kitty::get(&made.residual, "kittyVoice"),
        Some(voice.clone())
    );
    let sound = model.items.get(sound_id).expect("the piece");
    assert_eq!(kitty::get(&sound.residual, "kittyVoice"), Some(voice));
}
