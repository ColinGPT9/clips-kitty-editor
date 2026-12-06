// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Animations by hand (kitty_anim.rs): the asks, the host's messages and the
//! page's state, with the clock and the timeline passed in; and, read from
//! the source, the parts of the Library that show the page. Slint has no
//! test backend in this build, so the window itself is not driven here.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::kitty_anim::{
    ANSWER_WAIT, Action, Anim, Ctx, GROUPS, Group, LONG_WAIT, LONGEST_S, MAX_FIELD, MAX_ITEMS,
    Making, Message, Preview, Stage, VarKind, data_root, eta_words, inside, parse, receive,
    same_file,
};

const PROJECT: &str = "D:\\Data\\editor\\projects\\p1";
const ROOT: &str = "D:/Data";

fn open(folder: &str) -> bool {
    folder == PROJECT
}

/// A 21.5 s program with the playhead at 5 s, nothing selected.
fn ctx() -> Ctx {
    Ctx {
        playhead: 5.0,
        end: Some(21.5),
        frame: 1.0 / 30.0,
        selected: None,
    }
}

fn catalog_items() -> Value {
    json!([
        { "name": "gg-pop", "kind": "template", "group": "Clips Kitty", "title": "GG pop",
          "description": "A big GG pops in over the game", "tags": ["gg", "gaming"],
          "duration": 1.6, "default_length": 1.6, "addable": true, "text": true,
          "has_preview": true, "poster": "D:/Data/animations/previews/gg-pop/poster.png" },
        { "name": "rain", "kind": "template", "group": "Clips Kitty", "title": "Falling rain",
          "duration": 4, "default_length": "whole", "addable": true, "text": false, "has_preview": true },
        { "name": "light-leak", "kind": "block", "group": "Over the video", "title": "Light leak",
          "tags": ["warm", "film"], "duration": 3, "addable": true, "has_preview": true,
          "poster": "https://static.heygen.ai/x.jpg" },
        { "name": "lower-third", "kind": "block", "group": "Text and cards", "title": "Lower third",
          "duration": 4, "addable": true, "text": ["name", "role"], "has_preview": false },
        { "name": "chart", "kind": "block", "group": "Other blocks", "title": "Bar chart",
          "duration": 5, "addable": true },
        { "name": "wipe", "kind": "block", "group": "Over the video", "title": "Wipe",
          "addable": false, "reason": "A transition: it goes between two clips." },
        { "name": "mystery", "kind": "block", "title": "Mystery", "addable": true, "text": true },
    ])
}

fn catalog(re: u64) -> Value {
    json!({ "project": PROJECT, "kind": "catalog", "re": re, "version": "0.9.94",
            "items": catalog_items() })
}

fn gg_effect(re: u64) -> Value {
    json!({
        "project": PROJECT, "kind": "effect", "re": re, "name": "gg-pop",
        "duration": 1.6, "default_length": 1.6,
        "variables": [
            { "id": "text", "type": "string", "label": "Text", "default": "GG", "maxLength": 16 },
            { "id": "fill", "type": "color", "label": "Fill", "default": "#ffffff" },
            { "id": "size", "type": "enum", "label": "Size", "default": "large",
              "options": [ { "value": "small", "label": "Small" }, { "value": "medium", "label": "Medium" },
                           { "value": "large", "label": "Large" } ] },
            { "id": "spin", "type": "number", "label": "Spin", "default": 0, "min": 0, "max": 360 },
            { "id": "glow_on", "type": "boolean", "label": "Glow", "default": true },
            { "id": "logo", "type": "image", "label": "Logo", "default": "logo.png" },
        ]
    })
}

fn send(anim: &mut Anim, message: Value, ctx: &Ctx, now: Instant) -> bool {
    receive(anim, &message, open, ctx, Some(PROJECT), now)
        .expect("the message is taken")
        .1
}

fn last_ask(anim: &Anim) -> (u64, &'static str, Value) {
    let ask = anim.asks().last().expect("an ask");
    (ask.seq, ask.kind, ask.params.clone())
}

fn kinds(anim: &Anim) -> Vec<&'static str> {
    anim.asks().map(|ask| ask.kind).collect()
}

/// An offered page on screen with the catalog in.
fn loaded(now: Instant) -> Anim {
    let mut anim = Anim::default();
    let ctx = ctx();
    send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "offer", "available": true, "ready": { "ok": true, "text": "" } }),
        &ctx,
        now,
    );
    anim.shown(true, Some(PROJECT), now);
    let (re, kind, _) = last_ask(&anim);
    assert_eq!(kind, "animations.catalog");
    assert!(send(&mut anim, catalog(re), &ctx, now));
    anim
}

/// `loaded`, with the GG pop picked and its settings in.
fn gg_picked(now: Instant) -> Anim {
    let mut anim = loaded(now);
    anim.pick("gg-pop", &ctx(), Some(PROJECT), now);
    let effect = anim
        .asks()
        .find(|ask| ask.kind == "animations.effect")
        .map(|ask| ask.seq)
        .expect("the settings are asked for");
    assert!(send(&mut anim, gg_effect(effect), &ctx(), now));
    anim
}

// ── the messages ──

