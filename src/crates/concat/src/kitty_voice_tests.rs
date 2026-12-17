// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Voice-over with Clips Kitty's voices (kitty_voice.rs): the asks, the
//! host's messages and the form's state, with the clock and the timeline
//! passed in; and, read from the source, the hooks that show the form in
//! the Text to speech pane. Slint has no test backend in this build, so the
//! window itself is not driven here.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::kitty_voice::{
    ANSWER_WAIT, Action, Ctx, LONG_WAIT, Line, MAX_ENGINES, MAX_LINE, MAX_LINES, MAX_VOICES,
    Making, Message, SPEEDS, Voice, line_from, lines_of, parse, receive,
};

const PROJECT: &str = "D:\\Data\\editor\\projects\\p1";

fn open(folder: &str) -> bool {
    folder == PROJECT
}

fn ctx() -> Ctx {
    Ctx {
        playhead: 4.25,
        open: true,
        line: None,
    }
}

fn send(voice: &mut Voice, message: Value, now: Instant) -> bool {
    let mut params = message;
    params["project"] = json!(PROJECT);
    receive(voice, &params, open, Some(PROJECT), now)
        .expect("the message is taken")
        .1
}

fn last_ask(voice: &Voice) -> (u64, &'static str, Value) {
    let ask = voice.asks().last().expect("an ask");
    (ask.seq, ask.kind, ask.params.clone())
}

fn engines() -> Value {
    json!([
        { "id": "kokoro", "name": "Built-in", "ready": true },
        { "id": "voicebox", "name": "Voicebox", "ready": false,
          "code": "not_running", "message": "Open Voicebox to use it.", "pace": false },
        { "id": "elevenlabs", "name": "ElevenLabs", "ready": true, "paid": true,
          "speed": { "min": 0.7, "max": 1.2 } }
    ])
}

/// A reducer the host has offered its voices to, with the options and the
/// built-in voice's English voices in.
fn ready(now: Instant) -> Voice {
    let mut voice = Voice::default();
    send(
        &mut voice,
        json!({ "kind": "offer", "available": true }),
        now,
    );
    let (re, kind, params) = last_ask(&voice);
    assert_eq!(kind, "voice.options");
    assert!(params["locale"].is_string());
    send(
        &mut voice,
        json!({ "kind": "options", "re": re, "engines": engines(), "engine": "kokoro",
                "languages": [{ "code": "en", "name": "English" }, { "code": "es", "name": "Spanish" }],
                "language": "en", "speed": { "min": 0.5, "max": 2 } }),
        now,
    );
    let (re, kind, params) = last_ask(&voice);
    assert_eq!(kind, "voice.voices");
    assert_eq!(params, json!({ "engine": "kokoro", "language": "en" }));
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "kokoro", "language": "en",
                "voices": [
                    { "id": "kokoro:af_bella", "label": "Bella", "detail": "American" },
                    { "id": "kokoro:af_heart", "label": "Heart", "detail": "American" },
                    { "id": "kokoro:bf_off", "label": "Off", "ready": false }
                ],
                "default": "kokoro:af_heart" }),
        now,
    );
    voice
}

fn a_line() -> Line {
    Line {
        item: "it-7".to_owned(),
        line: "line-2".to_owned(),
        take: "take-1".to_owned(),
        text: "The second line.".to_owned(),
        voice: "kokoro:af_bella".to_owned(),
        language: "en".to_owned(),
        speed: Some(1.1),
    }
}

#[test]
fn every_message_kind_parses() {
    let project = json!(PROJECT);
    for message in [
        json!({ "kind": "offer", "available": true }),
        json!({ "kind": "options", "re": 1, "engines": engines(), "engine": "kokoro",
                "languages": [{ "code": "en", "name": "English" }], "language": "en" }),
        json!({ "kind": "voices", "re": 2, "engine": "kokoro", "language": "en",
                "voices": [{ "id": "kokoro:af_heart", "label": "Heart" }], "default": "kokoro:af_heart",
                "message": "", "code": "" }),
        json!({ "kind": "line", "re": 3, "item": "it-1", "text": "Hi", "voice": "kokoro:af_heart" }),
        json!({ "kind": "accepted", "re": 4 }),
        json!({ "kind": "progress", "re": 4, "stage": "speaking", "line": 1, "lines": 3, "fraction": 0.2 }),
        json!({ "kind": "progress", "text": "Working" }),
        json!({ "kind": "done", "re": 4, "action": "make", "lines": 3, "start": 4.25 }),
        json!({ "kind": "done", "re": 5, "action": "redo", "text": "Line redone.", "overlap": true }),
        json!({ "kind": "failed", "re": 4, "text": "Open Voicebox to use it.", "code": "not_running", "retry": true }),
        json!({ "kind": "failed", "text": "Gone" }),
    ] {
        let mut params = message.clone();
        params["project"] = project.clone();
        let (folder, _) = parse(&params).unwrap_or_else(|why| panic!("{message}: {why}"));
        assert_eq!(folder, PROJECT);
    }
}

