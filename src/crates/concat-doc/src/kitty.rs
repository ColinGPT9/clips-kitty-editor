// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Clips Kitty's own keys on a record (PATCHES.md, "The project model").
//!
//! Clips Kitty marks records with keys of its own: `kittyRole` on a lane,
//! `kittyTimeLink`, `kittyReframe`, `kittyAnimation` and `kittyBlend` on an
//! item, `kittyWas` on a sequence, `kittyPhonePreview` on the document.
//! This model has no field for any of them, so they live where every
//! unknown field of a record lives, in its [`Residual`], by the same name
//! and with the same JSON value as in a 3.0 project, and are kept however
//! the record is edited.
//!
//! A project converted from an earlier edit before the import hook ran (a
//! build without it) holds them one level down, inside the importer's
//! `imported` field; [`get`] reads both, the top level first.

use crate::model::ids::{Raw, Residual};
use serde_json::Value;

/// The residual field the importer keeps an earlier record's unknown
/// fields under, as one JSON object.
pub const IMPORTED: &str = "imported";

/// Every key Clips Kitty writes, by name.
pub const KEYS: &[&str] = &[
    "kittyRole",
    "kittyTimeLink",
    "kittyLookLink",
    "kittyReframe",
    "kittyAnimation",
    "kittyBlend",
    "kittyWas",
    "kittyPhonePreview",
];

/// Whether `name` is one of Clips Kitty's keys.
pub fn is_kitty(name: &str) -> bool {
    name.starts_with("kitty")
}

/// The value of `key` on a record: its own top-level field, else the same
/// key inside `imported`.
pub fn get(residual: &Residual, key: &str) -> Option<Value> {
    if let Some((_, raw)) = residual.fields.iter().find(|(name, _)| name == key) {
        return serde_json::from_str(raw.as_str()).ok();
    }
    let (_, raw) = residual.fields.iter().find(|(name, _)| name == IMPORTED)?;
    let imported: Value = serde_json::from_str(raw.as_str()).ok()?;
    imported.get(key).cloned()
}

/// The value of `key` when it is a string.
pub fn get_str(residual: &Residual, key: &str) -> Option<String> {
    match get(residual, key)? {
        Value::String(text) => Some(text),
        _ => None,
    }
}

/// Sets `key` to `value` at the top level (in place when it is there, else
/// at the end), or takes it away when `value` is `None`. A copy inside
/// `imported` goes either way, so the two never disagree.
pub fn set(residual: &mut Residual, key: &str, value: Option<&Value>) {
    drop_imported(residual, key);
    match value {
        Some(value) => {
            let raw = Raw(value.to_string());
            if let Some(field) = residual.fields.iter_mut().find(|(name, _)| name == key) {
                field.1 = raw;
            } else {
                residual.fields.push((key.to_owned(), raw));
            }
        }
        None => residual.fields.retain(|(name, _)| name != key),
    }
}

/// Takes `key` out of `imported`; `imported` goes when it is left empty.
fn drop_imported(residual: &mut Residual, key: &str) {
    let Some(at) = residual
        .fields
        .iter()
        .position(|(name, _)| name == IMPORTED)
    else {
        return;
    };
    let Ok(Value::Object(mut map)) = serde_json::from_str::<Value>(residual.fields[at].1.as_str())
    else {
        return;
    };
    if map.remove(key).is_none() {
        return;
    }
    if map.is_empty() {
        residual.fields.remove(at);
    } else {
        residual.fields[at].1 = Raw(Value::Object(map).to_string());
    }
}

/// Lifts every `kitty*` field out of `imported` to the record's top level
/// (a top-level field of the same name wins); the other `imported` fields
/// stay where they are. Answers whether anything moved.
pub fn lift(residual: &mut Residual) -> bool {
    let Some(at) = residual
        .fields
        .iter()
        .position(|(name, _)| name == IMPORTED)
    else {
        return false;
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(residual.fields[at].1.as_str())
    else {
        return false;
    };
    let (ours, rest): (Vec<_>, Vec<_>) = map.into_iter().partition(|(name, _)| is_kitty(name));
    if ours.is_empty() {
        return false;
    }
    if rest.is_empty() {
        residual.fields.remove(at);
    } else {
        let rest: serde_json::Map<String, Value> = rest.into_iter().collect();
        residual.fields[at].1 = Raw(Value::Object(rest).to_string());
    }
    for (name, value) in ours {
        if !residual.fields.iter().any(|(have, _)| *have == name) {
            residual.fields.push((name, Raw(value.to_string())));
        }
    }
    true
}

/// Every Clips Kitty key on a record, top level and `imported`, as a JSON
/// object (top level wins).
pub fn all(residual: &Residual) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    for (name, raw) in &residual.fields {
        if is_kitty(name)
            && let Ok(value) = serde_json::from_str(raw.as_str())
        {
            out.insert(name.clone(), value);
        }
    }
    if let Some((_, raw)) = residual.fields.iter().find(|(name, _)| name == IMPORTED)
        && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw.as_str())
    {
        for (name, value) in map {
            if is_kitty(&name) && !out.contains_key(&name) {
                out.insert(name, value);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with(fields: &[(&str, &str)]) -> Residual {
        Residual {
            fields: fields
                .iter()
                .map(|(n, v)| ((*n).to_owned(), Raw((*v).to_owned())))
                .collect(),
            derived: None,
        }
    }

    #[test]
    fn reads_top_level_then_imported() {
        let r = with(&[(IMPORTED, r#"{"kittyRole":"game","glow":1}"#)]);
        assert_eq!(get_str(&r, "kittyRole").as_deref(), Some("game"));
        let r = with(&[
            ("kittyRole", r#""cam""#),
            (IMPORTED, r#"{"kittyRole":"game"}"#),
        ]);
        assert_eq!(get_str(&r, "kittyRole").as_deref(), Some("cam"));
        assert_eq!(get(&r, "kittyBlend"), None);
    }

    #[test]
    fn lift_moves_only_ours_and_keeps_values() {
        let mut r = with(&[(
            IMPORTED,
            r#"{"kittyReframe":{"v":1,"by":"auto","axes":"x","shot":3,"auto":true},"glow":1}"#,
        )]);
        assert!(lift(&mut r));
        assert_eq!(
            get(&r, "kittyReframe"),
            Some(json!({"v":1,"by":"auto","axes":"x","shot":3,"auto":true}))
        );
        assert_eq!(r.fields[0].0, IMPORTED);
        assert_eq!(r.fields[0].1.as_str(), r#"{"glow":1}"#);
        assert!(!lift(&mut r));
        let mut r = with(&[(IMPORTED, r#"{"kittyBlend":"display"}"#)]);
        assert!(lift(&mut r));
        assert_eq!(r.fields.len(), 1);
        assert_eq!(r.fields[0].0, "kittyBlend");
    }

    #[test]
    fn set_replaces_and_removes_both_copies() {
        let mut r = with(&[(IMPORTED, r#"{"kittyTimeLink":"a","glow":1}"#)]);
        set(&mut r, "kittyTimeLink", Some(&json!("b")));
        assert_eq!(get_str(&r, "kittyTimeLink").as_deref(), Some("b"));
        assert_eq!(all(&r).len(), 1);
        set(&mut r, "kittyTimeLink", None);
        assert_eq!(get(&r, "kittyTimeLink"), None);
        assert_eq!(r.fields.len(), 1);
    }
}
