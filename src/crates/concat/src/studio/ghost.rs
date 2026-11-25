// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors
//! The faded outside of a reframed picture (Clips Kitty; see `reframe`).
//!
//! A reframed picture shows a window of a wider source. While it is the one
//! picture selected and the cut is paused, its whole source frame is drawn
//! in the well around the stage, under black at 65%, where the frame would
//! put it, so what the crop leaves out is there to see and to slide into
//! view (after OpenShorts' ReframeEditor.jsx, MIT). The stage's own frame
//! stays on top. The picture is the clip's file at the playhead, with nothing
//! on it - no crop, placement, keys, masks or effects - drawn by a monitor
//! of its own over the window's reader pool, so it is normally the frame the
//! monitor has just decoded. Its place is worked out on every publish from
//! the document, or from the echo while a slide is under way, so it slides
//! with the pointer while its picture stays the same frame.

use super::*;

/// The widest the outside is drawn, in pixels.
const GHOST_WIDTH: u32 = 960;

impl Studio {
    /// The reframed picture whose outside is shown now: the clip, where its
    /// whole source lands in the frame, and the frame of it to draw. None
    /// while playing, with no or several pictures selected, and for a
    /// picture that is turned, off the playhead or wholly inside the frame.
    fn ghost_target(&self) -> Option<(&Clip, Footprint, GhostKey)> {
        if self.on_start
            || self.session.is_none()
            || self.source.is_some()
            || self.playing
            || self.selection.len() != 1
        {
            return None;
        }
        let clip = self.clip(&self.selection[0])?;
        if !matches!(clip.kind, model::ClipKind::Video | model::ClipKind::Image) {
            return None;
        }
        let tag = reframe::Tag::of(clip)?;
        let playhead = f64::from(self.playhead);
        if playhead < clip.start || playhead >= clip.start + clip.duration {
            return None;
        }
        if !self
            .timeline()
            .tracks
            .iter()
            .any(|track| track.id == clip.track_id && track.visible)
        {
            return None;
        }
        let footprint = self.footprint(clip);
        if footprint.rotation.abs() > 1e-6 {
            return None;
        }
        let overhangs = match tag.by {
            reframe::By::Offset => footprint.w > 1.001 || footprint.h > 1.001,
            reframe::By::Crop => clip.crop.is_some_and(|crop| !crop.is_none()),
        };
        if !overhangs {
            return None;
        }
        let media = self.project().media_by_id(&clip.media_id)?;
        let (Some(media_w), Some(media_h)) = (media.width, media.height) else {
            return None;
        };
        if media_w == 0 || media_h == 0 || media.path.is_empty() {
            return None;
        }
        let width = media_w.clamp(2, GHOST_WIDTH) & !1;
        let height = ((f64::from(width) * f64::from(media_h) / f64::from(media_w)).round() as u32)
            .max(2)
            & !1;
        let frame = if clip.kind == model::ClipKind::Image {
            0
        } else {
            let fps = media.frame_rate.filter(|rate| *rate > 0.0).unwrap_or(30.0);
            (self.source_at_playhead(clip) * fps + 1e-6).floor() as i64
        };
        Some((
            clip,
            reframe::ghost_rect(&footprint, clip.crop),
            GhostKey {
                path: media.path.clone(),
                frame,
                width,
                height,
                flip: (clip.flip_h, clip.flip_v),
            },
        ))
    }