#[test]
fn the_engines_carry_their_flags_and_speeds() {
    let params = json!({ "project": PROJECT, "kind": "options", "re": 1, "engines": engines(),
                         "speed": { "min": 0.5, "max": 2 } });
    let Ok((_, Message::Options { engines, speed, .. })) = parse(&params) else {
        panic!("options");
    };
    assert_eq!(speed, Some((0.5, 2.0)));
    assert!(engines[0].ready && engines[0].pace && !engines[0].paid);
    assert_eq!(engines[0].speed, (0.5, 2.0));
    assert!(!engines[1].ready && !engines[1].pace);
    assert_eq!(engines[1].message, "Open Voicebox to use it.");
    assert!(engines[2].paid);
    assert_eq!(engines[2].speed, (0.7, 1.2));
}

#[test]
fn bad_messages_are_refused_with_the_field() {
    let long = "x".repeat(2001);
    let many_engines: Vec<Value> = (0..=MAX_ENGINES)
        .map(|n| json!({ "id": format!("e{n}"), "name": "E" }))
        .collect();
    let many_voices: Vec<Value> = (0..=MAX_VOICES)
        .map(|n| json!({ "id": format!("v{n}") }))
        .collect();
    for (message, why) in [
        (json!("nope"), "bad message: params"),
        (
            json!({ "kind": "offer", "available": true }),
            "bad message: project",
        ),
        (json!({ "project": PROJECT }), "bad message: kind"),
        (
            json!({ "project": PROJECT, "kind": "dance" }),
            "unknown kind",
        ),
        (
            json!({ "project": PROJECT, "kind": "offer" }),
            "bad message: available",
        ),
        (
            json!({ "project": PROJECT, "kind": "options" }),
            "bad message: re",
        ),
        (
            json!({ "project": PROJECT, "kind": "options", "re": 1, "engines": many_engines }),
            "bad message: engines",
        ),
        (
            json!({ "project": PROJECT, "kind": "options", "re": 1, "engines": [{ "name": "No id" }] }),
            "bad message: engines.id",
        ),
        (
            json!({ "project": PROJECT, "kind": "options", "re": 1, "speed": { "min": 2, "max": 1 } }),
            "bad message: speed",
        ),
        (
            json!({ "project": PROJECT, "kind": "voices", "re": 1, "voices": many_voices }),
            "bad message: voices",
        ),
        (
            json!({ "project": PROJECT, "kind": "voices", "re": 1, "voices": [{ "label": "No id" }] }),
            "bad message: voices.id",
        ),
        (
            json!({ "project": PROJECT, "kind": "line", "re": 1 }),
            "bad message: item",
        ),
        (
            json!({ "project": PROJECT, "kind": "progress", "fraction": "half" }),
            "bad message: fraction",
        ),
        (
            json!({ "project": PROJECT, "kind": "done", "re": 1, "action": "dance" }),
            "bad message: action",
        ),
        (
            json!({ "project": PROJECT, "kind": "failed", "text": long }),
            "bad message: text",
        ),
    ] {
        assert_eq!(
            parse(&message).map(|_| ()),
            Err(why.to_owned()),
            "{message}"
        );
    }
}

#[test]
fn another_projects_message_is_refused() {
    let mut voice = Voice::default();
    let params = json!({ "project": "D:\\Other", "kind": "offer", "available": true });
    let refused = receive(&mut voice, &params, open, Some(PROJECT), Instant::now());
    assert_eq!(refused.map(|_| ()), Err("not the open project".to_owned()));
    assert!(!voice.page.offered);
}

