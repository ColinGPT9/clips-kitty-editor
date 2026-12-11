// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Clips Kitty's own interface lines, in every language the editor ships.
//!
//! Upstream's locales (`locales/`) stay word for word as upstream writes
//! them (PATCHES.md, section 1). The lines this fork adds live apart, in
//! `locales-kitty/<code>.json`, one file per shipped code, in the same
//! format, with keys that start `kitty.`. [`crate::i18n::t`] answers a
//! `kitty.` key from here: the interface's language, then English, then
//! the key itself. `en.json` is the inventory; the other files are
//! AI-made translations (PATCHES.md, section 12).

use std::collections::HashMap;
use std::sync::OnceLock;

/// The fork's own locales, as `(code, file)`: the same codes as
/// `i18n::BUILT_IN`, English first.
pub(crate) const KITTY: [(&str, &str); 27] = [
    ("en", include_str!("../locales-kitty/en.json")),
    ("ar", include_str!("../locales-kitty/ar.json")),
    ("az", include_str!("../locales-kitty/az.json")),
    ("bn", include_str!("../locales-kitty/bn.json")),
    ("de", include_str!("../locales-kitty/de.json")),
    ("es", include_str!("../locales-kitty/es.json")),
    ("fa", include_str!("../locales-kitty/fa.json")),
    ("fr", include_str!("../locales-kitty/fr.json")),
    ("he", include_str!("../locales-kitty/he.json")),
    ("hi", include_str!("../locales-kitty/hi.json")),
    ("hr", include_str!("../locales-kitty/hr.json")),
    ("hu", include_str!("../locales-kitty/hu.json")),
    ("id", include_str!("../locales-kitty/id.json")),
    ("it", include_str!("../locales-kitty/it.json")),
    ("ja", include_str!("../locales-kitty/ja.json")),
    ("ko", include_str!("../locales-kitty/ko.json")),
    ("nl", include_str!("../locales-kitty/nl.json")),
    ("pl", include_str!("../locales-kitty/pl.json")),
    ("pt-BR", include_str!("../locales-kitty/pt-BR.json")),
    ("ru", include_str!("../locales-kitty/ru.json")),
    ("th", include_str!("../locales-kitty/th.json")),
    ("tr", include_str!("../locales-kitty/tr.json")),
    ("uk", include_str!("../locales-kitty/uk.json")),
    ("ur", include_str!("../locales-kitty/ur.json")),
    ("vi", include_str!("../locales-kitty/vi.json")),
    ("zh-Hans", include_str!("../locales-kitty/zh-Hans.json")),
    ("zh-TW", include_str!("../locales-kitty/zh-TW.json")),
];

/// A file's name for its language and its lines; `None` for a file that
/// is not a JSON object.
fn parse(text: &str) -> Option<(String, HashMap<String, String>)> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let object = value.as_object()?;
    let name = object
        .get("_")
        .and_then(|meta| meta.get("name"))
        .and_then(|name| name.as_str())
        .unwrap_or_default()
        .to_owned();
    let lines = object
        .iter()
        .filter(|(key, _)| key.as_str() != "_")
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .collect();
    Some((name, lines))
}

/// Every language's lines, read once.
fn sets() -> &'static HashMap<&'static str, HashMap<String, String>> {
    static SETS: OnceLock<HashMap<&'static str, HashMap<String, String>>> = OnceLock::new();
    SETS.get_or_init(|| {
        KITTY
            .iter()
            .filter_map(|(code, text)| Some((*code, parse(text)?.1)))
            .collect()
    })
}

