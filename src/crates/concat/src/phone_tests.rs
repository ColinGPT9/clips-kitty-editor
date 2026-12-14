// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Clips Kitty contributors

//! Clips Kitty's Phone preview (src/phone.rs), against `phone_fixture.json`:
//! a byte copy of the file Clips Kitty writes for the editor, its
//! `tests/fixtures/editor_platforms.json`, which its own tests build from
//! the app's tables. Read by these tests only, never at run time. A parser
//! that rounds, swaps or drops an edge fails the exact fractions below.

use std::path::{Path, PathBuf};

use crate::doc_view::Kind as ClipKind;
use serde_json::{Map, Value, json};

use crate::phone::{
    self, Area, Doc, Item, Phone, Zone, frame_lines, is_tall, mirror_path, resolve, under,
};

const FIXTURE: &str = include_str!("phone_fixture.json");
const CANVAS: (f64, f64) = (1080.0, 1920.0);

fn doc() -> Doc {
    Doc::parse(FIXTURE).expect("the fixture reads")
}

fn area(id: &str) -> Area {
    doc()
        .platforms
        .iter()
        .find(|platform| platform.id == id)
        .map(|platform| platform.area)
        .expect("the app is offered")
}

fn fixture_value() -> Value {
    serde_json::from_str(FIXTURE).expect("the fixture is JSON")
}

fn extra(pairs: &[(&str, &str)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), Value::String((*value).to_owned())))
        .collect()
}

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "concat-phone-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a scratch folder");
    root
}

fn source(relative: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(relative))
        .unwrap_or_else(|error| panic!("reading {relative}: {error}"))
        .replace("\r\n", "\n")
}

/// Check 1: The three apps, in the file's order, with their safe zones as exact
/// fractions of the frame.
#[test]
fn the_fixture_gives_three_apps_with_exact_areas() {
    let doc = doc();
    assert_eq!(doc.canvas, CANVAS);
    let ids: Vec<&str> = doc.platforms.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["tiktok", "reels", "shorts"]);
    let labels: Vec<&str> = doc.platforms.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["TikTok", "Instagram Reels", "YouTube Shorts"]);
    for (id, top, bottom, right) in [
        ("tiktok", 180.0, 420.0, 190.0),
        ("reels", 245.0, 400.0, 205.0),
        ("shorts", 250.0, 350.0, 190.0),
    ] {
        let area = area(id);
        assert_eq!(area.top, top / 1920.0, "{id} top");
        assert_eq!(1.0 - area.bottom, 1.0 - bottom / 1920.0, "{id} bottom");
        assert_eq!(1.0 - area.right, 1.0 - right / 1080.0, "{id} right");
        assert_eq!(area.left, 60.0 / 1080.0, "{id} left");
    }
    // Every shape of the file is drawn, each icon's label and the pill's
    // word as shapes of their own.
    let counts: Vec<usize> = doc.platforms.iter().map(|p| p.shapes.len()).collect();
    assert_eq!(counts, [14 + 4, 12 + 4, 17 + 5 + 1]);
    // The safe zones in the file's own pixels, as host.state reports them.
    let tiktok = &doc.platforms[0];
    assert_eq!(
        (
            tiktok.safe.top,
            tiktok.safe.bottom,
            tiktok.safe.left,
            tiktok.safe.right
        ),
        (180.0, 420.0, 60.0, 190.0)
    );
}

/// 1b. The look is the file's: the shades, the strength, the shadow.
#[test]
fn the_look_is_the_files() {
    let look = doc().look;
    assert_eq!(look.top_y, 0.0);
    assert_eq!(look.top_h, (300.0 / 1920.0) as f32);
    assert_eq!(look.bottom_y, (1450.0 / 1920.0) as f32);
    assert_eq!(look.bottom_h, (470.0 / 1920.0) as f32);
    assert_eq!(look.opacity, 0.92);
    assert_eq!(look.shadow_opacity, 0.55);
    assert_eq!(look.dim, 0.6);
    assert_eq!(look.icon_stroke, 2.0);
    assert_eq!(
        look.top_from,
        slint::Color::from_argb_f32(0.35, 0.0, 0.0, 0.0)
    );
    assert_eq!(
        look.bottom_to,
        slint::Color::from_argb_f32(0.45, 0.0, 0.0, 0.0)
    );
    assert_eq!(look.edge, slint::Color::from_rgb_u8(255, 255, 255));
}

