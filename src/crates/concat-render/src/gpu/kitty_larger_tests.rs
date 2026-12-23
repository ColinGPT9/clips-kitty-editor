// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! A picture drawn larger than it was decoded (Clips Kitty, PATCHES.md
//! section 27). Skips on a machine without an adapter, as the upstream
//! suite does.

use std::sync::Arc;

use concat_core::frame::Frame;
use concat_core::mask::{MaskShape, MaskStack, ShapeMask, StackedMask};
use concat_core::timeline::{Blend, Transform};

use super::*;
use crate::CpuCompositor;
use crate::metrics::ssim;
use crate::plan::{Backdrop, Crop, detached_clip};

fn gpu() -> Option<WgpuCompositor> {
    let compositor = WgpuCompositor::new();
    if compositor.is_none() {
        assert!(
            std::env::var_os("CONCAT_REQUIRE_GPU").is_none(),
            "CONCAT_REQUIRE_GPU is set and no GPU adapter is usable"
        );
        eprintln!("no usable GPU adapter; skipping");
    }
    compositor
}

fn painted(width: u32, height: u32, colour: impl Fn(u32, u32) -> [u8; 4]) -> Frame {
    let mut frame = Frame::transparent(width, height);
    for y in 0..height {
        for x in 0..width {
            frame.set_pixel(x, y, colour(x, y));
        }
    }
    frame
}

fn layer(frame: Frame) -> PlannedLayer {
    PlannedLayer::picture(detached_clip(), Arc::new(frame))
}

fn scaled(frame: Frame, scale: f64) -> PlannedLayer {
    let mut drawn = layer(frame);
    drawn.transform = Transform {
        scale,
        ..Transform::default()
    };
    drawn
}

fn plan(width: u32, height: u32, layers: Vec<PlannedLayer>) -> FramePlan {
    FramePlan {
        layers,
        ..FramePlan::empty(width, height)
    }
}

/// How far the stored green of `frame` swings about its mean, its outer
/// eighths left out.
fn swing(frame: &Frame) -> f64 {
    let (width, height) = (frame.width(), frame.height());
    let mut seen = Vec::new();
    for y in height / 8..height - height / 8 {
        for x in width / 8..width - width / 8 {
            seen.push(f64::from(frame.pixel(x, y).expect("inside")[1]));
        }
    }
    let mean = seen.iter().sum::<f64>() / seen.len() as f64;
    (seen.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / seen.len() as f64).sqrt()
}

