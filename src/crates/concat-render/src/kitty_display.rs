// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Animation layers (Clips Kitty, PATCHES.md section 15): the
//! display-gamma "over".
//!
//! The compositor works in linear light, so a half-covering layer lands
//! half the light of the way between the ground and itself. A browser, and
//! FFmpeg's `overlay`, mix the stored (gamma-encoded) values instead, and a
//! HyperFrames animation is made and filmed in a browser: a see-through
//! dark panel there is much darker than the same panel mixed in light (a
//! 60 % black panel over a picture stored at 200 is stored at 80 in the
//! browser and at 137 in light). [`Blend::Display`] mixes the way the
//! browser did, so an animation looks in the editor as it does in the clip
//! Clips Kitty made:
//!
//! `out = dec(a·enc(s) + (1 - a)·enc(d))`
//!
//! with `s` the layer's straight colour and `d` the ground, both linear
//! light, `a` the layer's alpha after its opacity, fades, masks and matte,
//! `enc(x) = x^(1/2.4)` and `dec(y) = y^2.4` (BT.1886, the gamma the
//! upload and the resolve use). Fully clear gives the ground, fully solid
//! the layer, as Normal does; only the mix between differs.
//!
//! The CPU reference and the GPU draw the same line. The GPU draws it as
//! the third of the ground blends (beside Lighten and Darken): the
//! fragment sees a copy of the ground, finishes the mix itself and writes
//! the result as it is, with no fixed-function blend after it (Replace).
//! Source-over after it would need a negative output wherever a dark
//! layer darkens a light ground, which the eight-bit fallback target
//! (`WORK_FALLBACK`) would clip; written whole, nothing is clipped.
//!
//! On an HDR timeline there is no one SDR gamma to mix in, so the blend
//! falls back to Normal there ([`effective`]).

use concat_core::frame::Signal;
use concat_core::timeline::Blend;

/// The gamma the stored values are taken in, as the upload and the
/// resolve take them.
const GAMMA: f32 = 2.4;

/// Linear light to its stored value. Below zero (a colour outside Rec.
/// 709) counts as zero, so the power is defined.
#[inline]
fn enc(light: f32) -> f32 {
    light.max(0.0).powf(1.0 / GAMMA)
}

/// A stored value back to linear light.
#[inline]
fn dec(stored: f32) -> f32 {
    stored.max(0.0).powf(GAMMA)
}

/// One channel of the display-gamma over: `colour` the layer's straight
/// colour and `under` the ground's, both linear light, `alpha` how much of
/// the layer is there. Linear light out.
#[inline]
pub(crate) fn display_over(colour: f32, under: f32, alpha: f32) -> f32 {
    let alpha = alpha.clamp(0.0, 1.0);
    dec(alpha * enc(colour) + (1.0 - alpha) * enc(under))
}

/// The blend a layer is drawn with on a frame whose output is `output`:
/// its own, except that the display-gamma over is Normal on an HDR
/// timeline (HLG or PQ; a wide-gamut SDR one keeps the 2.4 gamma).
#[inline]
pub(crate) fn effective(blend: Blend, output: Signal) -> Blend {
    if blend == Blend::Display && matches!(output, Signal::Hlg | Signal::Pq) {
        Blend::Normal
    } else {
        blend
    }
}

/// The GPU's half, appended to the compositor's shader: `fs_display_over`
/// for a [`Blend::Display`] layer, with the ground bound as group 2, drawn
/// by a pipeline that writes its output as it is (no blend state).
///
/// The ground copy is premultiplied: its alpha is how covered the canvas
/// was (all of it, unless the canvas is see-through). The layer's share of
/// what is covered after it is drawn weighs the mix, over the ground's
/// straight colour, and the result is premultiplied again with that
/// coverage as its alpha: what source-over would have left for coverage,
/// and the mix for colour. Where the layer is clear (its wipes, its
/// masks, a transparent texel) that is the ground, written back.
pub(crate) const SHADER: &str = r#"
fn kitty_enc(v: vec3<f32>) -> vec3<f32> {
    return pow(max(v, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4));
}

fn kitty_dec(v: vec3<f32>) -> vec3<f32> {
    return pow(max(v, vec3<f32>(0.0)), vec3<f32>(2.4));
}