/// 1c. Shapes come out in fractions of the frame: TikTok's "Following" is
/// centred on x 447 with its baseline at 162, bold.
#[test]
fn a_word_is_placed_by_its_baseline() {
    let doc = doc();
    let first = &doc.platforms[0].shapes[0];
    assert_eq!(first.kind, 1);
    assert_eq!(first.text.as_str(), "Following");
    assert!(first.centred);
    assert_eq!(first.weight, 700);
    assert_eq!(first.x, (447.0 / 1080.0) as f32);
    assert_eq!(first.y, ((162.0 - 0.8 * 38.0) / 1920.0) as f32);
    assert_eq!(first.size, (38.0 / 1920.0) as f32);
    // "For You" is dimmed.
    assert!(doc.platforms[0].shapes[1].dim);
    // The ringed avatar: a circle of radius 56 round (961, 875).
    let avatar = &doc.platforms[0].shapes[3];
    assert_eq!(avatar.kind, 2);
    assert_eq!(avatar.x, ((961.0 - 56.0) / 1080.0) as f32);
    assert_eq!(avatar.w, (112.0 / 1080.0) as f32);
    assert_eq!(avatar.border, (4.0 / 1080.0) as f32);
}

/// Check 2: A file that cannot be used is no data, never a failure; one app that
/// does not hold together is dropped and the rest kept; what this build
/// does not know is skipped or ignored.
#[test]
fn a_bad_file_is_no_data_and_a_bad_part_is_dropped() {
    let empty = scratch("missing");
    assert!(Doc::load(&empty).is_none());
    assert!(Phone::load(&empty).doc.is_none());

    let malformed = scratch("malformed");
    std::fs::write(malformed.join(phone::FILE), "{ not json").expect("written");
    assert!(Doc::load(&malformed).is_none());

    let mut later = fixture_value();
    later["version"] = json!(2);
    assert!(Doc::parse(&later.to_string()).is_err());
    let mut other = fixture_value();
    other["format"] = json!("something-else");
    assert!(Doc::parse(&other.to_string()).is_err());
    let mut flat = fixture_value();
    flat["canvas"] = json!([1080]);
    assert!(Doc::parse(&flat.to_string()).is_err());

    let mut squashed = fixture_value();
    squashed["platforms"]["reels"]["safe"]["bottom"] = json!(1700);
    let kept = Doc::parse(&squashed.to_string()).expect("the others still read");
    let ids: Vec<&str> = kept.platforms.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["tiktok", "shorts"]);

    let mut odd = fixture_value();
    odd["platforms"]["tiktok"]["shapes"]
        .as_array_mut()
        .expect("shapes")
        .insert(0, json!({ "k": "hologram", "x": 1, "y": 2 }));
    odd["platforms"]["tiktok"]["shapes"]
        .as_array_mut()
        .expect("shapes")
        .push(json!({ "k": "icon", "icon": "not-an-icon", "x": 1, "y": 2, "s": 3 }));
    odd["somethingNew"] = json!({ "a": 1 });
    odd["platforms"]["tiktok"]["badge"] = json!("new");
    let read = Doc::parse(&odd.to_string()).expect("unknown parts are skipped");
    assert_eq!(read.platforms[0].shapes.len(), 14 + 4);

    let mut none = fixture_value();
    none["order"] = json!([]);
    assert!(Doc::parse(&none.to_string()).is_err());

    // In place, the file reads through the window's own door.
    let placed = scratch("placed");
    std::fs::write(placed.join(phone::FILE), FIXTURE).expect("written");
    let mut held = Phone::load(&placed);
    assert_eq!(held.offered(), ["tiktok", "reels", "shorts"]);
    let mut residual = concat_doc::model::ids::Residual::default();
    concat_doc::kitty::set(&mut residual, phone::HINT, Some(&json!("reels")));
    held.reload(&placed, &residual);
    assert_eq!(held.hint.as_deref(), Some("reels"));
    for dir in [empty, malformed, placed] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Check 3: A mirrored icon: twice is the original, x becomes 24 - x, and a
