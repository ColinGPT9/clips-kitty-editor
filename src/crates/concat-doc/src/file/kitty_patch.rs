// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! `kittyPatch` (Clips Kitty, PATCHES.md section 16): records put and
//! taken away in `project.concat`'s own form, as one edit.
//!
//! Clips Kitty changes a clip project of its own (a layout, a language's
//! tab, an animation layer) by sending the records it changed, written as
//! this file writes them:
//!
//! ```text
//! {"op":"kittyPatch",
//!  "document":  {"kittyPhonePreview": "tiktok"},
//!  "media":     {"put": {"<id>|new:<n>": <record> | {"$probe": path}}, "remove": [ids]},
//!  "sequences": {"put": {...}, "remove": [ids], "tabs": [ids], "showing": id},
//!  "lanes":     {"put": {...}, "remove": [ids]},
//!  "items":     {"put": {...}, "remove": [ids]}}
//! ```
//!
//! The patch is laid over the document as this file writes it, and the
//! result is read back by [`super::read`], so every record settles exactly
//! as a saved file does and every rule of the model holds. All or
//! nothing: a reference to nothing, a piece left on a lane taken away, or
//! anything the reading had to set aside or put right refuses the whole
//! patch, with its words, and the document is as it was.
//!
//! - `new:<n>` names a record the patch makes; each table mints its own,
//!   in the order of the names (media, sequences, lanes, items), and a
//!   reference to one is read in `lane.sequence`, `item.lane`,
//!   `content.media.media`, `content.nest.sequence`, `heard.clip`,
//!   `link.*` and the view's tabs. The ids made are the command's
//!   [`Applied::minted`](crate::commands::Applied) in that order.
//! - A caption heard in a piece the patch takes away (and does not put
//!   again) stops being heard before the piece goes, so it stays where it
//!   is rather than going with it. Put a changed piece on its own id.
//! - `document` sets or takes away (with `null`) the document's own
//!   `kitty*` fields only.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::TypedId;
use crate::commands::{CommandError, Ed};
use crate::model::{ItemId, LaneId, Media, MediaId, SequenceId};

/// The patch's tables, in the order their names are minted.
const TABLES: [&str; 4] = ["media", "sequences", "lanes", "items"];

fn refused<T>(why: impl Into<String>) -> Result<T, CommandError> {
    Err(CommandError::Refused(format!(
        "That Clips Kitty change could not be made: {}",
        why.into()
    )))
}

/// The `new:` names a patch makes, table by table, in minting order.
pub fn new_names(patch: &Value) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for table in TABLES {
        let Some(put) = patch
            .get(table)
            .and_then(|t| t.get("put"))
            .and_then(Value::as_object)
        else {
            continue;
        };
        let mut names: Vec<&String> = put.keys().filter(|k| k.starts_with("new:")).collect();
        names.sort();
        out.extend(names.into_iter().map(|n| (table, n.clone())));
    }
    out
}

