// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Other languages (kitty_langs.rs): the asks, the host's messages and the
//! page's state, with the clock passed in; and, read from the source, the
//! parts of the Library that show the page. Slint has no test backend in
//! this build, so the window itself is not driven here.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::kitty_langs::{
    ANSWER_WAIT, ASKS_KEPT, Langs, MAKE_WAIT, Making, Message, ModelState, REMEMBER_AFTER,
    asks_json, parse, receive, tab_language_in,
};
use crate::language_names::{FSI, PDI};

const PROJECT: &str = "D:\\Projects\\My clip";

fn open(folder: &str) -> bool {
    folder == PROJECT
}

fn options(re: u64) -> Value {
    json!({
        "project": PROJECT,
        "kind": "options",
        "re": re,
        "languages": [
            { "code": "es", "name": "Spanish", "native": "Español", "canDub": true },
            { "code": "fr", "name": "French", "native": "Français", "canDub": true },
            { "code": "de", "name": "German", "native": "Deutsch", "canDub": true },
            { "code": "sw", "name": "Swahili", "native": "Kiswahili", "canDub": false },
        ],
        "dubbing": true,
        "have": ["de"],
        "pending": [],
        "picked": ["es", "de", "xx", "sw"],
        "voices": { "es": "ef_dora" },
        "glossary": { "protected": ["Kitty"], "ignored": [] },
        "model": { "state": "suggest", "model": "qwen2.5:7b" },
        "ready": { "ok": true, "text": "" },
        "busy": null,
    })
}

/// `text` without the isolation marks a label carries.
fn bare(text: &str) -> String {
    text.chars().filter(|c| *c != FSI && *c != PDI).collect()
}

/// The interface in English for the length of a test: labels are made in
/// the interface's language, which is the process's.
fn english() -> std::sync::MutexGuard<'static, ()> {
    let lock = crate::i18n::language_lock();
    let root = std::env::temp_dir().join(format!("concat-kitty-names-{}", std::process::id()));
    crate::i18n::select("en", &concat_host::AppDirs::under(&root));
    lock
}

/// The last ask, which must be of `kind`.
fn last(langs: &Langs, kind: &str) -> (u64, Value) {
    let ask = langs.asks().last().expect("an ask");
    assert_eq!(ask.kind, kind);
    assert_eq!(ask.project, PROJECT);
    (ask.seq, ask.params.clone())
}

fn send(langs: &mut Langs, message: Value, now: Instant) -> bool {
    receive(langs, &message, open, Some(PROJECT), now)
        .expect("taken")
        .1
}

/// A page offered, shown, and given its options.
fn ready_page(now: Instant) -> Langs {
    let mut langs = Langs::default();
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "offer", "available": true }),
        now,
    );
    langs.shown(true, Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.options");
    send(&mut langs, options(re), now);
    langs
}

#[test]
fn asks_get_rising_numbers_and_only_the_last_twenty_are_kept() {
    let now = Instant::now();
    let mut langs = Langs::default();
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "offer", "available": true }),
        now,
    );
    for _ in 0..30 {
        langs.try_again(Some(PROJECT), now);
        let (re, _) = last(&langs, "languages.options");
        send(&mut langs, options(re), now);
    }
    let asks = asks_json(&langs);
    assert_eq!(asks.len(), ASKS_KEPT);
    let numbers: Vec<u64> = asks
        .iter()
        .map(|ask| ask["seq"].as_u64().unwrap())
        .collect();
    for pair in numbers.windows(2) {
        assert!(pair[1] > pair[0], "the numbers rise: {numbers:?}");
    }
    for ask in &asks {
        for key in ["seq", "project", "kind", "params"] {
            assert!(ask.get(key).is_some(), "{key} is missing");
        }
    }
}

