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
    Making, Message, RECHECK, Retry, SPEEDS, Voice, engine_detail, line_from, lines_of, parse,
    plain_name, receive,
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
        voice_pieces: 0,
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
    // Said once, as the warning with Try again (ux:voice), not again as
    // a plain line under Voice.
    assert_eq!(data.voices_note.as_str(), "");
    assert!(data.engine_retry);
    assert!(!data.can_act, "no voice to speak with");
    assert_eq!(data.blocked.as_str(), "Open Voicebox to use it.");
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
    assert!(
        voice
            .page
            .error
            .as_ref()
            .is_some_and(|(_, retry)| *retry == Retry::No)
    );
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
            Retry::No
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
    assert!(
        voice
            .page
            .error
            .as_ref()
            .is_some_and(|(_, retry)| *retry == Retry::Refresh)
    );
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
    voice.try_again(&ctx(), Some(PROJECT), now);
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

/// A tooltip that is up follows what its button says: the pointer resting
/// on Make while a voice-over was made read "is being made" for as long as
/// it stayed there, finished or not.
#[test]
fn a_tooltip_that_is_up_says_what_is_true_now() {
    let page = ui("dialogs/kitty-voice.slint");
    let action = &page[page.find("component VoiceAction ").expect("VoiceAction")..];
    let action = &action[..action.find("\n}\n").expect("it ends")];
    let changed = &action[action.find("changed said =>").expect("followed")..];
    assert!(changed.contains("if (touch.has-hover && Tips.shown) {"));
    assert!(changed.contains("Tips.text = root.said;"));
    assert!(
        changed.contains("text: root.said;"),
        "the same words come up"
    );
}

#[test]
fn the_pane_and_the_sheet_show_the_form_only_while_offered() {
    // The pane: our form scrolls its own fields with the button pinned
    // under them (ux:voice); upstream's form scrolls in the pane as before.
    let pane = ui("workspace/speech-pane.slint");
    assert!(
        pane.contains(
            "if KittyVoice.offered: KittyVoiceForm { scrolls: true; vertical-stretch: 1; }"
        )
    );
    assert!(pane.contains(
        "if !KittyVoice.offered: PaneScroll {\n        vertical-stretch: 1;\n        SpeechForm { }\n    }"
    ));
    let sheet = ui("dialogs/speech.slint");
    assert!(sheet.contains("if KittyVoice.offered: KittyVoiceForm { }"));
    assert!(sheet.contains("if !KittyVoice.offered: SpeechForm { }"));
    // Upstream's form shows nowhere else: in the pane only inside the
    // guarded PaneScroll above, in the sheet only behind its guard.
    assert_eq!(pane.matches("SpeechForm { }").count(), 1);
    assert!(
        !sheet.contains("\n    SpeechForm { }\n"),
        "dialogs/speech.slint: upstream's form alone"
    );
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

// ---- ux:voice: a closed voice app, the keyboard, the names ------------------

/// A reducer whose options list Voicebox as ready (the app's status does
/// not ask Voicebox itself), with Voicebox picked and its strict voice
/// list come back empty: Voicebox is closed.
fn closed_voicebox(now: Instant) -> Voice {
    let mut voice = ready(now);
    voice.try_again(&ctx(), Some(PROJECT), now);
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.options");
    send(
        &mut voice,
        json!({ "kind": "options", "re": re, "engine": "kokoro", "language": "en",
                "languages": [{ "code": "en", "name": "English" }],
                "engines": [
                    { "id": "kokoro", "name": "Built-in", "ready": true },
                    { "id": "voicebox", "name": "Voicebox", "ready": true, "pace": false },
                    { "id": "elevenlabs", "name": "ElevenLabs", "ready": true, "paid": true,
                      "speed": { "min": 0.7, "max": 1.2 } }
                ] }),
        now,
    );
    voice.pick_engine(1, Some(PROJECT), now);
    let (re, kind, params) = last_ask(&voice);
    assert_eq!(kind, "voice.voices");
    assert_eq!(params["engine"], "voicebox");
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "voicebox", "language": "en", "voices": [],
                "default": "", "message": "Open Voicebox to use it.", "code": "not_running" }),
        now,
    );
    voice
}