/// circle is two arcs.
#[test]
fn a_mirrored_path_mirrors_and_a_circle_is_two_arcs() {
    let share = "M10 9V5l-7 7 7 7v-4.1c5 0 8.5 1.6 11 5.1-1-5-4-10-11-11z";
    let once = mirror_path(share, 24.0).expect("it reads");
    assert!(once.starts_with("M 14 9 "), "{once}");
    let twice = mirror_path(&once, 24.0).expect("it reads back");
    let numbers = |text: &str| -> Vec<f64> {
        mirror_path(text, 0.0)
            .expect("it reads")
            .split(' ')
            .filter_map(|token| token.parse::<f64>().ok())
            .collect()
    };
    let (a, b) = (numbers(share), numbers(&twice));
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert!((x - y).abs() < 1e-9, "{x} against {y}");
    }
    // An arc turns the other way, its end mirrored; flags may run together.
    assert_eq!(
        mirror_path("M2 2a1 1 0 01 4 0", 24.0).as_deref(),
        Some("M 22 2 a 1 1 0 0 0 -4 0")
    );
    assert!(mirror_path("2 2", 24.0).is_none());
    assert!(mirror_path("M2 2 X 4", 24.0).is_none());

    assert_eq!(
        phone::circle_path(12.0, 13.0, 3.0),
        "M 9 13 a 3 3 0 1 0 6 0 a 3 3 0 1 0 -6 0 Z"
    );
    let doc = doc();
    let camera = doc.platforms[1]
        .shapes
        .iter()
        .find(|shape| shape.kind == 0 && shape.commands.contains("a 3 3 0 1 0 6 0"))
        .expect("the camera's lens");
    assert!(camera.stroke);
    let share_icon = doc.platforms[0]
        .shapes
        .iter()
        .filter(|shape| shape.kind == 0)
        .nth(4)
        .expect("TikTok's share");
    assert!(
        share_icon.commands.starts_with("M 14 9 "),
        "{}",
        share_icon.commands
    );
}

/// Check 4: Only a 9:16 output.
#[test]
fn only_a_tall_frame_is_tall() {
    assert!(is_tall((1080, 1920)));
    assert!(is_tall((720, 1280)));
    assert!(!is_tall((1080, 1350)));
    assert!(!is_tall((1080, 1080)));
    assert!(!is_tall((1920, 1080)));
    assert!(!is_tall((1080, 0)));
}

/// Check 5: His pick wins; until he has picked, the project's hint; nothing on a
/// frame that is not 9:16 or without data.
#[test]
fn the_shown_app_is_resolved() {
    let offered: Vec<String> = ["tiktok", "reels", "shorts"].map(str::to_owned).to_vec();
    assert_eq!(resolve(&offered, true, None, Some("reels")), Some(1));
    assert_eq!(resolve(&offered, true, Some("off"), Some("reels")), None);
    assert_eq!(
        resolve(&offered, true, Some("shorts"), Some("reels")),
        Some(2)
    );
    assert_eq!(resolve(&offered, false, Some("shorts"), None), None);
    assert_eq!(resolve(&offered, true, None, Some("vine")), None);
    assert_eq!(resolve(&offered, true, None, None), None);
    let fewer: Vec<String> = ["tiktok", "shorts"].map(str::to_owned).to_vec();
    assert_eq!(resolve(&fewer, true, Some("reels"), None), None);
    assert_eq!(resolve(&[], true, Some("tiktok"), None), None);

    // Through the window's state: a pick on a wide frame changes nothing
    // that is kept, and the same pick shows again on a tall one.
    let phone = Phone {
        doc: Some(doc()),
        hint: Some("reels".to_owned()),
    };
    assert!(phone.shown(Some("shorts"), (1920, 1080)).is_none());
    assert_eq!(
        phone
            .shown(Some("shorts"), (1080, 1920))
            .map(|p| p.id.as_str()),
        Some("shorts")
    );
    assert_eq!(
        phone.shown(None, (1080, 1920)).map(|p| p.id.as_str()),
        Some("reels")
    );
}