#[test]
fn every_kind_of_host_message_parses() {
    let messages = [
        json!({ "project": PROJECT, "kind": "offer", "available": false }),
        options(1),
        json!({ "project": PROJECT, "kind": "voices", "re": 2, "language": "es",
            "voices": [{ "id": "ef_dora", "label": "Dora", "ready": true }],
            "default": "ef_dora", "message": "" }),
        json!({ "project": PROJECT, "kind": "glossary", "re": 3,
            "protected": ["Kitty"], "ignored": ["Game"] }),
        json!({ "project": PROJECT, "kind": "model", "re": 4,
            "model": { "state": "using", "model": "qwen2.5:7b" } }),
        json!({ "project": PROJECT, "kind": "accepted", "re": 5, "languages": ["es"] }),
        json!({ "project": PROJECT, "kind": "progress", "text": "Translating.",
            "fraction": null, "phase": "working" }),
        json!({ "project": PROJECT, "kind": "done", "added": ["es"], "text": "" }),
        json!({ "project": PROJECT, "kind": "failed", "re": 5, "text": "No.", "retry": true }),
    ];
    let kinds: Vec<&str> = messages
        .iter()
        .map(|message| message["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, crate::kitty_langs::MESSAGE_KINDS);
    for message in &messages {
        let (project, _) = parse(message).unwrap_or_else(|why| panic!("{message}: {why}"));
        assert_eq!(project, PROJECT);
    }
    match parse(&messages[4]).unwrap().1 {
        Message::Model { re, state, model } => {
            assert_eq!(
                (re, state, model.as_str()),
                (4, ModelState::Using, "qwen2.5:7b")
            );
        }
        other => panic!("{other:?}"),
    }
    match parse(&messages[6]).unwrap().1 {
        Message::Progress { fraction, .. } => assert_eq!(fraction, None),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_wrong_message_is_refused_and_says_why() {
    let refused = |message: Value| parse(&message).expect_err("refused");
    assert_eq!(
        refused(json!({ "project": PROJECT, "kind": "dance" })),
        "unknown kind"
    );
    assert_eq!(
        refused(json!({ "project": PROJECT, "kind": "offer", "available": "yes" })),
        "bad message: available"
    );
    assert_eq!(
        refused(json!({ "project": 7, "kind": "offer", "available": true })),
        "bad message: project"
    );
    let long = "x".repeat(crate::kitty_langs::MAX_TEXT + 1);
    assert_eq!(
        refused(json!({ "project": PROJECT, "kind": "progress", "text": long })),
        "bad message: text"
    );
    let mut many = options(1);
    many["languages"] = Value::Array(
        (0..=crate::kitty_langs::MAX_LANGUAGES)
            .map(|at| json!({ "code": format!("l{at}"), "native": "x" }))
            .collect(),
    );
    assert_eq!(refused(many), "bad message: languages");
    let voices: Vec<Value> = (0..=crate::kitty_langs::MAX_VOICES)
        .map(|at| json!({ "id": format!("v{at}") }))
        .collect();
    assert_eq!(
        refused(json!({ "project": PROJECT, "kind": "voices", "re": 1,
            "language": "es", "voices": voices })),
        "bad message: voices"
    );

    // Another project's folder is refused, and changes nothing.
    let mut langs = Langs::default();
    let elsewhere = json!({ "project": "D:\\Projects\\Other", "kind": "offer", "available": true });
    assert_eq!(
        receive(&mut langs, &elsewhere, open, Some(PROJECT), Instant::now()).expect_err("refused"),
        "not the open project"
    );
    assert!(!langs.page.offered);
}

#[test]
fn the_options_make_the_rows() {
    let _english = english();
    let now = Instant::now();
    let langs = ready_page(now);
    let page = &langs.page;
    assert!(page.loaded);
    assert_eq!(page.languages.len(), 4);
    // Remembered picks that are on the list and have no tab yet.
    assert_eq!(page.picked, vec!["es".to_owned(), "sw".to_owned()]);
    assert!(page.locked("de"));
    assert!(!page.locked("es"));
    assert_eq!(page.voice.get("es").map(String::as_str), Some("ef_dora"));
    assert_eq!(
        page.model,
        Some((ModelState::Suggest, "qwen2.5:7b".to_owned()))
    );
    assert!(page.can_make());

    let data = crate::kitty_langs::data(page);
    use slint::Model;
    assert_eq!(data.rows.row_count(), 4);
    let german = data.rows.row_data(2).unwrap();
    assert!(german.has_tab && german.checked);
    let spanish = data.rows.row_data(0).unwrap();
    // An older host sends no shown names: the editor's own table names
    // it, in the interface's language, then by its own name.
    assert_eq!(bare(&spanish.label), "Spanish (Español)");
    assert_eq!(
        spanish.label.as_str(),
        "\u{2068}Spanish\u{2069} (\u{2068}Español\u{2069})"
    );
    assert!(spanish.checked && !spanish.has_tab);
    assert!(data.has_new && data.ready && !data.busy);
}

#[test]
fn make_asks_only_for_new_languages_and_their_set_voices() {
    let _english = english();
    let now = Instant::now();
    let mut langs = ready_page(now);
    let names = json!({ "es": "Spanish (Español)", "sw": "Swahili (Kiswahili)" });
    // Without dubbing: no voices at all. Each new tab's name is its label
    // as the page showed it, without the marks.
    let params = langs.page.make_params();
    assert_eq!(
        params,
        json!({ "languages": ["es", "sw"], "dub": false, "names": names })
    );

    // Dubbing: the voices of each new pick that can be dubbed are asked
    // for, once.
    langs.dub_toggled(true, Some(PROJECT), now);
    let voice_asks: Vec<String> = langs
        .asks()
        .filter(|ask| ask.kind == "languages.voices")
        .map(|ask| ask.params["language"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(voice_asks, vec!["es".to_owned()]);
    let (re, _) = last(&langs, "languages.voices");
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "voices", "re": re, "language": "es",
            "voices": [
                { "id": "ef_dora", "label": "Dora", "ready": true },
                { "id": "em_alex", "label": "Alex", "ready": false },
                { "id": "em_santa", "label": "Santa", "ready": true },
            ],
            "default": null, "message": "" }),
        now,
    );
    let (labels, off, current, offset) = langs.page.voice_choices("es");
    assert_eq!(offset, 1, "Default voice comes first without a default");
    assert_eq!(labels.len(), 4);
    assert_eq!(off, vec![false, false, true, false]);
    assert_eq!(current, 1, "the remembered voice is shown");
    // A voice that is not ready cannot be picked.
    langs.voice_changed("es", 2, now);
    assert_eq!(langs.page.voice["es"], "ef_dora");
    langs.voice_changed("es", 3, now);
    assert_eq!(langs.page.voice["es"], "em_santa");
    assert_eq!(
        langs.page.make_params(),
        json!({ "languages": ["es", "sw"], "dub": true, "voices": { "es": "em_santa" },
            "names": names })
    );
    // "Default voice": no voice is sent for it.
    langs.voice_changed("es", 0, now);
    assert_eq!(
        langs.page.make_params(),
        json!({ "languages": ["es", "sw"], "dub": true, "voices": {}, "names": names })
    );

    langs.make(Some(PROJECT), now);
    let (_, params) = last(&langs, "languages.make");
    assert_eq!(params["languages"], json!(["es", "sw"]));
    assert_eq!(langs.page.making, Making::Asking);
    assert!(!langs.page.can_make(), "one make at a time");
}

#[test]
fn an_ask_with_no_answer_gives_up_and_a_late_answer_is_ignored() {
    let _language = crate::i18n::language_lock();
    let now = Instant::now();
    let mut langs = ready_page(now);
    langs.make(Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.make");
    assert!(!langs.tick(Some(PROJECT), now + MAKE_WAIT - Duration::from_millis(1)));
    assert!(langs.tick(Some(PROJECT), now + MAKE_WAIT));
    assert_eq!(langs.page.making, Making::Idle, "the controls come back");
    assert_eq!(
        langs.page.error,
        Some((crate::i18n::t("kitty.languages.noAnswer"), true))
    );
    // The host's answer, too late.
    assert!(!send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "accepted", "re": re }),
        now + MAKE_WAIT,
    ));
    assert_eq!(langs.page.making, Making::Idle);

    // An options ask gives up after its own wait.
    langs.try_again(Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.options");
    assert!(langs.tick(Some(PROJECT), now + ANSWER_WAIT));
    assert!(!send(&mut langs, options(re), now + ANSWER_WAIT));
}

#[test]
fn done_turns_the_library_to_the_page_and_names_what_was_added() {
    let _english = english();
    let now = Instant::now();
    let mut langs = ready_page(now);
    langs.make(Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.make");
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "accepted", "re": re }),
        now,
    );
    assert!(matches!(langs.page.making, Making::Working { .. }));
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "progress", "text": "Translating. You can keep editing.",
            "fraction": 0.4, "phase": "working" }),
        now,
    );
    assert_eq!(
        langs.page.making,
        Making::Working {
            text: "Translating. You can keep editing.".to_owned(),
            fraction: Some(0.4)
        }
    );
    let jump = langs.page.jump;
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "done", "added": ["es", "sw"], "text": "" }),
        now,
    );
    assert_eq!(langs.page.jump, jump + 1);
    assert_eq!(
        langs.page.added_codes,
        vec!["es".to_owned(), "sw".to_owned()]
    );
    assert_eq!(
        bare(&crate::kitty_langs::data(&langs.page).added),
        "Spanish (Español), Swahili (Kiswahili)"
    );
    // Said once as a notice as well.
    assert_eq!(
        langs.take_announce(),
        Some(vec!["es".to_owned(), "sw".to_owned()])
    );
    assert_eq!(langs.take_announce(), None);
    assert_eq!(langs.page.making, Making::Idle);
    assert!(langs.page.locked("es"), "the new tabs show as Has a tab");
    assert!(langs.page.picked.is_empty());
    // The options are asked again.
    last(&langs, "languages.options");

    // A new process: the host replays a make's progress, then done.
    let mut fresh = Langs::default();
    send(
        &mut fresh,
        json!({ "project": PROJECT, "kind": "offer", "available": true }),
        now,
    );
    send(
        &mut fresh,
        json!({ "project": PROJECT, "kind": "progress", "text": "Reopening.", "phase": "reopening" }),
        now,
    );
    assert!(fresh.page.busy());
    send(
        &mut fresh,
        json!({ "project": PROJECT, "kind": "done", "added": ["es"], "text": "" }),
        now,
    );
    assert_eq!(fresh.page.jump, 1);
    assert!(!fresh.page.busy());
}