#[test]
fn a_closed_voice_app_is_a_warning_with_try_again_and_names_itself_on_make() {
    let now = Instant::now();
    let mut voice = closed_voicebox(now);
    voice.edit("Hello there.");
    let data = crate::kitty_voice::data(&voice.page);
    assert_eq!(data.engine_note.as_str(), "Open Voicebox to use it.");
    assert!(data.engine_retry, "Try again beside the warning");
    assert_eq!(data.voices_note.as_str(), "", "said once");
    assert!(!data.can_act);
    assert_eq!(
        data.blocked.as_str(),
        "Open Voicebox to use it.",
        "Make's tooltip names the closed app, not \"Pick a voice first.\""
    );
    // Voice from shows the reason beside Voicebox too.
    let voicebox = voice.page.engines[1].clone();
    assert_eq!(
        engine_detail(&voice.page, &voicebox),
        "Open Voicebox to use it."
    );
    let builtin = voice.page.engines[0].clone();
    assert_eq!(engine_detail(&voice.page, &builtin), "");
    // A list with no voices for another reason is not a closed app.
    let empty = crate::kitty_voice::VoiceList {
        message: "No voices to pick here.".to_owned(),
        code: "ok".to_owned(),
        ..Default::default()
    };
    assert!(!empty.closed());
    // Try again asks the options and then the voices afresh.
    voice.try_again(&ctx(), Some(PROJECT), now);
    assert_eq!(last_ask(&voice).1, "voice.options");
}

#[test]
fn an_open_pane_asks_again_about_a_closed_app_until_it_opens() {
    let now = Instant::now();
    let mut voice = closed_voicebox(now);
    let open = ctx();
    // The pane is seen open for the first time: the options are asked afresh.
    let asks = voice.asks().count();
    voice.recheck(&open, Some(PROJECT), now);
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.options");
    assert_eq!(voice.asks().count(), asks + 1);
    // Still closed when the answer comes.
    send(
        &mut voice,
        json!({ "kind": "options", "re": re, "engine": "kokoro", "language": "en",
                "languages": [{ "code": "en", "name": "English" }],
                "engines": [
                    { "id": "kokoro", "name": "Built-in", "ready": true },
                    { "id": "voicebox", "name": "Voicebox", "ready": true, "pace": false }
                ] }),
        now,
    );
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.voices");
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "voicebox", "language": "en", "voices": [],
                "message": "Open Voicebox to use it.", "code": "not_running" }),
        now,
    );
    // Not again before RECHECK.
    let asks = voice.asks().count();
    voice.recheck(&open, Some(PROJECT), now + RECHECK / 2);
    assert_eq!(voice.asks().count(), asks, "not before its time");
    // After it: asked again.
    let later = now + RECHECK;
    voice.recheck(&open, Some(PROJECT), later);
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.options");
    // Not twice while that ask waits.
    voice.recheck(&open, Some(PROJECT), later + RECHECK);
    assert_eq!(last_ask(&voice).0, re, "one ask at a time");
    // Voicebox was opened meanwhile: the form turns ready by itself.
    send(
        &mut voice,
        json!({ "kind": "options", "re": re, "engine": "kokoro", "language": "en",
                "languages": [{ "code": "en", "name": "English" }],
                "engines": [
                    { "id": "kokoro", "name": "Built-in", "ready": true },
                    { "id": "voicebox", "name": "Voicebox", "ready": true, "pace": false }
                ] }),
        later,
    );
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.voices");
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "voicebox", "language": "en",
                "voices": [{ "id": "voicebox:p1", "label": "My voice" }], "default": "voicebox:p1",
                "code": "ok" }),
        later,
    );
    assert_eq!(voice.page.problem(), None);
    assert_eq!(voice.page.voice.as_deref(), Some("voicebox:p1"));
    // Ready now: only a quiet look at the engines (ux:voice-2), and with
    // nothing changed no voice list is asked and the form stays as it is.
    let asks = voice.asks().count();
    let quiet_at = later + RECHECK * 3;
    voice.recheck(&open, Some(PROJECT), quiet_at);
    assert_eq!(voice.asks().count(), asks + 1);
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.options");
    let before = voice.page.clone();
    assert!(!send(
        &mut voice,
        json!({ "kind": "options", "re": re, "engine": "kokoro", "language": "en",
                "languages": [{ "code": "en", "name": "English" }],
                "engines": [
                    { "id": "kokoro", "name": "Built-in", "ready": true },
                    { "id": "voicebox", "name": "Voicebox", "ready": true, "pace": false }
                ] }),
        quiet_at,
    ));
    assert_eq!(voice.page, before, "an unchanged answer changes nothing");
    assert_eq!(voice.asks().count(), asks + 1, "no voice list asked");
}

