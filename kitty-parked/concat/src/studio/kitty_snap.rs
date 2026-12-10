// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors
//! Clips Kitty: the snap guide on the timeline, and where an animation
//! layer's end stops. See PATCHES.md, "Animation layers: snap guide and end
//! cap".
//!
//! Concat already snaps a trimmed or moved edge to the origin, the playhead
//! and the other clips' edges, but only a stage move draws a line for it, so
//! on the lanes a snap could not be seen. These functions answer *where* an
//! edge snapped as well as how far it moved, and the lanes draw a line there.
//!
//! An animation layer (a clip Clips Kitty marked with `kittyAnimation` in its
//! `extra`) is a transparent file of a set length. Dragged past the file's
//! end, Concat holds the last frame, and an animation's last frame is often
//! empty, so the layer looked longer and showed nothing. Its end now stops
//! at its file's end and at the end of the program (the last end of the clips
//! that are not animation layers). Every other clip trims as before.

use std::borrow::Borrow;

use concat_project::model::{Clip, MediaItem};

/// The key Clips Kitty sets in a clip's `extra` on an animation layer.
pub const ANIMATION_KEY: &str = "kittyAnimation";

/// Whether the clip is one of Clips Kitty's animation layers.
pub fn is_animation(clip: &Clip) -> bool {
    clip.extra
        .get(ANIMATION_KEY)
        .is_some_and(|value| !value.is_null())
}

/// `time` pulled to the nearest target inside `threshold`, and the target it
/// landed on, if one was in reach. A target exactly `threshold` away does
/// not pull, as before.
pub fn nearest(time: f32, threshold: f32, targets: &[f32]) -> (f32, Option<f32>) {
    let mut best = time;
    let mut hit = None;
    let mut best_distance = threshold;
    for &target in targets {
        let distance = (target - time).abs();
        if distance < best_distance {
            best = target;
            hit = Some(target);
            best_distance = distance;
        }
    }
    (best, hit)
}

/// The shift that lands the nearest of `edges` on a target inside
/// `threshold` (zero when none is in reach), and that target.
pub fn nearest_shift(edges: &[f32], threshold: f32, targets: &[f32]) -> (f32, Option<f32>) {
    let mut best = 0.0;
    let mut hit = None;
    let mut best_distance = threshold;
    for &edge in edges {
        for &target in targets {
            let distance = (target - edge).abs();
            if distance < best_distance {
                best = target - edge;
                hit = Some(target);
                best_distance = distance;
            }
        }
    }
    (best, hit)
}

/// Where the program ends: the last end of the clips that are not
/// animation layers. None when there is no such clip.
pub fn program_end<C: Borrow<Clip>>(clips: &[C]) -> Option<f32> {
    clips
        .iter()
        .map(|clip| Borrow::<Clip>::borrow(clip))
        .filter(|clip| !is_animation(clip))
        .map(|clip| (clip.start + clip.duration) as f32)
        .reduce(f32::max)
}

/// The latest time an animation layer's end may reach: the end of its file
/// on the timeline (`start + (file length - in-point) / speed`) and the
/// program's end, whichever comes first. None for a clip that is not an
/// animation layer, or when neither is known; then nothing changes.
pub fn animation_end_cap<C: Borrow<Clip>>(
    clip: &Clip,
    media: &[MediaItem],
    clips: &[C],
) -> Option<f32> {
    if !is_animation(clip) {
        return None;
    }
    let speed = if clip.speed > 0.0 { clip.speed } else { 1.0 };
    let media_end = media
        .iter()
        .find(|item| item.id == clip.media_id)
        .and_then(|item| item.duration)
        .filter(|length| *length > 0.0)
        .map(|length| (clip.start + (length - clip.source_start).max(0.0) / speed) as f32);
    [media_end, program_end(clips)]
        .into_iter()
        .flatten()
        .reduce(f32::min)
}