    /// Asks for the outside's picture when the one held is not the frame
    /// now wanted. One at a time: the answer asks again.
    pub fn refresh_ghost(&mut self) {
        let Some((id, key, mut bare)) = self
            .ghost_target()
            .map(|(clip, _, key)| (clip.id.clone(), key, clip.clone()))
        else {
            return;
        };
        if let Some(ghost) = self.ghost.as_mut()
            && ghost.key == key
        {
            // The same picture: a piece of the same shot under the playhead.
            ghost.clip = id;
            return;
        }
        if self.ghost_pending.is_some() {
            return;
        }
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let project_dir = std::path::PathBuf::from(session.path());
        let mut settings = session.settings();
        settings.width = key.width;
        settings.height = key.height;
        // The picture alone, on a timeline of its own, fitted to a frame of
        // its own shape: the source as shot.
        bare.crop = None;
        bare.scale = 1.0;
        bare.offset_x = 0.0;
        bare.offset_y = 0.0;
        bare.rotation = 0.0;
        bare.stretch_x = 1.0;
        bare.stretch_y = 1.0;
        bare.opacity = 1.0;
        bare.keys.clear();
        bare.masks.clear();
        bare.cutout = None;
        bare.motion = None;
        bare.stabilize = None;
        bare.filters.clear();
        bare.video_effects.clear();
        bare.transition_in = None;
        bare.background = None;
        bare.blend = String::new();
        bare.muted = Some(true);
        let mut project = self.project().clone();
        {
            let timeline = project.active_mut();
            timeline.clips = vec![Arc::new(bare)];
            timeline.background = model::Background::None;
        }
        let mut clips =
            concat_export::flatten::flatten_timeline_in(&project, None, Some(&project_dir));
        if clips.is_empty() {
            return;
        }
        for clip in &mut clips {
            clip.hidden = false;
            clip.muted = true;
        }
        let spec = concat_host::preview::FrameSpec {
            time: f64::from(self.playhead),
            width: key.width,
            height: key.height,
            moving: false,
            proxy: false,
            color_space: self.project().active().video.color_space,
            canvas: [0, 0, 0, 255],
            nearest: false,
        };
        let monitor = self
            .ghost_monitor
            .get_or_insert_with(concat_host::preview::Monitor::new)
            .clone();
        self.ghost_pending = Some(key.clone());
        spawn_in_project(
            move || {
                let started = std::time::Instant::now();
                let drawn = monitor
                    .frame_pixels(Arc::new(clips), &settings, spec)
                    .map(|(pixels, _)| pixels);
                (drawn, started.elapsed())
            },
            move |studio, _, _, (drawn, took)| {
                studio.ghost_pending = None;
                let (width, height) = (key.width, key.height);
                let image = match drawn {
                    Ok(pixels) if pixels.len() == (width as usize) * (height as usize) * 4 => {
                        log::debug!(
                            "reframe: the outside of {id} drawn in {}",
                            concat_log::span(took)
                        );
                        let buffer =
                            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                                &pixels, width, height,
                            );
                        slint::Image::from_rgba8(buffer)
                    }
                    // Held as no picture, so the same frame is not asked
                    // for again and again.
                    Ok(pixels) => {
                        log::warn!(
                            "reframe: the outside of {id} came back as {} bytes, not {width}x{height}",
                            pixels.len()
                        );
                        slint::Image::default()
                    }
                    Err(error) => {
                        log::warn!("reframe: the outside of {id} could not be drawn: {error}");
                        slint::Image::default()
                    }
                };
                studio.ghost = Some(Ghost {
                    clip: id,
                    key,
                    image,
                });
                studio.refresh_ghost();
            },
        );
    }

    /// The outside, onto the window: its picture and where it goes, in
    /// fractions of the frame, or nothing.
    pub fn publish_ghost(&self, app: &App) {
        let editor = app.global::<Editor>();
        let shown = self.ghost_target().and_then(|(clip, rect, _)| {
            let ghost = self.ghost.as_ref()?;
            (ghost.clip == clip.id && ghost.image.size().width > 0)
                .then(|| (ghost.image.clone(), rect))
        });
        match shown {
            Some((image, rect)) => {
                editor.set_ghost(image);
                editor.set_ghost_cx(rect.cx as f32);
                editor.set_ghost_cy(rect.cy as f32);
                editor.set_ghost_w(rect.w as f32);
                editor.set_ghost_h(rect.h as f32);
                editor.set_has_ghost(true);
            }
            None => editor.set_has_ghost(false),
        }
    }
}