#[test]
fn a_quiet_look_names_a_voice_app_closed_since_beside_it() {
    // ux:voice-2: Voice from showed no "closed" note on Voicebox while it
    // was closed and another voice was picked.
    let now = Instant::now();
    let mut voice = ready(now);
    let open = ctx();
    voice.recheck(&open, Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    let opened = json!([
        { "id": "kokoro", "name": "Built-in", "ready": true },
        { "id": "voicebox", "name": "Voicebox", "ready": true, "pace": false },
        { "id": "elevenlabs", "name": "ElevenLabs", "ready": true, "paid": true,
          "speed": { "min": 0.7, "max": 1.2 } }
    ]);
    let options = |re: u64, engines: &Value| {
        json!({ "kind": "options", "re": re, "engines": engines, "engine": "kokoro",
                "languages": [{ "code": "en", "name": "English" }, { "code": "es", "name": "Spanish" }],
                "language": "en", "speed": { "min": 0.5, "max": 2 } })
    };
    send(&mut voice, options(re, &opened), now);
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.voices");
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "kokoro", "language": "en",
                "voices": [{ "id": "kokoro:af_heart", "label": "Heart" }], "default": "kokoro:af_heart" }),
        now,
    );
    assert_eq!(
        engine_detail(&voice.page, &voice.page.engines[1].clone()),
        ""
    );
    // Voicebox is closed now; the next quiet look says so beside it.
    let later = now + RECHECK;
    voice.recheck(&open, Some(PROJECT), later);
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.options");
    let closed = json!([
        { "id": "kokoro", "name": "Built-in", "ready": true },
        { "id": "voicebox", "name": "Voicebox", "ready": false, "code": "not_running",
          "message": "Open Voicebox to use it.", "pace": false },
        { "id": "elevenlabs", "name": "ElevenLabs", "ready": true, "paid": true,
          "speed": { "min": 0.7, "max": 1.2 } }
    ]);
    assert!(send(&mut voice, options(re, &closed), later));
    assert_eq!(
        engine_detail(&voice.page, &voice.page.engines[1].clone()),
        "Open Voicebox to use it."
    );
    assert_eq!(
        voice.page.engine.as_deref(),
        Some("kokoro"),
        "the pick stays"
    );
    // The changed engines asked the picked one's voices afresh.
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.voices");
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "kokoro", "language": "en",
                "voices": [{ "id": "kokoro:af_heart", "label": "Heart" }], "default": "kokoro:af_heart" }),
        later,
    );
    // A quiet look with no answer says nothing.
    voice.recheck(&open, Some(PROJECT), later + RECHECK * 4);
    assert_eq!(last_ask(&voice).1, "voice.options");
    voice.tick(later + RECHECK * 4 + crate::kitty_voice::ANSWER_WAIT * 2);
    assert!(voice.page.error.is_none(), "{:?}", voice.page.error);
}

#[test]
fn a_voice_over_taken_back_no_longer_says_it_was_added() {
    // ux:voice-2: after Ctrl+Z removed it, the pane still said "Added the
    // voice-over at 0.00 s. Lines: 2." and Make's tooltip that it was
    // already on the timeline.
    let now = Instant::now();
    let mut voice = ready(now);
    let again = crate::i18n::t("kitty.voice.makeAgainTip");
    voice.edit("One.\nTwo.");
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "done", "re": re, "action": "make", "lines": 2, "start": 0.0 }),
        now,
    );
    assert!(voice.page.done.is_some());
    let with = |n: usize| Ctx {
        voice_pieces: n,
        ..ctx()
    };
    // The timeline is looked at once the pieces are in.
    assert!(!voice.pieces(&with(3)));
    assert!(!voice.pieces(&with(3)));
    assert!(
        crate::kitty_voice::data(&voice.page)
            .act_tip
            .contains(again.as_str())
    );
    // Ctrl+Z: fewer pieces than right after the make.
    assert!(voice.pieces(&with(1)));
    let data = crate::kitty_voice::data(&voice.page);
    assert_eq!(data.done.as_str(), "");
    assert!(!data.act_tip.contains(again.as_str()), "{}", data.act_tip);
    // Nothing more to follow.
    assert!(!voice.pieces(&with(0)));
}