#[test]
fn nothing_is_asked_until_the_host_offers_its_voices() {
    let now = Instant::now();
    let mut voice = Voice::default();
    voice.shown(Some(PROJECT), now);
    voice.make(&ctx(), Some(PROJECT), now);
    assert_eq!(voice.asks().count(), 0);
    assert!(!voice.page.offered);
}

#[test]
fn the_offer_asks_for_the_options_and_they_pick_the_hosts_engine_and_voice() {
    let now = Instant::now();
    let voice = ready(now);
    let page = &voice.page;
    assert!(page.offered && page.loaded);
    assert_eq!(page.engine.as_deref(), Some("kokoro"));
    assert_eq!(page.language.as_deref(), Some("en"));
    assert_eq!(
        page.voice.as_deref(),
        Some("kokoro:af_heart"),
        "the list's default"
    );
    assert!(page.captions, "captions are on by default");
    assert_eq!(page.speed_range(), SPEEDS);
    assert!(page.paced());
}

#[test]
fn showing_the_form_asks_for_the_options_afresh_once_at_a_time() {
    let now = Instant::now();
    let mut voice = ready(now);
    let before = voice.asks().count();
    voice.shown(Some(PROJECT), now);
    voice.shown(Some(PROJECT), now);
    assert_eq!(
        voice.asks().count(),
        before + 1,
        "one ask while one is waiting"
    );
    assert_eq!(last_ask(&voice).1, "voice.options");
}

#[test]
fn a_new_options_answer_keeps_the_picks_it_still_lists() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.pick_engine(2, Some(PROJECT), now);
    voice.shown(Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "options", "re": re, "engines": engines(), "engine": "kokoro",
                "languages": [{ "code": "en" }], "language": "en" }),
        now,
    );
    assert_eq!(voice.page.engine.as_deref(), Some("elevenlabs"), "kept");
    assert!(voice.page.voices.is_empty(), "the lists are asked again");
    assert_eq!(
        last_ask(&voice).2,
        json!({ "engine": "elevenlabs", "language": "en" })
    );
}

#[test]
fn an_engine_that_is_not_ready_stays_picked_and_says_why() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.pick_engine(1, Some(PROJECT), now);
    assert_eq!(
        voice.page.engine.as_deref(),
        Some("voicebox"),
        "never swapped"
    );
    assert_eq!(voice.page.voice, None);
    assert!(!voice.page.paced(), "Voicebox takes no speed");
    let (re, kind, params) = last_ask(&voice);
    assert_eq!(kind, "voice.voices");
    assert_eq!(params, json!({ "engine": "voicebox", "language": "en" }));
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "voicebox", "language": "en", "voices": [],
                "message": "Open Voicebox to use it.", "code": "not_running" }),
        now,
    );
    let data = crate::kitty_voice::data(&voice.page);
    assert_eq!(data.engine_note.as_str(), "Open Voicebox to use it.");
    assert_eq!(data.voices_note.as_str(), "Open Voicebox to use it.");
    assert!(!data.can_act, "no voice to speak with");
    voice.edit("Hello");
    voice.make(&ctx(), Some(PROJECT), now);
    assert_eq!(last_ask(&voice).1, "voice.voices", "nothing asked to make");
    assert!(voice.page.error.is_some());
}

#[test]
fn a_paid_engine_says_so_and_holds_its_speeds() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.set_speed(1.8);
    voice.pick_engine(2, Some(PROJECT), now);
    assert_eq!(voice.page.speed_range(), (0.7, 1.2));
    assert!(
        (voice.page.speed - 1.2).abs() < 1e-9,
        "held to the engine's top"
    );
    voice.set_speed(0.2);
    assert!((voice.page.speed - 0.7).abs() < 1e-9);
    let data = crate::kitty_voice::data(&voice.page);
    assert!(!data.paid_note.is_empty(), "the paid line shows");
    assert!(!data.speed_note.is_empty(), "the speed range shows");
    voice.pick_engine(0, Some(PROJECT), now);
    let data = crate::kitty_voice::data(&voice.page);
    assert!(data.paid_note.is_empty() && data.speed_note.is_empty());
}

#[test]
fn a_voice_list_is_asked_once_per_engine_and_language() {
    let now = Instant::now();
    let mut voice = ready(now);
    let before = voice.asks().count();
    voice.pick_language(1, Some(PROJECT), now);
    voice.pick_language(0, Some(PROJECT), now);
    voice.pick_language(1, Some(PROJECT), now);
    assert_eq!(
        voice.asks().count(),
        before + 1,
        "Spanish once; English came already"
    );
    assert_eq!(
        last_ask(&voice).2,
        json!({ "engine": "kokoro", "language": "es" })
    );
    assert_eq!(voice.page.language.as_deref(), Some("es"));
}

