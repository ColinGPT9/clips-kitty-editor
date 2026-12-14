// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors
//! The faded outside of a reframed picture (Clips Kitty; see `reframe`).
//!
//! A reframed picture shows a window of a wider source. While it is the one
//! picture selected and the cut is paused, its whole source frame is drawn
//! in the well around the stage, under black at 65%, where the frame would
//! put it, so what the crop leaves out is there to see and to slide into
//! view. The stage's own frame stays on top. The picture is the item's file
//! at the playhead, with nothing on it - no crop, placement, keys, masks or
//! effects - drawn by a monitor of its own over the reader pool, so it is
//! normally the frame the monitor has just decoded. Its place is worked out
//! on every publish from the document, or from the echo while a slide is
//! under way, so it slides with the pointer while its picture stays the
//! same frame.

use std::num::NonZeroU32;

use super::*;

/// The widest the outside is drawn, in pixels.
const GHOST_WIDTH: u32 = 960;

impl Studio {
    /// The reframed picture whose outside is shown now: its id, where its
    /// whole source lands in the frame, and the frame of it to draw. None
    /// while playing, with no or several pictures selected, and for a
    /// picture that is turned, off the playhead or wholly inside the frame.
    fn ghost_target(&self) -> Option<(String, Footprint, GhostKey)> {
        if self.on_start
            || self.session.is_none()
            || self.source.is_some()
            || self.playing
            || self.selection.len() != 1
        {
            return None;
        }
        let id = self.selection[0].clone();
        let clip = self.clip(&id)?;
        let kind = self.kind(clip);
        if !matches!(kind, Kind::Video | Kind::Image) {
            return None;
        }
        let tag = reframe::Tag::of(clip)?;
        let playhead = doc_view::tick(f64::from(self.playhead));
        if playhead < clip.start || playhead >= doc_view::end(clip) {
            return None;
        }
        if !doc_view::lane(self.doc(), clip.lane).is_some_and(|lane| lane.visible) {
            return None;
        }
        let footprint = self.footprint(clip);
        if footprint.rotation.abs() > 1e-6 {
            return None;
        }
        let overhangs = match tag.by {
            reframe::By::Offset => footprint.w > 1.001 || footprint.h > 1.001,
            reframe::By::Crop => clip
                .picture
                .crop
                .is_some_and(|crop| crop.left + crop.right + crop.top + crop.bottom > 1e-4),
        };
        if !overhangs {
            return None;
        }
        let media = doc_view::media_of(self.doc(), clip)?;
        let size = media.size?;
        let (media_w, media_h) = (size.width.get(), size.height.get());
        if media.path.is_empty() {
            return None;
        }
        let width = media_w.clamp(2, GHOST_WIDTH) & !1;
        let height = ((f64::from(width) * f64::from(media_h) / f64::from(media_w)).round() as u32)
            .max(2)
            & !1;
        let frame = if kind == Kind::Image {
            0
        } else {
            let fps = media
                .rate
                .map(|rate| rate.display_per_second())
                .filter(|rate| *rate > 0.0)
                .unwrap_or(30.0);
            (self.source_at_playhead(clip) * fps + 1e-6).floor() as i64
        };
        Some((
            id,
            reframe::ghost_rect(&footprint, clip.picture.crop),
            GhostKey {
                path: media.path.clone(),
                frame,
                width,
                height,
                flip: (clip.picture.flip_h, clip.picture.flip_v),
            },
        ))
    }

    /// Asks for the outside's picture when the one held is not the frame
    /// now wanted. One at a time: the answer asks again.
    pub fn refresh_ghost(&mut self) {
        let Some((id, _, key)) = self.ghost_target() else {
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
        let (Some(item), Some(sequence)) = (
            doc_view::parse::<ItemId>(&id),
            self.clip(&id)
                .and_then(|clip| doc_view::sequence_of(self.doc(), clip)),
        ) else {
            return;
        };
        let (Some(width), Some(height)) = (NonZeroU32::new(key.width), NonZeroU32::new(key.height))
        else {
            return;
        };
        // The picture alone, fitted to a frame of its own shape: the
        // source as shot.
        let mut bare = Doc::clone(self.doc());
        let stripped = bare.items.update(item, |clip| {
            let (flip_h, flip_v) = (clip.picture.flip_h, clip.picture.flip_v);
            clip.picture = model::Picture {
                flip_h,
                flip_v,
                ..model::Picture::default()
            };
            clip.effects.clear();
            clip.masks.clear();
            clip.cut_in = None;
        });
        if stripped.is_err() {
            return;
        }
        let mut clips =
            concat_export::flatten::clips_of(&bare, sequence, Some(&[item]), Some(&project_dir));
        if clips.is_empty() {
            return;
        }
        for clip in &mut clips {
            clip.hidden = false;
            clip.muted = true;
        }
        let shown = doc_view::sequence(self.doc())
            .map_or_else(model::Frame::hd, |sequence| sequence.frame.clone());
        let settings = model::Frame {
            width,
            height,
            ..shown.clone()
        };
        let spec = concat_host::preview::FrameSpec {
            time: f64::from(self.playhead),
            width: key.width,
            height: key.height,
            moving: false,
            proxy: false,
            color_space: concat_export::ColorSpace::of(&shown.color),
            canvas: [0, 0, 0, 255],
            nearest: false,
        };
        let monitor = self
            .ghost_monitor
            .get_or_insert_with(concat_host::preview::Monitor::new)
            .clone();
        self.ghost_pending = Some(key.clone());
        crate::host::spawn_in_project(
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
                        log::debug!("reframe: the outside of {id} drawn in {took:?}");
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
        let shown = self.ghost_target().and_then(|(id, rect, _)| {
            let ghost = self.ghost.as_ref()?;
            (ghost.clip == id && ghost.image.size().width > 0).then(|| (ghost.image.clone(), rect))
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