#[test]
fn a_closed_pane_or_a_paid_engine_is_not_asked_about_again() {
    let now = Instant::now();
    let mut voice = closed_voicebox(now);
    let shut = Ctx {
        open: false,
        ..ctx()
    };
    let asks = voice.asks().count();
    voice.recheck(&shut, Some(PROJECT), now + RECHECK * 5);
    assert_eq!(voice.asks().count(), asks, "the pane is closed");
    // ElevenLabs with a key it refused: never asked again on its own (each
    // ask would reach ElevenLabs); Try again asks.
    let mut voice = ready(now);
    voice.pick_engine(2, Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "elevenlabs", "language": "en", "voices": [],
                "message": "ElevenLabs did not accept your key. Check it in Settings > Voice.",
                "code": "bad_key" }),
        now,
    );
    assert!(voice.page.problem().is_some());
    voice.recheck(&ctx(), Some(PROJECT), now);
    let asks = voice.asks().count();
    voice.recheck(&ctx(), Some(PROJECT), now + RECHECK * 5);
    assert_eq!(voice.asks().count(), asks, "a paid engine is not polled");
    let data = crate::kitty_voice::data(&voice.page);
    assert!(data.engine_retry, "Try again is there for it");
    // ElevenLabs that can speak: the quiet look asks the engines (the
    // app's own settings, never ElevenLabs), and no ElevenLabs voice list.
    let mut voice = ready(now);
    voice.pick_engine(2, Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "elevenlabs", "language": "en",
                "voices": [{ "id": "elevenlabs:v1", "label": "Rachel" }], "default": "elevenlabs:v1" }),
        now,
    );
    voice.recheck(&ctx(), Some(PROJECT), now);
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.options");
    send(
        &mut voice,
        json!({ "kind": "options", "re": re, "engines": engines(), "engine": "kokoro",
                "languages": [{ "code": "en", "name": "English" }, { "code": "es", "name": "Spanish" }],
                "language": "en", "speed": { "min": 0.5, "max": 2 } }),
        now,
    );
    // The pane opening asked afresh, so the list once more.
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.voices");
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "elevenlabs", "language": "en",
                "voices": [{ "id": "elevenlabs:v1", "label": "Rachel" }], "default": "elevenlabs:v1" }),
        now,
    );
    for later in 1..6 {
        voice.recheck(&ctx(), Some(PROJECT), now + RECHECK * later);
        let (re, kind, params) = last_ask(&voice);
        assert_eq!(kind, "voice.options", "{params}");
        send(
            &mut voice,
            json!({ "kind": "options", "re": re, "engines": engines(), "engine": "kokoro",
                    "languages": [{ "code": "en", "name": "English" }, { "code": "es", "name": "Spanish" }],
                    "language": "en", "speed": { "min": 0.5, "max": 2 } }),
            now + RECHECK * later,
        );
        assert!(
            voice
                .asks()
                .all(|ask| ask.kind != "voice.voices" || ask.seq < re),
            "no ElevenLabs list is polled"
        );
    }
}

#[test]
fn makes_tooltip_says_the_cost_and_that_the_same_script_adds_a_copy() {
    let now = Instant::now();
    let mut voice = ready(now);
    let tip = crate::i18n::t("kitty.voice.makeTip");
    let again = crate::i18n::t("kitty.voice.makeAgainTip");
    voice.edit("One.\nTwo.");
    assert_eq!(crate::kitty_voice::data(&voice.page).act_tip.as_str(), tip);
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "done", "re": re, "action": "make", "lines": 2, "start": 4.25 }),
        now,
    );
    let data = crate::kitty_voice::data(&voice.page);
    assert!(data.act_tip.contains(again.as_str()), "{}", data.act_tip);
    assert!(data.can_act, "still allowed: a second copy may be wanted");
    // Blank lines and spaces do not make another script.
    voice.edit("One.\n\n  Two.  ");
    assert!(
        crate::kitty_voice::data(&voice.page)
            .act_tip
            .contains(again.as_str())
    );
    voice.edit("One.\nTwo, changed.");
    assert_eq!(crate::kitty_voice::data(&voice.page).act_tip.as_str(), tip);
    // A failed make is not on the timeline.
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "failed", "re": re, "text": "Nope." }),
        now,
    );
    assert_eq!(crate::kitty_voice::data(&voice.page).act_tip.as_str(), tip);
    // A paid engine says it spends the person's credits.
    voice.pick_engine(2, Some(PROJECT), now);
    let data = crate::kitty_voice::data(&voice.page);
    assert!(
        data.act_tip
            .contains(&crate::i18n::tf("kitty.voice.paidTip", &[&"ElevenLabs"])),
        "{}",
        data.act_tip
    );
}