#[test]
fn a_voice_that_is_not_ready_is_not_picked() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.pick_voice(2);
    assert_eq!(voice.page.voice.as_deref(), Some("kokoro:af_heart"));
    voice.pick_voice(0);
    assert_eq!(voice.page.voice.as_deref(), Some("kokoro:af_bella"));
    voice.pick_voice(9);
    assert_eq!(voice.page.voice.as_deref(), Some("kokoro:af_bella"));
}

#[test]
fn make_asks_with_every_line_at_the_playhead() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("  First line.\n\nSecond line.  \n   \nThird.\n");
    voice.set_captions(false);
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, kind, params) = last_ask(&voice);
    assert_eq!(kind, "voice.make");
    assert_eq!(
        params,
        json!({ "lines": ["First line.", "Second line.", "Third."], "engine": "kokoro",
                "voice": "kokoro:af_heart", "language": "en", "speed": 1.0, "start": 4.25,
                "captions": false })
    );
    assert_eq!(
        voice.page.making,
        Making::Asking {
            re,
            action: Action::Make
        }
    );
    assert!(crate::kitty_voice::data(&voice.page).busy);
    // A second press while one runs asks nothing.
    voice.make(&ctx(), Some(PROJECT), now);
    assert_eq!(last_ask(&voice).0, re);
}

#[test]
fn make_refuses_an_empty_script_too_many_lines_and_a_long_line() {
    let now = Instant::now();
    let mut voice = ready(now);
    let asks = voice.asks().count();
    voice.edit("   \n  ");
    voice.make(&ctx(), Some(PROJECT), now);
    assert!(voice.page.error.as_ref().is_some_and(|(_, retry)| !retry));
    let many: Vec<String> = (0..=MAX_LINES).map(|n| format!("Line {n}")).collect();
    voice.edit(&many.join("\n"));
    voice.make(&ctx(), Some(PROJECT), now);
    assert!(voice.page.error.is_some());
    voice.edit(&format!("Short.\n{}", "a".repeat(MAX_LINE + 1)));
    voice.make(&ctx(), Some(PROJECT), now);
    assert!(voice.page.error.is_some());
    assert_eq!(voice.asks().count(), asks, "nothing asked");
    assert_eq!(voice.page.making, Making::Idle);
}

#[test]
fn a_make_runs_from_accepted_through_progress_to_done() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("One.\nTwo.");
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    assert!(send(
        &mut voice,
        json!({ "kind": "accepted", "re": re }),
        now
    ));
    assert_eq!(
        voice.page.making,
        Making::Working {
            re,
            action: Action::Make
        }
    );
    // Taken on: no time limit from here.
    assert!(!voice.tick(now + LONG_WAIT * 4));
    send(
        &mut voice,
        json!({ "kind": "progress", "re": re, "stage": "speaking", "line": 2, "lines": 2, "fraction": 0.5 }),
        now,
    );
    let (words, fraction) = voice.page.progress.clone().expect("progress");
    assert!(words.contains('2'));
    assert_eq!(fraction, Some(0.5));
    send(
        &mut voice,
        json!({ "kind": "done", "re": re, "action": "make", "lines": 2, "start": 4.25, "overlap": true }),
        now,
    );
    assert_eq!(voice.page.making, Making::Idle);
    let done = voice.page.done.clone().expect("done");
    assert!(done.contains("4.25"), "{done}");
    assert!(voice.page.note.is_some(), "both captions show");
    assert!(voice.page.progress.is_none());
}

#[test]
fn the_hosts_own_words_win_on_done_and_progress() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("One.");
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "progress", "text": "Heating up" }),
        now,
    );
    assert_eq!(voice.page.progress.clone().unwrap().0, "Heating up");
    send(
        &mut voice,
        json!({ "kind": "done", "re": re, "text": "Added 1 line at 4.25 s.",
                "note": "Line 3 was not moved because it would cover another piece." }),
        now,
    );
    assert_eq!(voice.page.done.as_deref(), Some("Added 1 line at 4.25 s."));
    assert_eq!(
        voice.page.note.as_deref(),
        Some("Line 3 was not moved because it would cover another piece.")
    );
}