#[test]
fn every_kind_parses_and_a_bad_one_is_refused() {
    let base = |kind: &str, extra: Value| {
        let mut message = json!({ "project": PROJECT, "kind": kind });
        for (key, value) in extra.as_object().unwrap() {
            message[key] = value.clone();
        }
        message
    };
    let good = [
        base("offer", json!({ "available": true })),
        base(
            "offer",
            json!({ "available": false, "ready": { "ok": false, "text": "Install it" } }),
        ),
        catalog(1),
        base(
            "preview",
            json!({ "re": 2, "name": "gg-pop", "poster": "", "frames": [] }),
        ),
        base(
            "preview",
            json!({ "re": 2, "name": "gg-pop", "error": "offline" }),
        ),
        gg_effect(3),
        base(
            "layer",
            json!({ "re": 4, "file": "anim-1.mov", "editable": true, "effect": "gg-pop",
                             "values": { "text": "GG", "spin": 3, "glow_on": true }, "start": 2, "duration": 1.6 }),
        ),
        base("accepted", json!({ "re": 5 })),
        base(
            "progress",
            json!({ "re": 5, "stage": "render", "fraction": 0.4, "eta_s": 12.5 }),
        ),
        base("progress", json!({ "stage": "lint" })),
        base(
            "done",
            json!({ "re": 5, "action": "add", "file": "anim-2.mov", "name": "gg-pop", "start": 5 }),
        ),
        base(
            "failed",
            json!({ "re": 5, "text": "The animation came out invisible, so it wasn't added." }),
        ),
        base("failed", json!({ "text": "No re" })),
    ];
    for message in good {
        let (project, _) = parse(&message).unwrap_or_else(|error| panic!("{message}: {error}"));
        assert_eq!(project, PROJECT);
    }
    let long = "x".repeat(2001);
    let too_many: Vec<Value> = (0..=MAX_ITEMS)
        .map(|i| json!({ "name": format!("b{i}") }))
        .collect();
    let bad = [
        (json!("text"), "bad message: params"),
        (json!({ "project": PROJECT }), "bad message: kind"),
        (base("shout", json!({})), "unknown kind"),
        (base("offer", json!({})), "bad message: available"),
        (
            base("offer", json!({ "available": "yes" })),
            "bad message: available",
        ),
        (base("catalog", json!({ "re": 1 })), "bad message: items"),
        (
            base("catalog", json!({ "re": 1, "items": too_many })),
            "bad message: items",
        ),
        (
            base("catalog", json!({ "re": 1, "items": [ { "name": "" } ] })),
            "bad message: items.name",
        ),
        (
            base(
                "catalog",
                json!({ "re": 1, "items": [ { "name": "a", "title": long.clone() } ] }),
            ),
            "bad message: items.title",
        ),
        (
            base(
                "catalog",
                json!({ "re": 1, "items": [ { "name": "a", "text": 3 } ] }),
            ),
            "bad message: items.text",
        ),
        (base("catalog", json!({ "items": [] })), "bad message: re"),
        (base("effect", json!({ "re": 1 })), "bad message: variables"),
        (
            base(
                "effect",
                json!({ "re": 1, "variables": [ { "type": "string" } ] }),
            ),
            "bad message: variables.id",
        ),
        (
            base(
                "effect",
                json!({ "re": 1, "variables": [ { "id": "a", "options": [ { "value": [1] } ] } ] }),
            ),
            "bad message: variables.options",
        ),
        (base("layer", json!({ "re": 1 })), "bad message: file"),
        (
            base(
                "layer",
                json!({ "re": 1, "file": "a", "values": { "x": [1] } }),
            ),
            "bad message: values",
        ),
        (
            base("progress", json!({ "fraction": "half" })),
            "bad message: fraction",
        ),
        (
            base("done", json!({ "re": 1, "action": "explode" })),
            "bad message: action",
        ),
        (base("failed", json!({ "text": long })), "bad message: text"),
    ];
    for (message, want) in bad {
        assert_eq!(parse(&message).unwrap_err(), want, "{message}");
    }
}

#[test]
fn another_projects_message_is_refused() {
    let mut anim = Anim::default();
    let message = json!({ "project": "D:\\Other", "kind": "offer", "available": true });
    let refused = receive(
        &mut anim,
        &message,
        open,
        &ctx(),
        Some(PROJECT),
        Instant::now(),
    );
    assert_eq!(refused.unwrap_err(), "not the open project");
    assert!(!anim.page.offered);
}

// ── the catalog ──

#[test]
fn the_catalog_is_asked_once_when_the_tab_shows_and_grouped_in_order() {
    let now = Instant::now();
    let mut anim = Anim::default();
    // Not offered: nothing is asked.
    anim.shown(true, Some(PROJECT), now);
    assert_eq!(anim.asks().count(), 0);
    let anim = {
        let anim = loaded(now);
        assert_eq!(kinds(&anim), ["animations.catalog"]);
        anim
    };
    assert_eq!(GROUPS[0], Group::Kitty);
    assert_eq!(GROUPS[4], Group::Off);
    let page = &anim.page;
    assert!(page.loaded);
    // Clips Kitty first, the GG pop first in it.
    let first: Vec<&str> = page
        .rows()
        .iter()
        .map(|block| block.name.as_str())
        .collect();
    assert_eq!(first, ["gg-pop", "rain"]);
    assert_eq!(page.count(Group::Kitty), 2);
    assert_eq!(page.count(Group::Over), 1);
    // A block with words and no group is a text block.
    assert_eq!(page.count(Group::Text), 2);
    assert_eq!(page.count(Group::Other), 1);
    // A block that cannot be added is in the last group, whatever its own.
    assert_eq!(page.count(Group::Off), 1);
    let wipe = page.block("wipe").unwrap();
    assert_eq!(wipe.group, Group::Off);
    assert_eq!(wipe.reason, "A transition: it goes between two clips.");
    let rain = page.block("rain").unwrap();
    assert!(rain.whole);
    // A second show asks nothing more.
    let mut anim = anim;
    anim.shown(false, Some(PROJECT), now);
    anim.shown(true, Some(PROJECT), now);
    assert_eq!(anim.asks().count(), 1);
}

#[test]
fn search_finds_blocks_across_the_groups() {
    let now = Instant::now();
    let mut anim = loaded(now);
    anim.search("GG");
    let found: Vec<&str> = anim
        .page
        .rows()
        .iter()
        .map(|block| block.name.as_str())
        .collect();
    assert_eq!(found, ["gg-pop"]);
    // By tag, by description, every word.
    anim.search("film warm");
    let found: Vec<&str> = anim
        .page
        .rows()
        .iter()
        .map(|block| block.name.as_str())
        .collect();
    assert_eq!(found, ["light-leak"]);
    anim.search("zzzz");
    assert!(anim.page.rows().is_empty());
    // A group pick clears the search.
    anim.group(4);
    assert!(anim.page.search.is_empty());
    let off: Vec<&str> = anim
        .page
        .rows()
        .iter()
        .map(|block| block.name.as_str())
        .collect();
    assert_eq!(off, ["wipe"]);
    anim.group(9);
    assert_eq!(anim.page.group, 4);
    // A search is held to the longest field.
    anim.search(&"a".repeat(500));
    assert_eq!(anim.page.search.chars().count(), MAX_FIELD);
}