/// Makes the patch in the command's draft.
pub(crate) fn apply(
    ed: &mut Ed<'_>,
    patch: &Value,
    probed: &[(String, Media)],
) -> Result<(), CommandError> {
    let Some(top) = patch.as_object() else {
        return refused("it is not an object");
    };
    for key in top.keys() {
        if !matches!(
            key.as_str(),
            "op" | "document" | "media" | "sequences" | "lanes" | "items"
        ) {
            return refused(format!("{key} is not part of a patch"));
        }
    }

    // The names it makes, minted first, per table.
    let mut made: BTreeMap<&'static str, BTreeMap<String, String>> = BTreeMap::new();
    let mut probes: Vec<(String, MediaId, Media)> = Vec::new();
    let mut first: (Option<crate::AnyId>, Option<crate::AnyId>) = (None, None);
    for (table, name) in new_names(patch) {
        let id = match table {
            "media" => {
                let id: MediaId = ed.mint()?;
                let record = &top["media"]["put"][name.as_str()];
                if let Some(path) = record.get("$probe").and_then(Value::as_str) {
                    let Some((_, media)) = probed.iter().find(|(p, _)| p == path) else {
                        return refused(format!("{path} was not probed"));
                    };
                    probes.push((name.clone(), id, media.clone()));
                }
                id.to_string()
            }
            "sequences" => {
                let id = ed.mint::<SequenceId>()?;
                first.1 = first.1.or(Some(id.any()));
                id.to_string()
            }
            "lanes" => ed.mint::<LaneId>()?.to_string(),
            _ => {
                let id = ed.mint::<ItemId>()?;
                first.0 = first.0.or(Some(id.any()));
                id.to_string()
            }
        };
        made.entry(table).or_default().insert(name, id);
    }
    // A probed file goes in as a record of the model, then is written out
    // with the rest.
    for (_, id, media) in &probes {
        ed.d.tables_mut()
            .media
            .insert(*id, media.clone())
            .map_err(CommandError::from)?;
    }

    // The document as this file writes it.
    let (text, _) = super::write_sealed(ed.d.tables(), ed.d.minted());
    let Ok(Value::Object(mut file)) = serde_json::from_str::<Value>(&text) else {
        return refused("the project could not be written out");
    };

    let resolve = |table: &'static str, value: &str| -> Result<String, CommandError> {
        match value.strip_prefix("new:") {
            Some(_) => made
                .get(table)
                .and_then(|names| names.get(value))
                .cloned()
                .map_or_else(|| refused(format!("{value} is not made by this patch")), Ok),
            None => Ok(value.to_owned()),
        }
    };
    let resolve_at = |record: &mut Value, path: &[&str], table: &'static str| {
        let mut at = &mut *record;
        for step in path {
            match at.get_mut(*step) {
                Some(next) => at = next,
                None => return Ok(()),
            }
        }
        if let Value::String(text) = at {
            *text = resolve(table, text)?;
        }
        Ok::<(), CommandError>(())
    };

    // Taken away first; what is put again on the same id is not taken away.
    let mut removed: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    for table in TABLES {
        let Some(list) = top.get(table).and_then(|t| t.get("remove")) else {
            continue;
        };
        let Some(list) = list.as_array() else {
            return refused(format!("{table}.remove is a list of ids"));
        };
        let rows = file
            .entry(table)
            .or_insert_with(|| Value::Object(Map::new()));
        let Some(rows) = rows.as_object_mut() else {
            return refused(format!("the project's {table} could not be read"));
        };
        for id in list {
            let Some(id) = id.as_str() else {
                return refused(format!("{table}.remove is a list of ids"));
            };
            if rows.remove(id).is_none() {
                return refused(format!("{id} is not in the project"));
            }
            removed.entry(table).or_default().push(id.to_owned());
        }
    }

    // The puts.
    let mut put_items: Vec<String> = Vec::new();
    for table in TABLES {
        let Some(put) = top.get(table).and_then(|t| t.get("put")) else {
            continue;
        };
        let Some(put) = put.as_object() else {
            return refused(format!("{table}.put is an object of id to record"));
        };
        for (key, record) in put {
            let id = resolve(table, key)?;
            if probes.iter().any(|(name, _, _)| name == key) {
                continue;
            }
            let mut record = record.clone();
            if !record.is_object() {
                return refused(format!("{key} is not a record"));
            }
            match table {
                "lanes" => resolve_at(&mut record, &["sequence"], "sequences")?,
                "items" => {
                    resolve_at(&mut record, &["lane"], "lanes")?;
                    resolve_at(&mut record, &["content", "media", "media"], "media")?;
                    resolve_at(&mut record, &["content", "nest", "sequence"], "sequences")?;
                    resolve_at(&mut record, &["heard", "clip"], "items")?;
                    if let Some(Value::Object(link)) = record.get_mut("link") {
                        for value in link.values_mut() {
                            if let Value::String(text) = value {
                                *text = resolve("items", text)?;
                            }
                        }
                    }
                    put_items.push(id.clone());
                }
                _ => {}
            }
            let rows = file
                .entry(table)
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(rows) = rows.as_object_mut() {
                rows.insert(id, record);
            }
        }
    }

    // A piece taken away and not put again: what was heard in it stays
    // where it is, no longer heard (upstream would take it away with the
    // piece). A caption the patch itself puts keeps what it says.
    let gone: Vec<&String> = removed
        .get("items")
        .map(|ids| ids.iter().filter(|id| !put_items.contains(id)).collect())
        .unwrap_or_default();
    if !gone.is_empty()
        && let Some(Value::Object(items)) = file.get_mut("items")
    {
        for (id, item) in items.iter_mut() {
            if put_items.contains(id) {
                continue;
            }
            let heard_in = item
                .get("heard")
                .and_then(|h| h.get("clip"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            if let Some(clip) = heard_in
                && gone.iter().any(|g| **g == clip)
                && let Some(fields) = item.as_object_mut()
            {
                fields.remove("heard");
                fields.remove("unheard");
            }
        }
    }

    // A lane taken away takes nothing with it: what is still on it, or a
    // lane on a sequence taken away, refuses the patch.
    if let Some(lanes) = removed.get("lanes")
        && let Some(Value::Object(items)) = file.get("items")
    {
        for (id, item) in items {
            if let Some(lane) = item.get("lane").and_then(Value::as_str)
                && lanes.iter().any(|l| l == lane)
            {
                return refused(format!("{id} would be left on a lane taken away"));
            }
        }
    }
    if let Some(sequences) = removed.get("sequences")
        && let Some(Value::Object(lanes)) = file.get("lanes")
    {
        for (id, lane) in lanes {
            if let Some(sequence) = lane.get("sequence").and_then(Value::as_str)
                && sequences.iter().any(|s| s == sequence)
            {
                return refused(format!("{id} would be left on a sequence taken away"));
            }
        }
    }

    // The view.
    if let Some(sequences) = top.get("sequences") {
        let view = file
            .entry("view")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(view) = view.as_object_mut() {
            if let Some(tabs) = sequences.get("tabs") {
                let Some(tabs) = tabs.as_array() else {
                    return refused("sequences.tabs is a list of ids");
                };
                let mut ids = Vec::new();
                for tab in tabs {
                    let Some(tab) = tab.as_str() else {
                        return refused("sequences.tabs is a list of ids");
                    };
                    ids.push(Value::String(resolve("sequences", tab)?));
                }
                view.insert("tabs".to_owned(), Value::Array(ids));
            }
            if let Some(showing) = sequences.get("showing") {
                match showing {
                    Value::String(id) => {
                        view.insert(
                            "showing".to_owned(),
                            Value::String(resolve("sequences", id)?),
                        );
                    }
                    Value::Null => {
                        view.remove("showing");
                    }
                    _ => return refused("sequences.showing is an id"),
                }
            }
        }
    }

    // The document's own Clips Kitty fields.
    if let Some(document) = top.get("document") {
        let Some(document) = document.as_object() else {
            return refused("document is an object of Clips Kitty's fields");
        };
        for (key, value) in document {
            if !crate::kitty::is_kitty(key) {
                return refused(format!("{key} is not one of Clips Kitty's fields"));
            }
            if value.is_null() {
                file.remove(key);
            } else {
                file.insert(key.clone(), value.clone());
            }
        }
    }

    // Read back as a saved file is, every rule checked.
    let text = serde_json::to_string(&Value::Object(file))
        .map_err(|error| CommandError::Refused(error.to_string()))?;
    let opened = match super::read(text.as_bytes()) {
        Ok(opened) => opened,
        Err(why) => return refused(why.to_string()),
    };
    // An effect or mask Clips Kitty names with its own writer's id
    // ("fx7.3") raises that writer's count on the way back: the draft takes
    // the raised count. Any other note refuses the patch.
    if let Some(note) = opened.notes.iter().find(|n| n.what != super::RAISED_NOTE) {
        return refused(note.to_string());
    }
    *ed.d.tables_mut() = opened.document.tables().clone();
    ed.d.kitty_raise_mint(opened.document.mint());
    // The first piece made, else the first tab: the API's `createdId`.
    ed.out.created = first.0.or(first.1);
    Ok(())
}