#[test]
fn done_before_the_options_is_named_once_they_come() {
    // A reopened editor gets the kept done before it has the options.
    let _english = english();
    let now = Instant::now();
    let mut fresh = Langs::default();
    send(
        &mut fresh,
        json!({ "project": PROJECT, "kind": "offer", "available": true }),
        now,
    );
    fresh.shown(true, Some(PROJECT), now);
    send(
        &mut fresh,
        json!({ "project": PROJECT, "kind": "progress", "text": "Reopening.", "phase": "reopening" }),
        now,
    );
    send(
        &mut fresh,
        json!({ "project": PROJECT, "kind": "done", "added": ["es"], "text": "" }),
        now,
    );
    // No options yet: the editor's own table names it.
    assert_eq!(
        bare(&crate::kitty_langs::data(&fresh.page).added),
        "Spanish (Español)"
    );
    let (re, _) = last(&fresh, "languages.options");
    assert!(send(&mut fresh, options(re), now));
    assert_eq!(fresh.page.added_codes, vec!["es".to_owned()]);
    assert_eq!(
        bare(&crate::kitty_langs::data(&fresh.page).added),
        "Spanish (Español)"
    );
}

#[test]
fn a_failure_gives_the_controls_back() {
    let now = Instant::now();
    let mut langs = ready_page(now);
    langs.make(Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.make");
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "failed", "re": re,
            "text": "Language tabs are already being made for this project.", "retry": false }),
        now,
    );
    assert_eq!(langs.page.making, Making::Idle);
    assert_eq!(
        langs.page.error,
        Some((
            "Language tabs are already being made for this project.".to_owned(),
            false
        ))
    );
    assert!(langs.page.can_make());

    // A failure without `re` ends a make under way.
    langs.make(Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.make");
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "accepted", "re": re }),
        now,
    );
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "failed", "text": "The translation did not finish.", "retry": true }),
        now,
    );
    assert_eq!(langs.page.making, Making::Idle);
    assert_eq!(
        langs.page.error.as_ref().map(|(_, retry)| *retry),
        Some(true)
    );
    // Try again asks for the options, not for another make.
    langs.try_again(Some(PROJECT), now);
    last(&langs, "languages.options");
    assert!(langs.page.error.is_none());
}