// ── picking and the form ──

#[test]
fn picking_asks_for_the_settings_and_the_preview_and_starts_at_the_playhead() {
    let now = Instant::now();
    let mut anim = loaded(now);
    anim.pick("gg-pop", &ctx(), Some(PROJECT), now);
    assert_eq!(
        kinds(&anim),
        [
            "animations.catalog",
            "animations.effect",
            "animations.preview"
        ]
    );
    assert_eq!(anim.page.start, 5.0);
    assert!((anim.page.length - 1.6).abs() < 1e-9);
    assert!(!anim.page.until_end);
    assert!(!anim.page.can_add(), "Add waits for the settings");
    // Picking it again asks nothing.
    anim.pick("gg-pop", &ctx(), Some(PROJECT), now);
    assert_eq!(anim.asks().count(), 3);
    // A block with no preview is not asked for one.
    anim.pick("lower-third", &ctx(), Some(PROJECT), now);
    assert_eq!(anim.asks().last().unwrap().kind, "animations.effect");
    assert_eq!(
        anim.page.previews.get("lower-third"),
        Some(&Preview::Missing)
    );
    // A rain covers the clip from the playhead to the end.
    anim.pick("rain", &ctx(), Some(PROJECT), now);
    assert!(anim.page.until_end);
    assert!((anim.page.length - 16.5).abs() < 1e-9);
    // The playhead past the end is held one frame before it.
    let late = Ctx {
        playhead: 30.0,
        ..ctx()
    };
    anim.pick("chart", &late, Some(PROJECT), now);
    assert!((anim.page.start - (21.5 - 1.0 / 30.0)).abs() < 1e-9);
    assert!(anim.page.length <= 1.0 / 30.0 + 1e-9);
    // An unknown name is ignored.
    anim.pick("nothing", &ctx(), Some(PROJECT), now);
    assert_eq!(anim.page.picked.as_deref(), Some("chart"));
}

#[test]
fn up_and_down_pick_the_next_row() {
    let now = Instant::now();
    let mut anim = loaded(now);
    anim.step(1, &ctx(), Some(PROJECT), now);
    assert_eq!(anim.page.picked.as_deref(), Some("gg-pop"));
    anim.step(1, &ctx(), Some(PROJECT), now);
    assert_eq!(anim.page.picked.as_deref(), Some("rain"));
    anim.step(1, &ctx(), Some(PROJECT), now);
    assert_eq!(anim.page.picked.as_deref(), Some("rain"), "held at the end");
    anim.step(-1, &ctx(), Some(PROJECT), now);
    assert_eq!(anim.page.picked.as_deref(), Some("gg-pop"));
}

#[test]
fn the_form_is_built_from_the_typed_settings() {
    let now = Instant::now();
    let mut anim = gg_picked(now);
    let effect = anim.page.effect().expect("the settings");
    let kinds: Vec<VarKind> = effect.variables.iter().map(|var| var.kind).collect();
    assert_eq!(
        kinds,
        [
            VarKind::Text,
            VarKind::Colour,
            VarKind::Choice,
            VarKind::Number,
            VarKind::Switch,
            VarKind::Picture
        ]
    );
    assert_eq!(effect.variables[0].max_len, 16);
    assert_eq!(
        effect.variables[2].options[1],
        (json!("medium"), "Medium".to_owned())
    );
    // The defaults fill the form; a picture is never sent.
    let sent = anim.page.variables();
    assert_eq!(sent["text"], json!("GG"));
    assert_eq!(sent["fill"], json!("#ffffff"));
    assert_eq!(sent["size"], json!("large"));
    assert!(!sent.contains_key("logo"));
    // Each kind takes only its own values.
    anim.set_text("text", "GG WP and a lot more words");
    assert_eq!(
        anim.page.values["text"],
        json!("GG WP and a lot "),
        "16 characters at most"
    );
    anim.set_text("fill", "red");
    assert_eq!(
        anim.page.values["fill"],
        json!("#ffffff"),
        "a colour is not text"
    );
    anim.set_colour("fill", "#00FF00");
    assert_eq!(anim.page.values["fill"], json!("#00ff00"));
    anim.set_colour("fill", "green");
    assert_eq!(
        anim.page.values["fill"],
        json!("#00ff00"),
        "not a colour code"
    );
    anim.set_number("spin", 999.0);
    assert_eq!(anim.page.values["spin"], json!(360.0), "held at the most");
    anim.set_number("spin", f64::NAN);
    assert_eq!(anim.page.values["spin"], json!(360.0));
    anim.set_choice("size", 1);
    assert_eq!(anim.page.values["size"], json!("medium"));
    anim.set_choice("size", 7);
    assert_eq!(anim.page.values["size"], json!("medium"));
    anim.set_switch("glow_on", false);
    assert_eq!(anim.page.values["glow_on"], json!(false));
    anim.set_text("logo", "mine.png");
    assert!(!anim.page.variables().contains_key("logo"));
    // Reset puts the block's own back.
    anim.reset();
    assert_eq!(anim.page.values["text"], json!("GG"));
    assert_eq!(anim.page.values["size"], json!("large"));
}

#[test]
fn start_and_length_stay_inside_the_program() {
    let now = Instant::now();
    let mut anim = gg_picked(now);
    let ctx = ctx();
    anim.set_start(-3.0, &ctx);
    assert_eq!(anim.page.start, 0.0);
    anim.set_start(21.0, &ctx);
    assert!(
        (anim.page.length - 0.5).abs() < 1e-9,
        "the length is cut at the end"
    );
    anim.set_start(10.0, &ctx);
    anim.set_length(500.0, &ctx);
    assert!((anim.page.length - 11.5).abs() < 1e-9);
    anim.set_length(0.0, &ctx);
    assert!((anim.page.length - 0.1).abs() < 1e-9);
    anim.set_until_end(true, &ctx);
    assert!((anim.page.length - 11.5).abs() < 1e-9);
    anim.set_start(15.0, &ctx);
    assert!(
        (anim.page.length - 6.5).abs() < 1e-9,
        "until the end follows the start"
    );
    anim.set_until_end(false, &ctx);
    assert!(
        (anim.page.length - 1.6).abs() < 1e-9,
        "back to its own length"
    );
    anim.use_playhead(&ctx);
    assert_eq!(anim.page.start, 5.0);
    // Without a program, the longest is 120 s.
    let empty = Ctx {
        end: None,
        ..ctx.clone()
    };
    anim.set_length(1000.0, &empty);
    assert_eq!(anim.page.length, LONGEST_S);
}

