// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Animation layers (Clips Kitty, PATCHES.md section 15): the GPU's
//! display-gamma over against the CPU reference. Skips on a machine
//! without an adapter, as the upstream suite does.

use std::sync::Arc;

use concat_core::frame::{Frame, Signal};
use concat_core::timeline::Blend;

use super::*;
use crate::CpuCompositor;
use crate::metrics::ssim;
use crate::plan::detached_clip;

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

fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Frame {
    let mut frame = Frame::transparent(width, height);
    frame.fill(rgba);
    frame
}

/// A picture with something everywhere: two ramps and a dark bar.
fn gradient(width: u32, height: u32) -> Frame {
    let mut frame = Frame::transparent(width, height);
    for y in 0..height {
        for x in 0..width {
            let r = (x * 255 / width) as u8;
            let g = (y * 255 / height) as u8;
            let bar = x > width / 3 && x < width / 2 && y > height / 4;
            frame.set_pixel(x, y, [r, g, if bar { 20 } else { 200 }, 255]);
        }
    }
    frame
}

/// An animation's soft edge: a red-violet panel fading from clear on the
/// left to solid on the right, and a dark see-through band across it.
fn soft_edged(width: u32, height: u32) -> Frame {
    let mut frame = Frame::transparent(width, height);
    for y in 0..height {
        for x in 0..width {
            let alpha = (x * 255 / (width - 1)) as u8;
            let band = y > height / 3 && y < height / 2;
            let colour = if band { [10, 10, 10] } else { [230, 40, 160] };
            frame.set_pixel(x, y, [colour[0], colour[1], colour[2], alpha]);
        }
    }
    frame
}

fn layer(frame: Frame) -> PlannedLayer {
    PlannedLayer::picture(detached_clip(), Arc::new(frame))
}

fn display(frame: Frame) -> PlannedLayer {
    let mut over = layer(frame);
    over.blend = Blend::Display;
    over
}

fn plan(width: u32, height: u32, layers: Vec<PlannedLayer>) -> FramePlan {
    FramePlan {
        layers,
        ..FramePlan::empty(width, height)
    }
}

/// The design's example on both paths: a 60 % black panel over a picture
/// stored at 200 lands at 80, where Normal (in light) lands near 137.
#[test]
fn a_dark_see_through_panel_is_as_dark_as_the_browser_made_it() {
    let ground = || layer(solid(8, 8, [200, 200, 200, 255]));
    let panel = [0, 0, 0, 153];
    let mixed = plan(8, 8, vec![ground(), display(solid(8, 8, panel))]);
    let normal = plan(8, 8, vec![ground(), layer(solid(8, 8, panel))]);
    let cpu = CpuCompositor.render(&mixed).pixel(4, 4).expect("a pixel");
    assert!(cpu[0].abs_diff(80) <= 1, "cpu {cpu:?}");
    let cpu_normal = CpuCompositor.render(&normal).pixel(4, 4).expect("a pixel");
    assert!(
        cpu_normal[0].abs_diff(137) <= 1,
        "cpu normal {cpu_normal:?}"
    );
    let Some(mut gpu) = gpu() else { return };
    let drawn = gpu.render(&mixed).pixel(4, 4).expect("a pixel");
    assert!(drawn[0].abs_diff(80) <= 1, "gpu {drawn:?}");
    assert_eq!(drawn[3], 255);
    let drawn_normal = gpu.render(&normal).pixel(4, 4).expect("a pixel");
    assert!(
        drawn_normal[0].abs_diff(137) <= 1,
        "gpu normal {drawn_normal:?}"
    );
}

/// A soft-edged layer over a picture, placed smaller and half faded: the
/// GPU agrees with the CPU's line everywhere.
#[test]
fn a_soft_edged_layer_matches_the_cpu_reference() {
    let Some(mut gpu) = gpu() else { return };
    let mut soft = display(soft_edged(64, 48));
    let whole = plan(64, 48, vec![layer(gradient(64, 48)), soft.clone()]);
    soft.opacity = 0.7;
    soft.transform = concat_core::timeline::Transform {
        scale: 0.6,
        offset_x: 0.15,
        ..concat_core::timeline::Transform::default()
    };
    let placed = plan(64, 48, vec![layer(gradient(64, 48)), soft]);
    for (name, framed) in [("whole", whole), ("placed", placed)] {
        let expected = CpuCompositor.render(&framed);
        let actual = gpu.render(&framed);
        let score = ssim(&expected, &actual);
        eprintln!("display over {name}: ssim {score:.4}");
        assert!(score >= 0.99, "{name}: ssim {score:.4}");
        let worst = expected
            .pixels()
            .iter()
            .zip(actual.pixels())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        assert!(worst <= 3, "{name}: worst channel difference {worst}");
    }
}

/// On a see-through canvas the GPU keeps the coverage and mixes over the
/// ground's own colour, as the CPU does.
#[test]
fn a_see_through_canvas_mixes_over_the_grounds_own_colour() {
    let Some(mut gpu) = gpu() else { return };
    let mut ground = layer(solid(8, 8, [200, 200, 200, 255]));
    ground.opacity = 0.5;
    let see_through = FramePlan {
        canvas: [0, 0, 0, 0],
        layers: vec![ground, display(solid(8, 8, [0, 0, 0, 153]))],
        ..FramePlan::empty(8, 8)
    };
    let cpu = CpuCompositor
        .render(&see_through)
        .pixel(4, 4)
        .expect("a pixel");
    let drawn = gpu.render(&see_through).pixel(4, 4).expect("a pixel");
    for channel in 0..4 {
        assert!(
            cpu[channel].abs_diff(drawn[channel]) <= 2,
            "cpu {cpu:?} gpu {drawn:?}"
        );
    }
}

/// On an HDR timeline the blend is Normal on both paths.
#[test]
fn an_hdr_timeline_draws_it_as_normal() {
    let Some(mut gpu) = gpu() else { return };
    let ground = || layer(solid(8, 8, [200, 200, 200, 255]));
    let panel = [0, 0, 0, 153];
    let hdr = |over: PlannedLayer| FramePlan {
        output: Signal::Pq,
        ..plan(8, 8, vec![ground(), over])
    };
    let mixed = gpu.render(&hdr(display(solid(8, 8, panel))));
    let normal = gpu.render(&hdr(layer(solid(8, 8, panel))));
    assert_eq!(mixed.pixel(4, 4), normal.pixel(4, 4));
}