#[test]
fn a_language_name_loses_its_isolation_marks() {
    assert_eq!(plain_name("\u{2068}English\u{2069}"), "English");
    assert_eq!(
        plain_name("Chinese (\u{2068}中文\u{2069})"),
        "Chinese (中文)"
    );
    assert_eq!(plain_name("Deutsch"), "Deutsch");
}

#[test]
fn the_tool_is_named_voice_over_wherever_it_is_reached() {
    // The tray's speaker, its overflow menu, the pane's switcher, the
    // pane's title and the sheet's: "Voice-over from text" while the app
    // offers its voices, so it is not taken for the Record Voiceover mic.
    for (file, upstream) in [
        ("timeline/tray.slint", "tray.textToSpeech"),
        ("workspace/timeline-pane.slint", "tray.textToSpeech"),
        ("workspace/pane-switcher.slint", "speech.textToSpeech"),
        ("workspace/speech-pane.slint", "speech.textToSpeech"),
        ("dialogs/speech.slint", "speech.textToSpeech"),
    ] {
        let text = ui(file);
        let ours =
            format!("KittyVoice.offered ? I18n.t(\"kitty.voice.tool\") : I18n.t(\"{upstream}\")");
        assert!(text.contains(&ours), "{file}");
        assert_eq!(
            text.matches(&format!("I18n.t(\"{upstream}\")")).count(),
            text.matches(&ours).count(),
            "{file}: every {upstream} goes with ours"
        );
    }
    // File's menu.
    let menu = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/studio/keyframes.rs"),
    )
    .expect("keyframes.rs")
    .replace("\r\n", "\n");
    assert!(menu.contains(
        "if crate::kitty_voice::offered() {\n                        t(\"kitty.voice.menu\")"
    ));
    assert_eq!(crate::i18n::t("kitty.voice.tool"), "Voice-over from text");
    assert!(!crate::i18n::t("kitty.voice.menu").contains('\u{2014}'));
}

#[test]
fn the_forms_controls_take_the_keyboard_and_tell_a_screen_reader_what_they_are() {
    let page = ui("dialogs/kitty-voice.slint");
    // Each dropdown is named by its row.
    for key in ["voiceFrom", "language", "voice"] {
        assert!(
            page.contains(&format!("name: I18n.t(\"kitty.voice.{key}\");")),
            "{key}"
        );
    }
    // The speed is a slider the keyboard moves.
    let speed = &page[page.find("component VoiceSpeed").expect("VoiceSpeed")..];
    let speed = &speed[..speed.find("\n}\n").unwrap()];
    for needle in [
        "accessible-role: AccessibleRole.slider;",
        "accessible-value: root.value-text;",
        "accessible-action-increment",
        "accessible-action-decrement",
        "accessible-action-set-value",
        "scope := FocusScope",
        "Key.RightArrow",
        "Key.LeftArrow",
        "Key.Home",
        "Key.End",
    ] {
        assert!(speed.contains(needle), "{needle}");
    }
    assert!(
        page.contains("VoiceSpeed {\n                    name: I18n.t(\"kitty.voice.speed\");")
    );
    // The fields scroll in a Flickable (ux:voice-2): Slint's Tab passes over
    // a control a plain clip hides, so with a tall script box Tab went from
    // the script straight to Make voice-over.
    let scroll = &page[page.find("component VoiceScroll").expect("VoiceScroll")..];
    let scroll = &scroll[..scroll.find("\n}\n").unwrap()];
    assert!(scroll.contains("flick := Flickable {"));
    assert!(scroll.contains("interactive: false;"));
    assert!(!scroll.contains("clip: root.scrolls;"));
    assert!(!scroll.contains("TouchArea"));
    let flick_at = scroll.find("flick := Flickable {").unwrap();
    assert!(flick_at < scroll.find("@children").unwrap());
    // Every control of the scrolled fields brings itself into view when it
    // takes the keyboard: the script, the three dropdowns, the speed and
    // the captions switch.
    assert_eq!(page.matches("body.reveal-at(").count(), 6);
    assert!(page.contains("body := VoiceScroll {"));
    // The main button is under the scrolled fields, pinned.
    let body_at = page.find("body := VoiceScroll {").unwrap();
    let pinned = page.find("// Pinned under the fields").unwrap();
    let button = page
        .find("label: root.data.redo ? I18n.t(\"kitty.voice.redo\")")
        .unwrap();
    assert!(body_at < pinned && pinned < button);
    // The paid line is beside that button.
    let paid = page
        .find("if root.data.paid-note != \"\": VoiceLine")
        .unwrap();
    assert!(pinned < paid && paid < button);
    // The script's hint reaches a screen reader too.
    assert!(page.contains(
        "accessible-description: root.data.redo ? I18n.t(\"kitty.voice.redoHint\") : I18n.t(\"kitty.voice.scriptHint\");"
    ));
    // Select (upstream's, patched): a combo box named by its caller.
    let select = ui("primitives/select.slint");
    assert!(select.contains("accessible-role: AccessibleRole.combobox;"));
    assert!(select.contains("accessible-label: root.name;"));
    assert!(select.contains("accessible-value: root.label;"));
    assert!(select.contains("out property <bool> has-focus: fs.has-focus;"));
    let switch = ui("dialogs/kitty-languages.slint");
    assert!(switch.contains("out property <bool> has-focus: scope.has-focus;"));
}