// ── add, update, delete ──

#[test]
fn add_sends_every_setting_and_shows_the_progress_then_the_layer() {
    let now = Instant::now();
    let mut anim = gg_picked(now);
    let ctx = ctx();
    anim.set_text("text", "GG WP");
    anim.set_colour("fill", "#00ff00");
    assert!(anim.page.can_add());
    anim.add(Some(PROJECT), now);
    let (re, kind, params) = last_ask(&anim);
    assert_eq!(kind, "animations.add");
    assert_eq!(params["effect"], json!("gg-pop"));
    assert_eq!(params["start"], json!(5.0));
    assert_eq!(params["duration"], json!(1.6));
    // Every setting but the picture: a text left as it was is sent too,
    // because the engine leaves a text it is not sent empty.
    assert_eq!(
        params["variables"],
        json!({ "text": "GG WP", "fill": "#00ff00", "size": "large", "spin": 0, "glow_on": true })
    );
    assert!(anim.page.busy());
    assert!(!anim.page.can_add(), "Add is off while a make runs");
    // A second press asks nothing.
    anim.add(Some(PROJECT), now);
    assert_eq!(
        anim.asks()
            .filter(|ask| ask.kind == "animations.add")
            .count(),
        1
    );
    // The form stays editable.
    anim.set_text("text", "NICE");
    assert_eq!(anim.page.values["text"], json!("NICE"));

    let message = |kind: &str, extra: Value| {
        let mut message = json!({ "project": PROJECT, "kind": kind });
        for (key, value) in extra.as_object().unwrap() {
            message[key] = value.clone();
        }
        message
    };
    assert!(send(
        &mut anim,
        message("accepted", json!({ "re": re })),
        &ctx,
        now
    ));
    assert!(matches!(
        anim.page.making,
        Making::Working {
            stage: Stage::Ready,
            ..
        }
    ));
    // No time limit once taken.
    anim.tick(now + LONG_WAIT * 4);
    assert!(matches!(anim.page.making, Making::Working { .. }));
    assert!(send(
        &mut anim,
        message(
            "progress",
            json!({ "re": re, "stage": "render", "fraction": 0.5, "eta_s": 7.2 })
        ),
        &ctx,
        now
    ));
    assert_eq!(
        anim.page.making,
        Making::Working {
            re,
            action: Action::Add,
            stage: Stage::Rendering,
            fraction: Some(0.5),
            eta: Some(7.2),
        }
    );
    // Another make's progress is not this one's.
    assert!(!send(
        &mut anim,
        message("progress", json!({ "re": re + 50, "stage": "gate" })),
        &ctx,
        now
    ));
    assert!(send(
        &mut anim,
        message(
            "done",
            json!({ "re": re, "action": "add", "file": "D:/Data/animations/anim-7.mov", "name": "gg-pop", "start": 5 })
        ),
        &ctx,
        now
    ));
    assert!(!anim.page.busy());
    assert!(anim.page.status.contains("GG pop"), "{}", anim.page.status);
    assert!(anim.page.status.contains("5.00"), "{}", anim.page.status);
    assert_eq!(
        anim.take_select().as_deref(),
        Some("D:/Data/animations/anim-7.mov")
    );
    assert_eq!(anim.take_select(), None);
    // A done that comes again is ignored.
    assert!(!send(
        &mut anim,
        message("done", json!({ "re": re, "file": "x" })),
        &ctx,
        now
    ));
}

#[test]
fn a_failed_add_gives_the_controls_back_with_the_apps_words() {
    let now = Instant::now();
    let mut anim = gg_picked(now);
    anim.add(Some(PROJECT), now);
    let (re, _, _) = last_ask(&anim);
    let text = "The animation came out invisible, so it wasn't added.";
    assert!(send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "failed", "re": re, "text": text }),
        &ctx(),
        now
    ));
    assert!(!anim.page.busy());
    assert_eq!(anim.page.error, Some((text.to_owned(), false)));
    assert!(anim.page.can_add());
    // An add the host never takes gives up after its wait.
    anim.add(Some(PROJECT), now);
    assert!(anim.page.error.is_none());
    assert!(!anim.tick(now + LONG_WAIT - Duration::from_millis(1)));
    assert!(anim.tick(now + LONG_WAIT));
    assert!(!anim.page.busy());
    assert_eq!(
        anim.page.error.as_ref().map(|(_, retry)| *retry),
        Some(true)
    );
}

#[test]
fn not_ready_or_cant_be_added_keeps_add_off() {
    let now = Instant::now();
    let mut anim = gg_picked(now);
    send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "offer", "available": true, "ready": { "ok": false, "text": "Install HyperFrames first." } }),
        &ctx(),
        now,
    );
    assert_eq!(
        anim.page.add_block(),
        Err("Install HyperFrames first.".to_owned())
    );
    send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "offer", "available": true, "ready": { "ok": true, "text": "" } }),
        &ctx(),
        now,
    );
    anim.pick("wipe", &ctx(), Some(PROJECT), now);
    assert_eq!(
        anim.page.add_block(),
        Err("A transition: it goes between two clips.".to_owned())
    );
    anim.add(Some(PROJECT), now);
    assert!(!anim.asks().any(|ask| ask.kind == "animations.add"));
    // The offer goes: nothing can be added.
    send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "offer", "available": false }),
        &ctx(),
        now,
    );
    assert!(!anim.page.offered);
    assert!(anim.page.add_block().is_err());
}