@fragment
fn fs_display_over(in: VsOut) -> @location(0) vec4<f32> {
    let s = shade(in);
    let size = vec2<f32>(textureDimensions(ground_texture));
    let g = textureSample(ground_texture, ground_sampler, in.position.xy / size);
    let covered = s.a + g.a * (1.0 - s.a);
    let share = select(0.0, s.a / max(covered, 1e-6), covered > 0.0);
    let straight = g.rgb / max(g.a, 1e-6);
    let mixed = kitty_dec(share * kitty_enc(s.rgb) + (1.0 - share) * kitty_enc(straight));
    return vec4<f32>(mixed * covered, covered);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored eight-bit level as linear light.
    fn light(level: f32) -> f32 {
        (level / 255.0).powf(GAMMA)
    }

    /// Linear light as a stored eight-bit level, unrounded.
    fn level(light: f32) -> f32 {
        light.powf(1.0 / GAMMA) * 255.0
    }

    /// The design's own example: a 60 % black panel over a picture stored
    /// at 200 is stored at 80, as the browser and FFmpeg's overlay make it
    /// (Normal, in light, gives about 136.5).
    #[test]
    fn a_sixty_percent_black_panel_over_200_is_80() {
        let out = level(display_over(0.0, light(200.0), 0.6));
        assert!((out - 80.0).abs() < 0.01, "{out}");
        let normal = level(light(200.0) * 0.4);
        assert!((normal - 136.5).abs() < 0.1, "{normal}");
        for (ground, want) in [(60.0, 24.0), (120.0, 48.0)] {
            let out = level(display_over(0.0, light(ground), 0.6));
            assert!((out - want).abs() < 0.01, "{ground}: {out}");
        }
    }

    #[test]
    fn clear_gives_the_ground_and_solid_gives_the_layer() {
        for (colour, under) in [(0.0, 0.5), (1.0, 0.02), (0.3, 0.7)] {
            assert!((display_over(colour, under, 0.0) - under).abs() < 1e-6);
            assert!((display_over(colour, under, 1.0) - colour).abs() < 1e-6);
        }
    }

    /// The mix is of stored values: half of white over black is stored
    /// half way up (127.5), not at the 186 that half the light is.
    #[test]
    fn half_a_layer_lands_half_way_in_stored_values() {
        let out = level(display_over(1.0, 0.0, 0.5));
        assert!((out - 127.5).abs() < 0.01, "{out}");
    }

    /// Out-of-range inputs stay defined: a colour below zero counts as
    /// black, and an alpha past the ends is clamped.
    #[test]
    fn out_of_range_inputs_stay_finite() {
        assert!(display_over(-0.2, 0.5, 0.5).is_finite());
        assert!((display_over(-0.2, 0.5, 1.0)).abs() < 1e-6);
        assert!((display_over(0.3, 0.5, 2.0) - 0.3).abs() < 1e-6);
        assert!((display_over(0.3, 0.5, -1.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn an_hdr_timeline_falls_back_to_normal() {
        assert_eq!(effective(Blend::Display, Signal::Sdr), Blend::Display);
        assert_eq!(effective(Blend::Display, Signal::SdrWide), Blend::Display);
        assert_eq!(effective(Blend::Display, Signal::Pq), Blend::Normal);
        assert_eq!(effective(Blend::Display, Signal::Hlg), Blend::Normal);
        for mode in Blend::ALL {
            assert_eq!(effective(mode, Signal::Pq), mode);
        }
    }

    /// The shader's arithmetic, spelled on the CPU: over an opaque ground
    /// it writes the mix itself, over a half covered one the mix at the
    /// layer's share, premultiplied, with the coverage source-over gives.
    #[test]
    fn the_shader_output_is_the_mix_premultiplied() {
        for (colour, alpha, ground, coverage) in [
            (0.0, 0.6, light(200.0), 1.0),
            (0.9, 0.3, light(40.0), 1.0),
            (0.0, 0.6, light(200.0), 0.5),
            (0.5, 0.0, light(90.0), 1.0),
            (0.5, 0.0, light(90.0), 0.25),
        ] {
            let premultiplied = ground * coverage;
            let covered: f32 = alpha + coverage * (1.0 - alpha);
            let share = alpha / covered;
            let straight = premultiplied / coverage;
            let written = display_over(colour, straight, share) * covered;
            if coverage == 1.0 {
                let want = display_over(colour, ground, alpha);
                assert!((written - want).abs() < 1e-6);
            }
            if alpha == 0.0 {
                // Clear: the ground, written back.
                assert!((written - premultiplied).abs() < 1e-6);
                assert!((covered - coverage).abs() < 1e-6);
            }
        }
    }
}