/// `key` in the language `code`, else in English; `None` for a key the
/// fork does not have.
pub(crate) fn line(code: &str, key: &str) -> Option<String> {
    let sets = sets();
    sets.get(code)
        .and_then(|lines| lines.get(key))
        .or_else(|| sets.get(crate::i18n::ENGLISH)?.get(key))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english() -> HashMap<String, String> {
        parse(KITTY[0].1).expect("en.json parses").1
    }

    fn places(text: &str) -> Vec<String> {
        let mut found: Vec<String> = text
            .match_indices('{')
            .filter_map(|(at, _)| {
                let rest = &text[at..];
                let end = rest.find('}')?;
                Some(rest[..=end].to_owned())
            })
            .collect();
        found.sort();
        found
    }

    #[test]
    fn every_kitty_locale_parses_names_itself_and_has_the_english_keys() {
        let english = english();
        assert!(english.len() >= 30, "the inventory is missing");
        for (code, text) in KITTY {
            let (name, lines) = parse(text).unwrap_or_else(|| panic!("{code}.json parses"));
            assert!(!name.is_empty(), "{code}.json names its language");
            let mut keys: Vec<&String> = lines.keys().collect();
            let mut wanted: Vec<&String> = english.keys().collect();
            keys.sort();
            wanted.sort();
            assert_eq!(keys, wanted, "{code}.json has the English keys, no more");
            for (key, value) in &lines {
                assert_eq!(
                    places(value),
                    places(&english[key]),
                    "{code} {key} keeps the English's places"
                );
                assert!(!value.trim().is_empty(), "{code} {key} is empty");
                assert!(!value.contains('\u{2014}'), "{code} {key} has an em dash");
                assert!(!value.contains("Concat"), "{code} {key} names upstream");
            }
        }
    }

    #[test]
    fn the_kitty_locales_are_the_shipped_languages() {
        let mine: Vec<&str> = KITTY.iter().map(|(code, _)| *code).collect();
        let shipped: Vec<&str> = crate::i18n::BUILT_IN
            .iter()
            .map(|(code, _)| *code)
            .collect();
        assert_eq!(mine, shipped);
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales-kitty");
        let mut files: Vec<String> = std::fs::read_dir(&folder)
            .expect("the locales-kitty folder")
            .flatten()
            .filter_map(|entry| {
                entry
                    .file_name()
                    .to_str()?
                    .strip_suffix(".json")
                    .map(str::to_owned)
            })
            .collect();
        files.sort();
        let mut listed: Vec<String> = mine.iter().map(|code| code.to_string()).collect();
        listed.sort();
        assert_eq!(files, listed, "every file in locales-kitty is compiled in");
    }

    #[test]
    fn every_kitty_key_is_kitty_and_dotted_lower_camel_case() {
        for key in english().keys() {
            let segments: Vec<&str> = key.split('.').collect();
            assert_eq!(segments[0], "kitty", "{key:?} starts kitty.");
            let fine = segments.len() >= 3
                && segments.iter().all(|segment| {
                    segment.starts_with(|c: char| c.is_ascii_lowercase())
                        && segment.chars().all(|c| c.is_ascii_alphanumeric())
                });
            assert!(fine, "{key:?} is not dotted lowerCamelCase");
        }
    }

    #[test]
    fn a_kitty_key_reads_in_the_interfaces_language() {
        let _language = crate::i18n::language_lock();
        let root = std::env::temp_dir().join(format!("kitty-i18n-{}", std::process::id()));
        let dirs = concat_host::AppDirs::under(&root);
        crate::i18n::select(crate::i18n::ENGLISH, &dirs);
        assert_eq!(crate::i18n::t("kitty.languages.make"), "Make language tabs");
        crate::i18n::select("es", &dirs);
        let spanish = line("es", "kitty.languages.make").expect("a Spanish line");
        assert_ne!(spanish, "Make language tabs");
        assert_eq!(crate::i18n::t("kitty.languages.make"), spanish);
        assert_eq!(
            crate::i18n::t("kitty.languages.nothingHere"),
            "kitty.languages.nothingHere"
        );
        crate::i18n::select(crate::i18n::ENGLISH, &dirs);
        assert_eq!(crate::i18n::t("kitty.languages.make"), "Make language tabs");
        let _ = std::fs::remove_dir_all(&root);
    }
}