#[test]
fn not_ready_keeps_make_off() {
    let now = Instant::now();
    let mut langs = Langs::default();
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "offer", "available": true }),
        now,
    );
    langs.shown(true, Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.options");
    let mut stopped = options(re);
    stopped["ready"] = json!({ "ok": false, "text": "Ollama isn't running." });
    send(&mut langs, stopped, now);
    assert!(!langs.page.can_make());
    let before = langs.asks().count();
    langs.make(Some(PROJECT), now);
    assert_eq!(langs.asks().count(), before, "no make is asked");
}

#[test]
fn another_project_starts_the_page_afresh() {
    let now = Instant::now();
    let mut langs = ready_page(now);
    langs.toggled("fr", true, Some(PROJECT), now);
    let jump = langs.page.jump;
    langs.switched();
    assert!(!langs.page.offered);
    assert!(!langs.page.loaded);
    assert!(langs.page.picked.is_empty());
    assert_eq!(langs.page.jump, jump);
    // The pick made just before was handed over for the old project.
    let (_, params) = last(&langs, "languages.remember");
    assert_eq!(params["languages"], json!(["es", "sw", "fr"]));
    // Not offered: showing the page asks nothing.
    let before = langs.asks().count();
    langs.shown(true, Some(PROJECT), now);
    assert_eq!(langs.asks().count(), before);
}