#[test]
fn a_failed_make_says_the_hosts_sentence_and_adds_nothing() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("One.");
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "failed", "re": re, "text": "ElevenLabs did not accept your key. Check it in Settings > Voice.",
                "code": "bad_key", "retry": false }),
        now,
    );
    assert_eq!(voice.page.making, Making::Idle);
    assert_eq!(
        voice.page.error,
        Some((
            "ElevenLabs did not accept your key. Check it in Settings > Voice.".to_owned(),
            false
        ))
    );
    assert!(voice.page.done.is_none());
}

#[test]
fn an_unanswered_make_gives_up_and_a_late_answer_is_ignored() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("One.");
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    assert!(!voice.tick(now + LONG_WAIT - Duration::from_millis(1)));
    assert!(voice.tick(now + LONG_WAIT));
    assert_eq!(voice.page.making, Making::Idle);
    assert!(voice.page.error.as_ref().is_some_and(|(_, retry)| *retry));
    assert!(!send(
        &mut voice,
        json!({ "kind": "accepted", "re": re }),
        now
    ));
    assert!(!send(&mut voice, json!({ "kind": "done", "re": re }), now));
    assert!(voice.page.done.is_none());
}

#[test]
fn unanswered_options_say_so_and_try_again_asks_again() {
    let now = Instant::now();
    let mut voice = Voice::default();
    send(
        &mut voice,
        json!({ "kind": "offer", "available": true }),
        now,
    );
    assert!(voice.tick(now + ANSWER_WAIT));
    assert!(voice.page.error.is_some() && !voice.page.loaded);
    let before = voice.asks().count();
    voice.try_again(Some(PROJECT), now);
    assert_eq!(voice.asks().count(), before + 1);
    assert_eq!(last_ask(&voice).1, "voice.options");
    assert!(voice.page.error.is_none());
}

#[test]
fn a_selected_line_turns_the_form_to_redo_with_its_words_and_voice() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("My script.");
    let seed = voice.page.seed;
    let selected = Ctx {
        line: Some(a_line()),
        ..ctx()
    };
    assert!(voice.selection(&selected, Some(PROJECT), now));
    assert!(voice.page.redoing());
    assert!(voice.page.seed > seed, "the box takes the line's words");
    assert_eq!(voice.page.text(), "The second line.");
    assert_eq!(voice.page.voice.as_deref(), Some("kokoro:af_bella"));
    assert!((voice.page.speed - 1.1).abs() < 1e-9);
    assert!(
        !voice.selection(&selected, Some(PROJECT), now),
        "the same line"
    );
    voice.edit("The 2nd line,\nsaid again.");
    voice.redo(Some(PROJECT), now);
    let (re, kind, params) = last_ask(&voice);
    assert_eq!(kind, "voice.redo");
    assert_eq!(
        params,
        json!({ "item": "it-7", "line": "line-2", "take": "take-1",
                "text": "The 2nd line, said again.", "engine": "kokoro",
                "voice": "kokoro:af_bella", "language": "en", "speed": 1.1 })
    );
    send(
        &mut voice,
        json!({ "kind": "done", "re": re, "action": "redo" }),
        now,
    );
    assert!(voice.page.done.is_some());
    // Let go: the script comes back as it was.
    assert!(voice.selection(&ctx(), Some(PROJECT), now));
    assert!(!voice.page.redoing());
    assert_eq!(voice.page.text(), "My script.");
}

#[test]
fn a_line_of_another_engine_picks_that_engine() {
    let now = Instant::now();
    let mut voice = ready(now);
    let line = Line {
        voice: "elevenlabs:abc".to_owned(),
        ..a_line()
    };
    voice.selection(
        &Ctx {
            line: Some(line),
            ..ctx()
        },
        Some(PROJECT),
        now,
    );
    assert_eq!(voice.page.engine.as_deref(), Some("elevenlabs"));
    assert_eq!(voice.page.voice.as_deref(), Some("elevenlabs:abc"));
    assert_eq!(
        last_ask(&voice).2,
        json!({ "engine": "elevenlabs", "language": "en" })
    );
}

