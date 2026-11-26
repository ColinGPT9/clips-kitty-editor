// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Animation layers (Clips Kitty, PATCHES.md section 15): the blend a
//! clip is flattened with.
//!
//! Clips Kitty puts each HyperFrames animation on a lane of its own and
//! tags the clip with `"kittyBlend": "display"` in its `extra`. Such a
//! clip, while its own blend is Normal, is drawn with the display-gamma
//! "over" ([`concat_core::timeline::Blend::Display`]): mixed in the
//! stored 2.4 gamma, as the browser HyperFrames films in and FFmpeg's
//! `overlay` mix, rather than in light. A see-through panel then looks as
//! dark as it did where it was made.
//!
//! The key lives in `Clip::extra`, which only the model clip carries, so
//! the choice is made here, while flattening, and handed on as the blend's
//! name ("kitty-display"), which `Blend::parse` reads. The monitor and the
//! export both flatten through `flatten_timeline_in`, so they agree. The
//! model's own `blend` is never written: the Inspector still shows Normal,
//! a pick from its menu wins over the key, and upstream Concat reading the
//! project ignores the key and draws Normal.

use concat_core::timeline::Blend;
use concat_project::model::Clip;

/// The `Clip::extra` key Clips Kitty sets on an animation layer.
pub const KEY: &str = "kittyBlend";

/// The key's one value that means anything.
pub const DISPLAY: &str = "display";

/// The blend name `clip` is flattened with: its own, unless that is
/// Normal (empty or "normal") and its `extra` asks for the display-gamma
/// blend.
pub(crate) fn export_blend(clip: &Clip) -> String {
    let own = clip.blend.trim();
    let normal = own.is_empty() || own == Blend::Normal.name();
    let wants_display = clip
        .extra
        .get(KEY)
        .and_then(|value| value.as_str())
        .is_some_and(|value| value.trim() == DISPLAY);
    if normal && wants_display {
        Blend::Display.name().to_owned()
    } else {
        clip.blend.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use concat_project::commands::NewMedia;
    use concat_project::model::Project;
    use concat_project::{Command, Editor};

    use super::*;
    use crate::flatten::flatten_timeline;

    /// A project with one video clip, built through the real command
    /// layer, and that clip's id.
    fn project() -> (Project, String) {
        let mut editor = Editor::new();
        let media_id = editor
            .apply(Command::AddMedia {
                item: NewMedia {
                    path: "/animations/anim-1.mov".into(),
                    name: "anim-1.mov".into(),
                    duration: Some(4.0),
                    kind: concat_project::model::MediaKind::Video,
                    width: Some(1080),
                    height: Some(1920),
                    frame_rate: None,
                    frame_rate_fraction: None,
                    video_codec: None,
                    audio_codec: None,
                    has_audio: false,
                    audio_tracks: Vec::new(),
                    origin: None,
                    color_space: Default::default(),
                },
            })
            .expect("adds media")
            .created_id
            .expect("mints an id");
        let track_id = editor.project().timelines[0].tracks[0].id.clone();
        let clip_id = editor
            .apply(Command::AddClip {
                media_id,
                track_id,
                start: 2.0,
                ripple: false,
            })
            .expect("adds clip")
            .created_id
            .expect("mints an id");
        (editor.project().clone(), clip_id)
    }

    /// The project with the clip changed by `edit`.
    fn edited(edit: impl FnOnce(&mut Clip)) -> Project {
        let (mut project, clip_id) = project();
        let clip = project
            .active_mut()
            .clips
            .iter_mut()
            .find(|clip| clip.id == clip_id)
            .expect("the clip");
        edit(Arc::make_mut(clip));
        project
    }

    fn flattened_blend(project: &Project) -> String {
        let flat = flatten_timeline(project, None);
        assert_eq!(flat.len(), 1);
        flat[0].blend.clone()
    }

    #[test]
    fn the_key_flattens_to_the_display_blend() {
        let project = edited(|clip| {
            clip.extra.insert(KEY.to_owned(), DISPLAY.into());
        });
        assert_eq!(flattened_blend(&project), "kitty-display");
        assert_eq!(Blend::parse(&flattened_blend(&project)), Blend::Display);
    }

    #[test]
    fn without_the_key_the_blend_is_as_before() {
        let (project, _) = project();
        assert_eq!(flattened_blend(&project), "");
        assert_eq!(Blend::parse(&flattened_blend(&project)), Blend::Normal);
    }

    #[test]
    fn a_written_normal_with_the_key_is_display_too() {
        let project = edited(|clip| {
            clip.blend = "normal".to_owned();
            clip.extra.insert(KEY.to_owned(), DISPLAY.into());
        });
        assert_eq!(flattened_blend(&project), "kitty-display");
    }

    /// A mode picked in the Inspector wins over the key.
    #[test]
    fn a_picked_blend_wins_over_the_key() {
        let project = edited(|clip| {
            clip.blend = "screen".to_owned();
            clip.extra.insert(KEY.to_owned(), DISPLAY.into());
        });
        assert_eq!(flattened_blend(&project), "screen");
    }

    #[test]
    fn any_other_value_of_the_key_changes_nothing() {
        for value in ["", "linear", "Display2"] {
            let project = edited(|clip| {
                clip.extra.insert(KEY.to_owned(), value.into());
            });
            assert_eq!(flattened_blend(&project), "", "{value:?}");
        }
        let project = edited(|clip| {
            clip.extra.insert(KEY.to_owned(), true.into());
        });
        assert_eq!(flattened_blend(&project), "");
    }

    /// The key survives a save and an open, and the model's own blend
    /// stays empty, so the Inspector's menu still reads Normal.
    #[test]
    fn the_key_round_trips_through_the_document() {
        let project = edited(|clip| {
            clip.extra.insert(KEY.to_owned(), DISPLAY.into());
            clip.extra
                .insert("kittyAnimation".to_owned(), "anim-1.mov".into());
        });
        let settings = concat_project::DocumentSettings {
            name: "animation".to_owned(),
            width: 1080,
            height: 1920,
            rate_num: 30,
            rate_den: 1,
            canvas: [0, 0, 0, 255],
        };
        let document = concat_project::to_document(&settings, &project);
        let reopened = Editor::from_document(&document).expect("reads back");
        let clip = &reopened.project().active().clips[0];
        assert_eq!(
            clip.extra.get(KEY).and_then(|value| value.as_str()),
            Some(DISPLAY)
        );
        assert_eq!(
            clip.extra.get("kittyAnimation").and_then(|v| v.as_str()),
            Some("anim-1.mov")
        );
        assert_eq!(clip.blend, "");
        assert_eq!(flattened_blend(reopened.project()), "kitty-display");
    }
}