#[test]
fn quick_changes_are_remembered_in_one_ask() {
    let now = Instant::now();
    let mut langs = ready_page(now);
    let before = langs.asks().count();
    langs.toggled("fr", true, Some(PROJECT), now);
    langs.toggled("sw", false, Some(PROJECT), now + Duration::from_millis(100));
    langs.toggled("fr", false, Some(PROJECT), now + Duration::from_millis(200));
    langs.toggled("fr", true, Some(PROJECT), now + Duration::from_millis(300));
    langs.tick(Some(PROJECT), now + Duration::from_millis(400));
    assert_eq!(langs.asks().count(), before, "not yet");
    langs.tick(
        Some(PROJECT),
        now + Duration::from_millis(300) + REMEMBER_AFTER,
    );
    assert_eq!(langs.asks().count(), before + 1);
    let (_, params) = last(&langs, "languages.remember");
    assert_eq!(params["languages"], json!(["es", "fr"]));
    assert_eq!(params["voices"], json!({ "es": "ef_dora" }));
    langs.tick(Some(PROJECT), now + Duration::from_secs(5));
    assert_eq!(langs.asks().count(), before + 1, "once");
    // A language with a tab cannot be ticked.
    langs.toggled("de", true, Some(PROJECT), now);
    assert!(!langs.page.picked.contains(&"de".to_owned()));
}

#[test]
fn the_glossary_and_the_model_are_asked_for() {
    let now = Instant::now();
    let mut langs = ready_page(now);
    langs.glossary("  Clips Kitty  ", "protect", Some(PROJECT), now);
    let (re, params) = last(&langs, "languages.glossary");
    assert_eq!(params, json!({ "term": "Clips Kitty", "rule": "protect" }));
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "glossary", "re": re,
            "protected": ["Kitty", "Clips Kitty"], "ignored": [] }),
        now,
    );
    assert_eq!(langs.page.glossary.as_ref().unwrap().0.len(), 2);
    let before = langs.asks().count();
    langs.glossary("   ", "protect", Some(PROJECT), now);
    langs.glossary("word", "shout", Some(PROJECT), now);
    assert_eq!(langs.asks().count(), before, "nothing to keep");

    langs.model("install", Some(PROJECT), now);
    let (re, params) = last(&langs, "languages.model");
    assert_eq!(
        params,
        json!({ "action": "install", "model": "qwen2.5:7b" })
    );
    assert!(langs.page.installing);
    // An install has no wait.
    assert!(!langs.tick(Some(PROJECT), now + Duration::from_secs(3600)));
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "model", "re": re,
            "model": { "state": "using", "model": "qwen2.5:7b" } }),
        now,
    );
    assert!(!langs.page.installing);
    assert_eq!(
        langs.page.model,
        Some((ModelState::Using, "qwen2.5:7b".to_owned()))
    );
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
fn the_library_shows_the_page_only_where_it_belongs() {
    let pane = ui("workspace/media-pane.slint");
    // v0.2.14: captions have a Library tab of their own (9); the
    // languages page is its second row, and upstream's captions page
    // shows only on the first.
    assert!(pane.contains(
        "if root.tab == 9 && root.captions-category == 1 && root.kitty-langs-offered: HorizontalLayout"
    ));
    assert!(pane.contains("KittyLanguagesForm {"));
    assert!(
        pane.contains(
            "if root.tab == 9 && (root.captions-category == 0 || !root.kitty-langs-offered): HorizontalLayout"
        ),
        "upstream's captions page stays off the languages page"
    );
    assert!(
        pane.contains("if root.captions-open && root.kitty-langs-offered: CategoryRow"),
        "the row shows only while the host offers it"
    );
    // A label of its own, short and unlike upstream's "Languages" just
    // above it (it was cut to "Other langua...").
    assert!(pane.contains("label: I18n.t(\"kitty.languages.sidebar\")"));
    // Make sits in a foot pinned under the page's scroll, never cut off.
    assert!(pane.contains("kitty-foot-page := KittyLanguagesFooter {"));
    // The scroll is pinned to the top (an element with a height and no y
    // is centred, which slid the list's last rows under the foot), and the
    // foot is opaque.
    let pages = &pane[pane
        .find("pages := PaneScroll {")
        .expect("the pages scroll")..];
    assert!(
        pages
            .chars()
            .take(400)
            .collect::<String>()
            .contains("y: 0;")
    );
    let foot = &pane[pane.find("kitty-foot := Rectangle {").expect("the foot")..];
    assert!(
        foot.chars()
            .take(800)
            .collect::<String>()
            .contains("background: Theme.panel;")
    );
    // The page is called what the sidebar calls it.
    let form = ui("dialogs/kitty-languages.slint");
    assert!(form.contains("title: I18n.t(\"kitty.languages.sidebar\");"));
    assert!(!form.contains("kitty.languages.row"));
    // Clips Kitty's Animations tab pins its own foot the same way.
    assert!(pane.contains(
        "height: Math.max(0px, parent.height - kitty-foot.height - kitty-anim-foot.height);"
    ));
    assert!(
        pane.contains("root.tab == 9 && root.captions-category == 1 && root.kitty-langs-offered")
    );
    let seat = ui("workspace/seat.slint");
    for line in [
        "kitty-langs: Editor.kitty-langs;",
        "kitty-langs-offered: Editor.kitty-langs-offered;",
        "kitty-langs-make => { Editor.kitty-langs-make(); }",
    ] {
        assert!(seat.contains(line), "seat.slint: {line}");
    }
}

