// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! A picture drawn larger than it was decoded (Clips Kitty, PATCHES.md
//! section 27).
//!
//! A clip is decoded at its file's size at most, so a wide video that
//! fills a vertical frame is made larger here, while it is drawn. The
//! graphics card's sampler mixes the four texels about a point, and that
//! leaves the picture softer than its file. Where a picture is drawn
//! larger it is read by a cubic through the sixteen about the point
//! instead (`a` = -0.75, as a browser and OpenCV enlarge). At its size or
//! smaller nothing changes: the sampler's own answer is used.
//!
//! - **On the stored values.** The working texture holds linear light, and
//!   an enlargement mixed in light makes bright lines wider and dark ones
//!   thinner: more contrast than the file has. The texels are taken back to
//!   the values they are stored as (the 2.4 gamma of the upload and the
//!   resolve), mixed, and turned into light again.
//! - **No rim.** A cubic overshoots beside a hard edge. The result is held
//!   between the darkest and the lightest of the four nearest texels, so
//!   nothing is drawn brighter or darker than the picture is there.
//! - **See-through pictures.** A texel's colour counts by its alpha, so the
//!   colour a clear texel happens to hold does not show at the edge.
//!
//! `Geometry::enlarged` says when. The CPU reference reads the same way,
//! line for line.

use concat_core::frame::Frame;

/// The GPU's half, appended to the compositor's shader; `shade` calls it.
pub(crate) const SHADER: &str = r#"
fn kitty_stored(v: vec3<f32>) -> vec3<f32> {
    return sign(v) * pow(abs(v), vec3<f32>(1.0 / 2.4));
}

fn kitty_light(v: vec3<f32>) -> vec3<f32> {
    return sign(v) * pow(abs(v), vec3<f32>(2.4));
}

// The weights of the four texels about a point `t` past the second, along
// one side: the cubic's, or the sampler's own two.
fn kitty_weights(t: f32, cubic: bool) -> vec4<f32> {
    let u = 1.0 - t;
    let four = vec4<f32>(
        -0.75 * t * u * u,
        1.0 + t * t * (1.25 * t - 2.25),
        1.0 + u * u * (1.25 * u - 2.25),
        -0.75 * u * t * t,
    );
    return select(vec4<f32>(0.0, u, t, 0.0), four, cubic);
}

fn kitty_layer_at(uv: vec2<f32>, enlarged: vec2<f32>) -> vec4<f32> {
    var result = textureSample(layer_texture, layer_sampler, uv);
    if (enlarged.x + enlarged.y > 0.5) {
        let size = vec2<i32>(textureDimensions(layer_texture));
        let at = uv * vec2<f32>(size) - 0.5;
        let first = floor(at);
        var across = kitty_weights(at.x - first.x, enlarged.x > 0.5);
        var down = kitty_weights(at.y - first.y, enlarged.y > 0.5);
        var colour = vec3<f32>(0.0);
        var alpha = 0.0;
        var low = vec4<f32>(1e6);
        var high = vec4<f32>(-1e6);
        for (var y = 0; y < 4; y = y + 1) {
            for (var x = 0; x < 4; x = x + 1) {
                let texel = clamp(vec2<i32>(first) + vec2<i32>(x - 1, y - 1), vec2<i32>(0), size - 1);
                let read = textureLoad(layer_texture, texel, 0);
                let stored = kitty_stored(read.rgb);
                let weight = across[x] * down[y] * read.a;
                colour = colour + stored * weight;
                alpha = alpha + weight;
                if ((x == 1 || x == 2) && (y == 1 || y == 2)) {
                    low.a = min(low.a, read.a);
                    high.a = max(high.a, read.a);
                    if (read.a > 0.0) {
                        low = vec4<f32>(min(low.rgb, stored), low.a);
                        high = vec4<f32>(max(high.rgb, stored), high.a);
                    }
                }
            }
        }
        // Clear all round: nothing is drawn, whatever its colour.
        if (high.a <= 0.0) {
            result = vec4<f32>(0.0);
        } else {
            let straight = colour / max(alpha, 1e-4);
            result = vec4<f32>(
                kitty_light(clamp(straight, low.rgb, high.rgb)),
                clamp(alpha, low.a, high.a),
            );
        }
    }
    return result;
}
"#;

/// The weights of the four texels about a point `t` past the second.
fn weights(t: f32, cubic: bool) -> [f32; 4] {
    let u = 1.0 - t;
    if !cubic {
        return [0.0, u, t, 0.0];
    }
    [
        -0.75 * t * u * u,
        1.0 + t * t * (1.25 * t - 2.25),
        1.0 + u * u * (1.25 * u - 2.25),
        -0.75 * u * t * t,
    ]
}

/// `source` at texel coordinate `sx`, `sy` - a texel's centre at `.0` -
/// straight colour and alpha in `0..=255`: read bilinearly, or by the cubic
/// along the sides `enlarged` names.
pub(crate) fn sample(source: &Frame, sx: f32, sy: f32, enlarged: (bool, bool)) -> [f32; 4] {
    if enlarged == (false, false) {
        return crate::reference::sample_bilinear(source, sx, sy);
    }
    let (left, top) = (sx.floor(), sy.floor());
    let across = weights(sx - left, enlarged.0);
    let down = weights(sy - top, enlarged.1);
    let held = |at: f32, step: usize, side: u32| {
        (at as i32 + step as i32 - 1).clamp(0, side as i32 - 1) as u32
    };
    let mut sum = [0.0f32; 4];
    let (mut low, mut high) = ([f32::MAX; 4], [f32::MIN; 4]);
    for (y, weigh_down) in down.iter().enumerate() {
        for (x, weigh_across) in across.iter().enumerate() {
            let read = source
                .pixel(held(left, x, source.width()), held(top, y, source.height()))
                .unwrap_or_default()
                .map(f32::from);
            let weight = weigh_across * weigh_down * read[3];
            for channel in 0..3 {
                sum[channel] += read[channel] * weight;
            }
            sum[3] += weight;
            if (1..3).contains(&x) && (1..3).contains(&y) {
                let from = if read[3] > 0.0 { 0 } else { 3 };
                for channel in from..4 {
                    low[channel] = low[channel].min(read[channel]);
                    high[channel] = high[channel].max(read[channel]);
                }
            }
        }
    }
    if high[3] <= 0.0 {
        return [0.0; 4];
    }
    let alpha = sum[3].max(0.01);
    std::array::from_fn(|channel| {
        let value = if channel < 3 {
            sum[channel] / alpha
        } else {
            sum[3]
        };
        value.clamp(low[channel], high[channel])
    })
}