/// An animation layer's end, `wanted`, held at its cap, never before
/// `start + min_duration`, and the cap when it held it (for the guide).
/// A layer already longer than the cap may still be shortened, and is not
/// pushed shorter by the cap alone.
pub fn capped_end(
    wanted: f32,
    start: f32,
    original_end: f32,
    cap: Option<f32>,
    min_duration: f32,
) -> (f32, Option<f32>) {
    let Some(cap) = cap else {
        return (wanted, None);
    };
    // A layer that already runs past the cap keeps its length as the most
    // it may have: the cap only stops a drag outwards.
    let ceiling = cap.max(original_end.min(wanted));
    if wanted > ceiling {
        (ceiling.max(start + min_duration), Some(ceiling))
    } else {
        (wanted, None)
    }
}

/// How far right a move may shift a set of clips that are all animation
/// layers, so none of their ends passes the program's end: `None` for no
/// limit. Each item is a layer's end where the press found it. A layer
/// already past the end may not move further right, and may move left.
pub fn move_room(ends_at_press: &[f32], program_end: Option<f32>) -> Option<f32> {
    let end = program_end?;
    ends_at_press
        .iter()
        .map(|at| (end - at).max(0.0))
        .reduce(f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn clip(id: &str, start: f64, duration: f64, animation: bool) -> Clip {
        let mut clip = Clip {
            id: id.to_owned(),
            media_id: format!("m-{id}"),
            start,
            duration,
            ..Clip::default()
        };
        if animation {
            clip.extra.insert(
                ANIMATION_KEY.to_owned(),
                Value::String("anim-1.mov".to_owned()),
            );
        }
        clip
    }

    fn media(id: &str, duration: Option<f64>) -> MediaItem {
        MediaItem {
            id: format!("m-{id}"),
            duration,
            ..MediaItem::default()
        }
    }

    #[test]
    fn nearest_reports_the_target_it_snapped_to() {
        assert_eq!(nearest(9.9, 0.4, &[0.0, 10.0, 21.5]), (10.0, Some(10.0)));
        assert_eq!(nearest(5.0, 0.4, &[0.0, 10.0]), (5.0, None));
        // Exactly at the threshold does not pull, as Concat's own rule
        // (halves, so the distance is exact in f32).
        assert_eq!(nearest(9.5, 0.5, &[10.0]).1, None);
        assert_eq!(nearest(9.75, 0.5, &[10.0]).1, Some(10.0));
        // The nearest of two in reach wins.
        assert_eq!(nearest(10.1, 0.5, &[10.0, 10.3]), (10.0, Some(10.0)));
    }

    #[test]
    fn nearest_shift_reports_the_target_an_edge_landed_on() {
        let (shift, hit) = nearest_shift(&[3.0, 7.9], 0.3, &[0.0, 8.0]);
        assert!((shift - 0.1).abs() < 1e-5);
        assert_eq!(hit, Some(8.0));
        assert_eq!(nearest_shift(&[3.0, 5.0], 0.3, &[0.0, 8.0]), (0.0, None));
    }

    #[test]
    fn only_marked_clips_are_animation_layers() {
        assert!(is_animation(&clip("a", 0.0, 4.0, true)));
        assert!(!is_animation(&clip("v", 0.0, 4.0, false)));
        let mut null = clip("n", 0.0, 4.0, false);
        null.extra.insert(ANIMATION_KEY.to_owned(), Value::Null);
        assert!(!is_animation(&null));
    }

    #[test]
    fn clips_held_as_the_timeline_holds_them_work_too() {
        use std::sync::Arc;
        let anim = clip("a", 0.0, 4.0, true);
        let clips = vec![
            Arc::new(clip("v", 0.0, 21.52, false)),
            Arc::new(anim.clone()),
        ];
        let cap = animation_end_cap(&anim, &[media("a", Some(30.0))], &clips).unwrap();
        assert!((cap - 21.52).abs() < 1e-4);
    }

    #[test]
    fn program_end_ignores_animation_layers() {
        let clips = [clip("v", 0.0, 21.52, false), clip("a", 0.0, 30.0, true)];
        assert!((program_end(&clips).unwrap() - 21.52).abs() < 1e-4);
        assert_eq!(program_end(&[clip("a", 0.0, 4.0, true)]), None);
    }

    #[test]
    fn an_animation_end_stops_at_its_file_end() {
        // A 4 s file on a 21.52 s clip: the file ends first.
        let anim = clip("a", 2.0, 4.0, true);
        let clips = [clip("v", 0.0, 21.52, false), anim.clone()];
        let cap = animation_end_cap(&anim, &[media("a", Some(4.0))], &clips);
        assert_eq!(cap, Some(6.0));
        let (end, hit) = capped_end(15.0, 2.0, 6.0, cap, 1.0 / 60.0);
        assert_eq!((end, hit), (6.0, Some(6.0)));
    }

    #[test]
    fn an_animation_end_stops_at_the_program_end() {
        // A 30 s file on a 21.52 s clip: the program ends first.
        let anim = clip("a", 0.0, 21.0, true);
        let clips = [clip("v", 0.0, 21.52, false), anim.clone()];
        let cap = animation_end_cap(&anim, &[media("a", Some(30.0))], &clips).unwrap();
        assert!((cap - 21.52).abs() < 1e-4);
        let (end, hit) = capped_end(25.0, 0.0, 21.0, Some(cap), 1.0 / 60.0);
        assert!((end - 21.52).abs() < 1e-4);
        assert!(hit.is_some());
        // Inside the cap, the end goes where it was dragged.
        assert_eq!(
            capped_end(10.0, 0.0, 21.0, Some(cap), 1.0 / 60.0),
            (10.0, None)
        );
    }

    #[test]
    fn the_in_point_and_speed_count_toward_the_file_end() {
        let mut anim = clip("a", 1.0, 2.0, true);
        anim.source_start = 1.0;
        anim.speed = 2.0;
        let clips = [clip("v", 0.0, 60.0, false), anim.clone()];
        // 4 s file, 1 s in, at 2x: 1.5 s of timeline left from 1.0.
        let cap = animation_end_cap(&anim, &[media("a", Some(4.0))], &clips);
        assert_eq!(cap, Some(2.5));
    }

    #[test]
    fn a_plain_clip_trims_past_the_end_as_before() {
        let video = clip("v", 0.0, 21.52, false);
        let clips = [video.clone(), clip("w", 0.0, 10.0, false)];
        let cap = animation_end_cap(&video, &[media("v", Some(21.52))], &clips);
        assert_eq!(cap, None);
        assert_eq!(capped_end(40.0, 0.0, 21.52, cap, 1.0 / 60.0), (40.0, None));
    }

    #[test]
    fn an_unknown_file_length_still_stops_at_the_program_end() {
        let anim = clip("a", 0.0, 4.0, true);
        let clips = [clip("v", 0.0, 21.52, false), anim.clone()];
        let cap = animation_end_cap(&anim, &[media("a", None)], &clips).unwrap();
        assert!((cap - 21.52).abs() < 1e-4);
        // No program and no file length: nothing changes.
        assert_eq!(
            animation_end_cap(&anim, &[], std::slice::from_ref(&anim)),
            None
        );
    }

    #[test]
    fn a_layer_already_past_the_cap_is_not_cut_by_it() {
        // An old 30 s layer on a 21.52 s clip, dragged out further: held at
        // its own end, not snapped back to 21.52.
        let (end, hit) = capped_end(32.0, 0.0, 30.0, Some(21.52), 1.0 / 60.0);
        assert_eq!((end, hit), (30.0, Some(30.0)));
        // Shortened, it goes where it is dragged.
        assert_eq!(
            capped_end(25.0, 0.0, 30.0, Some(21.52), 1.0 / 60.0),
            (25.0, None)
        );
    }

    #[test]
    fn a_moved_layer_stops_at_the_program_end() {
        assert_eq!(move_room(&[4.0], Some(21.5)), Some(17.5));
        assert_eq!(move_room(&[4.0, 10.0], Some(21.5)), Some(11.5));
        assert_eq!(move_room(&[30.0], Some(21.5)), Some(0.0));
        assert_eq!(move_room(&[4.0], None), None);
    }
}