#[test]
fn every_word_on_the_page_is_a_kitty_line() {
    let page = ui("dialogs/kitty-languages.slint");
    let mut calls = 0;
    for (at, _) in page.match_indices("I18n.t") {
        let rest = &page[at..];
        let open = rest.find('(').unwrap();
        let argument = rest[open + 1..].trim_start();
        assert!(
            argument.starts_with("\"kitty."),
            "a line that is not the fork's own: {}",
            &rest[..rest.find('\n').unwrap_or(rest.len())]
        );
        calls += 1;
    }
    assert!(calls >= 25, "found {calls} lines");
    // No literal words: every `text:` and `label:` reads data or a line.
    for line in page.lines() {
        let line = line.trim();
        for property in ["text: \"", "label: \""] {
            assert!(!line.starts_with(property), "a literal: {line}");
        }
    }
    assert!(!page.contains('\u{2014}'), "no em dash");
}

// ── the names (PATCHES.md, section 13) ──

/// The options of a host that names the languages: in `names_in`.
fn named_options(re: u64, names_in: &str) -> Value {
    let mut message = options(re);
    message["namesIn"] = json!(names_in);
    message["languages"] = json!([
        { "code": "es", "name": "Spanish", "native": "Español", "shown": "Espagnol", "canDub": true },
        { "code": "fr", "name": "French", "native": "Français", "shown": "Français", "canDub": true },
        { "code": "de", "name": "German", "native": "Deutsch", "shown": "Allemand", "canDub": true },
        { "code": "qq", "name": "Testish", "native": "Testisch", "canDub": false },
    ]);
    message
}

#[test]
fn the_options_ask_names_the_interface_language() {
    let _english = english();
    let now = Instant::now();
    let langs = ready_page(now);
    let options_ask = langs
        .asks()
        .find(|ask| ask.kind == "languages.options")
        .expect("an options ask");
    assert_eq!(options_ask.params, json!({ "locale": "en" }));
}

#[test]
fn a_row_is_named_by_the_host_in_the_editors_language_else_by_the_table() {
    let _english = english();
    let now = Instant::now();
    let mut langs = Langs::default();
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "offer", "available": true }),
        now,
    );
    langs.shown(true, Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.options");
    // Named in French while the editor is in English: the table's names.
    send(&mut langs, named_options(re, "fr"), now);
    assert_eq!(langs.page.plain_label("en", "es"), "Spanish (Español)");
    // In the editor's language: the host's, its own name after.
    assert_eq!(langs.page.plain_label("fr", "es"), "Espagnol (Español)");
    // Once when the two are the same.
    assert_eq!(langs.page.plain_label("fr", "fr"), "Français");
    // A code the table does not know, and no shown name: the host's
    // English name, then its own; never the own name alone.
    assert_eq!(langs.page.plain_label("en", "qq"), "Testish (Testisch)");
    assert_eq!(langs.page.plain_label("fr", "qq"), "Testish (Testisch)");
    let label = langs.page.label("fr", "es");
    assert_eq!(label, "\u{2068}Espagnol\u{2069} (\u{2068}Español\u{2069})");
    // The row shows the label in the interface's language (English here).
    let data = crate::kitty_langs::data(&langs.page);
    use slint::Model;
    let first = data.rows.row_data(0).unwrap();
    assert_eq!(bare(&first.label), "Spanish (Español)");
}