/// `gg_picked`, with a GG layer selected on the timeline and its settings in.
fn layer_selected(now: Instant) -> (Anim, Ctx) {
    let mut anim = gg_picked(now);
    let ctx = Ctx {
        selected: Some(("anim-3.mov".to_owned(), 8.0, 1.6)),
        ..ctx()
    };
    assert!(anim.selection(&ctx, Some(PROJECT), now));
    let (re, kind, params) = last_ask(&anim);
    assert_eq!(kind, "animations.layer");
    assert_eq!(params, json!({ "file": "anim-3.mov" }));
    // The same selection asks nothing more.
    assert!(!anim.selection(&ctx, Some(PROJECT), now));
    assert!(send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "layer", "re": re, "file": "anim-3.mov", "editable": true,
                "effect": "gg-pop", "title": "GG pop",
                "values": { "text": "GG WP", "fill": "#00ff00", "size": "large", "spin": 0, "glow_on": true },
                "start": 7.0, "duration": 1.6 }),
        &ctx,
        now
    ));
    (anim, ctx)
}

#[test]
fn a_selected_layer_fills_the_form_and_update_sends_only_what_changed() {
    let now = Instant::now();
    let (mut anim, ctx) = layer_selected(now);
    assert!(anim.page.editing());
    assert_eq!(anim.page.picked.as_deref(), Some("gg-pop"));
    assert_eq!(anim.page.values["text"], json!("GG WP"));
    // The place is the editor's, not the record's.
    assert_eq!(anim.page.start, 8.0);
    assert_eq!(anim.page.group, Group::Kitty as usize);
    // Nothing changed: Update is off.
    assert_eq!(anim.page.update_params(), None);
    assert!(!anim.page.can_update());
    // A retime only.
    anim.set_start(9.0, &ctx);
    assert_eq!(
        anim.page.update_params(),
        Some(json!({ "file": "anim-3.mov", "start": 9.0 }))
    );
    anim.set_start(8.0, &ctx);
    // New words: every setting goes, so the render has them all.
    anim.set_text("text", "NICE");
    anim.set_choice("size", 1);
    let params = anim.page.update_params().expect("an update");
    assert_eq!(params["file"], json!("anim-3.mov"));
    assert_eq!(params["variables"]["text"], json!("NICE"));
    assert_eq!(params["variables"]["size"], json!("medium"));
    assert!(params.get("start").is_none());
    anim.update(Some(PROJECT), now);
    let (re, kind, _) = last_ask(&anim);
    assert_eq!(kind, "animations.update");
    assert!(send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "done", "re": re, "action": "update", "file": "anim-4.mov", "name": "gg-pop" }),
        &ctx,
        now
    ));
    assert_eq!(anim.take_select().as_deref(), Some("anim-4.mov"));
    assert!(!anim.page.busy());
}

#[test]
fn delete_removes_only_the_selected_layer() {
    let now = Instant::now();
    let (mut anim, ctx) = layer_selected(now);
    assert!(anim.page.can_delete());
    anim.delete(Some(PROJECT), now);
    let (re, kind, params) = last_ask(&anim);
    assert_eq!(kind, "animations.delete");
    assert_eq!(params, json!({ "file": "anim-3.mov" }));
    assert!(!anim.page.can_delete(), "once");
    assert!(send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "done", "re": re, "action": "delete", "file": "anim-3.mov" }),
        &ctx,
        now
    ));
    assert!(anim.page.layer.is_none());
    assert!(!anim.page.status.is_empty());
    assert_eq!(anim.take_select(), None, "nothing to select after a delete");
}

#[test]
fn a_layer_written_by_ai_chat_can_be_deleted_but_not_updated() {
    let now = Instant::now();
    let mut anim = loaded(now);
    let ctx = Ctx {
        selected: Some(("anim-9.mov".to_owned(), 0.0, 3.0)),
        ..ctx()
    };
    anim.selection(&ctx, Some(PROJECT), now);
    let (re, _, _) = last_ask(&anim);
    send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "layer", "re": re, "file": "anim-9.mov", "editable": true, "effect": "" }),
        &ctx,
        now,
    );
    let layer = anim.page.layer.as_ref().expect("the band shows");
    assert!(
        !layer.editable,
        "no block: not editable whatever the host says"
    );
    assert!(!anim.page.editing());
    assert!(anim.page.can_delete());
    assert!(!anim.page.can_update());
}

#[test]
fn an_undo_that_takes_the_layer_away_clears_the_band() {
    let now = Instant::now();
    let (mut anim, _) = layer_selected(now);
    assert!(anim.page.layer.is_some());
    // The editor's selection no longer holds an animation layer.
    assert!(anim.selection(&ctx(), Some(PROJECT), now));
    assert!(anim.page.layer.is_none());
    assert!(!anim.page.editing());
    // A drag of the selected layer moves the form's start with it.
    let (mut anim, mut moved) = layer_selected(now);
    moved.selected = Some(("anim-3.mov".to_owned(), 10.0, 1.6));
    assert!(anim.selection(&moved, Some(PROJECT), now));
    assert_eq!(anim.page.start, 10.0);
    assert_eq!(
        anim.page.update_params(),
        None,
        "the editor already has it there"
    );
}

#[test]
fn a_late_layer_answer_for_another_selection_is_ignored() {
    let now = Instant::now();
    let mut anim = gg_picked(now);
    let first = Ctx {
        selected: Some(("anim-1.mov".to_owned(), 1.0, 1.6)),
        ..ctx()
    };
    anim.selection(&first, Some(PROJECT), now);
    let (re, _, _) = last_ask(&anim);
    let second = Ctx {
        selected: Some(("anim-2.mov".to_owned(), 3.0, 1.6)),
        ..ctx()
    };
    anim.selection(&second, Some(PROJECT), now);
    assert!(!send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "layer", "re": re, "file": "anim-1.mov", "editable": true, "effect": "gg-pop" }),
        &second,
        now
    ));
    assert!(anim.page.layer.is_none());
}

// ── previews and the clock ──