// ---- Try again makes it again (PATCHES.md, section 23) ----------------------

fn fail(voice: &mut Voice, re: u64, now: Instant) {
    send(
        voice,
        json!({ "kind": "failed", "re": re, "text": "ElevenLabs is out of credits.",
                "code": "no_credits", "retry": true }),
        now,
    );
}

fn makes(voice: &Voice) -> usize {
    voice
        .asks()
        .filter(|ask| matches!(ask.kind, "voice.make" | "voice.redo"))
        .count()
}

#[test]
fn try_again_after_a_failed_make_makes_again_once_from_the_form_as_it_is() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("One.");
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    fail(&mut voice, re, now);
    assert_eq!(
        voice.page.error,
        Some(("ElevenLabs is out of credits.".to_owned(), Retry::Again))
    );
    // Changed since: the new words, voice and playhead are the ones spoken.
    voice.edit("One.\nTwo.");
    voice.pick_voice(0);
    let moved = Ctx {
        playhead: 9.5,
        ..ctx()
    };
    voice.try_again(&moved, Some(PROJECT), now);
    let (again, kind, params) = last_ask(&voice);
    assert_eq!(kind, "voice.make");
    assert!(again > re);
    assert_eq!(params["lines"], json!(["One.", "Two."]));
    assert_eq!(params["voice"], "kokoro:af_bella");
    assert_eq!(params["start"], 9.5);
    assert!(voice.page.error.is_none() && voice.page.busy());
    // One press, one ask: a double click's second press adds nothing.
    voice.try_again(&moved, Some(PROJECT), now);
    assert_eq!(makes(&voice), 2);
    assert_eq!(last_ask(&voice).0, again);
}

#[test]
fn try_again_with_nothing_to_say_asks_nothing_and_says_why() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("One.");
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    fail(&mut voice, re, now);
    voice.edit("  ");
    voice.try_again(&ctx(), Some(PROJECT), now);
    assert_eq!(last_ask(&voice).0, re, "nothing is asked");
    assert_eq!(
        voice.page.error,
        Some((crate::i18n::t("kitty.voice.typeFirst"), Retry::No))
    );
}