#[test]
fn dub_the_voice_is_remembered_with_the_picks() {
    let _english = english();
    let now = Instant::now();
    let mut langs = Langs::default();
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "offer", "available": true }),
        now,
    );
    langs.shown(true, Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.options");
    let mut message = options(re);
    message["dub"] = json!(true);
    send(&mut langs, message, now);
    assert!(
        langs.page.dub,
        "the remembered choice is on at the next open"
    );

    let before = langs
        .asks()
        .filter(|ask| ask.kind == "languages.remember")
        .count();
    langs.dub_toggled(false, Some(PROJECT), now);
    langs.tick(Some(PROJECT), now + REMEMBER_AFTER);
    let (_, params) = last(&langs, "languages.remember");
    assert_eq!(params["dub"], json!(false));
    assert_eq!(
        langs
            .asks()
            .filter(|ask| ask.kind == "languages.remember")
            .count(),
        before + 1
    );

    // An older host says nothing about it: the switch stays as it is.
    langs.try_again(Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.options");
    send(&mut langs, options(re), now);
    assert!(!langs.page.dub);
    // A change not yet handed over beats what the host remembered.
    langs.try_again(Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.options");
    langs.dub_toggled(true, Some(PROJECT), now);
    let mut message = options(re);
    message["dub"] = json!(false);
    send(&mut langs, message, now);
    assert!(langs.page.dub);
}

#[test]
fn a_language_tab_is_known_by_the_hosts_list_else_by_its_name() {
    let _english = english();
    let now = Instant::now();
    let mut langs = ready_page(now);
    // ready_page's options say German has a tab. No list from the host:
    // a tab named as the page names German, or by its English name.
    assert_eq!(
        tab_language_in(&langs.page, "tl5", "German (Deutsch)").as_deref(),
        Some("de")
    );
    assert_eq!(
        tab_language_in(&langs.page, "tl5", "German").as_deref(),
        Some("de")
    );
    assert_eq!(tab_language_in(&langs.page, "TL1", "Timeline 1"), None);
    // A language without a tab is not one.
    assert_eq!(tab_language_in(&langs.page, "tl6", "Spanish"), None);
    // The host's list, when it sends one, is the answer.
    assert!(send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "offer", "available": true,
            "tabs": { "tl7": "de" } }),
        now,
    ));
    assert_eq!(
        tab_language_in(&langs.page, "tl7", "My cut").as_deref(),
        Some("de")
    );
    assert_eq!(tab_language_in(&langs.page, "tl5", "German"), None);
    // A bad list is refused.
    assert!(
        parse(&json!({ "project": PROJECT, "kind": "offer", "available": true, "tabs": ["de"] }))
            .is_err()
    );
}

/// A project closed and opened again: nothing is asked until the Translate
/// page is looked at, so what the host offers has to name the language tabs
/// by itself. Without them a language tab said Save and "Replaces this clip
/// in the Library", though its file is a video of its own. The offer is told
/// again with the tabs of a make that just ended, and the window's words
/// follow it.
#[test]
fn the_first_offer_after_an_open_names_the_language_tabs() {
    let _english = english();
    let now = Instant::now();
    let mut langs = Langs::default();
    let offer = |tabs: Value| json!({ "project": PROJECT, "kind": "offer", "available": true, "tabs": tabs });
    assert_eq!(tab_language_in(&langs.page, "tl2", "French"), None);
    assert!(send(&mut langs, offer(json!({ "tl2": "fr" })), now));
    assert!(langs.asks().next().is_none(), "nothing had to be asked");
    assert_eq!(
        tab_language_in(&langs.page, "tl2", "French").as_deref(),
        Some("fr")
    );
    assert_eq!(tab_language_in(&langs.page, "TL1", "Timeline 1"), None);
    assert!(send(
        &mut langs,
        offer(json!({ "tl2": "fr", "tl3": "de" })),
        now
    ));
    assert_eq!(
        tab_language_in(&langs.page, "tl3", "").as_deref(),
        Some("de")
    );

    let source = include_str!("kitty_langs.rs").replace("\r\n", "\n");
    let told = &source[source.find("fn host_message(").expect("host_message")..];
    let told = &told[..told.find("\n}\n").expect("it ends")];
    assert!(
        told.contains("if retold || notice.is_some() {"),
        "the top bar and the Export sheet are published when the tabs change"
    );
}

/// Settings' Language box follows the saved language after a pick: the list
/// is re-sorted in the new language, so a Select that wrote its own `current`
/// kept showing whatever landed at the old row (Spanish showed Portuguese).
#[test]
fn the_language_box_shows_the_language_the_data_names() {
    let select = ui("primitives/select.slint");
    assert!(select.contains("in property <bool> held;"));
    assert!(
        select.contains("if (!root.held) {\n                root.current = index;\n            }")
    );
    let modal = ui("primitives/modal.slint");
    assert!(modal.contains("held: root.choice-held;"));
    let settings = ui("dialogs/settings.slint");
    let at = settings
        .find("choice: root.data.language;")
        .expect("the language box");
    assert!(
        settings[at..]
            .chars()
            .take(400)
            .collect::<String>()
            .contains("choice-held: true;")
    );
}