#[test]
fn preview_paths_outside_the_data_folder_are_dropped() {
    let now = Instant::now();
    let mut anim = loaded(now);
    anim.pick("gg-pop", &ctx(), Some(PROJECT), now);
    let re = anim
        .asks()
        .find(|ask| ask.kind == "animations.preview")
        .unwrap()
        .seq;
    send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "preview", "re": re, "name": "gg-pop",
                "poster": "C:/Windows/evil.png",
                "frames": ["D:/Data/animations/previews/gg-pop/frame-01.png",
                           "D:/Data/animations/../../secret.png",
                           "D:/Data/animations/previews/gg-pop/frame-02.png"] }),
        &ctx(),
        now,
    );
    assert_eq!(
        anim.page.previews.get("gg-pop"),
        Some(&Preview::Shown {
            poster: String::new(),
            frames: vec![
                "D:/Data/animations/previews/gg-pop/frame-01.png".to_owned(),
                "D:/Data/animations/previews/gg-pop/frame-02.png".to_owned(),
            ],
        })
    );
    // Offline: "Couldn't get the preview", and the form still works.
    anim.pick("light-leak", &ctx(), Some(PROJECT), now);
    let re = anim.asks().last().unwrap().seq;
    send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "preview", "re": re, "name": "light-leak", "error": "offline" }),
        &ctx(),
        now,
    );
    assert_eq!(anim.page.previews.get("light-leak"), Some(&Preview::Failed));
    // Try again asks for it afresh.
    anim.try_again(Some(PROJECT), now);
    assert_eq!(anim.page.previews.get("light-leak"), Some(&Preview::Asking));
}

#[test]
fn an_unanswered_ask_says_so_and_a_late_answer_is_ignored() {
    let now = Instant::now();
    let mut anim = Anim::default();
    send(
        &mut anim,
        json!({ "project": PROJECT, "kind": "offer", "available": true }),
        &ctx(),
        now,
    );
    anim.shown(true, Some(PROJECT), now);
    let (re, _, _) = last_ask(&anim);
    assert!(!anim.tick(now + Duration::from_secs(29)));
    assert!(anim.tick(now + LONG_WAIT));
    assert_eq!(
        anim.page.error.as_ref().map(|(_, retry)| *retry),
        Some(true)
    );
    assert!(!send(&mut anim, catalog(re), &ctx(), now));
    assert!(!anim.page.loaded);
    // Try again asks again; that answer is taken.
    anim.try_again(Some(PROJECT), now);
    let (re, kind, _) = last_ask(&anim);
    assert_eq!(kind, "animations.catalog");
    assert!(send(&mut anim, catalog(re), &ctx(), now));
    assert!(anim.page.loaded);
    assert!(ANSWER_WAIT < LONG_WAIT);
}

#[test]
fn another_project_starts_the_page_afresh() {
    let now = Instant::now();
    let (mut anim, _) = layer_selected(now);
    anim.add(Some(PROJECT), now);
    let jump = anim.page.jump;
    anim.switched(Some("E:\\Other\\editor\\projects\\p2"));
    assert!(!anim.page.offered);
    assert!(!anim.page.loaded);
    assert!(anim.page.layer.is_none());
    assert!(!anim.page.busy());
    assert_eq!(anim.page.jump, jump);
    assert_eq!(anim.page.root.as_deref(), Some("E:/Other"));
    assert!(!anim.tick(now + LONG_WAIT * 2), "nothing is waited for");
}

#[test]
fn asks_are_numbered_and_the_last_ones_kept() {
    let now = Instant::now();
    let mut anim = loaded(now);
    for name in ["gg-pop", "rain", "light-leak", "lower-third", "chart"]
        .iter()
        .cycle()
        .take(40)
    {
        anim.pick(name, &ctx(), Some(PROJECT), now);
    }
    let seqs: Vec<u64> = anim.asks().map(|ask| ask.seq).collect();
    assert!(seqs.len() <= crate::kitty_langs::ASKS_KEPT);
    assert!(seqs.windows(2).all(|pair| pair[1] == pair[0] + 1));
    assert!(anim.asks().all(|ask| ask.project == PROJECT));
}

// ── helpers ──

#[test]
fn file_names_folders_and_times() {
    assert!(same_file("anim-1.mov", "D:\\Data\\animations\\anim-1.mov"));
    assert!(same_file("D:/a/ANIM-1.MOV", "anim-1.mov"));
    assert!(!same_file("anim-1.mov", "anim-2.mov"));
    assert!(!same_file("", ""));
    assert_eq!(data_root(PROJECT).as_deref(), Some(ROOT));
    assert_eq!(
        data_root("D:/Data/clips/projects/p1/").as_deref(),
        Some(ROOT)
    );
    // The Concat project sits deeper, in <id>/p/<name>: still the data folder.
    assert_eq!(
        data_root("D:\\Data\\editor\\projects\\p1\\p\\speech_vertical_20s").as_deref(),
        Some(ROOT)
    );
    assert_eq!(data_root("D:/Data/editor/projects"), None);
    assert_eq!(data_root("D:/Data/p1/p/name"), None);
    assert_eq!(data_root("p1"), None);
    assert_eq!(data_root("D:/../editor/projects/p1"), None);
    assert!(inside(ROOT, "D:\\Data\\animations\\previews\\a.png"));
    assert!(inside(ROOT, "d:/data/animations/a.png"));
    assert!(!inside(ROOT, "D:/Data"));
    assert!(!inside(ROOT, "D:/DataX/a.png"));
    assert!(!inside(ROOT, "D:/Data/../x.png"));
    assert!(!inside(ROOT, "https://static.heygen.ai/x.jpg"));
    assert!(!inside("", "D:/Data/a.png"));
    assert_eq!(eta_words(None), "");
    assert!(eta_words(Some(12.2)).contains("13"));
    assert!(eta_words(Some(130.0)).contains('3'));
}

// ── the source of the page ──

fn ui(relative: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("ui")
            .join(relative),
    )
    .unwrap_or_else(|error| panic!("reading ui/{relative}: {error}"))
    .replace("\r\n", "\n")
}