#[test]
fn try_again_after_a_failed_redo_redoes_that_line_and_never_another() {
    let now = Instant::now();
    let selected = Ctx {
        line: Some(a_line()),
        ..ctx()
    };
    let mut voice = ready(now);
    voice.selection(&selected, Some(PROJECT), now);
    voice.redo(Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    fail(&mut voice, re, now);
    voice.try_again(&selected, Some(PROJECT), now);
    let (re, kind, params) = last_ask(&voice);
    assert_eq!((kind, &params["line"]), ("voice.redo", &json!("line-2")));
    // Another line is picked before the answer: its Try again would redo
    // that one, so none is offered.
    let other = Ctx {
        line: Some(Line {
            item: "it-9".to_owned(),
            line: "line-3".to_owned(),
            ..a_line()
        }),
        ..ctx()
    };
    voice.selection(&other, Some(PROJECT), now);
    fail(&mut voice, re, now);
    assert!(matches!(voice.page.error, Some((_, Retry::No))));
    // Nor for a new voice-over that failed with a line picked since.
    voice.selection(&ctx(), Some(PROJECT), now);
    voice.edit("One.");
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    voice.selection(&other, Some(PROJECT), now);
    fail(&mut voice, re, now);
    assert!(matches!(voice.page.error, Some((_, Retry::No))));
}

#[test]
fn try_again_says_what_it_does_and_what_it_costs() {
    let now = Instant::now();
    let mut voice = ready(now);
    voice.edit("One.");
    let tip = |voice: &Voice| crate::kitty_voice::data(&voice.page).retry_tip.to_string();
    assert_eq!(tip(&voice), crate::i18n::t("kitty.voice.tryAgainTip"));
    voice.pick_engine(2, Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "elevenlabs", "language": "en",
                "voices": [{ "id": "elevenlabs:x", "label": "X" }], "default": "elevenlabs:x" }),
        now,
    );
    voice.make(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    fail(&mut voice, re, now);
    let data = crate::kitty_voice::data(&voice.page);
    assert!(data.retry);
    let paid = crate::i18n::tf("kitty.voice.paidTip", &[&"ElevenLabs"]);
    assert!(tip(&voice).contains(&paid), "{}", tip(&voice));
    assert_eq!(data.retry_tip, data.act_tip);
}

#[test]
fn try_again_with_a_voice_app_closed_since_looks_at_the_app_and_makes_nothing() {
    let now = Instant::now();
    let mut voice = closed_voicebox(now);
    voice.edit("One.");
    voice.page.error = Some(("Voicebox stopped.".to_owned(), Retry::Again));
    let data = crate::kitty_voice::data(&voice.page);
    assert_eq!(
        data.retry_tip.as_str(),
        crate::i18n::t("kitty.voice.tryAgainTip")
    );
    let before = makes(&voice);
    voice.try_again(&ctx(), Some(PROJECT), now);
    assert_eq!(last_ask(&voice).1, "voice.options");
    assert_eq!(makes(&voice), before);
}

#[test]
fn try_again_while_a_quiet_look_is_out_still_finds_the_voices() {
    let now = Instant::now();
    let mut voice = ready(now);
    let options = |re: u64| {
        json!({ "kind": "options", "re": re, "engines": engines(), "engine": "kokoro",
                "languages": [{ "code": "en", "name": "English" }, { "code": "es", "name": "Spanish" }],
                "language": "en", "speed": { "min": 0.5, "max": 2 } })
    };
    voice.recheck(&ctx(), Some(PROJECT), now);
    let (re, _, _) = last_ask(&voice);
    send(&mut voice, options(re), now);
    let (re, _, _) = last_ask(&voice);
    let list = json!({ "kind": "voices", "re": re, "engine": "kokoro", "language": "en",
                       "voices": [{ "id": "kokoro:af_heart", "label": "Heart" }],
                       "default": "kokoro:af_heart" });
    send(&mut voice, list, now);
    // The next quiet look goes out, then Try again is pressed.
    let later = now + RECHECK;
    voice.recheck(&ctx(), Some(PROJECT), later);
    let (quiet, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.options");
    voice.try_again(&ctx(), Some(PROJECT), later);
    assert_eq!(
        last_ask(&voice).0,
        quiet,
        "one ask for the options at a time"
    );
    // Its answer, with nothing changed, still asks for the voices.
    assert!(send(&mut voice, options(quiet), later));
    let (re, kind, _) = last_ask(&voice);
    assert_eq!(kind, "voice.voices");
    send(
        &mut voice,
        json!({ "kind": "voices", "re": re, "engine": "kokoro", "language": "en",
                "voices": [{ "id": "kokoro:af_heart", "label": "Heart" }],
                "default": "kokoro:af_heart" }),
        later,
    );
    assert_eq!(
        crate::kitty_voice::data(&voice.page).voices_note.as_str(),
        ""
    );
}