/// Check 6: What is under TikTok's interface.
#[test]
fn what_runs_under_the_app_is_named() {
    let tiktok = area("tiktok");
    let y = |px: f64| px / 1920.0;
    let x = |px: f64| px / 1080.0;
    // A caption block ending at 1480 is clear of the bottom (1500); at 1505
    // it is under it.
    assert!(
        under(
            Item::Caption,
            [0.1, y(1400.0), 0.8, y(1480.0)],
            tiktok,
            CANVAS
        )
        .is_empty()
    );
    assert_eq!(
        under(
            Item::Caption,
            [0.1, y(1400.0), 0.8, y(1505.0)],
            tiktok,
            CANVAS
        ),
        [Zone::Caption]
    );
    // A title reaching 5 px into the buttons' column, and one stopping 5 px
    // short of it.
    assert_eq!(
        under(
            Item::Title,
            [0.3, y(600.0), 1.0 - x(185.0), y(800.0)],
            tiktok,
            CANVAS
        ),
        [Zone::Buttons]
    );
    assert!(
        under(
            Item::Title,
            [0.3, y(600.0), 1.0 - x(195.0), y(800.0)],
            tiktok,
            CANVAS
        )
        .is_empty()
    );
    // A full-width webcam across the top runs off the edges on purpose.
    assert!(under(Item::Webcam, [0.0, 0.0, 1.0, y(700.0)], tiktok, CANVAS).is_empty());
    // The same box as a caption gets no such pass.
    assert_eq!(
        under(Item::Caption, [0.0, 0.0, 1.0, y(700.0)], tiktok, CANVAS),
        [Zone::TopBar, Zone::Buttons]
    );
    // A floating webcam in the buttons' column.
    assert_eq!(
        under(
            Item::Webcam2,
            [x(900.0), y(300.0), x(1060.0), y(500.0)],
            tiktok,
            CANVAS
        ),
        [Zone::Buttons]
    );
    // Off the frame altogether: nothing.
    assert!(under(Item::Title, [1.2, 0.2, 1.4, 0.4], tiktok, CANVAS).is_empty());

    // The gameplay and a background are never warned about, whatever their
    // size; a caption is a title linked to the captions' look.
    assert_eq!(
        Item::from_parts(ClipKind::Video, &extra(&[(phone::ROLE, "game")])),
        None
    );
    assert_eq!(
        Item::from_parts(ClipKind::Video, &extra(&[(phone::ROLE, "cam_fill")])),
        None
    );
    assert_eq!(Item::from_parts(ClipKind::Video, &extra(&[])), None);
    assert_eq!(Item::from_parts(ClipKind::Image, &extra(&[])), None);
    assert_eq!(Item::from_parts(ClipKind::Shape, &extra(&[])), None);
    assert_eq!(
        Item::from_parts(ClipKind::Video, &extra(&[(phone::ROLE, "cam")])),
        Some(Item::Webcam)
    );
    assert_eq!(
        Item::from_parts(ClipKind::Video, &extra(&[(phone::ROLE, "cam2")])),
        Some(Item::Webcam2)
    );
    assert_eq!(
        Item::from_parts(ClipKind::Video, &extra(&[(phone::ROLE, "ui")])),
        Some(Item::GameUi)
    );
    assert_eq!(
        Item::from_parts(ClipKind::Text, &extra(&[("kittyLookLink", "captions")])),
        Some(Item::Caption)
    );
    assert_eq!(
        Item::from_parts(ClipKind::Text, &extra(&[])),
        Some(Item::Title)
    );

    // A turned caption is measured by its upright bounds.
    let turned = |rotation: f64| {
        let footprint = crate::studio::Footprint {
            cx: 0.5,
            cy: 0.5,
            w: 0.5,
            h: 0.3,
            rotation,
        };
        let (hw, hh) = footprint.half_bounds((1080, 1920));
        under(
            Item::Caption,
            [0.5 - hw, 0.5 - hh, 0.5 + hw, 0.5 + hh],
            tiktok,
            CANVAS,
        )
    };
    assert!(turned(0.0).is_empty());
    assert_eq!(turned(30.0), [Zone::Buttons]);

    // In English.
    assert_eq!(
        phone::under_text(&[Zone::Buttons], "TikTok"),
        "Under TikTok's buttons"
    );
    assert_eq!(
        phone::under_text(&[Zone::TopBar, Zone::Caption], "TikTok"),
        "Under TikTok's top bar. Under TikTok's caption and username area"
    );
    assert_eq!(
        phone::under_text(&[Zone::Buttons, Zone::TopBar], "Instagram Reels"),
        "Under Instagram Reels' buttons. Under Instagram Reels' top bar"
    );
}