#[test]
fn the_library_shows_the_tab_only_while_offered() {
    let pane = ui("workspace/media-pane.slint");
    assert!(pane.contains("if root.kitty-anim-offered: LibraryTab {"));
    assert!(pane.contains("label: I18n.t(\"kitty.anim.tab\");"));
    assert!(pane.contains("if root.tab == 90 && root.kitty-anim-offered: Rectangle {"));
    // Its own Flickable, not dragged: Tab reaches the fields below the fold
    // and Slint scrolls each into view.
    let start = pane.find("kitty-anim-flick := Flickable {");
    let page = &pane[start.expect("the page's scroll")..];
    let head: String = page.chars().take(300).collect();
    assert!(head.contains("interactive: false;"));
    assert!(pane.contains("KittyAnimationsForm {"));
    assert!(pane.contains("kitty-anim-foot-page := KittyAnimationsFooter {"));
    // The foot holds only the main button and the progress: what went
    // wrong, Add as new and Delete scroll with the page.
    let page = ui("dialogs/kitty-animations.slint");
    let foot_page = &page[page.find("export component KittyAnimationsFooter").unwrap()..];
    assert!(!foot_page.contains("kitty.anim.addAsNew"));
    assert!(!foot_page.contains("kitty.anim.delete"));
    assert!(!foot_page.contains("root.data.error"));
    let form = &page[..page.find("export component KittyAnimationsFooter").unwrap()];
    assert!(form.contains("kitty.anim.addAsNew"));
    assert!(form.contains("kitty.anim.delete"));
    assert!(pane.contains(
        "height: Math.max(0px, parent.height - kitty-foot.height - kitty-anim-foot.height);"
    ));
    let foot = &pane[pane
        .find("kitty-anim-foot := Rectangle {")
        .expect("the foot")..];
    assert!(
        foot.chars()
            .take(800)
            .collect::<String>()
            .contains("background: Theme.panel;")
    );
    // The tab sits beside Stickers, before Transitions.
    let stickers = pane.find("label: I18n.t(\"mediaPane.stickers\");").unwrap();
    let mine = pane.find("label: I18n.t(\"kitty.anim.tab\");").unwrap();
    let transitions = pane
        .find("label: I18n.t(\"mediaPane.transitions\");")
        .unwrap();
    assert!(stickers < mine && mine < transitions);
    let seat = ui("workspace/seat.slint");
    for line in [
        "kitty-anim: Editor.kitty-anim;",
        "kitty-anim-offered: Editor.kitty-anim-offered;",
        "kitty-anim-add => { Editor.kitty-anim-add(); }",
        "kitty-anim-delete => { Editor.kitty-anim-delete(); }",
    ] {
        assert!(seat.contains(line), "seat.slint: {line}");
    }
}

/// Tab reaches every control below the fold, and Slint scrolls it into
/// view: nothing between a focus stop and the page's Flickable clips
/// (Slint lets Tab past only a Flickable's clip; PATCHES.md, section 19c).
#[test]
fn nothing_between_a_control_and_the_page_scroll_clips() {
    let controls = ui("dialogs/kitty-anim-controls.slint");
    assert!(
        !controls.contains("clip:"),
        "the page's own controls clip nothing"
    );
    let page = ui("dialogs/kitty-animations.slint");
    let form = &page[page
        .find("export component KittyAnimationsForm")
        .expect("the form")
        ..page
            .find("export component KittyAnimationsFooter")
            .expect("the foot")];
    for clipping in ["DialogSection", "Field {", "ColourField", "SearchField"] {
        assert!(!form.contains(clipping), "{clipping} clips its controls");
    }
    for own in [
        "KittyAnimSection {",
        "KittyAnimSearch {",
        "KittyAnimInput {",
        "KittyAnimColour {",
    ] {
        assert!(form.contains(own), "{own}");
    }
    // The one clip on the form is the preview picture's, and it holds no
    // control: Play sits under it.
    assert_eq!(form.matches("clip: true").count(), 1);
    let preview = &form[form.find("clip: true").unwrap()..];
    let preview = &preview[..preview
        .find("if root.data.frames.length > 1: HorizontalLayout")
        .expect("Play")];
    assert!(!preview.contains("KittyAction"));
    // The buttons and the switch clip nothing either.
    let langs = ui("dialogs/kitty-languages.slint");
    for name in [
        "export component KittyAction",
        "export component KittySwitch",
    ] {
        let rest = &langs[langs.find(name).expect(name) + name.len()..];
        let end = rest.find("\ncomponent ").unwrap_or(rest.len());
        let end = end.min(rest.find("\nexport component ").unwrap_or(rest.len()));
        assert!(!rest[..end].contains("clip:"), "{name} clips");
    }
}

#[test]
fn every_word_on_the_page_is_a_kitty_line() {
    let page = ui("dialogs/kitty-animations.slint");
    let mut calls = 0;
    for (at, _) in page.match_indices("I18n.t") {
        let rest = &page[at..];
        let open = rest.find('(').unwrap();
        let argument = rest[open + 1..].trim_start();
        assert!(
            argument.starts_with("\"kitty.anim."),
            "a line that is not the page's own: {}",
            &rest[..rest.find('\n').unwrap_or(rest.len())]
        );
        calls += 1;
    }
    assert!(calls >= 30, "found {calls} lines");
    for line in page.lines() {
        let line = line.trim();
        for property in ["text: \"", "label: \"", "tip: \"", "placeholder: \""] {
            assert!(!line.starts_with(property), "a literal: {line}");
        }
    }
    assert!(!page.contains('\u{2014}'), "no em dash");
    // No script or download from the page: pictures come from Rust.
    assert!(!page.contains("http"));
}

#[test]
fn the_stage_words_and_groups_are_kitty_lines() {
    for group in GROUPS {
        assert!(
            !group.label().starts_with("kitty."),
            "{group:?} has English"
        );
    }
    for stage in [
        Stage::Ready,
        Stage::Checking,
        Stage::Rendering,
        Stage::Result,
        Stage::Placing,
    ] {
        assert!(
            !stage.words().starts_with("kitty."),
            "{stage:?} has English"
        );
    }
    let message = Message::Failed {
        re: None,
        text: String::new(),
    };
    let mut anim = Anim::default();
    anim.answer(message, &ctx(), Some(PROJECT), Instant::now());
    assert!(!anim.page.error.as_ref().unwrap().0.starts_with("kitty."));
}

