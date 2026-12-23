// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah and Concat contributors

//! A text box keeps the keyboard when the press lands in its padding.
//!
//! The whole window, laid out and pressed as a person presses it, with no
//! screen: Slint's software renderer stands in for the desktop, so this
//! runs wherever the tests do.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use concat_doc::commands::Command;
use concat_doc::model::{ItemId, Title};
use concat_host::playback::{Playback, PlaybackEvents};
use concat_host::{AppDirs, projects};
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::private_unstable_api::re_exports::{TextInput, WindowInner};
use slint::{ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, PlatformError};

use crate::host::{Host, Shell};
use crate::studio::{Models, Studio};
use crate::ui::{App, Editor};
use crate::{doc_view, keymap};

const WIDTH: u32 = 1440;
const HEIGHT: u32 = 900;

/// The desktop's stand-in: the one window, drawn into memory.
struct Desk(Rc<MinimalSoftwareWindow>);

impl Platform for Desk {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

struct Silent;

impl PlaybackEvents for Silent {
    fn position(&self, _seconds: f64) {}
    fn error(&self, _message: String) {}
}

/// The services with everything they keep under `root`, nobody's own
/// settings among them.
fn host(root: PathBuf) -> Host {
    std::fs::create_dir_all(&root).expect("a folder for them");
    let dirs = AppDirs::under(&root);
    Host {
        titles: Arc::new(concat_host::Titles::new(&dirs)),
        cutouts: Arc::new(concat_host::Cutouts::new(&dirs.data)),
        stabilizers: Arc::new(concat_host::Stabilizers::new()),
        brushes: Arc::new(concat_host::Brushes::new(&dirs.data)),
        enhancers: Arc::new(concat_host::Enhancers::new(&dirs.data)),
        reversers: Arc::new(concat_host::Reversers::new()),
        dirs,
        playback: Playback::start(Arc::new(Silent)).expect("the audio thread starts"),
        monitor: concat_host::preview::Monitor::new(),
        exporter: concat_host::export::Exporter::new(),
        transcriber: Arc::new(concat_speech::Transcriber::new()),
        speech: Arc::new(concat_speech::Speech::new()),
        server: None,
        open_projects: concat_api::OpenProjects::default(),
    }
}

/// The text field holding the keyboard: its words, whether it takes more
/// than one line, its top left corner in the window, and its height.
fn typing_in(app: &App) -> Option<(String, bool, LogicalPosition, f32)> {
    let item = WindowInner::from_pub(app.window())
        .focus_item
        .borrow()
        .upgrade()?;
    let input = item.downcast::<TextInput>()?;
    let input = input.as_pin_ref();
    let corner = item.map_to_window(item.geometry().origin);
    Some((
        input.text().to_string(),
        !input.single_line(),
        LogicalPosition::new(corner.x, corner.y),
        item.geometry().size.height,
    ))
}

/// A press in the few pixels round a title's words is a press on its text
/// box: what is typed next is written, and never runs as a shortcut on the
/// timeline. W is Delete Right, which cuts the clip at the playhead.
#[test]
fn a_press_in_a_text_boxs_padding_keeps_the_typing_in_it() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    slint::platform::set_platform(Box::new(Desk(window.clone()))).expect("the one platform");
    let root = std::env::temp_dir().join(format!("concat-text-box-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a scratch folder");

    // A project with one title in it, four seconds long and selected, and
    // the playhead at its first second.
    let mut studio = Studio::new(host(root.join("app")));
    let place = root.to_string_lossy().into_owned();
    let info = projects::create(&place, "Titles", 1920, 1080, 30, 1, [0, 0, 0, 255])
        .expect("a project folder");
    studio.open_project(info).expect("it opens");
    let title: ItemId = studio
        .apply(Command::AddTextClip {
            start: doc_view::tick(0.0),
            len: Some(doc_view::len(4.0)),
            lane: None,
            above: true,
            offset_y: None,
            title: Some(Title {
                content: "Lower third".to_owned(),
                ..Title::default()
            }),
        })
        .and_then(|id| id.typed())
        .expect("a title");
    studio.selection = vec![title.to_string()];
    studio.playhead = 1.0;
    // The room the panels share, which the window tells it as it opens.
    studio.workspace = (WIDTH as f32, HEIGHT as f32 - 40.0);

    let app = App::new().expect("the window");
    let shell = Rc::new(Shell {
        app: app.as_weak(),
        studio: RefCell::new(studio),
        models: Models::new(),
    });
    let editor = app.global::<Editor>();
    editor.set_seats(ModelRc::from(shell.models.seats.clone()));
    editor.set_dividers(ModelRc::from(shell.models.dividers.clone()));
    editor.set_tracks(ModelRc::from(shell.models.tracks.clone()));
    editor.set_clips(ModelRc::from(shell.models.clips.clone()));
    // The key table's own way from a key no field wanted to the edit it
    // runs; `start` in lib.rs has the rest of it.
    let keys = shell.clone();
    editor.on_key_chord(move |text, shift, alt, control, meta, _| {
        let mut studio = keys.studio.borrow_mut();
        let action = keymap::chord(text.as_str(), shift, alt, control, meta)
            .and_then(|chord| keymap::resolve(&studio.prefs, &chord));
        if let Some(action) = action {
            studio.shortcut(action);
        }
        action.is_some()
    });
    let studio = &shell.studio;
    studio.borrow().publish(&app, &shell.models);
    app.show().expect("shows");

    let settle = || {
        let mut pixels = vec![PremultipliedRgbaColor::default(); (WIDTH * HEIGHT) as usize];
        for _ in 0..3 {
            slint::platform::update_timers_and_animations();
            window.request_redraw();
            window.draw_if_needed(|renderer| {
                renderer.render(&mut pixels[..], WIDTH as usize);
            });
        }
    };
    // A press as the window gets it: first the raw event, which takes the
    // keyboard from a field it misses, and then Slint's own.
    let press = |x: f32, y: f32| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        if super::press_misses_focused_input(app.window(), x, y) {
            app.invoke_blur();
        }
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        settle();
    };
    let key = |text: slint::SharedString| {
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        settle();
    };
    let length = || doc_view::len_s(studio.borrow().clip(&title.to_string()).expect("the title"));

    // The title double-clicked on the stage: its words take the keyboard.
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    settle();
    studio.borrow_mut().words_edit += 1;
    studio.borrow().publish(&app, &shell.models);
    settle();
    let (text, block, words, height) =
        typing_in(&app).expect("the title's words have the keyboard");
    assert!(block && text == "Lower third", "{text:?}");
    press(words.x + 12.0, words.y + 6.0);
    assert!(typing_in(&app).is_some(), "a press on the words types");
    key("w".into());
    assert_eq!(length(), 4.0, "typed in the box, W is a letter");
    let typed = typing_in(&app).expect("still typing").0;
    assert_eq!(typed.len(), "Lower third".len() + 1, "{typed:?}");

    // The same in the padding, which is six pixels here: three above the
    // field, and four below it.
    let mut wrong = Vec::new();
    for (place, y) in [("above", words.y - 3.0), ("below", words.y + height + 4.0)] {
        press(words.x + 12.0, y);
        let kept = typing_in(&app).is_some();
        key("w".into());
        let left = length();
        if !kept || left != 4.0 {
            wrong.push(format!(
                "{place}: typing kept {kept}, and after W the 4 s title is {left} s"
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    assert!(wrong.is_empty(), "a press in the box's padding, {wrong:?}");
}