/// The picker's rows, state and tooltip.
#[test]
fn the_picker_says_what_and_why() {
    let none = Phone::default();
    let greyed = phone::picker(&none, Some("tiktok"), (1080, 1920), &[]);
    assert!(!greyed.allowed);
    assert_eq!(greyed.index, 0);
    assert_eq!(greyed.options.len(), 1);
    assert!(greyed.tip.contains("Clips Kitty app"), "{}", greyed.tip);

    let phone = Phone {
        doc: Some(doc()),
        hint: None,
    };
    let wide = phone::picker(&phone, Some("tiktok"), (1920, 1080), &[]);
    assert!(!wide.allowed);
    assert_eq!(wide.index, 0);
    assert_eq!(wide.options.len(), 4);
    assert!(wide.tip.ends_with("This one is 16:9."), "{}", wide.tip);
    let odd = phone::picker(&phone, Some("tiktok"), (1000, 1000), &[]);
    assert!(odd.tip.ends_with("This one is 1000 × 1000."), "{}", odd.tip);

    let clear = phone::picker(&phone, Some("tiktok"), (1080, 1920), &[]);
    assert!(clear.allowed);
    assert_eq!(clear.index, 1);
    assert!(!clear.warn);
    assert!(clear.tip.ends_with("Never exported."), "{}", clear.tip);
    let options: Vec<&str> = clear.options.iter().map(|o| o.as_str()).collect();
    assert_eq!(
        options,
        [
            "Phone preview off",
            "TikTok",
            "Instagram Reels",
            "YouTube Shorts"
        ]
    );

    let warned = phone::picker(
        &phone,
        Some("tiktok"),
        (1080, 1920),
        &[Item::Caption, Item::Webcam, Item::Caption],
    );
    assert!(warned.warn);
    assert!(
        warned
            .tip
            .ends_with("Under TikTok's interface: Caption, Webcam"),
        "{}",
        warned.tip
    );
    let off = phone::picker(&phone, Some("off"), (1080, 1920), &[]);
    assert_eq!(off.index, 0);
    assert!(off.allowed);
}

/// Check 7: With an app shown its safe zone joins the frame's own snap lines;
/// without one the lines are the frame's alone.
#[test]
fn the_safe_zone_joins_the_snap_lines() {
    let (xs, ys) = frame_lines(None);
    assert_eq!(xs, [0.0, 0.5, 1.0]);
    assert_eq!(ys, [0.0, 0.5, 1.0]);
    let (xs, ys) = frame_lines(Some(area("tiktok")));
    assert_eq!(xs, [0.0, 0.5, 1.0, 60.0 / 1080.0, 1.0 - 190.0 / 1080.0]);
    assert_eq!(ys, [0.0, 0.5, 1.0, 180.0 / 1920.0, 1.0 - 420.0 / 1920.0]);
    // Both stage drags take their lines from here.
    let stage = source("src/studio/stage.rs");
    assert_eq!(
        stage
            .matches("let (mut xs, mut ys) = self.frame_lines();")
            .count(),
        2
    );
    assert!(!stage.contains("let mut xs = vec![0.0, 0.5, 1.0];"));
}