#[test]
fn a_line_is_read_from_its_kitty_voice() {
    let value = json!({ "take": "t", "line": "l", "text": "Hi.", "voice": "kokoro:af_heart",
                        "language": "en", "speed": 1.25 });
    let line = line_from("it-1", &value).expect("a line");
    assert_eq!(line.item, "it-1");
    assert_eq!(line.line, "l");
    assert_eq!(line.take, "t");
    assert_eq!(line.speed, Some(1.25));
    assert_eq!(line_from("it-1", &json!({ "text": "No id" })), None);
    assert_eq!(line_from("", &value), None);
    assert_eq!(
        line_from("it-1", &json!({ "line": "l", "speed": "fast" })).and_then(|line| line.speed),
        None
    );
}

#[test]
fn the_script_splits_on_line_breaks() {
    assert_eq!(lines_of("a\r\nb\n\n c \n"), vec!["a", "b", "c"]);
    assert!(lines_of("  \n\t\n").is_empty());
}

#[test]
fn the_offer_going_stops_the_form_and_another_project_starts_afresh() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("Keep me.");
    voice.make(&ctx(), Some(PROJECT), now);
    assert!(send(
        &mut voice,
        json!({ "kind": "offer", "available": false }),
        now
    ));
    assert!(!voice.page.offered);
    assert_eq!(voice.page.making, Making::Idle);
    let seed = voice.page.seed;
    voice.switched();
    assert!(!voice.page.offered && !voice.page.loaded);
    assert!(voice.page.engines.is_empty());
    assert_eq!(
        voice.page.script, "Keep me.",
        "the words being written are kept"
    );
    assert!(voice.page.seed > seed);
    assert!(!voice.tick(now + LONG_WAIT * 2), "nothing waits");
}

#[test]
fn the_failed_answer_to_a_voice_list_says_why() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.pick_engine(2, Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "failed", "re": re, "text": "Add your ElevenLabs key in Settings > Voice first.",
                "code": "no_key" }),
        now,
    );
    assert_eq!(
        voice.page.error.as_ref().map(|(words, _)| words.as_str()),
        Some("Add your ElevenLabs key in Settings > Voice first.")
    );
    assert_eq!(voice.page.making, Making::Idle);
    // An answer for no ask of the form's is not taken.
    assert!(!send(
        &mut voice,
        json!({ "kind": "failed", "re": 999, "text": "?" }),
        now
    ));
}

fn ui(path: &str) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui").join(path);
    std::fs::read_to_string(&file)
        .unwrap_or_else(|_| panic!("{}", file.display()))
        .replace("\r\n", "\n")
}

#[test]
fn every_word_on_the_form_is_a_kitty_line() {
    let page = ui("dialogs/kitty-voice.slint");
    let mut calls = 0;
    for (at, _) in page.match_indices("I18n.t") {
        let rest = &page[at..];
        let open = rest.find('(').unwrap();
        let argument = rest[open + 1..].trim_start();
        assert!(
            argument.starts_with("\"kitty.voice."),
            "a line that is not the form's own: {}",
            &rest[..rest.find('\n').unwrap_or(rest.len())]
        );
        calls += 1;
    }
    assert!(calls >= 15, "found {calls} lines");
    for line in page.lines() {
        let line = line.trim();
        for property in [
            "text: \"",
            "label: \"",
            "tip: \"",
            "placeholder: \"",
            "title: \"",
        ] {
            assert!(!line.starts_with(property), "a literal: {line}");
        }
    }
    assert!(!page.contains('\u{2014}'), "no em dash");
    assert!(!page.contains("http"));
}

#[test]
fn the_pane_and_the_sheet_show_the_form_only_while_offered() {
    for file in ["workspace/speech-pane.slint", "dialogs/speech.slint"] {
        let text = ui(file);
        assert!(
            text.contains("if KittyVoice.offered: KittyVoiceForm { }"),
            "{file}"
        );
        assert!(
            text.contains("if !KittyVoice.offered: SpeechForm { }"),
            "{file}"
        );
        assert!(
            !text.contains("\n        SpeechForm { }\n"),
            "{file}: upstream's form alone"
        );
    }
    // The speech crate's families are not touched (section 22): the mode is
    // the pane's, not a Family.
    let tts = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../concat-speech/src/tts.rs"),
    )
    .expect("tts.rs");
    assert!(!tts.contains("Host"), "no host family in concat-speech");
}

