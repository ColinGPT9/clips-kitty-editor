// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Clips Kitty: the editor's large files (models, voices, sounds, caches,
//! logs) where Clips Kitty keeps its own (PATCHES.md, section 24).
//!
//! When somebody moves Clips Kitty's files to another drive, the app moves
//! the editor's `data` folder with them and starts the editor with
//! `CLIPS_KITTY_EDITOR_DATA` naming the new place. Only `data` follows:
//! the settings, the recents and what the person installed stay in
//! `config`.
//!
//! A project names a sound of the Audio page by its full path, in `data`.
//! `follow` reads such a path as the file's new place once the old one is
//! gone, so a move there, on to a third drive or back leaves no clip
//! silent.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use concat_doc::Document;
use concat_doc::model::Model;

use crate::dirs::{AppDirs, DATA_FOLDERS, IDENTIFIER};

/// The data folder, a full path, set by Clips Kitty.
pub const ENV: &str = "CLIPS_KITTY_EDITOR_DATA";
/// `1` in every editor Clips Kitty starts; without it [`ENV`] is ignored.
const HOST: &str = "CLIPS_KITTY_HOST";
/// The name Clips Kitty gives the folder inside its own.
const FOLDER: &str = "editor-data";

/// The data folder Clips Kitty chose for this process, if it did.
pub(crate) fn folder() -> Option<PathBuf> {
    chosen(std::env::var_os(HOST), std::env::var_os(ENV))
}

fn chosen(host: Option<OsString>, folder: Option<OsString>) -> Option<PathBuf> {
    if host? != "1" {
        return None;
    }
    folder.map(PathBuf::from).filter(|path| path.is_absolute())
}

/// The document with the files of a data folder that has moved found where
/// they are now. Part of the document's starting point, not a step of
/// undo; the file on disk changes with the next save.
pub(crate) fn follow(document: Document<Model>) -> Document<Model> {
    let gone = document
        .media
        .iter()
        .any(|(_, media)| in_data(&media.path).is_some() && !Path::new(&media.path).is_file());
    match AppDirs::locate() {
        Ok(dirs) if gone => follow_to(document, &dirs.data),
        _ => document,
    }
}

fn follow_to(document: Document<Model>, data: &Path) -> Document<Model> {
    let mut found = Vec::new();
    for (id, media) in document.media.iter() {
        if let Some(path) = moved(&media.path, data) {
            let mut media = media.as_ref().clone();
            media.path = path;
            found.push((id, media));
        }
    }
    if found.is_empty() {
        return document;
    }
    let count = found.len();
    let mut draft = document.begin("Follow the data folder", crate::session::ORIGIN);
    for (id, media) in found {
        if draft.media.replace(id, media).is_err() {
            return document;
        }
    }
    match draft.commit() {
        Ok(commit) => {
            log::info!("project: {count} files found in the moved data folder");
            commit.into_document()
        }
        Err(error) => {
            log::warn!("project: files of the moved data folder were not followed: {error}");
            document
        }
    }
}

/// Where the file at `path` is now, when it is gone from there and the
/// data folder has it.
fn moved(path: &str, data: &Path) -> Option<String> {
    let inside = in_data(path)?;
    if Path::new(path).is_file() {
        return None;
    }
    let now = data.join(inside);
    now.is_file().then(|| now.to_string_lossy().into_owned())
}

/// The part of `path` inside a data folder of this editor's, by the
/// folder's name and one of the folders it holds: `sounds/x.wav`.
fn in_data(path: &str) -> Option<PathBuf> {
    let parts: Vec<Component> = Path::new(path).components().collect();
    let is = |part: &Component, name: &str| matches!(part, Component::Normal(held) if held.eq_ignore_ascii_case(name));
    let at = (0..parts.len().saturating_sub(2)).rev().find(|&at| {
        (is(&parts[at], IDENTIFIER) || is(&parts[at], FOLDER))
            && DATA_FOLDERS.iter().any(|name| is(&parts[at + 1], name))
    })?;
    let inside = &parts[at + 1..];
    inside
        .iter()
        .all(|part| matches!(part, Component::Normal(_)))
        .then(|| inside.iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn absolute(name: &str) -> OsString {
        std::env::temp_dir().join(name).into_os_string()
    }

    #[test]
    fn kitty_the_data_folder_is_the_hosts_only_when_the_host_started_it() {
        let folder = absolute(FOLDER);
        let one = || Some(OsString::from("1"));
        assert_eq!(
            chosen(one(), Some(folder.clone())),
            Some(PathBuf::from(&folder))
        );
        assert_eq!(
            chosen(None, Some(folder.clone())),
            None,
            "not started by it"
        );
        assert_eq!(chosen(Some("0".into()), Some(folder)), None);
        assert_eq!(chosen(one(), None), None, "nothing moved");
        assert_eq!(chosen(one(), Some("".into())), None);
        assert_eq!(chosen(one(), Some("editor-data".into())), None, "relative");
    }

    #[test]
    fn kitty_a_file_is_followed_only_out_of_a_data_folder_it_is_gone_from() {
        let scratch = tempfile::tempdir().expect("scratch");
        let old = scratch.path().join(IDENTIFIER);
        let new = scratch.path().join("drive").join(FOLDER);
        std::fs::create_dir_all(old.join("sounds")).unwrap();
        std::fs::create_dir_all(new.join("sounds").join("deep")).unwrap();
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let was = |name: &str| text(old.join("sounds").join(name));
        std::fs::write(new.join("sounds").join("a.wav"), b"a").unwrap();
        std::fs::write(new.join("sounds").join("deep").join("b.wav"), b"b").unwrap();

        assert_eq!(
            moved(&was("a.wav"), &new),
            Some(text(new.join("sounds").join("a.wav")))
        );
        assert!(moved(&text(old.join("sounds").join("deep").join("b.wav")), &new).is_some());
        // Not in the new place either: it stays missing, under its own path.
        assert_eq!(moved(&was("c.wav"), &new), None);
        // Still where it was: left alone.
        std::fs::write(old.join("sounds").join("a.wav"), b"a").unwrap();
        assert_eq!(moved(&was("a.wav"), &new), None);
        // And back again.
        std::fs::remove_file(new.join("sounds").join("a.wav")).unwrap();
        assert_eq!(
            moved(&text(new.join("sounds").join("a.wav")), &old),
            Some(was("a.wav"))
        );
        // The person's own files, and a path that climbs out, are not ours.
        assert_eq!(
            in_data(&text(scratch.path().join("sounds").join("a.wav"))),
            None
        );
        assert_eq!(in_data(&text(old.join("settings.json"))), None);
        assert_eq!(
            in_data(&text(old.join("sounds").join("..").join("x.wav"))),
            None
        );
    }

    #[test]
    fn kitty_a_project_finds_its_sound_in_the_moved_folder() {
        let scratch = tempfile::tempdir().expect("scratch");
        let new = scratch.path().join(FOLDER);
        std::fs::create_dir_all(new.join("audio")).unwrap();
        std::fs::write(new.join("audio").join("bell.wav"), b"bell").unwrap();
        let old = scratch
            .path()
            .join(IDENTIFIER)
            .join("audio")
            .join("bell.wav");
        let mut made = crate::test_doc::Doc::new();
        made.media(crate::test_doc::video(&old.to_string_lossy(), 3.0));
        let document = follow_to(made.0, &new);
        let paths: Vec<String> = document
            .media
            .iter()
            .map(|(_, media)| media.path.clone())
            .collect();
        assert_eq!(
            paths,
            [new.join("audio").join("bell.wav").to_string_lossy()]
        );
    }
}