// ── what Make will make, and fresh Voice lists (ux:voice-2) ──

#[test]
fn make_says_every_language_it_will_make_and_what_a_paid_dub_sends() {
    let _english = english();
    let now = Instant::now();
    let mut langs = ready_page(now);
    // ready_page's options remember Spanish and Swahili as ticked (German
    // has a tab): both are named beside Make, though the list may show
    // neither, and neither is dropped.
    assert_eq!(
        langs.page.makes("en"),
        "Makes: Spanish (Español), Swahili (Kiswahili)."
    );
    assert_eq!(langs.page.picked, vec!["es".to_owned(), "sw".to_owned()]);
    assert_eq!(
        crate::kitty_langs::data(&langs.page).makes.as_str(),
        langs.page.makes("en")
    );
    // A paid dub says about how many characters it sends: one language
    // that can be dubbed (Swahili can't) times the clip's captions.
    let mut paid = options(0);
    paid["paid"] = json!({ "name": "ElevenLabs", "characters": 1234 });
    langs.try_again(Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.options");
    paid["re"] = json!(re);
    send(&mut langs, paid, now);
    assert_eq!(
        langs.page.makes("en"),
        "Makes: Spanish (Español), Swahili (Kiswahili).",
        "no dub, nothing sent"
    );
    langs.dub_toggled(true, Some(PROJECT), now);
    assert_eq!(
        langs.page.makes("en"),
        "Makes: Spanish (Español), Swahili (Kiswahili). The dub sends about 1,234 characters to ElevenLabs."
    );
    langs.toggled("fr", true, Some(PROJECT), now);
    assert!(
        langs
            .page
            .makes("en")
            .ends_with("about 2,468 characters to ElevenLabs."),
        "{}",
        langs.page.makes("en")
    );
    // Nothing ticked: nothing said.
    for code in ["es", "sw", "fr"] {
        langs.toggled(code, false, Some(PROJECT), now);
    }
    assert_eq!(langs.page.makes("en"), "");
    // A bad paid block is refused.
    let mut bad = options(1);
    bad["paid"] = json!({ "name": "ElevenLabs" });
    assert!(parse(&bad).is_err());
    let page = ui("dialogs/kitty-languages.slint");
    let makes = page.find("if root.data.makes != \"\"").expect("the line");
    let button = page.find("I18n.t(\"kitty.languages.make\")").expect("Make");
    assert!(makes < button, "said right above Make");
}

#[test]
fn the_voice_lists_are_asked_again_when_the_page_shows_or_the_offer_is_said_again() {
    let _english = english();
    let now = Instant::now();
    let mut langs = ready_page(now);
    langs.dub_toggled(true, Some(PROJECT), now);
    let (re, _) = last(&langs, "languages.voices");
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "voices", "re": re, "language": "es",
            "voices": [{ "id": "ef_dora", "label": "Dora", "ready": true }],
            "default": "ef_dora", "message": "" }),
        now,
    );
    let voice_asks = |langs: &Langs| {
        langs
            .asks()
            .filter(|ask| ask.kind == "languages.voices")
            .count()
    };
    let before = voice_asks(&langs);
    // The usual voice changed in Settings > Voice; back on the Editor page
    // the app says its offer again: the options, then the lists, afresh.
    assert!(send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "offer", "available": true }),
        now,
    ));
    assert!(langs.page.voices.is_empty());
    let (re, _) = last(&langs, "languages.options");
    send(&mut langs, options(re), now);
    assert_eq!(voice_asks(&langs), before + 1);
    let (re, params) = last(&langs, "languages.voices");
    assert_eq!(params["language"], "es");
    send(
        &mut langs,
        json!({ "project": PROJECT, "kind": "voices", "re": re, "language": "es",
            "voices": [{ "id": "elevenlabs:v1", "label": "Rachel", "ready": true }],
            "default": "elevenlabs:v1", "message": "" }),
        now,
    );
    let (labels, _, _, _) = langs.page.voice_choices("es");
    assert!(labels.iter().any(|label| label == "Rachel"), "{labels:?}");
    // Shown again: the same.
    langs.shown(false, Some(PROJECT), now);
    langs.shown(true, Some(PROJECT), now);
    assert!(langs.page.voices.is_empty());
    let (re, _) = last(&langs, "languages.options");
    send(&mut langs, options(re), now);
    assert_eq!(voice_asks(&langs), before + 2);
    // Never on a clock.
    let asks = langs.asks().count();
    langs.tick(Some(PROJECT), now + Duration::from_secs(5));
    assert_eq!(langs.asks().count(), asks);
}