/// Typing in a setting changes its row in place: the Field is not rebuilt,
/// so it keeps its focus (black-box S2: only the first key was kept).
#[test]
fn a_typed_setting_changes_its_row_in_place() {
    use slint::Model;
    let field = |id: &str, kind: i32, text: &str| crate::ui::KittyAnimField {
        id: id.into(),
        kind,
        text: text.into(),
        ..Default::default()
    };
    let model = slint::VecModel::from(vec![field("name", 0, ""), field("role", 0, "")]);
    crate::kitty_anim::sync_fields(&model, vec![field("name", 0, "C"), field("role", 0, "")]);
    crate::kitty_anim::sync_fields(&model, vec![field("name", 0, "Cl"), field("role", 0, "")]);
    assert_eq!(model.row_count(), 2);
    assert_eq!(model.row_data(0).unwrap().text, "Cl");
    // Another block's settings replace the rows.
    crate::kitty_anim::sync_fields(&model, vec![field("text", 0, "GG")]);
    assert_eq!(model.row_count(), 1);
    assert_eq!(model.row_data(0).unwrap().id, "text");
    // The page reads the settings from their own model, never from the
    // data struct that is set anew on every change.
    let page = ui("dialogs/kitty-animations.slint");
    assert!(page.contains("for field in root.fields:"));
    assert!(!page.contains("in root.data.fields"));
    assert!(!page.contains("root.data.fields.length"));
    assert!(ui("workspace/seat.slint").contains("kitty-anim-fields: Editor.kitty-anim-fields;"));
    assert!(ui("workspace/media-pane.slint").contains("fields: root.kitty-anim-fields;"));
}

/// A narrow panel (black-box T1): Start wraps Use playhead under it rather
/// than shrinking to a sliver, and the scroll reaches the last row with
/// padding the Add bar's height under it.
#[test]
fn a_narrow_panel_keeps_every_row_in_reach() {
    let page = ui("dialogs/kitty-animations.slint");
    assert!(page.contains("if !root.start-wraps: KittyAction {"));
    assert!(page.contains("if root.start-wraps: HorizontalLayout {"));
    assert_eq!(
        page.matches("I18n.t(\"kitty.anim.usePlayhead\")").count(),
        3
    );
    assert!(page.contains("playhead-words.preferred-width"));
    assert!(page.contains("out property <length> content-bottom: end-mark.y + end-mark.height;"));
    // The mark is the form's last child.
    let form = &page[page.find("export component KittyAnimationsForm").unwrap()
        ..page.find("export component KittyAnimationsFooter").unwrap()];
    let mark = form.find("end-mark := Rectangle {").expect("the mark");
    assert!(form[mark..].contains("height: 0px;"));
    assert!(!form[mark..].contains("KittyAction"));
    let controls = ui("dialogs/kitty-anim-controls.slint");
    assert!(controls.contains("min-width: 48px;"));
    let pane = ui("workspace/media-pane.slint");
    let flick = &pane[pane.find("kitty-anim-flick := Flickable {").unwrap()..];
    let head: String = flick.chars().take(900).collect();
    assert!(head.contains("kitty-anim-form.content-bottom"));
    assert!(head.contains("+ 4px + kitty-anim-foot.height);"));
}

/// Tab and Shift+Tab walk the groups and the Library tabs on the
/// Animations tab (black-box T1: Shift+Tab skipped them), and the main
/// button's ring shows outside its accent fill.
#[test]
fn the_groups_and_the_library_tabs_take_tab() {
    let pane = ui("workspace/media-pane.slint");
    assert!(pane.contains("for group[index] in root.kitty-anim.groups: KittyAnimGroupRow {"));
    assert!(!pane.contains("in root.kitty-anim.groups: CategoryRow"));
    assert!(
        pane.contains(
            "property <bool> kitty-anim-keys: root.tab == 90 && root.kitty-anim-offered;"
        )
    );
    assert_eq!(pane.matches("LibraryTab {\n").count(), 10, "the chips");
    assert_eq!(pane.matches("keyboard: root.kitty-anim-keys;").count(), 10);
    let tab = &pane[pane
        .find("component LibraryTab inherits Rectangle {")
        .unwrap()..];
    let tab = &tab[..tab.find("\ncomponent StripEnd").unwrap()];
    let scope = tab.find("FocusScope {").expect("a focus");
    assert!(
        scope < tab.find("drag := DragArea {").unwrap(),
        "under the press"
    );
    assert!(tab.contains("enabled: root.keyboard || self.has-focus;"));
    let page = ui("dialogs/kitty-animations.slint");
    let row = &page[page.find("export component KittyAnimGroupRow").unwrap()..];
    let row = &row[..row.find("\n}\n").unwrap()];
    assert!(row.contains("FocusScope {"));
    assert!(row.contains("event.text == \" \" || event.text == \"\\n\""));
    assert!(row.contains("border-color: Theme.accent;"));
    let langs = ui("dialogs/kitty-languages.slint");
    let action = &langs[langs.find("export component KittyAction").unwrap()..];
    let action = &action[..action.find("\n}\n").unwrap()];
    assert!(action.contains("x: root.primary ? -3px : 0px;"));
}

/// A tooltip goes when the page scrolls, when a sheet opens, and when a
/// button's reason changes under the pointer (black-box F3).
#[test]
fn tooltips_follow_the_page() {
    let pane = ui("workspace/media-pane.slint");
    let flick = &pane[pane.find("kitty-anim-flick := Flickable {").unwrap()..];
    let head: String = flick.chars().take(1400).collect();
    assert!(head.contains("changed viewport-y => { Tips.close(); }"));
    assert!(ui("app.slint").contains("changed sheet-up => { Tips.close(); }"));
    let langs = ui("dialogs/kitty-languages.slint");
    assert!(langs.contains("property <string> why: root.enabled ? \"\" : root.tip;"));
    assert!(langs.contains("active: under.has-hover && root.why != \"\";"));
}