/// 7b. A pick is the editor's setting and nothing else: the document, its
/// undo and the project's folder are not touched.
#[test]
fn a_pick_touches_only_the_settings() {
    let stage = source("src/studio/stage.rs");
    let start = stage.find("pub fn phone_picked").expect("the pick");
    let body = &stage[start..];
    let body = &body[..body.find("\n    }\n").expect("its end")];
    assert!(body.contains("self.prefs.save("));
    for forbidden in ["apply(", "session", "dirty", "Command::", "request_preview"] {
        assert!(!body.contains(forbidden), "the pick calls {forbidden}");
    }
    for name in [
        "phone_under",
        "phone_unders",
        "phone_state",
        "publish_phone",
        "phone_platform",
    ] {
        let start = stage.find(&format!("fn {name}(")).expect("the helper");
        let rest = &stage[start..];
        let body = &rest[..rest.find("\n    }\n").expect("its end")];
        assert!(!body.contains("apply("), "{name} edits");
        assert!(
            !body.contains("&mut self"),
            "{name} takes the studio mutably"
        );
    }
}

/// Check 9: The drawing takes no input and sits inside the stage, under the
/// overlay's grips; the picker is in the tray.
#[test]
fn the_drawing_takes_no_press() {
    let layer = source("ui/workspace/phone-layer.slint");
    for component in [
        "export component PhoneLayer",
        "export component UnderOutline",
    ] {
        let start = layer.find(component).expect("the component");
        let rest = &layer[start + component.len()..];
        let body = &rest[..rest.find("\nexport component").unwrap_or(rest.len())];
        for taker in ["TouchArea", "FocusScope", "Flickable", "TextInput"] {
            assert!(!body.contains(taker), "{component} has a {taker}");
        }
    }
    let pane = source("ui/workspace/preview-pane.slint");
    let stage = pane.find("stage := Rectangle {").expect("the stage");
    let layer = pane.find("PhoneLayer {").expect("the layer");
    let overlay = pane.find("overlay := StageOverlay {").expect("the overlay");
    assert!(stage < layer && layer < overlay);
    // The rings: after the snap lines and before the grips.
    let guides = pane
        .find("for guide in root.guides: Guide {")
        .expect("the guides");
    let rings = pane.find("UnderOutline {").expect("the rings");
    let grips = pane
        .find("if entry.selected && !root.picking: StageItem {")
        .expect("the grips");
    assert!(guides < rings && rings < grips);
    let picker = pane.find("PhonePicker {").expect("the picker");
    let ratio = pane.rfind("RatioPicker {").expect("the ratio picker");
    assert!(picker < ratio);
}

/// Check 10: Nothing that draws a frame - the engine, the export, the saved
/// frame, the thumbnails - knows the Phone preview: it is the window's.
#[test]
fn nothing_outside_the_window_knows_the_phone_layer() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates folder");
    let marks = [
        "PhoneShapeData",
        "PhoneLookData",
        "clips-kitty-platforms",
        "kittyPhonePreview",
        "crate::phone",
    ];
    let mut stack = vec![crates.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("listed").flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "target" && !(dir == crates && name == "concat") {
                    stack.push(path);
                }
            } else if name.ends_with(".rs") || name.ends_with(".slint") {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                // The project crates only carry the old 3.0 document key
                // through a save untouched; they never draw with it.
                let carrier = path.components().any(|c| {
                    let part = c.as_os_str();
                    part == "concat-doc" || part == "concat-import"
                });
                for mark in marks {
                    if carrier && mark == "kittyPhonePreview" {
                        continue;
                    }
                    assert!(!text.contains(mark), "{} has {mark}", path.display());
                }
            }
        }
    }
    for file in ["src/panes/export.rs", "src/host.rs"] {
        let text = source(file);
        for mark in [
            "phone::",
            "PhoneShapeData",
            "phone_shapes",
            "phone_preview",
            "PhoneLayer",
        ] {
            assert!(!text.contains(mark), "{file} has {mark}");
        }
    }
    let lib = source("src/lib.rs");
    let start = lib.find("on_save_frame").expect("the saved frame");
    let rest = &lib[start..];
    let handler = &rest[..rest.find("\n    }));").unwrap_or(rest.len())];
    assert!(
        !handler.contains("phone"),
        "the saved frame knows the Phone preview"
    );
}