#[test]
fn the_progress_and_done_words_are_kitty_lines() {
    for key in [
        "kitty.voice.speaking",
        "kitty.voice.timing",
        "kitty.voice.placing",
        "kitty.voice.added",
        "kitty.voice.redone",
        "kitty.voice.paid",
        "kitty.voice.speedRange",
        "kitty.voice.noAnswer",
    ] {
        assert_ne!(crate::i18n::t(key), key, "{key} has English");
    }
}

// ---- bb:voice-1: the form never shows a stale line -------------------------

#[test]
fn the_offer_said_again_asks_afresh_and_clears_a_stale_key_line() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.pick_engine(2, Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "failed", "re": re, "text": "Add your ElevenLabs key in Settings > Voice first.",
                "code": "no_key" }),
        now,
    );
    assert!(voice.page.error.is_some());
    // The key was added in Settings; the app's Editor page is shown again.
    let before = voice.asks().count();
    assert!(send(
        &mut voice,
        json!({ "kind": "offer", "available": true }),
        now
    ));
    assert!(voice.page.error.is_none(), "the old line goes");
    assert_eq!(voice.asks().count(), before + 1);
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.options");
    // Said again while that ask waits: nothing more is asked.
    send(
        &mut voice,
        json!({ "kind": "offer", "available": true }),
        now,
    );
    assert_eq!(voice.asks().count(), before + 1);
    send(
        &mut voice,
        json!({ "kind": "options", "re": re, "engines": engines(), "engine": "kokoro",
                "languages": [{ "code": "en" }], "language": "en" }),
        now,
    );
    assert_eq!(voice.page.engine.as_deref(), Some("elevenlabs"), "kept");
    assert_eq!(
        last_ask(&voice).2,
        json!({ "engine": "elevenlabs", "language": "en" }),
        "its voices asked again"
    );
}

#[test]
fn picking_an_engine_asks_its_voices_afresh_and_drops_the_last_makes_lines() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("Hello there.");
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "done", "re": re, "action": "make", "lines": 1, "start": 4.25,
                "note": "This sent 12 characters to ElevenLabs, on your own account." }),
        now,
    );
    assert!(voice.page.done.is_some() && voice.page.note.is_some());
    // Voicebox's list came while it was open.
    voice.pick_engine(1, Some(PROJECT), now);
    assert!(voice.page.done.is_none() && voice.page.note.is_none());
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "voicebox", "language": "en",
                "voices": [{ "id": "voicebox:v1", "label": "Heart" }], "default": "voicebox:v1" }),
        now,
    );
    assert_eq!(voice.page.voice.as_deref(), Some("voicebox:v1"));
    // Voicebox closed since; picked again: its list is asked again, the old one not shown.
    voice.pick_engine(0, Some(PROJECT), now);
    let before = voice.asks().count();
    voice.pick_engine(1, Some(PROJECT), now);
    assert_eq!(voice.asks().count(), before + 1);
    assert_eq!(
        last_ask(&voice).2,
        json!({ "engine": "voicebox", "language": "en" })
    );
    assert!(voice.page.voice_list().is_none(), "no old voices meanwhile");
    assert_eq!(voice.page.voice, None);
}

#[test]
fn a_selected_line_changed_on_the_timeline_shows_its_new_words() {
    let now = Instant::now();
    let mut voice = ready(now);
    let selected = Ctx {
        line: Some(a_line()),
        ..ctx()
    };
    voice.selection(&selected, Some(PROJECT), now);
    voice.redo(Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "done", "re": re, "action": "redo" }),
        now,
    );
    // The redo is on the timeline: the same piece, new words and take.
    let redone = Ctx {
        line: Some(Line {
            text: "New words.".to_owned(),
            take: "take-2".to_owned(),
            ..a_line()
        }),
        ..ctx()
    };
    let seed = voice.page.seed;
    assert!(voice.selection(&redone, Some(PROJECT), now));
    assert_eq!(voice.page.text(), "New words.");
    assert!(voice.page.seed > seed);
    assert!(voice.page.done.is_some(), "Line redone. stays");
    // Undone: the old words come back to the box.
    assert!(voice.selection(&selected, Some(PROJECT), now));
    assert_eq!(voice.page.text(), "The second line.");
    // Typing in the box is kept while the timeline does not change.
    voice.edit("Still typing");
    assert!(!voice.selection(&selected, Some(PROJECT), now));
    assert_eq!(voice.page.text(), "Still typing");
}