/// Stripes four pixels each keep their contrast, across and down, made
/// 1.33, 1.78 and 2 times larger; the sampler alone left 0.84 to 0.87.
#[test]
fn a_picture_drawn_larger_keeps_its_fine_detail() {
    let Some(mut gpu) = gpu() else { return };
    let wave = |at: u32| {
        let level = 128.0 + 70.0 * (std::f64::consts::TAU * (f64::from(at) + 0.7) / 4.0).sin();
        [
            level.round() as u8,
            level.round() as u8,
            level.round() as u8,
            255,
        ]
    };
    let mut wrong = Vec::new();
    for (name, source) in [
        ("across", painted(192, 108, |x, _| wave(x))),
        ("down", painted(192, 108, |_, y| wave(y))),
    ] {
        let own = swing(&source);
        for (width, height, scale) in [(256, 144, 1.0), (192, 108, 1.78), (384, 216, 1.0)] {
            let drawn = gpu.render(&plan(width, height, vec![scaled(source.clone(), scale)]));
            let kept = swing(&drawn) / own;
            eprintln!("{name}, {width} wide at {scale}: {kept:.3} of its contrast");
            if !(0.93..=1.05).contains(&kept) {
                wrong.push(format!("{name}, {width} at {scale}: {kept:.3}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Beside a hard edge nothing is brighter or darker than the picture is
/// there, and a flat colour stays the colour it is.
#[test]
fn a_hard_edge_gets_no_rim() {
    let Some(mut gpu) = gpu() else { return };
    let (dark, bright) = ([40, 60, 30, 255], [200, 180, 220, 255]);
    let source = painted(64, 36, |x, y| {
        if (x > 20 && x < 40) != (y > 17) {
            bright
        } else {
            dark
        }
    });
    let drawn = gpu.render(&plan(64, 36, vec![scaled(source, 1.78)]));
    for pixel in drawn.pixels().chunks_exact(4) {
        for channel in 0..3 {
            assert!(
                (dark[channel]..=bright[channel]).contains(&pixel[channel]),
                "a rim: {pixel:?}"
            );
        }
    }
}

/// The picture is mixed as it is stored: a chequer's mean stays where it
/// was. Mixed in light it came out brighter.
#[test]
fn an_enlarged_picture_is_no_brighter() {
    let Some(mut gpu) = gpu() else { return };
    let source = painted(96, 54, |x, y| {
        let level = if (x + y) % 2 == 0 { 40 } else { 200 };
        [level, level, level, 255]
    });
    let drawn = gpu.render(&plan(96, 54, vec![scaled(source, 1.9)]));
    let mean = drawn
        .pixels()
        .chunks_exact(4)
        .map(|pixel| f64::from(pixel[1]))
        .sum::<f64>()
        / f64::from(96 * 54);
    assert!(
        (mean - 120.0).abs() <= 1.0,
        "the mean is {mean:.2}, not 120"
    );
}

/// A picture cut in two by the crop and drawn side by side is the picture
/// drawn whole: no line where the halves meet.
#[test]
fn two_cropped_halves_meet_without_a_seam() {
    let Some(mut gpu) = gpu() else { return };
    let source = painted(64, 36, |x, y| {
        [
            (40 + (x * 37 + y * 11) % 170) as u8,
            (x * 4) as u8,
            (y * 7) as u8,
            255,
        ]
    });
    let whole = gpu.render(&plan(128, 72, vec![layer(source.clone())]));
    // A half fits the frame by its height, as the whole does.
    let half = |left: f64, right: f64, offset_x: f64| {
        let mut half = layer(source.clone());
        half.crop = Crop::of([left, 0.0, right, 0.0]);
        half.transform = Transform {
            offset_x,
            ..Transform::default()
        };
        half
    };
    let halves = gpu.render(&plan(
        128,
        72,
        vec![half(0.0, 0.5, -0.25), half(0.5, 0.0, 0.25)],
    ));
    for y in 0..72 {
        for x in 0..128 {
            let (want, got) = (whole.pixel(x, y).unwrap(), halves.pixel(x, y).unwrap());
            for channel in 0..3 {
                assert!(
                    want[channel].abs_diff(got[channel]) <= 1,
                    "({x}, {y}): {want:?} whole, {got:?} in halves"
                );
            }
        }
    }
}

/// A white shape whose clear texels are black, drawn larger over white: no
/// dark line runs round it.
#[test]
fn a_see_through_picture_gets_no_dark_line() {
    let Some(mut gpu) = gpu() else { return };
    let shape = painted(48, 48, |x, y| {
        let far = (f64::from(x) - 23.5).hypot(f64::from(y) - 23.5);
        if far < 16.0 { [255; 4] } else { [0; 4] }
    });
    let ground = painted(48, 48, |_, _| [255; 4]);
    for blend in [Blend::Normal, Blend::Display] {
        let mut over = scaled(shape.clone(), 1.3);
        over.blend = blend;
        let drawn = gpu.render(&plan(48, 48, vec![layer(ground.clone()), over]));
        let darkest = drawn.pixels().iter().min().copied();
        assert!(darkest >= Some(254), "{blend:?}: {darkest:?}");
    }
}

/// Turned, mirrored, cropped, half faded and cut by a rounded box, the GPU
/// and the CPU reference draw the same enlarged picture.
#[test]
fn an_enlarged_picture_matches_the_cpu_reference() {
    let Some(mut gpu) = gpu() else { return };
    let source = painted(64, 48, |x, y| {
        [
            (x * 255 / 64) as u8,
            (y * 255 / 48) as u8,
            if (x / 5 + y / 5) % 2 == 0 { 40 } else { 190 },
            if x < 8 { (x * 32) as u8 } else { 255 },
        ]
    });
    let plainly = scaled(source, 1.7);
    let mut cropped = plainly.clone();
    cropped.crop = Crop::of([0.13, 0.07, 0.21, 0.11]);
    cropped.flip_h = true;
    let mut turned = plainly.clone();
    turned.transform.rotation = 17.0;
    turned.opacity = 0.6;
    let mut rounded = plainly.clone();
    rounded.masks = MaskStack {
        masks: vec![StackedMask::adding(ShapeMask {
            shape: MaskShape::Rectangle,
            width: 0.5,
            height: 0.5,
            roundness: 0.5,
            feather: 0.02,
            ..ShapeMask::default()
        })],
    };
    let mut wide = plainly.clone();
    wide.transform.stretch_y = 0.4;
    for (name, drawn) in [
        ("plain", plainly),
        ("cropped and mirrored", cropped),
        ("turned and faded", turned),
        ("a rounded box", rounded),
        ("wider and lower", wide),
    ] {
        let ground = painted(80, 60, |_, _| [90, 90, 90, 255]);
        let framed = plan(80, 60, vec![layer(ground), drawn]);
        let (cpu, card) = (CpuCompositor.render(&framed), gpu.render(&framed));
        let score = ssim(&cpu, &card);
        assert!(score >= 0.99, "{name}: ssim {score:.4}");
        let near = cpu
            .pixels()
            .iter()
            .zip(card.pixels())
            .filter(|(a, b)| a.abs_diff(**b) <= 3)
            .count() as f64
            / cpu.pixels().len() as f64;
        assert!(near >= 0.98, "{name}: {near:.3} of the picture agrees");
    }
}

/// Only a picture drawn larger is read by the cubic. At its size, by whole
/// pixels or a part of one, and smaller, the sampler reads it as ever; one
/// a tenth of a pixel larger, a box cut at a fraction of a pixel, is.
#[test]
fn only_an_enlarged_picture_is_read_by_the_cubic() {
    let blank = |width, height| Frame::transparent(width, height);
    let read = |drawn: PlannedLayer, width, height| {
        let source = drawn.source.clone().expect("a picture");
        drawn.geometry(&source, width, height).enlarged()
    };
    assert_eq!(read(layer(blank(1080, 1920)), 1080, 1920), (false, false));
    let mut moved = layer(blank(1080, 1920));
    moved.transform.offset_x = 0.123_456;
    assert_eq!(read(moved, 1080, 1920), (false, false));
    assert_eq!(
        read(scaled(blank(1080, 1920), 0.98), 1080, 1920),
        (false, false)
    );
    assert_eq!(read(layer(blank(1920, 1080)), 1080, 1920), (false, false));
    assert_eq!(
        read(scaled(blank(1918, 1080), 3.160_494), 1080, 1920),
        (true, true)
    );
    // A gaming clip's box on whole pixels, its crop rounded to six places.
    let mut whole = layer(blank(2120, 1192));
    whole.crop = Crop::of([0.279_245, 0.0, 0.211_321, 0.0]);
    assert_eq!(read(whole, 1080, 1920), (false, false));
    // The same box in a project from before: 1079.9 pixels drawn as 1080.
    let mut before = layer(blank(2120, 1192));
    before.crop = Crop::of([0.279_167, 0.0, 0.211_458, 0.0]);
    before.transform.stretch_y = 0.999_465;
    assert_eq!(read(before, 1080, 1920), (true, true));
    // Three times wider and half as high.
    let mut wide = scaled(blank(1080, 1920), 1.0);
    (wide.transform.stretch_x, wide.transform.stretch_y) = (3.0, 0.5);
    assert_eq!(read(wide, 1080, 1920), (true, false));
    // A wide video filling a vertical frame, with an effect: made smaller
    // for the effect, and larger only when it is placed.
    let filled = scaled(blank(1920, 1080), 3.160_494);
    let source = filled.source.clone().expect("a picture");
    let geometry = filled.geometry(&source, 1080, 1920);
    assert_eq!(geometry.enlarged_fitted(), (false, false));
    assert_eq!(geometry.prepared().enlarged(), (true, true));
    // The same picture blurred behind the frame has no detail to keep.
    let behind = filled
        .backdrop(&Backdrop::Blur { sigma: 12.0 }, 1080, 1920, |_| None)
        .expect("a picture to blur");
    assert_eq!(read(behind, 1080, 1920), (false, false));
}
