# Clips Kitty Editor: what this build changes

Clips Kitty Editor is a modified build of [Concat](https://github.com/jub0t/Concat)
(AGPL-3.0-or-later), made to run as the Editor page inside the
[Clips Kitty](https://github.com/ColinGPT9/clips-studio) desktop app on Windows.
It is not Concat and is not offered as Concat: Concat's
[TRADEMARK.md](TRADEMARK.md) asks a modified build to carry another name, so
this one does. Concat's name is kept where it is a fact: the credit in
Settings > About, the licence and notice files, this file, and the source.

- Source of this build: https://github.com/ColinGPT9/clips-kitty-editor (branch `kitty/concat-port`; its embed base is `kitty/port-base`)
- Built from: https://github.com/jub0t/Concat (release `v0.2.14`, ef21b152, merged in on 2026-12-10; see "Updating from Concat")
- Licence: AGPL-3.0-or-later, unchanged. [LICENSE](LICENSE) and
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) ship with every build, with this file.

Everything below is on top of upstream. Without `--embed`, the editor behaves
as upstream's does, apart from the name, the icon, the colours, the data
folder and the removed update page.

## 1. The name, in as few places as possible

**On v0.2.14:** Carried to v0.2.14 unchanged (on the embed base). v0.2.14 added no new Concat line a person sees in this build.

The brand is kept in three places so that merging upstream stays cheap:

| Place | Holds |
|---|---|
| `src/crates/concat-host/src/brand.rs` | the name, the program's file name, the data folder id, the credit, the two source links, the default accent, and two switches (no update page, no adoption of a Concat folder) |
| `src/crates/concat/ui/brand.slint` | the same name and credit as Slint literals: the window's title and the About page's credit |
| `src/crates/concat/ui/theme/dark.slint`, `light.slint` | the colours (section 3) |

What reads them:

- **Every sentence a person sees.** The 26 locale files are left exactly as
  upstream writes them. `i18n::t` (the one function every string of the
  interface comes through, Rust's and Slint's alike) replaces the word
  "Concat" with "Clips Kitty Editor" in the sentence it returns. So "Restart
  Concat?" reads "Restart Clips Kitty Editor?" in every language, and a merge
  never touches a locale.
- **The window's title** (`ui/app.slint`), the start-up failure dialog and its
  title (`platform.rs`), Settings > About's name and system report
  (`sysinfo.rs`; its Engine row says only the FFmpeg build, not the internal
  `concat-engine` crate name), the build line in the log (`machine.rs`).
- **Messages made in Rust** that reach a notice: "a ... project already exists",
  "is not a ... project", "open in another ...", "saved by a newer ...", the
  microphone format message, the reason Windows is given for staying awake
  (`projects.rs`, `lock.rs`, `session.rs`, `record.rs`, `awake.rs`).
- **The default folder for new projects**: `Desktop\Clips Kitty Editor`
  (`panes/start.rs`).
- **The program**: `clips-kitty-editor.exe` (`[[bin]]` in
  `src/crates/concat/Cargo.toml`; the crate and the library keep the name
  `concat`). `--version` prints `clips-kitty-editor <version>`. Its Windows
  file properties say "Clips Kitty Editor" and credit Concat in the copyright
  line (`build.rs`).
- **The icon**: Clips Kitty's own (`assets/icons/clips-kitty-editor.ico`, and a
  256 px PNG of it for the window), in place of the Concat logo, which is not
  used anywhere in this build. The upstream logo files stay in `assets/` only
  because removing them would make every merge conflict; nothing compiles them in.

## 2. Its own data folder

**On v0.2.14:** Carried to v0.2.14 unchanged.

`com.clipskitty.editor` in place of `app.concat.editor` (`dirs.rs` reads
`brand::IDENTIFIER`): settings in `%APPDATA%\com.clipskitty.editor`, models,
caches and logs in `%LOCALAPPDATA%\com.clipskitty.editor`. Nothing is shared
with a Concat on the same PC: not the settings, not the crash flag, not the
models. The one-time adoption of a folder left by an unreleased upstream build
(`org.standalones.concat`) is switched off, so nothing of a Concat is ever
moved or read.

Environment variable names are kept as upstream's (`CONCAT_EMBED_TOKEN`,
`CONCAT_MCP_ROOTS`, `CONCAT_GPU`, ...). No person sees them, and renaming them
would touch dozens of files on every merge.

## 3. Colours

**On v0.2.14:** Carried to v0.2.14 unchanged.

Clips Kitty's theme, from its `theme.css`: base `#0a1628`, surface `#13243d`,
raised `#1c3354`, ink `#f1f5f9`, muted `#94a3b8`, accent `#38bdf8`.

- `dark.slint`: the surfaces (panel, raised, well, field and its two states,
  the launch ladder, lanes, ruler, page) are that navy ladder, each step kept
  where upstream's grey one was; the ink and the muted ink are Clips Kitty's.
  The playhead stays upstream's lime: Settings > Appearance names that swatch
  "Lime", and a blue playhead was labelled "Lime" in the first build.
- The "Sky" accent row is Clips Kitty's blue in both palettes (`#38bdf8` on
  dark; `#0369a1` on light, where the bright blue cannot be read as ink), and
  it is the default accent (`prefs.rs` asks `brand::DEFAULT_ACCENT`). The other
  five accents, the light palette's surfaces, and every layout are upstream's.

## 4. Credit

**On v0.2.14:** Carried to v0.2.14 unchanged.

Settings > About shows the name and version, then "Based on Concat",
"AGPL-3.0-or-later" (on screen, and in the section's hint), and two links:
Concat's repository and this build's own source (`ui/dialogs/settings.slint`,
reading `brand.slint`).

## 5. No calls to the upstream project's servers on the editor's behalf

**On v0.2.14:** Carried to v0.2.14. The launch screen still leaves out upstream's Discord line (`start.slint`, which v0.2.14 put back on its list).

Searched for: every `http://` and `https://` literal in the Rust sources, and
every caller of the network module.

| Found | What it did | In this build |
|---|---|---|
| `concat-host/src/updates.rs` (`api.github.com/repos/jub0t/Concat/releases`), reached only from Settings > Version | lists Concat's releases, downloads and installs one | **Off.** The Version page is not in Settings (it would install Concat over this editor), and `check_updates` returns at once (`brand::UPDATES` is false). The code stays for merges. |
| Launch screen links: guides, "report a problem", Discord, "what's new", release notes (`panes/start.rs`) | open a web page when clicked | "Report a problem" opens Clips Kitty's own issues (`brand::REPORT_URL`, github.com/ColinGPT9/clips-studio/issues): this build's repository has its issues switched off, so a link there would not open. GitHub, "what's new" and release notes open this build's own repository (its front page, this file). The Discord card is gone from the launch screen: it is left off both card lists in `ui/start.slint` (`Learn.desk`, `Learn.phone`), because Clips Kitty has no Discord of its own and the card used to open the switched-off issues page; `link("discord")` is None. The card's definition stays, so its locale line stays in use and the locales stay upstream's. Since v0.2.13 the launch screen also has a "Concat Hub" card (concatapp.com: its library, forum and news); it is hidden in this build (`Brand.show-hub` in `ui/brand.slint`, read by both places `ui/start.slint` draws it), since that site is the upstream project's. The two guide links still open Concat's guides, which describe the editor's features. Embedded, the launch screen is not shown at all. |
| Model downloads (`concat-host/src/models.rs`): `github.com/jub0t/Concat/releases/download/models-v1/...`, `huggingface.co`, `hf-mirror.com`, and the model authors' own release pages | fetch a speech, cut-out, enhance or voice model when a person presses Download for that feature | **Kept, except the voice model** (section 10: no Chatterbox in this build). They are downloads a person starts, of files this editor needs to do what was asked. Settings names the first source without claiming it and without naming another product: "Project mirror (GitHub)", with github.com as its detail (it is the upstream project's GitHub release). The sound library's offline line says "Could not reach the sound library". Both are this build's own lines (`brand::OVERRIDES`, read first by `i18n::t`), in English for every language, so the locales stay upstream's. |
| Sound library (`raw.githubusercontent.com/concatapp/assets`, and that repository's releases) | fetches the list of free sounds when a person opens the Audio page's shelf and presses Load; a sound when one is picked | **Kept, unchanged**, for the same reason. |
| Telemetry, analytics, crash upload, a "what's new" fetch, an update check at start | | **None found.** Nothing is sent anywhere without a press; the crash handler writes a local log only. |

## 6. `--embed`: the editor inside another program's window (Windows)

**On v0.2.14:** Carried to v0.2.14 (embed base `kitty/port-base`). The phone shell is gone upstream, so its branches in `platform.rs`, `publish.rs`, `app.slint`, `export.slint` and `settings.slint` went with it; the embed branches stay. `host.state` reports `hostApi` 3 with features `languages`, `live`, `animations`, `save` (no `outside` until section 17 is ported). `host.input` is unchanged code on Slint 1.19.1.

```
clips-kitty-editor.exe --embed <HWND, decimal or 0x hex>
        [--bounds x,y,w,h] [--api 127.0.0.1:PORT] [--project DIR]
        [--export-dir DIR] [--export-name NAME] [--export-note TEXT] [--hidden]
```

The window is created as a borderless child of the host's window: no title
bar, no taskbar entry; it moves, hides and closes with the host. The host
steers it over the editor's own JSON-RPC server (loopback, token) with
`host.*` methods answered beside the API's. Code: `src/crates/concat/src/embed.rs`,
with small hooks in `launch.rs`, `main.rs`, `lib.rs`, `platform.rs`,
`panes/settings.rs`, `panes/export.rs`, `studio/publish.rs`, `studio/edit.rs`,
`studio/keyframes.rs`, `gpu.rs`, `ui/app.slint`, `ui/dialogs/export.slint`,
`ui/dialogs/settings.slint`, and `HostMethods` in `concat-server`.

### Start

- The token comes in `CONCAT_EMBED_TOKEN` and is **required** (20 characters
  or more, as the server's own rule asks). Without it, with a weak one, with
  an `--api` address that is not loopback, or with options that do not parse,
  the editor writes one line to standard error and exits with code 2. It never
  shows a dialog for this, never mints a token, never prints one.
- **No `automation.json`** is written while embedded: the address and token
  stay between the host and the editor, so no other program on the PC finds
  the embedded editor's API. The one exception is a second server the
  person turns on in Clips Kitty's Settings for their own AI apps (section
  17); the host's own server is never listed.
- `--hidden`: the window is created outside the host's visible area and hidden
  before its first frame; it shows when the host calls `host.set_visible`.
  Without `--hidden` it is created at `--bounds`, at that size.
- The child has no sizing frame (`WS_THICKFRAME`): it is created not
  resizable, and the style bit is cleared again after anything that rewrites
  the window's style.
- **The start-up crash flag is not used while embedded.** Upstream marks each
  start and, if the process dies in its first 15 seconds, draws the next start
  in software. A host starts and stops the editor at will, so embedded the mark
  is not left, `softwareAfterCrash` is neither written nor obeyed, and
  Settings' "Draw on the GPU" switch is not shown or obeyed. A kill at any
  moment cannot put the next start in software. What the editor draws on is
  reported instead (`host.state`, `host.info`), for the host to say.

### Host methods

| Method | Does |
|---|---|
| `host.set_bounds {x, y, width, height}` | where the editor sits, in physical pixels of the host window's client area |
| `host.set_visible {visible}` | shown or hidden; hiding gives the keyboard back |
| `host.focus`, `host.blur` | the keyboard to the editor, or back to the host's window |
| `host.close` | the editor's own close: the project is saved, then the process leaves |
| `host.info` | the window, its parent, its place, its style bits, `software`, `focused` |
| `host.state` | what the host polls (below) |
| `host.open_project {path, exportDir, exportName, destination}` | another project, opened as File > Open does: the open project is saved and closed first. Answers `{}` once it is on screen. Refused with a sentence starting `busy:` while an export runs. A folder that is not a project, or that another process holds, is refused before the open project is touched, so it stays open; if the new project fails later than that, the one that was open is opened again |
| `host.languages {project, kind, ...}` | the host's answers to the Other languages page's asks (section 12). Refused with `not the open project`, `unknown kind` or `bad message: <field>` |
| `host.live_read {path, what}`, `host.live_apply {path, rev, job, command}` | Clips Kitty's live edits on the project on screen, one undo step each (section 16) |
| `host.input {events}` | **tests only**: clicks, drags, the wheel, keys and typing fed straight into the editor's scene (below). There only when the process started with `CLIPS_KITTY_TEST_INPUT=1`; otherwise answered word for word as an unknown method |

#### `host.input`, for tests

Why: tests drove the editor with the real mouse and keyboard
(`SetCursorPos`, `mouse_event`, `keybd_event`), which took the pointer from
the person using the PC. This method lets a test click and type with no real
input at all: the pointer never moves, nothing is pressed on the keyboard,
and the window need not be in front or have the focus.

- **Gate.** The environment variable `CLIPS_KITTY_TEST_INPUT=1` (exactly `1`)
  in the editor process, read once at start (`embed::test_input::on`, latched
  in `embed::set`; a warning line in the log says it is on). Without it,
  `host.input` gets the same error as any unknown `host.*` method. The embed
  token is required as for every `host.*` method. Clips Kitty never sets the
  variable; only the test launcher does.
- **Params.** `{events: [{kind, x, y, button, dx, dy, key, text}]}`, at most
  256 events, at most 1000 characters per `text`, and at most 4096 scene
  events once text and chords are expanded. Everything is checked before
  anything is sent; one bad event refuses the whole call.
  - `move {x, y}`, `down {x, y, button}`, `up {x, y, button}`: `x`, `y` in
    physical pixels of the editor's area, divided by the window's scale
    factor into Slint's logical pixels. `button`: `left` (default), `right`,
    `middle`.
  - `wheel {x, y, dx, dy}`: a scroll at that point, `dx`/`dy` in physical
    pixels (one of them not 0).
  - `key_down {key}`, `key_up {key}`: a named key (`Enter`, `Escape`, `Tab`,
    `Backspace`, `Delete`, `Space`, `Up`/`Down`/`Left`/`Right`, `Home`, `End`,
    `PageUp`, `PageDown`, `Insert`, `Menu`, `F1`-`F24`, `Ctrl`, `Shift`,
    `Alt`, `Meta`), one character, or a chord such as `Ctrl+Shift+S`. A
    chord's `key_down` presses the modifiers in order and then the key; its
    `key_up` releases them in reverse. Slint keeps the modifier state itself
    from these presses, so chords need no OS keyboard state.
  - `text {text}`: a key press and release per character (`\n` is Enter,
    `\t` is Tab; other control characters are refused).
- **How.** On the event loop's thread, each event becomes
  `slint::Window::dispatch_event` (`PointerMoved`, `PointerPressed`,
  `PointerReleased`, `PointerScrolled`, `KeyPressed`, `KeyReleased`). A press
  away from the text field being typed into takes the focus back first, as a
  real press does (`platform::press_misses_focused_input`). Answers
  `{ok: true, dispatched: n}` once all are sent.
- **A call that times out sends nothing later.** When the event loop has not
  picked the call up within 20 s (the UI thread busy with a load or an
  export), the call is marked abandoned and answered with an error; the
  queued work then finds the mark and sends no event, so a test's clicks
  never land later in a state the test has moved past. A call the loop has
  already started is waited for instead, since it is being sent.
- **Not covered** (they need real input): winit's own key translation
  (keyboard layouts, IME, the `VK_PACKET` loss below), Ctrl+F6 and Tab
  between the host and the editor, the OS file dialogs, resizing by an edge,
  hover that depends on the real pointer staying over the window, and any
  popup Slint opens as a window of its own.
- **Tests.** `embed::test_input::tests`: the gate (only `1` turns it on; off,
  the answer equals an unknown method's), pointer parsing, chord order, key
  codes, text expansion, and every refusal including the caps.

`host.state` (every key always present; `project` is null on the empty screen):

```json
{"hostApi": 3, "version": "0.2.14", "pid": 1234,
 "visible": true, "focused": false,
 "graphics": {"software": false, "adapter": "<name>", "backend": "Direct3D 12"},
 "project": {"path": "<dir>", "name": "My clip", "dirty": false},
 "export": {"running": false, "fraction": 0.0, "stage": ""},
 "exports": [{"seq": 1, "state": "done", "project": "<dir>", "output": "<file>",
              "width": 1080, "height": 1920, "error": "", "timeline": "TL1"}],
 "features": ["languages"],
 "asks": [{"seq": 7, "project": "<dir>", "kind": "languages.options", "params": {}}],
 "phone": {"data": true, "allowed": true, "platform": "tiktok", "picked": true, ...}}
```

- `hostApi` is 3 since `features`, `asks` and `host.languages` (section 12);
  2 before. `phone` (section 14) is additive and left it at 3, as are
  `"live"` in `features` and `project.rev` (section 16).

- `project.path` and an export's `project` are spelled exactly as the host
  gave the folder (`--project`, `host.open_project`), so the host can compare
  strings.
- `dirty` is true from an edit until the save that follows it is on disk: the
  edit's flag, the 1.5 s autosave timer, or a save still being written.
- `graphics.software` is true when the window or the preview draws in
  software for any reason: a software adapter (WARP), `CONCAT_GPU=software`,
  or previews fallen back to the CPU after the device was lost.
- An export's `timeline` is the id of the timeline it was started from
  (captured when the render starts, so switching tabs during it changes
  nothing): Clips Kitty saves a language tab's export to the export folder
  instead of making it the clip's video.
- `exports` holds the last 20 exports of the Export sheet that ended since the
  process started, oldest first; `seq` starts at 1 and only grows. `state` is
  `done`, `failed` or `cancelled`. **A `done` entry is added only after the
  file is complete under its final name**: the engine renders to a file beside
  it and renames it over the name as its last step
  (`concat-export/src/lib.rs`, `std::fs::rename(finished, &output)`), and the
  sheet's `Finished` message, where the entry is made, is sent after that
  returns. A failed or cancelled export leaves no file under the final name
  (an older file of that name, if the person chose to replace it, is left as
  it was).

### The Export sheet, when the host named the folder

With `--export-dir` (or `exportDir`), the file goes into that folder (made if
missing); the sheet shows no folder line, no Browse and no "Show in folder".
The name starts as `--export-name` and can still be changed; the question
before replacing a file of the same name stays. Where the folder line was,
the sheet shows the host's own line, read-only: `--export-note` at start,
`destination` with `host.open_project` (Clips Kitty says "Replaces this clip
in the Library", or the export folder the file will be moved to). No line
when the host gives none.

### The panels, embedded

A host's page is narrower than a window of the editor's own: in a
1056-pixel area upstream's arrangement cut off the library's tabs, its
Import button, the inspector's tabs and the timeline's tools. Embedded:

- the panels start as `embed::embedded_dock`: library, picture and
  inspector across the top, the timeline the whole width under them;
- the library and the inspector are widened to at least 300 logical pixels
  whenever the area changes size and the rest of their row keeps 420
  (`embed::fit_sides`); a column a person made wider is left alone;
- the arrangement is not read from or saved to the settings (a host's area
  is not a window size to come back to). Below 860 pixels the editor's own
  compact arrangement takes over, as upstream's does.

### The timeline when a project opens

Upstream's timeline keeps the foot of the lane stack in view (on a phone,
the main lane is the bottom one). A host's project has its sound lanes
under the picture, so it opened showing only empty lanes. Embedded, each
time a project opens the lanes are shown from the top lane that has
something on it, until the person scrolls them (`timeline-first-row` and
`timeline-open-seq` in `ui/editor.slint`, `embed::note_opened`).

### Not offered while embedded

File > Open project, Close project and Exit, and their keys (Ctrl+O, Ctrl+W,
Ctrl+Q); the launch screen with New project, Open, Open recent and Import
CapCut draft (an empty ground is shown when no project is open); Settings >
Automation; Settings' "Draw on the GPU" switch; the window's own minimise,
maximise and close buttons. The host offers what replaces them.

The project's folder is not shown either (Details > Project > Folder, and the
line under the name in the project sheet): embedded, the folder is the host's
own storage, an id under its data folder rather than a place the person chose.

### Keyboard

A press in the editor gives it the keyboard. `host.blur`, hiding the editor,
or **Ctrl+F6** pressed in the editor gives it back to the host's window.
When the keyboard lands on the host's own window within half a second of a
key pressed in the editor, while that window is in front and nobody asked
for it back, the editor takes it back (see the findings at the end).

### Staying on top of the host's other child windows

Chromium (Electron 31) makes a child window of its own some time after start
(`Chrome_RenderWidgetHostHWND`, for accessibility and touch) and puts it first
among the window's children. It is drawn under the editor, so nothing looks
wrong, but it took every click meant for the editor (K1 tests: clicks in the
editor reached the host's page). The watch on the host's window (every 250 ms)
puts the editor's window back on top whenever a shown sibling that overlaps it
is above it (`keep_on_top` in `embed.rs`).

### `host.open_project` with the Export sheet open

The sheet closes, and a finished or failed export of the project before is
forgotten (see section 9); the next opening takes the host's folder and name.
Before, the sheet kept the old project's name, and after an export it went on
saying "Exported · 31 MB" and offering "Export again" for a project that was
never exported.

### When the host goes away

The editor watches the host's window; when it is gone the project is saved and
closed and the process leaves (a host should start the editor detached, so
that its own crash does not take the editor down before it can save).

### Words still being typed when the host closes or switches

Many of upstream's text fields commit only when they lose the focus or on
Enter: a timeline tab's rename box, the inspector's number fields, the colour
hex boxes (the caption's Content box marks its words for the save from the
first key, so it was already safe). A person closes a project by clicking
somewhere else first, so the field always lost the focus before the save.
The host does not: `host.close` (Clips Kitty quitting, or leaving the Editor
page), `host.open_project` (switching to another clip) and the host's window
going all saved the project while the field still had the keyboard, and what
was typed in it was never written. FL2 F6's reproduction (Clips Kitty's
desktop app, build 44855595570): "Timeline 1" renamed by typing, `host.close`
at once, the project reopened as "Timeline 1".

All three now call `embed::commit_typing` first, on the event loop and before
the save: the keyboard goes to the window's own scope (`App::blur`, what a
click beside the field does) and Slint's change handlers are run at once
(`slint::platform::update_timers_and_animations`), so each field's own
"changed has-focus" commit lands in the studio, and the close's save
(`close_project`, which also lands a caption's pending words) writes it.
Embedded only, and only with a project open. Files: `embed.rs`
(`commit_typing`, `imp::close`, `open_project`), `lib.rs`
(`embedded_host_gone`), and a source check in `field_focus_tests.rs`
(`the_hosts_ways_out_commit_the_typing_first`). Not covered: text still
being composed in a Windows input method (IME) and not yet confirmed.

**An edit of the host's lands while a title is typed (2026-12-24).** Those
edits take the keyboard from the field the same way (section 16,
`land_typing`), and the letters typed next ran the one-key shortcuts. The
title's Content box now takes it back once the edit is in, for the same title
only, the caret where it was: `KittyTyping.landing` (`ui/util.slint`) is on
while the edit lands, and `ui/inspector/text-panel.slint` answers it. The
other fields let go as before. With the keyboard back, somebody who types on
moves the revision at every try, and the edit would be refused each time. So
an edit made for the document before the typing goes in after it when it names
none of the clips typed on (`Typed::holds`; `Studio::held_for`); one that names
them is a conflict as before. Tests: `field_focus_tests`
`an_edit_from_outside_gives_the_words_the_keyboard_back`, `kitty_live`
`kitty_live_typing_does_not_refuse_an_edit_elsewhere`.

### The host's own default shortcuts

Clips Kitty puts every bare-letter shortcut on a Ctrl chord (Mute on
Ctrl+M, Freeze on Ctrl+F, ...) by writing them into the settings file before
it starts the editor. Written only as `keybinds` (the person's own
rebinds), a row's Reset in Settings > Shortcuts, and Reset all, put the
action back on upstream's bare letter, and that letter then cut the
timeline again (FL2 X1: Mute reset to M; M alone muted the selected clip).

The settings file now has a second map, `hostKeybinds` (action id to one
chord, "" for none; `Preferences::host_keybinds`), which the host writes and
the editor never does. `keymap.rs` reads an action's defaults through
`defaults_of`: the host's chord where it gave one, else the shipped list. So
what an action answers to, the chord its menus and tooltips name, what Reset
and Reset all put back, and whether a capture is "back to the default" all
follow the host's table. With no `hostKeybinds` (standalone, or a host that
writes none) nothing changes. Not embed-only in code: it is driven only by
that key, which only Clips Kitty writes. Files: `prefs.rs`, `keymap.rs`
(`defaults_of`, `bound`, `answers`, `bind`, `reset`; test
`the_hosts_defaults_are_what_reset_puts_back`), and the `keymap::` tests
in the Windows build.

## 7. "The first pause after launch is dropped" (stage 1's report)

**On v0.2.14:** Carried to v0.2.14 unchanged (`keep_focus_after_key`).

See the end of this file for what was found.

## 8. Build

**On v0.2.14:** v0.2.14 pins Rust 1.95.0 and Slint 1.19.1. The test step runs the new modules (`concat-doc` kitty and `tests/kitty_patch.rs`, `concat-import` kitty, `concat-export` kitty_blend); the old `concat-project` line is gone.

`.github/workflows/build-windows.yml` (by hand): the same environment as
upstream's Windows job, the `release` profile with thin LTO, and the staged
folder uploaded as an artifact (`clips-kitty-editor.exe`, FFmpeg 8.1 LGPL
shared DLLs, ONNX Runtime, whisper's CPU modules, the Visual C++ runtime,
LICENSE, THIRD_PARTY_NOTICES.md, PATCHES.md). `scripts/ci/smoke-windows.ps1`
tries whichever program name the bundle has.

`.github/workflows/upstream-check.yml` (Mondays, and by hand; it runs from
`kitty/embed`, the fork's default branch): with a read-only token, finds
Concat's newest release tag and, when `kitty/embed` lacks it, merges it in the
runner only. A conflict is listed in the run's summary; a clean merge is built
by `build-windows.yml` (`concat_tag`), whose artifact can be tried inside
Clips Kitty. Either way the run ends red so GitHub sends its notice. It pushes
nothing and opens nothing: the kept merge is made on the owner's PC, below.
`main` is left as a copy of Concat's main. `build-windows.yml` has a
read-only token.

## 9. Fixes that apply without `--embed` too

**On v0.2.14:** On v0.2.14: the field-press focus fix sits on upstream's moved script box in the captions sheet; the export's real size and the sheet closing on another project are kept; the caption lane float tolerance went with `concat-project` (whole ticks make it moot).

Plain bug fixes, standalone as well as embedded; each could go upstream as it is.

- **A press inside a text box's border keeps the typing in it.** The caption
  text box in the inspector, and the script boxes of Captions, Speech and
  Voice-over (`ResizeBox`), leave padding round their words (6 to 8 px above
  and below, and a gutter on the right). A press there landed on the window's
  own keyboard scope (`keys` in `ui/app.slint`), which takes the focus on a
  press on nothing: the field let go with only its border turning grey, and
  the letters typed next ran the one-key shortcuts (w trimmed a caption with
  a ripple, m muted a clip, Delete removed a clip). `ResizeBox` now has a
  `focus-field` callback and a press anywhere in its frame calls it; every box
  answers it with its field's `focus()`. The same holds now for the colour's
  hex field (the picker's padding, and the `#` beside the inspector's) and a
  timeline tab's rename box. The other fields already took a press in their
  padding. `src/field_focus_tests.rs` checks it in the source (this build has
  no Slint test backend). Inside a focused field no shortcut ever fired: a key
  reaches the window's shortcuts only when no field takes it.
- **The Export sheet says the finished file's real size.** "Exported · 46 MB"
  was the estimate made before the render, for a file of 5 MB. It is now the
  size of the written file on disk; a failed or cancelled export, or a file
  that cannot be read, says no size ("Export finished").
- **Another project opening closes the Export sheet** and forgets a finished
  or failed export (a render still running is left as it is).
- **Captions laid end to end share one lane.** A caption added with no lane
  named goes to the first free lane above the highest busy one
  (`first_free_track_above`, `concat-project/src/commands/clips.rs`). "Busy"
  was a strict overlap test with no tolerance, so the float sum of a
  caption's start and length could overshoot the next caption's start by a
  hair (0.14 + (1.30 - 0.14) = 1.3000000000000003) and push that one caption
  onto a lane of its own. It now uses the shared touch tolerance of
  `placement.rs` (`covers`, `TOUCH = 1e-6`, made `pub(crate)`), as every
  other placement already did. Upstream code (upstream commit 27c064f9a).
  Test: `captions_laid_end_to_end_share_a_lane_despite_float_overshoot` in
  `concat-project/src/lib.rs` (0.14-1.30 and 1.30-1.94 share a lane; a real
  overlap still gets its own). Projects made before keep their lanes until
  they are made again.
  **Since v0.2.13** upstream's concat-doc (which replaced concat-project)
  places on whole ticks (705,600,000 a second), each time rounded from the
  seconds it was given, so a start plus a length lands on the next start
  exactly and the tolerance has nothing left to absorb; the patch went with
  the crate.

Not fixed here: characters typed as `VK_PACKET` (a key-down and key-up with
`KEYEVENTF_UNICODE`, as some automation, remote-control and on-screen
keyboards send) are sometimes lost when the editor is embedded. winit 0.30
drops a `WM_CHAR` that arrives after its key's key-up
(`platform_impl/windows/keyboard.rs`, the "probably IME" branch), and a child
window shares the host's input queue, which makes that order likely. A
physical keyboard never sends `VK_PACKET`; the fix belongs in winit.

## 10. Linked clips

**On v0.2.14:** **Ported** (`concat-doc/src/commands/kitty_links.rs`, ours). A converted 3.0 gaming clip keeps its columns together: a delete (plain or ripple), a trim of either edge, a speed or speed-curve change, a split and a move of one section's piece reach every piece with the same `kittyTimeLink` in one undo step; a split gives the tails a new link (`<link>@<tail start in ticks>`), so either half still pairs up later; a copy (Duplicate, and Paste on its own timeline, which duplicates) and a freeze frame's new pieces lose the link. A ripple on the main lane does not move a lane that holds a piece of the edited column a second time (`Ed::held`, one filter in `place.rs` `ripple`). An edge dragged with several clips selected (acba5a0d, section 27) and Delete Left or Right on several send one batch of trims: each trim in a batch, at any depth, reaches its own column, and a piece the batch trims itself is trimmed once, by its own trim (`trims_with_partners`; `held_by_trim`, called where `Ed::apply` trims, gives the held lanes of each trim). The look link is ported the 3.0 way: `updateClip` with a title on a look-linked title lays only the fields it changed over each partner's own title (so a second speaker's colour stays unless the colour itself changed; words and per-word looks stay per title), and `setClipTransform` sets the same values on all of them. "Captions follow the column" now rides on upstream's heard captions: when a 3.0 project is converted, every caption (a title with a `kittyLookLink`) is made heard in the time-linked piece that wholly covers it, a `game` or `picture` section first (`hear_captions`, called from concat-import's `kitty::settle`). Upstream then moves, retimes, cuts and removes it with its piece after every command. Differences from 3.0: a caption that runs across a cut (no one piece covers it) is heard in nothing and stays where it is, where 3.0 trimmed it; a stage drag of a caption shows the others moving with it during the drag (3.0 moved them on release). Hooks: `commands/mod.rs` `apply` (the expansion before the command, the relink after it) and the `held` field of `Ed`; `place.rs` `ripple`. Tests: `concat-import/src/kitty_links_tests.rs` (a converted two-section clip through each edit). A caption lane's restyle (the Text panel's colour, size or any style field on one caption, which upstream sends as the titles' updates plus `setCaptionLook`) keeps the height the captions sit at when they all sit at one height, as a look-linked drag leaves them; upstream put them back at the lane look's own height, so a drag and then a colour change undid the drag (`studio/text.rs` `restyle_offset_y`, tests `studio/kitty_restyle_tests.rs`).

A gaming clip is one picture cut into sections (gameplay, webcam, game UI),
each section its own lane, all copies of the main lane's pieces. Clips Kitty
links them so an edit on one reaches the others, and links all of a clip's
captions so they share one look, the way a phone editor's captions do.

- **The links.** Two optional string keys on a clip, kept in `Clip::extra`
  (no model change, so every build keeps them and upstream ignores them):
  `kittyTimeLink` (clips with the same value on the same timeline take
  timing edits together) and `kittyLookLink` (titles with the same value
  share their look). Missing, empty or non-string is no link; a project
  without links behaves exactly as before. The app writes them; the editor
  never adds one, except a split's (below).
- **Linked in time.** Delete and ripple delete, speed and speed curves
  (ripple or not), trimming either edge (ripple or not), a split and a move
  reach every clip of the link. A split's tails share a new link (the main
  lane tail's id), the heads keep the old one, so later edits on either side
  still pair up. A move moves the partners by the same time on their own
  lanes. Picture edits (crop, position, scale, masks, effects, volume, mute)
  stay per clip. Each lane is shifted once: a lane that holds a member moves
  by its own command, and the main lane's linkage (`follow_main`) leaves it
  alone; every other lane (captions, music) follows the main lane once, as
  before. A freeze frame's and a detached sound's new clips are not members.
- **Linked look.** A text style change on one title (the stage's side
  handle, Width, size, font, colour and every other style field) reaches
  every title of its look link: the changed fields are laid over each
  partner's own style, and the words (`content`) and per-word looks
  (`runs`) stay per title. A position, scale, rotation or stretch change
  (`setClipTransform`) sets the same values on all of them. A words-only
  edit, per-word styles and keys stay per title. During a stage drag only
  the dragged caption moves; the others follow on release.
- **One undo step.** The command is replaced by one all-or-nothing batch of
  itself and its partners' commands, so one undo takes it all back. Inside
  a batch that already names a partner (a column selected whole), that
  partner is edited once, not twice.
- **Copies are not linked.** Paste and Duplicate (`MatchClip`) keep the
  target's own links, so a pasted piece does not join its source's column.
- **Captions follow the column.** When a linked edit changes a column's
  time, the captions over it follow in the same undo step, the way a phone
  editor's auto captions follow their clip. Captions are the titles with a
  look link (the app writes one on every caption, never on the hook or the
  watermark). The column's main-lane piece gives the times:
  - delete (plain or ripple): a caption wholly inside the deleted span goes,
    one partly inside is trimmed to what is left outside it (the longer
    side when it runs across the whole span), and a ripple pulls the ones
    after back by what went;
  - speed or a speed curve: the captions over the piece are retimed by the
    same factor (old length over new), and the ones after shift when the
    lane behind moved (a ripple, or a slower piece pushing the next one);
  - trim: what came off either edge is cut as a delete is, and what a
    magnetic trim put back pushes the captions after it along;
  - move: a caption that starts over the piece goes with it (cut at the
    piece's end), one that runs into it keeps the part before it, and a
    caption left where the piece now lands is cleared like a delete.
  Captions outside the edited range move only by a ripple. They are held
  from the main lane's linkage during the edit, so none moves twice. A
  caption selected with the piece (or a whole-column razor's caption
  pieces) is not handed to the delete: its lane follows the column like
  the others, and the selected captions go after it is placed, in the
  same undo step. Handing them over would close their lane by the
  delete's ripple and then again by the main lane's linkage. With linkage
  off, or on clips without a time link, captions behave exactly as before.
  A split never cuts captions (a whole-column razor already includes
  them).

Files: `concat-project/src/links.rs` (ours: keys, expansion, split relink,
look diff), `links_tests.rs` (ours), and small hooks: `commands/mod.rs`
`apply` (the expansion, and the batch's naming), `commands/clips.rs`
`follow_main` (skips held lanes and the captions a linked edit places
itself), `commands/properties.rs` `MatchClip`
(keeps the target's links).

## 11. Reframe

**On v0.2.14:** **Ported back on v0.2.14 (2026-12-14)** onto the `doc_view` / `concat-doc` model. The tag is read from the item's residual (`concat_doc::kitty::get(&item.residual, "kittyReframe")`), the same key and JSON a converted 3.0 project keeps; source-second keys are laid on each piece at content ticks (`doc_view::at_share`); the release and Automatic framing are each one `Command::Batch`, so one undo. Sharp export stays dropped (upstream #989).

Clips Kitty opens a tall clip cut from a wide video as the wide source in
the tall frame (Fill), cut at each camera shot and placed where its
automatic framing put it, so the sides the crop leaves out are still there.
This build lets a person see those sides and slide a shot left or right.
Only items the app tags are touched: every other item behaves exactly as
upstream's.

- **The tag.** One key kept in the item's residual (no model change, so every
  build keeps it and upstream ignores it): `kittyReframe`
  `{v: 1, by, axes, shot, auto}`. `by` is `offset` (a Fill picture: the slide
  moves `picture.offset_x`/`offset_y`) or `crop` (a two-box split or a gaming
  section: the slide shifts the crop window and the box stays where it is).
  `axes` is `x`, `y` or `xy`. `shot` groups the pieces of one camera shot; a
  razor or a paste keeps the residual, so both halves stay in the shot.
  `auto` is the automatic placement (`scale`, `offsetX`, `offsetY`, `keys` as
  `{t: source seconds, v: offsetX}`, or `crop`). Missing, malformed or
  another `v` is no tag.
- **The slide.** A press on a tagged picture that is the only one selected
  starts a reframe slide (`Gesture::Reframe`) instead of a move. The whole
  shot (every item of its sequence with the same `shot` and `by`, on lanes
  that are not locked) slides with the pointer on the tag's axes only, with
  no snapping, through the echo. An offset slide stops where the picture's
  edge meets the frame's (half of what overhangs, so +-1.0802 for 16:9 in
  9:16). A crop slide moves the window the other way, keeps how much is cut,
  and stops at the source's edges. A slid shot gets one position for its
  whole length: its keys on that axis are dropped. On release the shot's
  placements (`SetClipTransform`), the keys it lost (`key_commands`) and its
  crops (`UpdateClip`) are one batch, so one undo puts it all back. Shots
  the person did not touch keep their automatic tracking keys.
- **The faded outside.** While one tagged picture is selected, the cut is
  paused and the picture overhangs the frame, its whole source frame at the
  playhead (no crop, placement, keys, masks or effects) is drawn in the well
  around the stage where the frame would put it, under black at 65%. The
  stage's own frame is drawn over it and it follows a slide. It is drawn by
  a `concat_host::preview::Monitor` of its own over the reader pool (from
  `concat_export::flatten::clips_of` on a copy of the document with that
  item stripped), at most 960 pixels wide, and is hidden during playback. A
  picture that is turned shows none.
- **Automatic framing.** A row on a tagged item's right-click menu, after
  Fit and Fill, puts every item of the shot back to `auto`: the offset path
  laid on each piece by its in-point in the source and its speed (straight
  lines, a key at each end), or the automatic crop. One batch, one undo. The
  row is greyed while nothing in the shot differs from `auto`. Its words,
  "Automatic framing", are in English in every locale for now.

Files: `concat/src/studio/reframe.rs` (ours: the tag, the shot, the slide's
arithmetic, the outside's place, Automatic framing and the release batch),
`studio/ghost.rs` (ours: the outside's picture and publishing it),
`studio/reframe_tests.rs` (ours, on a `doc_view::bench::Bench` document),
and small hooks: `studio.rs` (the `Gesture::Reframe` variant, the outside's
state, the modules), `studio/stage.rs` (press, drag and release),
`studio/gestures.rs` (the variant in two matches), `studio/keyframes.rs`
(the menu row; `refresh_art` asks for the outside), `studio/keyboard.rs`
(the row's action), `studio/publish.rs` (`publish_ghost`),
`panes/monitor.rs` (a paused frame asks for the outside), `ui/editor.slint`,
`ui/workspace/seat.slint` and `ui/workspace/preview-pane.slint` (the faded
picture under the stage), and the fork's own locale set
(`kitty.reframe.automatic` in `locales-kitty/`, section 12's rule).
`build-windows.yml` runs the `reframe` tests.

## 12. Other languages (subtitles and dubbing in the editor)

**On v0.2.14:** Ported to v0.2.14. The reducer (`kitty_langs.rs`) was model-free and is unchanged; the page moved from Text > Captions (upstream's Captions page became a Library tab of its own, tab 9) to a second shelf of that Captions tab, `captions-category` 1, in `media-pane.slint`. A language tab is found by its sequence id or name (`panes/export.rs`, `showing_tab`). The host must remap its stored tab ids after conversion (`kittyWas`).

Clips Kitty makes a tab per language in a clip's project: the captions
translated in the project's own look, and, if asked, the voice dubbed on a
lane of its own. The choice used to sit in a window of the app's, above the
editor; it is now a page of the editor's own Library, so nothing covers the
editor. The work stays in the app: the editor only asks.

- **Where.** The Library's Text & Captions tab, under the Captions heading:
  a row "Translate" below "Auto captions" (`text-category` 3; its own key
  `kitty.languages.sidebar`: "Other languages" was cut to "Other langua...",
  right under upstream's own "Languages" for text looks). It is
  there only while the host offers it for the open project; when the offer
  goes while the page is up, the Library goes back to Auto captions. The
  preset grid shows only for Styles and Languages now (`text-category < 2`).
- **The page** (`ui/dialogs/kitty-languages.slint`, `KittyLanguagesForm`): a
  hint; the not-ready line with Try again; "Dub the voice" (only when the
  host can dub); one row per language with a tick box and the language's
  label, its name in the editor's language then its own (section 13), "Has
  a tab" or "Being added" on languages
  that cannot be ticked, and while dubbing a Voice list under each new pick
  (voices that are not ready are shown greyed), "Finding voices…", "No
  voice: captions only", or the voice app's warning; "Words to keep as they
  are" (kept words, an Add field with Keep it and Enter, the words let be);
  the translation model line (hidden for a cloud AI); the error line; the
  progress (a real bar when the app gives a fraction, else a creep that never
  reaches the end); "Added: …"; and Make language tabs. The last four are
  the page's foot (`KittyLanguagesFooter`), pinned by the media pane under
  the page's scroll (at most half the pane's height), so Make is never cut
  off at the bottom however long the list is. Every control takes
  the keyboard (Tab, Space, Enter) and has an accessible role and label. The
  Voice list sits on its own line under the language rather than at the row's
  right end: the Library column is narrow.
- **The state** is in Rust (`src/kitty_langs.rs`), a reducer with the clock
  passed in, kept for the life of the process; leaving the page and coming
  back shows the same thing. Nothing is written to disk: not the prefs, not
  the project. Another project (`host.open_project`) resets it.
- **The bridge.** The editor cannot call the host, so its asks are listed in
  `host.state`, as ended exports are:
  - `asks`: `[{seq, project, kind, params}]`, the last 20, `seq` rising by
    one per ask for the life of the process; `project` spelled as the host
    gave it. Kinds and params:
    - `languages.options {locale}`: when the page comes into view, on Try
      again, and after `done` (answer `options`, 15 s). `locale` is the
      editor's interface language, for the names (section 13);
    - `languages.voices {language}`: once per language while dubbing (answer
      `voices`, 15 s);
    - `languages.glossary {term (100 characters at most), rule: protect |
      ignore | auto}` (answer `glossary`, 15 s);
    - `languages.model {action: use, model} | {action: clipping} | {action:
      install, model}` (answer `model`, 15 s; no limit for an install);
    - `languages.remember {languages, voices, dub}`: 500 ms after the last
      change of the picks, the voices or "Dub the voice", no answer;
    - `languages.make {languages, dub, voices, names}`: only the ticked
      languages without a tab; `voices` only when dubbing, only for
      languages with a voice, only when one is set; `names` each new
      language's label as the page showed it, without the isolation marks,
      for its tab's name (answer `accepted` in 30 s, then `progress`, then
      `done` or `failed`).
  - `host.languages {project, kind, ...}`: the host's answers, one message a
    call, answered `{}`. Kinds: `offer {available, tabs?}`, `options {re,
    languages: [{code, name, native, shown?, canDub}], namesIn?, dubbing,
    dub?, have, pending, picked, voices, tabs?, glossary: {protected,
    ignored} | null, model: {state: using | qwenInstalled | suggest | cloud,
    model}, ready: {ok, text}, busy: {text, fraction} | null}`. `shown` is a
    language's name in `namesIn`; `dub` the remembered "Dub the voice" (kept
    unless a change of the person's is still to be handed over); `tabs` the
    project's language tabs, `{timelineId: code}` (64 at most). All four are
    optional: an older app sends none. `voices {re, language, voices: [{id, label, ready}],
    default, message}`, `glossary {re, protected, ignored}`, `model {re,
    model}`, `accepted {re, languages}`, `progress {text, fraction, phase}`,
    `done {added, text}`, `failed {re?, text, retry}`. Refused: a `project`
    that is not the open project's folder (`not the open project`), an
    unknown kind, a wrong type, a string over 2000 characters, more than 64
    languages or more than 300 voices (`bad message: <field>`).
  - An ask with no answer in its time shows "Clips Kitty did not answer. Try
    again."; an answer that comes later is ignored. A `failed` with `re`
    answers that ask; one without ends a make.
  - `done` turns the Library to the page (`kitty-langs-jump-token`), says
    "Added: …" with the languages' labels on the page and in a notice (the
    reopened editor can come up on another page), and asks for the options
    again.
    The app closes and reopens the editor to add the tabs, and replays the
    offer and the last progress or `done` to the new process.
    The page keeps the added codes and names them when it is drawn, so a
    `done` that comes before the options still reads "Added: Spanish
    (Español)" (from the editor's own table, section 13).
  - **Export on a language tab.** The Export sheet's line where the folder
    row was is the host's own (`--export-note`, "Replaces this clip in the
    Library"), except on a language tab: its file is not the clip, the host
    saves it in the export folder as a video of its own named with its
    language, so the line says that (`kitty.languages.exportNote`,
    `panes/export.rs` `destination`). A tab is a language tab when the
    host's `tabs` names it; from an app that sends no `tabs`, when its name
      is the label or the English name of a language that has a tab.
    The app says them with its offer, so they are known from the start of an
    open project, before the page has asked for anything (2026-12-24: until
    then a language tab said Save); when they change, `host_message` publishes
    the top bar and the sheet too.
  - `HOST_API` is 3, and `host.state` says `"features": ["languages"]`.
- **Words.** The page's lines are this fork's own, keys `kitty.languages.*`,
  in `locales-kitty/<code>.json`, one file per shipped language (the same 26
  codes as `i18n::BUILT_IN`), compiled in by `src/kitty_i18n.rs`.
  `locales-kitty/en.json` is the inventory; **the other 25 files are
  AI-made translations**. Upstream's `locales/` files are not touched. The
  hook is a few lines in `i18n::t` (marked "Clips Kitty"): a key that starts
  `kitty.` is answered from the fork's set, in the interface's language, then
  English, then the key. `scripts/locales.py` skips `kitty.` keys in
  upstream's inventory and checks them against `locales-kitty` instead. The
  words the app sends (its status lines, errors, language and voice names)
  are in the app's language; the page's own are in the editor's. Both
  follow the PC's language unless someone changes one of them.
- **Tests.** `src/kitty_langs_tests.rs`: the asks' numbering and the 20 kept,
  every message kind parsed and every refusal, the rows from the options,
  Make's params, the timeouts and a late answer, `done`, `failed`, a
  project switch, the remember's debounce, the glossary and model asks, and
  source checks of the Library and the page (only `kitty.` lines, no literal
  words). `kitty_i18n` tests: every file parses and names its language, has
  the English keys and placeholders, no em dash, no upstream name; the keys'
  shape; `t` in English and Spanish. `embed` tests: `hostApi` 3, `features`
  and `asks` always present.

Files: `src/kitty_langs.rs`, `src/kitty_langs_tests.rs`, `src/kitty_i18n.rs`,
`locales-kitty/*.json`, `ui/dialogs/kitty-languages.slint` (all ours), and
small hooks: `src/i18n.rs` (`t`), `src/embed.rs` (`HOST_API`, `state`,
`host.languages`, the reset on `open_project`, `open_folder`,
`is_open_folder`), `src/lib.rs` (the modules, `kitty_langs::wire`),
`src/panes/export.rs` (`destination`), `ui/editor.slint`,
`ui/workspace/seat.slint`, `ui/workspace/media-pane.slint` (the row, the
page, the pinned foot), `ui/app.slint` (the structs), `scripts/locales.py`,
`.github/workflows/build-windows.yml` (the test lines).

## 13. Language names: the shown name, then the own name

**On v0.2.14:** Ported to v0.2.14 (Settings' list a live model again: `Models::languages`, relabelled in `keyframes.rs`).

Wherever the editor lists or picks a language, it shows the language's
name in the language the interface is set to, then its own name in
brackets: "Chinese (中文)" in English, "Chino (中文)" in Spanish, "英语
(English)" in Chinese; once when the two are the same ("English" in
English). Never the own name alone, which a person cannot read when it is
not their language, and never English alone. Above all in Settings >
Language: whoever switched to a language they cannot read finds their way
back by the name in brackets.

- **The names are CLDR's**, never typed or translated by hand.
  `scripts/language-names.mjs` (Node, no packages) reads them through
  `Intl.DisplayNames` and writes `src/crates/concat/language-names.json`:
  every language the editor lists (the 26 interface locales and the
  transcriber's 100 languages), its name in each interface locale
  (`shown`), its own name (`own`), and per locale the order of the shown
  names (`order`, `Intl.Collator`). First letters are capitalised as CLDR's
  list context does ("chino" -> "Chino"). Where CLDR needs it a code is named
  as another: `zh-TW` as `zh-Hant` (Traditional Chinese), `pt-BR` as `pt`,
  whisper's `jw` as `jv`. For the three languages CLDR has no data of their
  own for (`ba`, `ht`, `la`) the own name is the one upstream already wrote
  in `transcribe.rs`. Never hand-edit the JSON: rerun the script.
  `node scripts/language-names.mjs --check` fails when the file is not the
  script's output; CI runs it on Node 22.11.0 (ICU 75.1, CLDR 45), the Node
  the file records, because another Node may carry other names. Moving Node
  is rerunning the script on it and committing the file.
- **`src/language_names.rs`** reads the table once: `shown(ui, code)`,
  `own(code)`, `label(ui, code)`, `label_with_own`, `label_of(shown, own)`,
  `order(ui, codes)`. A locale the table does not hold falls back to its
  base language, then English; a code it does not know reads as itself.
- **Right to left.** Each part of a label is wrapped in U+2068 FIRST STRONG
  ISOLATE and U+2069 POP DIRECTIONAL ISOLATE, so an Arabic or Urdu name sits
  right inside an English line and the other way round. The marks are added
  only to what is drawn; sorting, comparing and the names sent to the host
  are plain.
- **Settings > Language** (`i18n::languages`): each locale's `label`, in the
  order of the labels, the machine's own locales after. Republished on each
  publish from `Models::languages`; a change of language relabels and
  reorders the list at once, and the chosen row is found again by its code.
- **Captions > Language** (`panes/captions.rs`): "Auto-detect", then the
  transcriber's languages by label in the interface's order; a row maps to
  its code through the same order (`language_codes`), so it never picks the
  wrong language after the interface changes. `transcribe.rs` is unchanged.
- **Other languages** (section 12): a row's label uses the host's `shown`
  name when its `namesIn` is the editor's locale, else the table's, else the
  host's English name with its own. `languages.options` sends the editor's
  `locale`; `languages.make` sends each new tab's label as `names`.
- **Tests.** `language_names` tests: the table covers every shipped locale
  and every listed language; labels ("Simplified Chinese (简体中文)",
  "Chino simplificado (简体中文)", "英语 (English)", "English"); the marks;
  never the own name alone, in any locale; the order; the fallbacks.
  `i18n` test: Settings' labels and order in four languages. `captions`
  test: a row reads back as its code in four interface languages.
  `kitty_langs_tests`: the ask's `locale`, the host's names against the
  table, make's `names`, "Dub the voice" remembered, language tabs known.

Files: `scripts/language-names.mjs`, `src/crates/concat/language-names.json`,
`src/language_names.rs` (all ours); `src/i18n.rs` (`Language::label`,
`languages`), `src/lib.rs` (the module; Settings' list as a live model),
`src/studio.rs` and `src/studio/keyframes.rs` (`Models::languages`),
`src/panes/settings.rs` (relabel on a change), `src/panes/captions.rs`,
`src/kitty_langs.rs`, `ui/dialogs/kitty-languages.slint` (`label`),
`ui/dialogs/settings.slint` and `ui/dialogs/captions.slint` (comments),
`.github/workflows/ci.yml` (the check), `.github/workflows/build-windows.yml`
(two test lines).

## 14. Phone preview

**On v0.2.14:** Ported to v0.2.14 (2026-12-13, after the port's UX check found it missing). `src/phone.rs` reads a picture's part from the item's residual (`kittyRole`, `kittyLookLink`, through `concat_doc::kitty::get_str`, so a converted 3.0 project's keys inside `imported` count too) and the project's hint from the document's residual (`kittyPhonePreview`); the stage hooks (`stage_items`' rings, `frame_lines` for a move's and a scale's snap, `publish_phone`, `phone_state`, `phone_picked`) are in their own `impl Studio` at the end of `studio/stage.rs`; the picker is back at the head of the preview tray's trailing controls. The `phone` tests run in the Windows build's test step.

Clips Kitty's own Phone preview: in the preview's tray, a picker (Phone
preview off, TikTok, Instagram Reels, YouTube Shorts) draws that app's
interface faintly over the stage: its top bar, its column of buttons and
its caption and username area, the way the Clips Kitty app's own layout
editor draws them. It is for checking that a caption, a title or a gaming
section's webcam is not under them.

- **Only on the stage.** The drawing is Slint elements inside the stage
  (`ui/workspace/phone-layer.slint`, `PhoneLayer`), over the engine's frame
  and under the stage overlay's snap lines and grips. The engine, the
  export, saved frames and thumbnails never see it (a test reads the
  sources to keep it so). It holds no TouchArea: every press, drag and
  wheel reaches the stage as before.
- **9:16 only.** For any other output the picker is greyed, with the reason
  in its tooltip; the choice is kept and comes back on a 9:16 output.
- **Snap lines.** With an app shown, its safe zone's four edges join the
  frame's own lines for a stage move and a stage scale (the magnet on, as
  before), and the usual dashed guide shows at the line.
- **The amber ring.** A caption (a title with `kittyLookLink` "captions"),
  any other title, and a gaming section by its `kittyRole` (`cam`, `cam2`,
  `ui`) that overlaps the shown app's top bar, buttons or caption area by
  more than a pixel gets an amber ring (`Theme.warn`), with a tooltip that
  names the part ("Under TikTok's buttons"). A section's side that runs
  to the frame's edge does not count for that edge's part (a full-width
  webcam across the top is meant to). The gameplay, a background and
  anything without a role are never flagged. Nothing is moved; the picker
  shows a warning sign and its tooltip and accessible description list
  what is under the app.
- **Remembered.** The pick is the editor's own setting `phonePreview` in
  `settings.json` ("off", "tiktok", "reels", "shorts"), written only by a
  pick. Until the first pick, a project's `kittyPhonePreview` key (set by
  Clips Kitty from the clip's caption style; it round-trips through
  `Project::extra`) chooses the app. A pick never touches the project or
  its undo.
- **The data: one source, the app's.** Clips Kitty writes
  `clips-kitty-platforms.json` beside the editor's `settings.json` before
  it starts the editor (its `ui/src/main/editorPlatforms.ts`, from the same
  tables its own preview and caption placement use). The editor reads it
  at start and again on every project open (`src/phone.rs`). Format
  `clips-kitty-platforms`, version 1 (a major: anything else is "no data");
  unknown fields are ignored, an app whose safe zone does not hold together
  is dropped, a shape it does not know is skipped. Without the file the
  picker is greyed and says the previews come from Clips Kitty. No new
  command-line flag (an older editor would refuse it).
- **The fixture.** `src/crates/concat/src/phone_fixture.json` is a byte copy
  of the app's `tests/fixtures/editor_platforms.json` (its golden of that
  file), read by `phone_tests.rs` only, never at run time. When the app's
  golden changes, copy it again. It is kept byte for byte (`-text` in
  `.gitattributes`).
- **`host.state`** gains `phone`: `data`, `allowed`, `platform` ("off" for
  none), `picked`, `hint`, `offered`, `safe` (each app's zone in the file's
  pixels) and `under` (each flagged clip with its item and parts).
  `hostApi` is unchanged: the field is additive.

Files: `src/phone.rs` and `src/phone_tests.rs` (ours), `ui/workspace/phone-layer.slint`
(ours), and small hooks: `studio/stage.rs` (`frame_lines`, the rings in
`stage_items`, `publish_phone`, `phone_picked`, `phone_state`),
`studio/publish.rs`, `studio/project_files.rs` (re-read on open), `studio.rs`
(the state and the two models), `lib.rs` (the pick and the models),
`prefs.rs` (`phonePreview`), `embed.rs` (`host.state.phone`),
`ui/timeline/model.slint` (`PhoneShapeData`, `PhoneLookData`,
`StageItemData.under`), `ui/workspace/preview-pane.slint` (the picker, the
layer, the rings), `ui/workspace/seat.slint`, `ui/editor.slint`,
`ui/app.slint`, `ui/primitives/select.slint` (an optional `tip`), and the
`kitty.phone.*` lines in every `locales-kitty/` file (upstream's
locale files stay word for word, section 12).

### Fixes after the combined build's click-through (2026-11-26)

- **Settings' Language box** showed the wrong language after a switch
  (Spanish showed Portuguese): `Select` wrote its own `current` on a pick,
  which cut its binding to the data for good, and the list is re-sorted in
  the new language. `Select` gains `held` (a pick is only reported) and
  `DialogSection` passes it as `choice-held`; the Language box sets it, so
  the box shows the row `settings.rs` finds by the language's code. The
  other Settings boxes are unchanged.
- **Phone preview:** "Instagram Reels' buttons", not "Reels's"
  (`Zone::line`); the picker's warning is a triangle at the eye's size in
  `Theme.warn` (a new `Glyph.warning`, `Select.glyph-tint`); the picker
  shrinks first in a narrow tray (its name elides), so the tray's last
  controls stay inside the pane.
- **Translate page:** its heading says "Translate", like the sidebar
  (`kitty.languages.row` is gone); the page's scroll is pinned to the top
  (a shorter scroll with no `y` was centred and ran under the foot), and
  the foot is opaque.

### A section's title gives way in a narrow panel (2026-12-13)

`DialogSection`'s title (`ui/primitives/modal.slint`) elides (min 24px)
and a title dropdown (`choices`) may shrink below its natural width, so a
page in a narrow Library panel (the Captions tab's Auto captions page:
the voice switch's title) is never wider than the panel. Before, the
title's full width was the page's minimum, and the page was cut off on
the right with no sideways scroll. The English title itself
(`captions.transcribeClipVoice`, en.json) is plain words: "Captions from
a voice clip" (upstream: "Transcribe Custom Voice Audio").

## 15. Animation layers: the display-gamma "over"

**On v0.2.14:** Ported to v0.2.14. `concat-export/src/kitty_blend.rs` reads `kittyBlend` from a document item's residual (top level, or under `imported` for a project converted without the hook); `flatten.rs` names the blend, and the window's monitor and the export both flatten there. `concat-core` `Blend::Display` and `concat-render` `kitty_display.rs` are unchanged.

Clips Kitty puts each HyperFrames animation (a transparent ProRes 4444
MOV) on a lane of its own above the clip, where it can be moved, trimmed,
resized, faded and deleted like any other layer. The editor already keeps
the file's transparency (decode.rs converts to RGBA; no proxy is made for
a 1080x1920 file). What differed was the mix: the compositor blends in
linear light, while the browser HyperFrames films the animation in, and
FFmpeg's `overlay` that burns it into a clip, mix the stored (2.4 gamma)
values. A see-through panel came out much lighter in the editor (a 60 %
black panel over a picture at level 200: 80 in the burn, 137 here).

- **The key.** A clip whose `Clip::extra` has `"kittyBlend": "display"`,
  and whose own blend is Normal (empty or "normal"), is drawn with
  `Blend::Display`: `out = dec(a*enc(s) + (1-a)*enc(d))`, `s` the layer's
  straight colour and `d` the ground in linear light, `enc(x) = x^(1/2.4)`,
  `dec(y) = y^2.4`, `a` the layer's alpha after its opacity, fades, masks
  and matte. Fully clear is the ground and fully solid is the layer, as
  Normal; only the mix between differs. Clips Kitty sets the key; the
  editor never writes it, and never writes "kitty-display" into a clip's
  own `blend`. A blend picked in the Inspector wins over the key. A
  project without the key draws exactly as before, and upstream Concat
  reading the project ignores the key and draws Normal.
- **Not in the menu.** `Blend::Display` is outside `Blend::ALL`, so the
  Inspector lists the same six modes and shows Normal for an animation
  layer. Its name is "kitty-display"; `Blend::parse` also accepts that name.
- **Where the key is read.** In `flatten.rs`, where the model clip (and its
  `extra`) becomes an `ExportClip`: the blend's name is handed on as
  "kitty-display" (`concat-export/src/kitty_blend.rs`). The monitor and
  the export both flatten through `flatten_timeline_in` and both resolve
  the name with `Blend::parse`, so the preview and the file agree.
- **Drawn.** The CPU reference (`reference.rs` `mix` and `blend_into`) and
  the GPU draw the same line (`concat-render/src/kitty_display.rs`). On the
  GPU it is the third ground pipeline beside Lighten and Darken
  (`fs_display_over`): the target is copied as the ground before the draw,
  the fragment finishes the mix over the ground's straight colour by the
  layer's share of what is covered, and writes the result premultiplied
  with no blend state after it (Replace). Written whole rather than through
  source-over, it needs no negative output, so the eight-bit fallback
  target clips nothing. On a see-through canvas the coverage comes out as
  source-over would give it.
- **HDR.** On an HLG or PQ timeline there is no one SDR gamma to mix in,
  so the blend falls back to Normal (`kitty_display::effective`). A
  wide-gamut SDR timeline keeps it.
- **Cost.** One ground copy per animation layer per frame, as a Lighten or
  Darken layer already costs.

Files: `concat-render/src/kitty_display.rs` (ours: the formula, the WGSL,
the HDR rule, tests), `concat-render/src/gpu/kitty_tests.rs` (ours: GPU
against the CPU, a 60 % black panel at 80, a soft edge, a see-through
canvas, HDR), `concat-export/src/kitty_blend.rs` (ours: the key, tests
including a save and reopen), and small hooks: `concat-core/src/timeline.rs`
(the variant, its name, `parse`), `concat-export/src/flatten.rs` (one line),
`concat-export/src/lib.rs` and `concat-render/src/lib.rs` (the modules),
`concat-render/src/reference.rs` (`mix`, `blend_into`, `Placed::of`),
`concat-render/src/gpu.rs` (the shader source, the third ground pipeline,
the ground claim, the draw's pipeline). No words a person sees, so no
locale lines.

## 16. Live edits on the project on screen (KL)

**On v0.2.14:** Ported to v0.2.14. `host.live_apply` takes one of the API's wire commands (`concat-api` `wire::Command`, made into the document's own on the window with `wire::to_doc`) or a `kittyPatch` v2 (see "The project model"); `addMedia` with `{"$probe": path}` is probed off the window. The answer carries `created_id` and, for a patch, `made` (each `new:` name and the id it became). `host.live_read` returns the document in `project.concat`'s own form (`"form": "project.concat"`). The revision is kept in `kitty_live::observe`, moved on whenever the project or its document's revision changes. `Studio::try_apply` (studio/edit.rs) applies without the notice. `Session::snapshot` is gone: the session's document is a cheap copy.

Clips Kitty changes the project it shows (a new layout from its Layout
picker; later its animations and its panels' edits) without closing the
editor. Before this, it closed the editor, edited `concat.json` and opened
it again: the undo history was lost, the window flickered, and it was slow.
Now the change lands on screen as ONE step of the editor's own undo
history (Ctrl+Z takes it back), with the person's unsaved edits kept.
Nothing outside the window could reach that project before: the API calls
it "open in the window" and refuses it.

- **Two host methods** (`src/crates/concat/src/kitty_live.rs`), so only
  the embedding host, which holds the embed token, can call them:
  - `host.live_apply {path, rev, job, command}`: one Concat command (a
    `batch`, or `kittyPatch` below) applied to the project on screen, on
    the event loop's thread, through `Studio::try_apply`: one undo step,
    the caches and the monitor brought up to date, the window published.
    Refused, in this order, with an answer `{code, message, rev?}`:
    `not_shown` (the project on screen is not `path`), `export` (an export
    is running: the shared export slot or the Export sheet), `sheet` (the
    Export sheet, Settings, the project sheet, relink, a confirmation or
    the Captions sheet is up), `drag` (a clip drag or trim, a stage move, a
    divider or a drop from the bin is in flight); then what is still being
    typed in a field lands (`land_typing`: `embed::commit_typing`, and the
    commit the inspector holds until its controls rest, which waits on the
    echo the edit drops); then a `job` id seen
    among the last 32 applied answers as it did and applies nothing (a safe
    resend); `conflict` with the editor's `rev` when `rev` is not the
    editor's revision; `failed` with the edit layer's own sentence when
    the editor refuses the command. A command that does not read as one is
    `not_allowed` before anything reaches the window. `{"$probe": path}` in
    place of a file is probed on the server's thread, as `media.import`
    probes one. Answer: `{rev_before, rev_after, created_id, can_undo,
    ui_micros}`. No notice is raised: Clips Kitty says what it did.
  - `host.live_read {path, what}`: on the event loop only a snapshot of
    the session (timelines shared, not copied), the revision, the playhead
    and the selection; the document is written out on the server's
    thread. Allowed during an export, a sheet or a drag. Answer: `{rev,
    ui_micros, jobs, document?, playhead?, selection?}`, `jobs` being the
    last ids applied.
  - `ui_micros` is how long the call held the event loop's thread.
- **`host.state`** lists `"live"` in `features` and gives the project's
  `rev` (written each time the window publishes). `hostApi` stays 3: both
  are additions.
- **`kittyPatch`** (`src/crates/concat-project/src/kitty_patch.rs`), a
  command of our own: a structural change as one undo step. None of
  Concat's commands writes the `kitty*` keys (`kittyRole`, the links,
  `kittyAnimation`, `kittyBlend`), and a batch cannot name an id it minted,
  so a layout's section lanes or an animation's layers cannot be rebuilt
  with Concat's own commands in one step. A patch carries the result:
  `media` (new files under `new:` refs; a path already in the bin is that
  item), and per timeline `tracks` and `clips`, each `remove` (ids) and
  `put` (whole lanes, with their `index` in the lane list, and whole
  pieces, as the document stores them). `new:` refs are minted (lanes
  "t", pieces "c") and resolved in `id`, `trackId`, `mediaId` and a
  medium's `ref` only. Order: media, removals (pieces, then lanes), lane
  puts by index, piece puts; all or nothing on a staged copy. No link
  expansion: the patch is the whole result. Each piece is settled as the
  document reader settles one; a lane may carry only `kittyRole` of the
  `kitty*` keys; unknown lanes, media and refs are refused, as is a piece
  left on a lane that is gone. The API's `edit.apply` refuses it (and a
  batch holding one): it is only for Clips Kitty's own layout and
  animation changes through `host.live_apply`.
- **From upstream** (Concat pull request #601, "live mode", by Irvingouj,
  for issue #337; not merged upstream when this was written): its
  window-side core, ported as it is: `Session::snapshot` and its test,
  `Editor::from_project`, `Studio::try_apply` (`Studio::apply` is now a
  wrapper; our `flush_commit`, `echo` and `last_commit` lines stay at its
  top), and `studio::same_folder` made `pub(crate)`. The hop to the event
  loop in `kitty_live.rs` follows its `live.rs`. **Not taken:** its
  `WindowLink` in concat-api, its Settings switch and `host.live` flag,
  its "A script is editing this project" notice and its locale lines.
- **When upstream ships live mode** (#601, or #916's "lend the project"):
  delete the ported pieces, keep `kitty_live.rs` and `kittyPatch` on top of
  upstream's, and recheck the export guard: once exports run in a process
  of their own (v0.2.13's crash isolation), "an export is running" must be
  read from the shared export slot, not the sheet (it already reads both).

Files: `src/crates/concat/src/kitty_live.rs` (ours: the two methods, the
guards, the job memory, tests), `src/crates/concat-project/src/kitty_patch.rs`
and `kitty_patch_tests.rs` (ours), and small hooks:
`concat-project/src/commands/mod.rs` (the `KittyPatch` variant, its arm in
`apply`, `CommandError::Patch`), `concat-project/src/lib.rs` (the modules),
`concat-project/src/doc.rs` (`settle_clip` made `pub(crate)`),
`concat-project/src/editor.rs` (`Editor::from_project`),
`concat-host/src/session.rs` (`Session::snapshot` and its test),
`concat-api/src/lib.rs` (`edit.apply` refuses a patch),
`concat/src/studio/edit.rs` (`try_apply`, `revision()`),
`concat/src/studio.rs` (`same_folder`, the activity trail's name for a
patch), `concat/src/studio/publish.rs` (the revision for `host.state`),
`concat/src/embed.rs` (the two methods' dispatch, `features`, `rev`),
`concat/src/lib.rs` (the module), and `.github/workflows/build-windows.yml`
(the new tests). No words a person sees, so no locale lines.

## 17. AI apps on this PC edit the project on screen (K6)

**On v0.2.14:** **Ported back on v0.2.14 (2026-12-14), smaller.** Concat v0.2.14 has no live mode (its #601 and #916 are unmerged; no `WindowLink`), and its stock `--mcp window` refuses the project a window holds ("open in the window"). So instead of re-porting #601's `WindowLink`, the outside server's gate answers every call naming the project on screen itself, through section 16's live-edit path. Concat's MCP server and its tools are unchanged. Dropped from 3.0 on purpose: `WindowLink`/`OutsideLink`, the op allow-list (`kitty-allowed-ops.txt` stays parked) and the pace limiter.

Clips Kitty has a switch in its Settings, "Let AI apps edit the open
project", off by default. While it is on, an AI app the person runs on
their own PC (Claude Code, Claude Desktop, Codex or any app that starts MCP
servers) can edit the project open on Clips Kitty's Editor page through
Concat's own MCP, `clips-kitty-editor --mcp window`. Clips Kitty's own MCP
server (HyperFrames, queue, clips, publish plans, AI Chat) is a separate
program and is not touched by this.

- **`host.set_outside {on, roots}`** (`src/crates/concat/src/kitty_outside.rs`),
  a host method, so only the embedding host can turn it on. ON starts a
  SECOND stock `concat_server::Server` in the editor, beside the host's:
  - `127.0.0.1` and an ephemeral port; the server mints the token; it
    refuses to run off loopback;
  - listed in Concat's own `automation.json` (`AppDirs::locate().config`,
    owner-only, written by Concat's `discovery` code and removed when the
    server stops), which is how `--mcp window` finds a window;
  - no `host.*` methods; at most 2 callers at once; the API's writes
    confined to `roots` (the project's folder and Clips Kitty's clips
    folder, as the host names them); it shares the window's export slot
    and register;
  - a gate (below) on every call.

  Before ON, a listing written by another editor whose server still
  answers is left alone and the answer is `{on: false, reason: "taken"}`;
  a listing whose server is gone is replaced. OFF, `host.close` (before it
  closes) and the editor ending stop the server, which removes the
  listing; at every embedded start a listing whose server is gone is
  removed. The answer is `{on, reason}` (`serving`, `taken`, `failed`,
  `off`), never the address or the token. `host.state` lists `"outside"` in
  `features` and gives `outside: {on, reason}`.
- **Nothing while OFF:** the second server never starts and nothing is
  listed, so `--mcp window` exits with its "not serving" message, which
  names Clips Kitty's switch (`concat-mcp/src/backend.rs`, words only). The
  host's own server is unchanged (still `discovery: None`).
- **The gate** (`Config::gate` / `Verdict::{Pass, Answer, Refuse}` and
  `Config::max_connections` in concat-server; `None` everywhere else):
  - pass: `version`, `catalogue.list`, `template.list`, `shapes.list`;
    `media.probe` of a file inside `roots`;
  - answered: `project.list` (the project on screen only); `project.close`
    (ok, does nothing: the project is the person's);
  - the project on screen only (any other `path`: "only the project open on
    the Clips Kitty Editor page can be used"):
    - reads (`project.open`, `project.get`, `project.document`,
      `preview.frame`, `clips.bounds`, `project.cover`) run on a scratch
      `Api` lent a snapshot of the window's session (`Session::kitty_snapshot`,
      timelines shared, no history; `Api::lend`), so every answer is the
      API's own shape, with the window's `canUndo`/`canRedo`;
    - `edit.apply` (`kitty_live::outside_apply`), `edit.undo`/`edit.redo`
      (`outside_step`), `media.import` (an `addMedia` of the probed file)
      go through section 16's path: refused while an export runs, a sheet
      is up or something is dragged; what is typed lands first; ONE
      `Studio::try_apply` (one step of the window's undo); published at
      once. The answer is the project view with `createdId`;
    - `project.save` is the window's own save (`outside_save`);
  - refused inside `edit.apply`, through batches (8 deep at most):
    `kittyPatch` (the host's own; the embedded editor runs with
    `CLIPS_KITTY_HOST=1`, so the wire would take it), `setTimelineVideo` (a
    new frame size breaks a gaming clip's sections), `$probe`, and any
    `path` outside `roots` (links and junctions resolved; `..` and relative
    paths refused);
  - everything else (`project.create`, `template.instantiate`/`save`,
    `project.setVideo`, `export.*` (the person's one export slot),
    `captions.*`, `host.*`, anything unknown): "Clips Kitty lets AI apps
    edit the open project only. Export from the editor's Export button."
- **No overwrite on save:** there is one session, the window's; the outside
  server never opens the project from disk, so the window's save writes the
  AI app's edits too.
- **The notice:** every change an AI app makes (an edit, or an undo or redo
  that did something) raises `kitty.outside.changed`: "An AI app changed
  this project. Ctrl+Z takes it back.", and the same words stand in for
  "saved" beside the project's name for 6 s (`status_note`, read by
  `Studio::publish_status`). Clips Kitty's own host calls raise nothing.
- **Titles above the picture:** `addTextClip` with no `trackId` from an AI
  app gets `above: true` (`lift_titles`, batches included).
- **`host.live_undo {path, rev}`** (kitty_live.rs, section 16) is unchanged.
- **Gaming:** an AI app's split, trim or delete on a main-lane piece goes
  through Concat's commands, so section 10's link expansion takes every
  section and the captions with it, in the same step.
- **Upstream files touched:** `concat-api/src/lib.rs` (`Api::lend` and its
  test), `concat-host/src/session.rs` (`Session::kitty_snapshot` and its
  test); concat-server's gate hook as before.
- **Tests:** `kitty_outside` (the gate's table, refusals through batches,
  `$probe`, paths and roots, `lift_titles`, a live, a stale and a foreign
  listing), `a_lent_window_session_is_read_and_not_claimed` (concat-api),
  `a_kitty_snapshot_reads_the_document_as_it_stands` (concat-host),
  concat-server's gate and seat cap, `host.state`'s `outside`
  (`build-windows.yml` runs them).
- **Updating from Concat:** when upstream ships live mode (#601), drop the
  gate's routing, `Api::lend` and `Session::kitty_snapshot`, keep
  `host.set_outside`, the listing handling and the refusals.

## 18. Animation layers: snap guide and end cap

**On v0.2.14:** **Parked on v0.2.14** (`kitty-parked/concat/src/studio/kitty_snap.rs`). v0.2.14 has its own resting against a neighbour (#943, #961). The Animations page reads the program's end and the selected layer from the document itself (`kitty_anim.rs`, `ctx_of`).

Two small changes to the timeline, for Clips Kitty's AI Chat animation
layers (section 15). Found in a click-through: a trimmed edge did snap, but
nothing on the lanes showed it, and an animation layer's end could be
dragged past its file, where Concat holds the last frame - for an
animation, usually an empty one - so the layer "got longer" and showed
nothing.

- **A snap guide on the lanes (every clip).** `snapped` and `snap_shift`
  (`studio/edit.rs`) now have `snapped_at` and `snap_shift_at`, which also
  answer the time they snapped to; the targets and the rule (nearest inside
  the pull, a target exactly at the pull's edge does not pull) are
  unchanged. `snap_shift` itself, used only by the move, is replaced by
  `snap_shift_at`; `snapped` stays for the drop. `gestures.rs` keeps the
  hit on `Studio::snap_hit` while a trim or move runs (only when the edge
  really sits on it after the neighbours' limits), and clears it on press,
  release and project close. `publish_lanes` hands it to
  `Editor.snap-at` / `Editor.snap-shown`, which `seat.slint`,
  `timeline-pane.slint` and the phone editor pass to `Lanes`; `lanes.slint`
  draws a 1 px line in the accent across the lanes and the ruler, under the
  playhead.
- **An animation layer's end stops (Kitty-only).** For a clip whose
  `Clip::extra` has `kittyAnimation`, a trim of its end stops at the
  earlier of its file's end on the timeline (`start + (file length -
  in-point) / speed`, when the bin knows the length) and the program's end
  (the last end of the clips that are not animation layers). A layer
  already longer than that keeps its length as the most it may have, and
  can still be shortened. A move of only animation layers stops their ends
  at the program's end. Reaching a stop shows the guide line. Every other
  clip trims and moves exactly as before.

Files: `concat/src/studio/kitty_snap.rs` (ours: `nearest`,
`nearest_shift`, `is_animation`, `program_end`, `animation_end_cap`,
`capped_end`, `move_room`, and 12 tests - a snap reports its target, clips held in `Arc` as the timeline holds them, the
cap at the file's end and at the program's end, in-point and speed, an
unknown file length, a layer already past the cap, the move room, and a
plain clip trimming past the end as before), and small hooks:
`concat/src/studio.rs` (the module, `snap_hit`), `studio/edit.rs`
(`snapped_at`, `snap_shift_at`), `studio/gestures.rs` (the hit, the cap),
`studio/publish.rs` (two setters), `studio/project_files.rs` (cleared on
close), `ui/editor.slint`, `ui/workspace/seat.slint`,
`ui/workspace/timeline-pane.slint`, `ui/phone/editor.slint`,
`ui/timeline/lanes.slint`. No words a person sees, so no locale lines.

## 19. Animations by hand (a Library tab of its own)

**On v0.2.14:** Ported to v0.2.14: the page and its reducer are unchanged; `ctx_of` and `select_layer` read `kittyAnimation` from the document's items.

Clips Kitty renders HyperFrames' ready-made blocks (and its own templates,
the GG pop first) as animation layers. AI Chat could already pick one; this
tab lets a person do it by hand, with no AI: browse the blocks, see a
preview, fill the block's settings, and add it at the playhead as a layer of
its own. A selected animation layer opens on the tab to be changed or
deleted. Concat has nothing that renders such blocks (its Effects are shader
effects on a clip, its Templates are project templates), so nothing here
copies a Concat feature; the controls are Concat's own (`SearchField`,
`ColourField`, `Field`, `Select`). The work stays in the app: the editor only
asks, as on the Translate page (section 12).

- **Where.** A Library tab "Animations" (`Glyph.wand`) after Stickers and
  before Transitions, index 90 (far from upstream's 0-8). It is there only
  while the host offers it for the open project; when the offer goes while
  it is up, the Library goes back to Media. The sidebar lists five groups
  with their counts: Clips Kitty, Over the video, Text and cards, Other
  blocks, Can't be added (the host's `group`, by id or English name; a block
  that cannot be added is always in the last group, with its reason in the
  row's tooltip).
- **The page** (`ui/dialogs/kitty-animations.slint`, `KittyAnimationsForm`):
  the "Selected layer" band (and, for a layer AI Chat wrote from scratch,
  "its settings can't be changed here"), a hint, the not-ready line, a search
  across every group, the list (one Tab stop; Up and Down pick the row above
  or below, Delete deletes the selected layer; each row a list item named
  "<title>, <group>"), then for the picked block its preview (the poster and
  frames the app made from the catalog's own preview files, played as a loop
  by a Slint `Timer`, with Play/Pause), its settings (text, colour, number,
  choice, switch; a picture setting is not set here: "Uses the block's own
  picture."), Reset, Start (the playhead when a block is picked, "Use
  playhead") and Length (the block's own, or "Until the end"). Start is held
  inside the program (one frame before its end) and the length never runs
  past the end or 120 s. The program's end is `kitty_snap::program_end`
  (section 16, now `pub(crate)`). The page ends with the error line (Try
  again), "Add as new" while a layer of the picked block is selected, and
  Delete while a layer is selected; a new error scrolls the page to it. The
  foot (`KittyAnimationsFooter`, pinned under the scroll like Translate's)
  holds only the progress (the app's stage worded by the page, "About 12 s
  left", a real bar when the app gives a fraction), what the last make did
  ("Added GG pop at 12.40 s."), and the one main button: Add, or Update
  while a layer of the picked block is selected. So a short window cuts
  nothing off.
- **Its scroll.** The page is not in the Library's shared `PaneScroll` but
  beside it, in a `Flickable` of its own (`interactive: false`, so no drag
  takes a press off a field; the wheel still scrolls, with the same
  `ThinScrollbar`). Slint 1.18 lets Tab reach a field that a Flickable has
  scrolled out of view and scrolls it in (`is_visible_or_clipped_by_flickable`,
  `try_scroll_into_visible`); the shared scroll only clips, so Tab skipped
  every field below the fold.
- **The state** is in Rust (`src/kitty_anim.rs`), a reducer with the clock
  and the timeline (`Ctx`: playhead, program end, frame, the one selected
  animation layer) passed in, kept for the life of the process. Nothing is
  written to disk. Another project (`host.open_project`) resets it. While
  the tab is up, a 250 ms clock reads the timeline's selection: one clip
  with `kittyAnimation` asks for that layer; none (a click elsewhere, or an
  undo that took it away) clears the band. A drag of the selected layer
  moves the form's start and length with it.
- **The bridge.** The asks go in `host.state`'s `asks`, the same list and
  numbering as Translate's (`kitty_langs::push_ask`), so the host reads one
  list in order:
  - `animations.catalog {locale}` when the tab first shows and on Try again
    (30 s); `animations.effect {name}` and `animations.preview {name}` on a
    pick (15 s, 30 s; the preview only for a template or a block with
    `has_preview`); `animations.layer {file}` when a layer is selected
    (15 s);
  - `animations.add {effect, variables, start, duration}`: every setting but
    pictures, its value or its default (the engine leaves a text it is not
    sent empty); `animations.update {file, start?, duration?, variables?}`:
    only what changed against the layer (variables whole when any changed);
    `animations.delete {file}`. Each is answered `accepted` in 30 s (then no
    limit) or `done` / `failed`.
  - `host.animations {project, kind, ...}`: the host's answers, one a call,
    answered `{}` (applied on the event loop's thread). Kinds: `offer
    {available, ready?: {ok, text}}`, `catalog {re, items: [{name, kind,
    group, title, description, tags, duration, default_length (a number or
    "whole"), addable, reason, text (a flag or the text ids), has_preview,
    poster}]}`, `preview {re, name, poster, frames} | {re, name, error}`,
    `effect {re, name, variables: [{id, type, label, description, default,
    options, min, max, maxLength}], duration, default_length}`, `layer {re,
    file, editable, effect, title, values, variables?, start, duration}`,
    `accepted {re}`, `progress {re?, stage, fraction, eta_s}`, `done {re,
    action, file, name, start}`, `failed {re?, text}`. Refused: a `project`
    that is not the open project's folder, an unknown kind, a wrong type, a
    string over 2000 characters, more than 300 items, 64 settings or 64
    tags, options or frames (`bad message: <field>`).
  - Pictures (posters, frames) are read only from paths under the app's
    data folder (what comes before the last `editor/projects` or
    `clips/projects` pair of the project's folder, which is
    `<data>/editor/projects/<id>/p/<name>`), plain (no `..`); anything else
    is dropped. Nothing on the page downloads anything.
  - `done` of an add or an update selects the new layer on the timeline (the
    clip whose `kittyAnimation` names that file), so the band shows it. The
    host puts the layer in through `host.live_apply` (section 16), so each
    Add, Update and Delete is one undo step in the open editor.
  - An ask with no answer in its time shows "Clips Kitty did not answer.
    Try again."; a later answer is ignored, as is an answer for a layer no
    longer selected.
  - `host.state` says `"features": ["languages", "live", "animations"]`.
- **Words.** `kitty.anim.*` in `locales-kitty/<code>.json` (56 lines; en is
  the inventory, the other 25 AI-made). The page has no literal words.
- **Tests.** `src/kitty_anim_tests.rs`: every message kind parsed and every
  refusal; another project refused; the catalog asked once and grouped (GG
  pop first); search; a pick's asks, start and length; Up and Down; the form
  from each setting type and each kind's checks; start and length held in
  the program; Add's params, accepted, progress, done (and the layer
  selected), a late or another make's message; a failed add and its
  timeout; not ready and can't be added; a selected layer filling the form,
  Update's params, Delete; a layer AI Chat wrote; an undo clearing the band
  and a drag following it; a late layer answer; preview paths outside the
  data folder dropped and a failed preview tried again; an unanswered ask; a
  project switch; the asks' numbering; and source checks of the Library and
  the page. `embed` tests: `features`. `kitty_langs_tests`: the pinned
  scroll's height with both feet.

Files: `src/kitty_anim.rs`, `src/kitty_anim_tests.rs`,
`ui/dialogs/kitty-animations.slint` (all ours), and small hooks:
`src/kitty_langs.rs` (`push_ask`), `src/embed.rs` (`features`,
`host.animations`, the reset on `open_project`), `src/lib.rs` (the modules,
`kitty_anim::wire`), `src/studio.rs` (`kitty_snap` is `pub(crate)`),
`ui/editor.slint`, `ui/app.slint` (the structs), `ui/workspace/seat.slint`,
`ui/workspace/media-pane.slint` (the tab, the groups, the page, the pinned
foot), `ui/dialogs/kitty-languages.slint` (`KittyAction` and `KittySwitch`
exported), `locales-kitty/*.json`.

Not in this round: the Inspector's "Edit animation" row (the tab opens a
selected layer by itself while it is up), Cancel while a block renders (the
engine has none), and picture settings.

### 17a. Black-box fix round 1

**On v0.2.14:** Parked with section 17.

- Previews: the data folder was taken three folders up from the project
  folder, but the Concat project sits in `<id>/p/<name>`, so every preview
  picture was dropped ("No preview for this one."). `data_root` now finds
  the `editor/projects` pair.
- Typing in a setting kept one key: the settings were a model inside
  `KittyAnimData`, set anew on every change, so the repeater rebuilt every
  Field and the one typed in lost its focus. They now have their own model,
  `Editor.kitty-anim-fields`, made once and changed row by row
  (`kitty_anim::sync_fields`).
- Section 16's `drag` guard no longer counts `divider_press`: upstream never
  clears it after a panel divider is let go, so after one divider drag every
  live edit was refused.

### 19c. Tab reaches every control on the page (2026-12-05)

**On v0.2.14:** Carried with section 19.

The page's own Flickable (above) was not enough: Tab still skipped Place,
Reset, Start, Use playhead, Length, Until the end and the preview's Play
whenever they were below the fold, and focus then fell out of the page, so
Add in the foot was never reached either. The cause is in Slint 1.18.1's
Tab walk: an item that is not visible may take focus only when the *first*
clipping element that hides it is a Flickable
(`ItemRc::is_visible_or_clipped_by_flickable`, which compares the item with
each clipping ancestor's clip, nearest first). Concat's `DialogSection`
clips its body (to fold it), and its `Field`, `ColourField` and
`SearchField` clip their text strip, so for every control below the fold
the first hiding element was one of those, never the page's Flickable.
Controls in view, and "Add as new" and Delete (which sat in no section),
worked, which is what the click-throughs saw.

- `ui/dialogs/kitty-anim-controls.slint` (ours): `KittyAnimSection`,
  `KittyAnimInput`, `KittyAnimColour` and `KittyAnimSearch`, drawn as
  Concat's non-folding `DialogSection`, `Field`, `ColourField` (no alpha,
  found colour or eyedropper) and `SearchField`, with nothing that clips: a
  text strip is a Flickable that never scrolls (its content is its own size,
  so the wheel goes on to the page and a press reaches the text), so the
  first hiding element is a Flickable and the walk goes on up to the page's.
  Slint then scrolls the page to the control (`try_scroll_into_visible`), at
  any window size.
- The page uses them in place of Concat's. A colour's words now sit over its
  field like the other settings' words, so a narrow panel no longer pushes
  the hex field and the swatch off its right edge. The text fields carry
  their words as their screen-reader name.
- Order: the search, the list, Play, each setting, Reset, Start, Use
  playhead, Length, Until the end, Try again, Add as new, Delete, then the
  foot's Add or Update; Shift+Tab goes back the same way. Focus shows as the
  accent border (fields) or the ring (list, buttons, switch, dropdown).
  Concat's own controls and the mouse are unchanged.
- Test: `kitty_anim_tests::nothing_between_a_control_and_the_page_scroll_clips`.

### 19d. A narrow panel, the keyboard and tooltips (2026-12-05)

**On v0.2.14:** Carried with section 19.

From the black-box run on the release branch (scenario T1, findings F1-F3):
with the Library panel dragged narrow, Start shrank to a sliver and "Until
the end" could not be reached; the main button showed no ring; Shift+Tab
skipped the groups and the Library tabs; a tooltip stayed up after its row
had scrolled away, and inside the Save window.

- Start wraps (`ui/dialogs/kitty-animations.slint`): Use playhead sits
  beside the field while the field keeps 80px, and under it otherwise. Its
  width is read from its words (a hidden Text, Concat's Button sizing), so
  the switch happens at the right width in every language. Our text field
  keeps 48px at the least (`kitty-anim-controls.slint`).
- Every row can be scrolled to: the page's scroll is sized from where its
  last row really ends (`content-bottom`, a zero-height mark at the end of
  the form, as laid out) as well as from its preferred height, which came
  out short in a narrow panel. Under the last row the scroll keeps padding
  the height of the Add bar, so a field Tab scrolls to never sits against
  the bar (`ui/workspace/media-pane.slint`).
- The ring on a main button (`KittyAction`, `ui/dialogs/kitty-languages.slint`,
  also Make on the Other languages page) is drawn 3px outside it: drawn on
  its edge, the accent ring vanished into the accent fill.
- Tab and Shift+Tab walk the groups and the Library tabs while the
  Animations tab is open. The groups are our own row, `KittyAnimGroupRow`
  (Concat's `CategoryRow`, drawn the same, with a focus, a ring and
  Space/Enter). Concat's `LibraryTab` (in `media-pane.slint`) gains a
  `keyboard` switch, a FocusScope under its press area and the same ring;
  the strip turns it on only on the Animations tab (`kitty-anim-keys`), so
  every other page keeps Concat's order. Concat's `CategoryRow` is
  unchanged.
- Tooltips: the page closes the bubble when it scrolls (the row under the
  pointer has moved), `app.slint` closes it when a sheet opens (the Save
  window covered the row), and `KittyAction` replaces or closes its bubble
  when its reason changes under the pointer ("wait" stayed up beside a
  button once the make had ended). Concat's `Tip` and `TooltipLayer` are
  unchanged.
- Tests: `kitty_anim_tests::a_narrow_panel_keeps_every_row_in_reach`,
  `the_groups_and_the_library_tabs_take_tab`, `tooltips_follow_the_page`.

## 20. Export says Save for a clip of the host's (2026-12-05)

**On v0.2.14:** Ported to v0.2.14 (the showing tab read from the document).

For a project that is a clip in Clips Kitty, the editor's Export writes the
edits back into that clip, so the words say Save: the top bar's button, the
sheet's title, its main button ("Save · ~33 MB"), the progress ("Saving ·
Rendering video"), Cancel, the finish ("Saved · 31 MB") and Save again, and
the notices. A whole video or a file of the person's own keeps Export, and
so does a language tab (its file is a video of its own; section 12).

- The host says which: `--export-save` (no value) at start, and `save: true`
  in `host.open_project` (both default to Export). `host.state`'s
  `features` lists `"save"` so a host can tell this build knows it.
  `embed::export_save`; `panes/export.rs` `saves` adds the language-tab
  rule and fills `ExportData.save`; `ui/dialogs/export.slint`,
  `ui/title-bar.slint` (`save`) and `ui/app.slint` read it.
- Words: `kitty.save.*` in `locales-kitty` (9 lines), each language's usual
  word for Save, taken from Concat's own `studio.save` and `common.saved`.
- Tests: `embed` (the target's `save`), `launch` (`--export-save`, once),
  `panes::export::a_clip_of_the_host_s_says_save`.
## 21. No voice models (Chatterbox and Kokoro)

**On v0.2.14:** New on v0.2.14 (was section 10 on `kitty/embed`).

Clips Kitty ships no voice model and downloads none (the owner's rule of
2026-11-12). Concat's text to speech is Chatterbox Turbo, fetched from
Hugging Face when a person presses Download in Settings > Speech, and read
with four stock voices carried in the program (`concat-speech/voices/`).
This build leaves both out:

- `src/crates/concat/Cargo.toml` turns on `concat-speech` with `beats`,
  `isolate` and `parakeet` only, not `chatterbox` and not `kokoro` (Concat
  v0.2.14 brought Kokoro back for many voices in eight languages). Without
  the features those modules (their download addresses included) and the
  stock voices are not compiled in; a read answers "The studio voice is not
  part of this build".
- `concat-speech/src/tts.rs`, `offered`: Chatterbox and Kokoro are each
  offered only in a build with its feature, so Settings > Speech lists no
  voice model to download (upstream offers them whatever the build).
  Its test reads `cfg!(feature = "chatterbox")` and `cfg!(feature = "kokoro")`.

Speech to text (whisper, and Parakeet since v0.2.14), voice isolation
(DeepFilterNet, carried in the program) and beats are not voices and stay.

## 22. Voice-over with Clips Kitty's voices (the Text to speech pane)

**New on v0.2.14** (branch `kitty/voiceover`, 2026-12-17).

Section 21 left Concat's Text to speech pane with no voice to read with:
it said "Download a voice model in Settings > Speech first." and Settings
offered none. While the Clips Kitty app offers its voices for the open
project, the pane now speaks with them instead: the app's built-in voice
(Kokoro, Piper as its fallback), the person's own Voicebox or VoiceStudio,
ElevenLabs on the person's own key, or their own voice app, whichever the
app lists. The pane makes a voice-over: each line of the script is spoken
as its own piece on a sound lane of its own, with captions timed to the
words, and a selected line can be redone alone. The work stays in the app:
the editor only asks, as on the Translate page (section 12) and the
Animations tab (section 19). No voice model is carried or downloaded, and
nothing is installed.

- **Where.** The pane itself (the tray's Text to speech, File > Text to
  speech, the Audio page's Voices shelf), both as the dock's pane
  (`workspace/speech-pane.slint`) and as the sheet in a narrow window
  (`SpeechDialog` in `dialogs/speech.slint`). Each shows
  `KittyVoiceForm` while `KittyVoice.offered`, else upstream's `SpeechForm`,
  unchanged. Without `--embed`, or with an app that sends no offer, the pane
  is upstream's.
- **Not a new family.** `concat-speech` is not touched: its `Family` enum
  (Chatterbox, Kokoro, System) and Settings > Speech stay upstream's, so a
  Concat port has nothing new to merge there. "Clips Kitty voices" is a mode
  of the pane: the form that shows in place of upstream's while the offer
  stands.
- **The form** (`ui/dialogs/kitty-voice.slint`, `KittyVoiceForm`): the
  script box (the hint "Each line becomes its own piece, so you can redo one
  line later."), then under "Clips Kitty voices": Voice from (the app's
  engines; one that can't speak now stays listed, with the app's reason under
  it, and is never swapped for another), the paid-service line for a paid
  engine ("ElevenLabs is a paid service. It uses your own account and
  credits."), Language (when there is more than one), Voice (voices that are
  not ready are greyed), "Finding voices…" or the app's reason there are
  none, Speed (hidden for an engine that takes none; held to the engine's
  range, with "ElevenLabs speaks between 0.7x and 1.2x." under it when that
  range is narrower), and the Captions switch (on; its tooltip "Adds captions
  timed to the spoken words, in your clip's caption style."). Under a rule:
  the error line with Try again, the progress (the app's stage, a real bar
  when the app gives a fraction), what the last make did, the app's note on
  it, and the one main button: Make voice-over, or Redo this line while a
  voice-over line is selected. The button's tooltip says what it does, and
  while it is off, why ("Type at least one line first.", "Pick a voice
  first.", "A voice-over is being made. Wait for it to finish."). Every
  control takes the keyboard and has an accessible name.
- **Redo this line.** While the pane is open, a 250 ms clock reads the
  timeline's selection (as the Animations tab does): one item whose
  `kittyVoice` names a line (its sound piece, or one of its captions, which
  stands for the sound piece with the same line id) turns the form to that
  line: its words in the box, its voice and speed picked. The form reads the
  line from the item itself; it does not ask the app for it. Letting go of
  the selection brings the script back as it was. The same line changed on
  the timeline (a redo, or that undone or done again) puts its new words in
  the box, keeping what the last redo said.
- **Never a stale line** (fix round bb:voice-1). Picking an engine asks its
  voices afresh (a voice app closed since its list came shows its reason,
  not its old voices) and clears what the last make said and its error. An
  `offer {available: true}` said again while offered (the app's Editor page
  shown again, after Settings) asks the options afresh and clears the error
  line, so a key added in Settings no longer leaves "Add your ElevenLabs
  key" showing.
- **Found by people using it** (fix round ux:voice).
  - *A closed voice app says so, and recovers.* An engine the app lists as
    ready whose strict voice list comes back empty with a code that is not
    `ok` (`voices {code: "not_running"}`: Voicebox closed) can't speak: its
    reason is the red line under Voice from with Try again (it was a grey
    line under Voice, with Voice: None), Make's tooltip names it instead of
    "Pick a voice first.", and Voice from shows it beside the engine. While
    the pane is open with such an engine picked, the app is asked again
    every 4 s (`RECHECK`; options, then that engine's voices), so the form
    turns ready soon after the app is opened (it still said closed 20 s
    later); opening the pane asks the options afresh. A paid engine is
    never asked about on its own (each ask would reach its service): Try
    again is there for it.
  - *Its name.* While the app offers its voices, the tray's speaker (and its
    overflow row), the pane's switcher, the pane's and the sheet's title
    say "Voice-over from text", and File's menu "Voice-over from text…"
    (`kitty.voice.tool`, `kitty.voice.menu`), so the tool is not taken for
    the Record Voiceover mic beside it. Upstream's names otherwise.
  - *The keyboard.* In the pane the fields scroll on their own
    (`VoiceScroll`) and the error, progress, the paid line and the main
    button stay pinned under them. Each control that takes the keyboard
    there (the script, the three dropdowns, the speed, Captions) scrolls
    itself into view (`reveal-at`). The speed is `VoiceSpeed`: the
    inspector's Rail, unchanged, inside a focus scope of ours that the arrow
    keys step (Page Up and Page Down by four steps, Home and End to the
    ends), with a focus ring.
  - *Screen readers.* `Select` (upstream's, patched) is a combo box named by
    its caller's new `name` and valued by the current option; the form names
    each by its row. The speed is a slider with its value, range, step and
    increment, decrement and set-value actions. The script's hint is its
    description. A language's name loses the bidi isolation marks the app
    wraps it in (read as "?English?").
  - *Cost and copies.* With a paid engine Make's tooltip adds "Each make
    uses ElevenLabs credits from your own account." (`kitty.voice.paidTip`)
    and the paid line sits beside the button; after a make, the same script
    (by its lines) adds "This script is already on the timeline. Pressing
    again adds another copy." (`kitty.voice.makeAgainTip`). It is not
    refused: a second copy may be wanted.
- **The state** is in Rust (`src/kitty_voice.rs`), a reducer with the clock
  and the timeline (`Ctx`: the playhead, whether the pane is open, the one
  voice-over line selected) passed in, kept for the life of the process.
  Nothing is written to disk. Another project (`host.open_project`) resets
  it, keeping only the script being written and the Captions switch.
- **The bridge.** The asks go in `host.state`'s `asks`, the same list and
  numbering as Translate's (`kitty_langs::push_ask`):
  - `voice.options {locale}` each time the form comes into view (a voice app
    opened since, or a key added, then shows as ready), on Try again, and
    when the offer comes (15 s);
  - `voice.voices {engine, language}` once per engine and language (15 s;
    asked again after new options);
  - `voice.make {lines, engine, voice, language, speed, start, captions}`:
    the script's lines (split on line breaks, trimmed, blank ones dropped; 60
    lines at most, 5000 characters a line, else the form says so and asks
    nothing), `start` the playhead in seconds;
  - `voice.redo {item, line, take, text, engine, voice, language, speed}`:
    `item` the sound piece's id, `line` and `take` from its `kittyVoice`,
    `text` the box's words as one line.

  Make and redo are answered `accepted` in 30 s (then no limit), then
  `progress`, then `done` or `failed`.
  - `host.voice {project, kind, ...}`: the host's answers, one a call,
    answered `{}` (applied on the event loop's thread). Kinds: `offer
    {available}`, `options {re, engines: [{id, name, ready, code, message,
    paid, pace, speed: {min, max}}], engine, languages: [{code, name}],
    language, speed: {min, max}}` (`engine` and `language` are the person's
    usual ones; a pick the new list still has is kept), `voices {re, engine,
    language, voices: [{id, label, detail, ready}], default, message, code}`,
    `line {item, text}` (an older bridge's; it only fills an empty box),
    `accepted {re}`, `progress {re?, stage: speaking | timing | placing,
    line, lines, text, fraction}` (the stage is worded by the form, "Speaking
    line 2 of 3"; any other stage shows `text`), `done {re, action: make |
    redo, lines, start, text, note, overlap}` (`text` replaces the form's
    "Added the voice-over at 4.25 s. Lines: 3." when given; `note` is shown
    under it; `overlap` adds "Your clip's own captions show at the same time.
    Turn one caption lane off on the timeline if both show."), `failed {re?,
    text, code, retry}` (the app's sentence as it is: "Open Voicebox to use
    it.", "ElevenLabs did not accept your key. Check it in Settings > Voice.";
    `retry` offers Try again: section 23). Refused: a `project` that is not the open
    project's folder (`not the open project`), an unknown kind, a wrong type,
    a string over 2000 characters, more than 16 engines, 300 languages or 300
    voices, a speed range that is not `0 < min <= max` (`bad message:
    <field>`).
  - An ask with no answer in its time shows "Clips Kitty did not answer. Try
    again."; an answer that comes later is ignored. The offer going stops a
    make that was waiting on it.
  - The host puts the lines in through `host.live_apply` (section 16): a
    voice-over, and a redo of one line, is one undo step.
  - `host.state`'s `project` has `playhead`, the playhead in seconds as the
    window last showed it (read by the same clock while the host offers its
    voices; null otherwise), so a voice-over made from elsewhere (AI Chat)
    can start at the playhead too.
  - `host.state` says `"features": ["languages", "live", "outside",
    "animations", "save", "voice", "voice-retry"]` (the last: section 23);
    `hostApi` stays 3.
- **What the app writes** (for reference; the editor only reads
  `kittyVoice.line`, `take`, `text`, `voice`, `language` and `speed`): each
  line's sound piece and its caption titles carry `kittyVoice {take, line,
  text, voice, language, speed}`; the captions are heard in their line's
  piece (so Concat keeps them with it when it is moved, trimmed or cut) and
  carry their timed words. `kittyPatch` keeps the key and resolves the
  caption's `heard.clip` to a piece made in the same patch (test below).
- **Words.** `kitty.voice.*` in `locales-kitty/<code>.json` (45 lines; en is
  the inventory, the other 25 AI-made). The form has no literal words, and
  no em dash.
- **Tests.** `src/kitty_voice_tests.rs`: every message kind parsed and every
  refusal; another project refused; nothing asked before the offer; the
  options pick the host's engine, language and voice, and a new answer keeps
  the picks it still lists; an engine that is not ready stays picked and
  says why; a paid engine's line and its speed range; a voice list asked once
  per engine and language; a voice that is not ready not picked; Make's
  params (lines, playhead, captions), its refusals (empty, too many lines, a
  long line), accepted, progress, done, failed and the host's own words; an
  unanswered make and options, and a late answer; a selected line turning the
  form to redo, its params, and letting go; a line of another engine; the
  line read from `kittyVoice`; the offer going and a project switch; source
  checks (the form's words are `kitty.voice.` lines, both the pane and the
  sheet show the form only while offered, `concat-speech` has no host
  family). `embed` tests: `features`. `concat-doc/tests/kitty_patch.rs`: a
  voice-over line put as one patch, its caption heard in the new piece by its
  `new:` name, its timed words and `kittyVoice` kept.

Files: `src/kitty_voice.rs`, `src/kitty_voice_tests.rs`,
`ui/dialogs/kitty-voice.slint` (all ours), and small hooks: `src/embed.rs`
(`features`, `host.voice`, the reset on `open_project`, `project.playhead`),
`src/lib.rs` (the modules, `kitty_voice::wire`), `ui/dialogs/speech.slint`
(`SpeechDialog` picks the form; its title), `ui/workspace/speech-pane.slint`
(the pane picks the form; its title), `ui/app.slint` (the global and the
struct), `locales-kitty/*.json`, and the test in
`concat-doc/tests/kitty_patch.rs`. Fix round ux:voice adds: the tool's name
in `ui/timeline/tray.slint`, `ui/workspace/timeline-pane.slint`,
`ui/workspace/pane-switcher.slint` and `src/studio/keyframes.rs` (File's
row); `ui/primitives/select.slint` (`name`, `has-focus`, the combo box
role); `ui/dialogs/kitty-languages.slint` (`KittySwitch.has-focus`).

### 22a. Fix round ux:voice-2 (2026-12-18)

- **Tab reaches every field.** `VoiceScroll` (the pane's scrolled fields)
  holds them in a `Flickable` (not interactive: the wheel and the keyboard
  scroll it, a drag over the script is a selection) instead of a clipped
  `Rectangle`. Slint's Tab passes over a control a clip hides unless that
  clip is a Flickable's (`is_visible_or_clipped_by_flickable`), so with a
  tall script box Tab went from Script straight to Make voice-over. Now the
  order is Script, Voice from, (Try again while a voice app is closed),
  Language, Voice, Speed, Captions, Make voice-over, and Shift+Tab the exact
  reverse; each field still scrolls itself into view (`reveal-at`), and Make
  stays pinned.
- **A voice app closed since says so in Voice from.** While the pane is open
  and the picked voice can speak, the options are asked again quietly every
  `RECHECK` (4 s): the host answers from its own settings and a look at the
  voice apps on this PC (never a paid service). A quiet answer with the same
  engines and languages changes nothing and asks no voice list; one with a
  changed engine is taken as any options answer, so Voicebox's row shows
  "Open Voicebox to use it." beside it. A quiet ask with no answer gives up
  silently. A paid engine that can't speak is still left to Try again.
- **A voice-over taken back is no longer "added".** `Ctx.voice_pieces` counts
  the voice-over sound pieces on the showing tab; after a make the first
  count is kept, and fewer than that (Ctrl+Z) clears "Added the voice-over
  at ...", its note, and Make's "the same script adds another copy".
- **Other languages: fresh Voice lists.** The lists are asked again when the
  page is shown and when the host says its offer again (the app's Editor
  page shown again, after Settings > Voice perhaps), never on a clock, so a
  new usual voice or ElevenLabs key shows without reopening the clip.
- **Other languages: what Make makes.** Above Make language tabs: "Makes:
  Italian (Italiano), Spanish (Español)." naming every ticked language
  without a tab, also one ticked in an earlier session and scrolled out of
  sight (the picks are kept, never dropped). The options may carry `paid:
  {name, characters}` (a dub spoken by a paid service, and about how many
  characters one language's dub sends); with Dub the voice on, the line adds
  "The dub sends about N characters to ElevenLabs." (N = characters times
  the ticked languages that can be dubbed). `KittyLangsData.makes`.
- **Words.** `kitty.languages.makes`, `kitty.languages.makesPaid` in all 27
  locale files.
- **Tests.** `kitty_voice_tests.rs`: the Flickable (source); a quiet look
  names a voice app closed since, changes nothing when nothing changed, and
  says nothing when unanswered; a paid engine's list is never polled; a
  voice-over taken back no longer says it was added. `kitty_langs_tests.rs`:
  what Make makes (hidden ticks named, the paid line, a bad `paid` refused,
  the line above Make); the lists asked again on show and on the offer said
  again, never on the clock.

### 22b. Fix round fix:voice-fix-1 (2026-12-18)

- **Even Loudness (`concat.clip-loudness`).** A new built-in sound package:
  one fixed gain (`gain`, -24 to +24 dB) and a limiter at -1.5 dB run at
  192 kHz with its look-ahead given back (`latency=1`), then a hard ceiling
  at the same -1.5 dB (`asoftclip=type=hard`, no state), since a piece starts
  with the limiter at rest. Measured in a headless Save of a clip cut every
  2.5 s: the same loudness as the uncut Save (-14.8 LUFS), never more than
  0.6 LU apart at any 0.1 s reading (a per-piece loudnorm was up to 6.5 LU).
  Two cuts still peak at +0.1 dBFS: not this chain, but the export summing
  the two pieces for about 5 to 25 ms after every seam (twice the level
  there, with no effect on the pieces too), an upstream export matter left
  for its own fix. The host puts it on
  every piece of a clip's main lane shown straight from the source, with the
  gain it measured once for the whole clip, so a cut (which copies a piece's
  effects) keeps the same treatment on both sides. `concat.loudness` is a
  one-pass loudnorm that levels each piece on its own, which jumped by up to
  6 LU at every cut and let peaks over -1 dBTP through just after one. The
  package is in the Library's sound shelf like any other; only its name and
  description are words, which packages keep in English as all built-ins do.
- **A voice-over is "added" until it is taken back, whichever tab shows.**
  `Ctx.voice_pieces` counts the voice-over pieces on every tab, not the
  showing one, so turning to a language tab (which never copies a
  voice-over) no longer reads as Ctrl+Z.

- **A tooltip that is up follows its button** (2026-12-24). Resting on Make
  while a voice-over was made, it went on saying "is being made" after.
  `VoiceAction` in `ui/dialogs/kitty-voice.slint`.

Not in this round: recording or cloning a voice (upstream's own Voice-over
recording, `panes/voiceover.rs`, is unchanged), Cancel while the app speaks
(the app has none yet), and starting from a selected title's start (the
voice-over starts at the playhead).

## 23. Voice-over: Try again makes it again

**New** (branch `kitty/next`, 2026-12-21). Try again in the Voice-over pane
only read the options and voices again, so after a failed make (no credits,
a refused key, a voice app that broke) the message went away and nothing was
made.

- **What it does.** `Page.error` carries a `Retry`: `No` (not offered),
  `Refresh` (reads the options and voices again, as before) or `Again`. The
  host's `retry: true` on a failed make or redo means `Again`; on anything
  else, and for an ask that had no answer, `Refresh`. `Again` asks
  `voice.make` or `voice.redo` once more from the form as it is now (words,
  voice, playhead), behind the same checks as the main button.
- **One press, one ask.** While a make is under way a press does nothing.
  With a voice that can't speak (closed since, a key taken out) it reads the
  voice's state and makes nothing. When another line was picked while a make
  or redo was under way, its failure offers no Try again: it would speak, and
  charge for, something else.
- **The tooltip** is then the main button's: what it makes, and with a paid
  voice "Each make uses ElevenLabs credits from your own account."
  (`KittyVoiceData.retry-tip`; no new words.)
- **The feature word** `voice-retry` in `host.state`'s `features`. A host sends
  `retry: true` for a failed make only to an editor that says it.
- **"Finding voices..." for good.** Try again removed the voice list while a
  quiet look (22a) was out; that look's unchanged answer was dropped and
  nobody asked for the list again. `ask_options` now turns a waiting quiet
  ask into a full one, so its answer asks for the voices.
- **Tests.** `kitty_voice_tests.rs`, "Try again makes it again"; `embed` tests:
  `features`.

Files: `src/kitty_voice.rs`, `src/kitty_voice_tests.rs`,
`ui/dialogs/kitty-voice.slint`, `src/embed.rs` (`features`).

## 24. The large files follow Clips Kitty's own (`CLIPS_KITTY_EDITOR_DATA`)

**New** (branch `kitty/next`, 2026-12-21). Clips Kitty can move its files to
another drive; the editor's models, voices, sounds, caches and logs (up to
about 3 GB in `%LOCALAPPDATA%\com.clipskitty.editor`) stayed behind.

- **The variable.** `AppDirs::locate` takes `CLIPS_KITTY_EDITOR_DATA` as `data`
  when it is an absolute path and `CLIPS_KITTY_HOST` is `1` (Clips Kitty
  started this process). Otherwise nothing changes. `config` (settings,
  recents, installed effects and caption styles) stays in `%APPDATA%`. The
  export's worker is a child process and inherits both. An editor that an AI
  app starts itself (`--mcp window`) has neither: it only passes calls to the
  window, which has them.
- **The host moves the files**, with the editor closed: every folder of
  `DATA_FOLDERS` (`dirs.rs`). `caption-previews`, also in `data`, is a cache
  the editor draws again. The editor moves nothing itself.
- **Projects keep their sounds.** A project names a sound of the Audio page by
  its full path in `data`. On open, a path inside a folder called
  `com.clipskitty.editor` or `editor-data`, under one of `DATA_FOLDERS`, whose
  file is gone, is read as the same file in the current `data` when it is
  there (`kitty_data::follow`): after a move, on to a third drive, and back.
  A file still in its old place, and every other file, is left alone. The
  change is part of the document as opened, and on disk with the next save.
- **Tests.** `kitty_data.rs`, run by the build's `concat-host kitty_` line.

Files: `concat-host/src/kitty_data.rs` (ours), and hooks in
`concat-host/src/dirs.rs` (`locate`; `by_convention` is Concat's `locate`),
`concat-host/src/session.rs` (`open`, `ORIGIN`) and `concat-host/src/lib.rs`.

## 25. A build that says when a test failed

**New** (branch `kitty/next`, 2026-12-21). `build-windows.yml` ran the tests
with `continue-on-error` and nothing read the result, so a failed test, or one
that did not compile, left the run green.

- The tests still never stop the bundle: it is staged and uploaded, and the
  last step then ends the run red when the tests or the smoke test failed.
- A test line that matches no test counts as failed too (a renamed module
  would otherwise pass for ever).
- The run's summary names each failed line.
- `prefs::` and `concat-host kitty_` joined the list.

## 26. The picture as it is in the source

**New** (branch `kitty/next`, 2026-12-21). A saved clip was softer than the
video it came from, and about two steps of 255 darker everywhere. Nothing here
sharpens or colours: the picture is only kept.

- **Brightness and colour.** The decoder's `scale` turned YUV into RGB with
  swscale's quick path, which loses about two steps. It now has
  `accurate_rnd+full_chroma_int` (`EXACT`), for every picture but one that is
  playing (below).
- **While it plays** (branch `kitty/last`, 2026-12-24). The exact way costs
  about four times the processor of the quick one: 0.64 of a core against 0.15
  for a 1080p picture at 60 a second. Concat's own repair (#1137, taken over
  early) keeps the quick way for a picture at its own size, calling it right
  there; measured, it is not: a grey comes out half a step to a step dark and
  colours one to one and a half, and out of NV12, what a graphics device hands
  back, two. So a plain 4:2:0 picture at its own size goes the quick way only
  while it plays (`DecodeOptions::quick`, `quick` in `decode.rs`), NV12 laid
  out as YUV420P first, which is cheaper too. No part of a real picture moves by
  more than 4 of 255, so stopping shows no jump. A resized picture, a paused,
  stepped or scrubbed one, and every export stay exact.
  `FrameRequest::quick` and `SourceKey::quick` keep the two apart in the
  pool: an exact picture at hand serves playing, never the other way about.
  One decoder does both (`Decoder::set_quick`, `Reader::take`), so neither
  play nor pause opens a second. Pausing asks for the picture again
  (`Studio::play_toggle`), which also swaps a proxy's picture for the file's.
- **Softness.** A cropped box is made larger by the decoder (`concat-export`
  `fitted_size`). A picture made larger now goes through lanczos; one made
  smaller, or kept, keeps bilinear.
- **Speed.** For plain 4:2:0 the enlarging is a step of its own before the
  change to RGB, which is the slow half. A small webcam is a corner of a picture
  4320 pixels wide, so the export says which part the crop leaves (`seen`,
  `DecodeOptions::shown`) and the decoder hands over only that part and 16
  pixels round it; `only_seen` counts the crop from there. Far less is copied to
  the graphics card. Not for a cutout or a stabilized clip, nor in the preview.
- **The colour between the two steps.** A `scale` step does not hand the
  frame's matrix on, and the next one then reads BT.709 as BT.601 (colours 4 %
  paler, a step darker). Both steps name the file's own (`plain_tags`).
- **The host's part.** The graphics card then places that box, and at a fraction
  of a pixel it softens it again. Clips Kitty gives its boxes whole pixels at
  the size `fitted_size` makes (`kitty_editor/sections.py` `_whole_pixels`): a
  change to `fitted_size` or to `Geometry::of` must be carried there.
- **Left as it was.** A whole picture drawn larger by its scale is decoded at
  the file's own size and enlarged by the graphics card, bilinear.
- **Tests.** `concat-media decode::tests` and `pool::tests`, and
  `concat-export a_part_of_the_picture`, in the build's list.

Files: `concat-media/src/decode.rs` (`EXACT`, `fit`, `quick`, `plain_tags`,
`seen`, `DecodeOptions::shown`, `DecodeOptions::quick` and `video_filter`'s
`source`; its tests quote the filter), `concat-media/src/pool.rs` (`quick`,
`Reader::take`), `concat-export/src/lib.rs` (`shown` where a clip's decoder is
opened, `only_seen` where its frame is drawn, `preview_sources_of`'s
`moving`), `concat-host/src/preview.rs` (`moving` handed on, and to what is
decoded ahead), `concat/src/studio/monitor.rs` (`play_toggle`).

## 27. Taken early from Concat (2026-12-24)

Repairs Concat made after v0.2.14, taken over from its `main` one by one
(`git cherry-pick -x`, its authors kept) for the release before the next
update. **At the next update they come in by themselves: take Concat's side
wherever one of these clashes, and delete this section.**

In: 2753e27f, 9208c30b, 07ba3344, 01e38cd3, b8949e61, 4022a37b, acba5a0d,
e89c408f, 55400622, fcb9e871, 2d5dc304, d34084d2, f02ef0a4, 25924574,
dc81cdbd, ce3af05e, 3188d86c. Five of them met something of ours or something
this version has not got:

- d34084d2: only `clips::SHORTFALL` is made public; `heard::plays` and `shows`
  are not in this version.
- dc81cdbd (#1137): our `fit` (section 26) already scaled every resized
  picture exactly; its test and its reason are taken.
- acba5a0d (#965): its trim of several clips is a batch, which our linked clips
  now look into (section 10).
- ce3af05e: our `pub(crate)` on the function stays.
- 3188d86c: without `JobStage::Fetching`, which this version has not got.

Left out:

- 42b7f9f0 (#967), taken and taken back: Duplicate settles twice under one
  name, the copies and then their names, and with it the second settle undoes
  the copies.
- 5c46fc6c and 4fdaf9cc on top of it: section 10 already does this for linked
  captions, in the same lines.
- db96e9c7: rewrites the closing of a project where our `--embed` close is.
- e43f45b6: needs 9674a228, which brings a copy of wgpu-core.
- 57f2a8b9: changes what a word is, which our caption lists go by; needs a
  crate this version has not got.
- bc412e28: the fault is not in this version.

## The project model (v0.2.14)

Concat v0.2.13 replaced the project file: every crate reads `concat-doc`'s
document (whole ticks, typed ids, lanes in order by key), saved as
`project.concat`, with `concat.json` keeping only the name and frame. A 3.0
project (Clips Kitty Editor 0.2.12) is converted on first open by Concat's
own importer, which keeps the original as `concat.earlier.json`. This build
adds three things of its own on top:

- **Our keys.** `kittyRole`, `kittyTimeLink`, `kittyLookLink`,
  `kittyReframe`, `kittyAnimation`, `kittyBlend`, `kittyWas` and
  `kittyPhonePreview` keep the names and values they had in 3.0, as unknown
  fields of a record's residual, which every edit keeps.
  `concat-doc/src/kitty.rs` (ours) reads and writes them (`get`, `get_str`,
  `set`, `lift`, `all`), the top level first, then the importer's
  `imported` field. `serde_json` became a dependency of `concat-doc` for it.
- **The conversion of a 3.0 project** (`concat-import/src/kitty.rs`, ours;
  one call in `import` before the document is made, and one hook in
  `timeline.rs`), on every path that converts (the window, `--embed`, the
  headless API and the MCP server): every `kitty*` key lifted out of
  `imported` to the record's top level; each sequence stamped `kittyWas`
  with its timeline's id in the 3.0 file, so Clips Kitty can move the ids
  it stored (a language's tab, the source tab) to the new ones; the extra
  lanes the importer makes for clips that overlapped on one track keep that
  track's keys (`ours_only`); and the notes that only said one of our keys
  was kept are dropped, so the earlier-project notice counts real
  approximations only. Tests: `concat-import` `kitty::tests` (a 3.0
  project with two timelines and an overflow lane).
- **`kittyPatch` v2** (`concat-doc/src/file/kitty_patch.rs`, ours; hooks:
  the `Command::KittyPatch` variant, its label and its arm in
  `commands/mod.rs`, `Draft::minted` and `Draft::kitty_raise_mint` in `document.rs`, the module line in
  `file/mod.rs`, the variant's two names in the window's `studio.rs`, and
  the wire's `kittyPatch` in `concat-api/src/wire.rs`). The records Clips
  Kitty changed, in `project.concat`'s own form, put and taken away as one
  edit and one undo step:

  ```
  {"op":"kittyPatch",
   "document":  {"kittyPhonePreview": "tiktok"},
   "media":     {"put": {"<id>|new:<n>": <record> | {"$probe": path}}, "remove": [ids]},
   "sequences": {"put": {...}, "remove": [ids], "tabs": [ids], "showing": id},
   "lanes":     {"put": {...}, "remove": [ids]},
   "items":     {"put": {...}, "remove": [ids]}}
  ```

  The draft is written as the file writes it, the patch laid over it, and
  the result read back by the file's own reader, so a record settles
  exactly as a saved one does. All or nothing: a reference to nothing, a
  piece left on a lane taken away, or anything the reader set aside or
  put right refuses the whole patch with its words, but one: an effect or
  mask id Clips Kitty names with its own writer (`fx7.3`, `mk7.1`) raises
  that writer's count on the way back, and the draft takes the raised
  count (`Draft::kitty_raise_mint`, `RAISED_NOTE` in `file/mod.rs`)
  instead of refusing. `new:` names are
  minted per table in the order media, sequences, lanes, items (sorted
  within each) and resolved in `lane.sequence`, `item.lane`,
  `content.media.media`, `content.nest.sequence`, `heard.clip`, `link.*`
  and the view's tabs; the command's `minted` is in that order and the
  live answer's `made` pairs them. A caption heard in a piece the patch
  takes away and does not put again stops being heard and stays where it
  is (upstream takes it away with its piece); Clips Kitty puts a changed
  piece on its own id, so its captions follow it. A caption the patch
  itself moves while its piece stays is placed by hand from then on.
  `document` sets only `kitty*` fields. The wire's `kittyPatch` (an
  automation or MCP `edit.apply`) is made only in a process started with
  `CLIPS_KITTY_HOST=1`; `host.live_apply` takes it from the host it is
  embedded in. Tests: `concat-doc/tests/kitty_patch.rs`.

What a 3.0 project keeps, record by record: media, timelines (as sequences
and tabs, the showing one too), tracks (as lanes, with their kitty keys),
every clip with its keys, words, styles, masks, effects and sound, fonts,
cover and the document's own keys. Converting it again is never needed:
`concat.earlier.json` is the original, never replaced.

## Updating from Concat

How the fork takes Concat's fixes: merge the release tag into the embed base (`kitty/embed`, since v0.2.14 `kitty/port-base`)
(a merge commit, never a rebase), resolve with this file as the map, build
on Actions, and try it inside Clips Kitty (open a clip, type in a caption,
split, delete, export). `upstream-check.yml` (section 8) tries the merge and
the build weekly and says when one is waiting.

### Updated to v0.2.14 (2026-12-10, branches `kitty/port-base` and `kitty/concat-port`)

| | |
|---|---|
| Upstream taken | `v0.2.14` (ef21b152, 2026-12-07): 260 commits after v0.2.12 (179 to v0.2.13, 81 more), 1,132 files. The project model above; caption lanes, heard captions, caption style cards and a Captions tab of the Library; exports in a worker process; Sharp export upstream (#989); Kokoro voices; Parakeet captions; Rust 1.95, Slint 1.19.1 |
| How | `kitty/port-base` = v0.2.14 merged into `kitty/concat-embed` (v0.2.13 + embed); 8 files conflicted (the phone shell's branches, the voice models, the captions sheet). Then `kitty/port-base` merged into `kitty/concat-port` (= `kitty/combined` a7ae7141, the 3.0 editor); 23 files conflicted, 7 of them the deleted `concat-project` crate and the phone shell. Merge commits only |
| Ported | sections 12, 13, 15, 16, 19, 20, the conversion of 3.0 projects and `kittyPatch` v2 (above) |
| Ported later | section 10 (time and look links): `concat-doc/src/commands/kitty_links.rs`, see section 10 |
| Parked | section 18 (snap guide and end cap): their code is in `kitty-parked/` (not compiled) or in `kitty/combined`'s history; every key they read is kept on the records |
| Dropped | Sharp export (upstream does it), the caption lane tolerance (ticks), the phone shell's hooks |
| Removed | the reframe helpers' outside notice and every mention of that project, from code, this file and THIRD_PARTY_NOTICES.md (the owner's decision of 2026-12-07); the fork's reframe code is its own Rust, so no licence file is owed. One commit message of 3.0's history (a28ecfe4) still names it; history is not rewritten |

Every file `kitty/combined` changed against `kitty/embed`, and where it went:

| File | Section | On v0.2.14 |
|---|---|---|
| `.gitattributes` | 8 | kept |
| `.github/README.md` | 1 | now `README.md` |
| `.github/workflows/build-windows.yml` | 8 | kept; test list updated |
| `.github/workflows/ci.yml` | 8 | kept |
| `.github/workflows/upstream-check.yml` | 8 | kept |
| `PATCHES.md` | - | updated |
| `README.md` | 1 | kept |
| `THIRD_PARTY_NOTICES.md` | 11 | reframe notice removed |
| `docs/CONCAT-README.md` | 1 | kept |
| `scripts/language-names.mjs` | 13 | kept |
| `scripts/locales.py` | 12 | kept |
| `concat-api/src/lib.rs` | 17 | upstream's file taken; `Api::lend` + its test added (no WindowLink) |
| `concat-cli/src/main.rs` | 6 | kept |
| `concat-core/src/timeline.rs` | 15 | kept |
| `concat-export/src/flatten.rs` | 15 | ported (blend hook on doc items) |
| `concat-export/src/kitty_blend.rs` | 15 | ported |
| `concat-export/src/lib.rs` | 11, 15 | blend module kept; sharp export test dropped |
| `concat-export/src/resolve.rs` | 11 | dropped: upstream #989 |
| `concat-host/src/session.rs` | 16, 17 | `snapshot` dropped (the document is a cheap copy); `kitty_snapshot` added for 17 |
| `concat-mcp/src/backend.rs` | 17 | kept (words only) |
| `concat-project/src/commands/clips.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-project/src/commands/mod.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-project/src/commands/properties.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-project/src/doc.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-project/src/editor.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-project/src/kitty_patch.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-project/src/kitty_patch_tests.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-project/src/lib.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-project/src/links.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-project/src/links_tests.rs` | 10, 16 | dropped with the crate; `links.rs` rewritten as concat-doc `commands/kitty_links.rs`, `kitty_patch.rs` as concat-doc `file/kitty_patch.rs` |
| `concat-render/src/gpu.rs` | 15 | kept |
| `concat-render/src/gpu/kitty_tests.rs` | 15 | kept |
| `concat-render/src/kitty_display.rs` | 15 | kept |
| `concat-render/src/lib.rs` | 15 | kept |
| `concat-render/src/reference.rs` | 15 | kept |
| `concat-server/src/json.rs` | 17 | kept (the gate's hook, used by 17) |
| `concat-server/src/lib.rs` | 17 | kept (as above) |
| `concat/language-names.json` | 13 | kept |
| `concat/locales-kitty/*.json (27)` | 12, 19, 20 | kept |
| `concat/src/embed.rs` | 6, 12, 16, 17, 19 | kept; `host.set_outside` and `outside` in features back |
| `concat/src/i18n.rs` | 13 | kept |
| `concat/src/kitty-allowed-ops.txt` | 17 | parked; 17 is back without an op list |
| `concat/src/kitty_anim.rs` | 19 | ported |
| `concat/src/kitty_anim_tests.rs` | 19 | kept |
| `concat/src/kitty_i18n.rs` | 12 | kept |
| `concat/src/kitty_langs.rs` | 12 | kept |
| `concat/src/kitty_langs_tests.rs` | 12 | kept |
| `concat/src/kitty_live.rs` | 16 | ported |
| `concat/src/kitty_outside.rs` | 17 | back, rewritten (gate answers through 16; no WindowLink, op list or pace) |
| `concat/src/language_names.rs` | 13 | kept |
| `concat/src/launch.rs` | 6, 20 | kept |
| `concat/src/lib.rs` | 12-19 | kept for 12, 13, 16, 17, 19 |
| `concat/src/panes/captions.rs` | 13 | kept |
| `concat/src/panes/export.rs` | 6, 20 | ported (showing tab from the document) |
| `concat/src/panes/monitor.rs` | 11 | upstream's taken; a paused frame asks for the outside |
| `concat/src/panes/settings.rs` | 13 | kept |
| `concat/src/phone.rs` | 14 | parked |
| `concat/src/phone_fixture.json` | 14 | parked |
| `concat/src/phone_tests.rs` | 14 | parked |
| `concat/src/prefs.rs` | 14 | kept (`phone_preview` setting, unused until 14 is ported) |
| `concat/src/studio.rs` | 11, 13, 14, 16, 18 | upstream's taken; `Models::languages`, `same_folder`, KittyPatch names re-added |
| `concat/src/studio/edit.rs` | 16, 18 | upstream's taken; `try_apply` re-added; snap guide parked |
| `concat/src/studio/gestures.rs` | 11, 18 | upstream's taken; `Gesture::Reframe` in two matches; 18 parked |
| `concat/src/studio/ghost.rs` | 11 | back, on doc_view |
| `concat/src/studio/keyboard.rs` | 11 | upstream's taken; Automatic framing's action |
| `concat/src/studio/keyframes.rs` | 11, 13 | upstream's taken; languages relabel and the reframe row re-added |
| `concat/src/studio/kitty_snap.rs` | 18 | parked |
| `concat/src/studio/project_files.rs` | 14, 18 | parked (upstream's taken) |
| `concat/src/studio/publish.rs` | 6, 14, 16, 17, 18 | upstream's taken; revision observe, outside note and ghost re-added; snap guide parked |
| `concat/src/studio/reframe.rs` | 11 | back, on doc_view / concat-doc |
| `concat/src/studio/reframe_tests.rs` | 11 | back, on `doc_view::bench` |
| `concat/src/studio/stage.rs` | 11, 14 | upstream's taken; the reframe slide's press, drag and release |
| `concat/ui/app.slint` | 12, 19 | kept |
| `concat/ui/dialogs/captions.slint` | 9 | kept on upstream's moved box |
| `concat/ui/dialogs/export.slint` | 6, 20 | kept |
| `concat/ui/dialogs/kitty-anim-controls.slint` | 19 | kept |
| `concat/ui/dialogs/kitty-animations.slint` | 19 | kept |
| `concat/ui/dialogs/kitty-languages.slint` | 12 | kept |
| `concat/ui/dialogs/settings.slint` | 6, 13 | kept |
| `concat/ui/editor.slint` | 11, 12, 14, 18, 19 | kept (parked features' properties stay unset) |
| `concat/ui/icons.slint` | 12, 19 | kept |
| `concat/ui/phone/editor.slint` | 14 | dropped (upstream removed the phone shell) |
| `concat/ui/primitives/modal.slint` | 13 | kept beside upstream's `choice-enabled` |
| `concat/ui/primitives/select.slint` | 13 | kept |
| `concat/ui/timeline/lanes.slint` | 18 | kept, unset (snap guide parked) |
| `concat/ui/timeline/model.slint` | 18 | kept, unset |
| `concat/ui/title-bar.slint` | 20 | kept |
| `concat/ui/workspace/media-pane.slint` | 12, 19 | ported (Other languages under the Captions tab) |
| `concat/ui/workspace/phone-layer.slint` | 14 | kept, unset |
| `concat/ui/workspace/preview-pane.slint` | 11, 14 | kept; the faded outside set again; the phone picker row taken out |
| `concat/ui/workspace/seat.slint` | 11, 14 | kept |
| `concat/ui/workspace/timeline-pane.slint` | 18 | kept |

### Updated to v0.2.13 (2026-11-30, branch `kitty/concat-embed`)

| | |
|---|---|
| Upstream taken | `v0.2.13` (0fab8e2f, 2026-11-27): 179 commits, 862 files. The big one: `concat-project` is gone; every crate reads `concat-doc`'s document (whole ticks, typed ids), saved as `project.concat` beside a `concat.json` that now holds only the name and frame. A project of an earlier build is imported on open (its manifest kept as `concat.earlier.json`), Clips Kitty's own clip keys (`kittyRole`, `kittyTimeLink`, `kittyLookLink`, `kittyBlend`) carried over as unread fields |
| Conflicted | 15 files on `kitty/embed`: 12 content (session, lib, export, settings, start, platform, prefs, edit, keyframes, project_files, speech.slint, start.slint) and 3 of ours in the removed `concat-project` (the caption lane tolerance, which concat-doc's ticks make unneeded: section 9) |
| Also changed | the launch screen's new "Concat Hub" card hidden (section 5); concat-doc's and the import's messages naming Concat say this build's name (section 1); Chatterbox left out (now section 21); two compile fixes the merge needed (`publish.rs`, the embedded server's start in `settings.rs`) |
| Wall time | about 25 minutes for the merge and the resolutions; 2 builds on Actions (the first stopped on 3 compile errors, 11 minutes; run 46576103778 at aae81039 green, 68 minutes with its tests and the smoke run); a headless smoke run of Clips Kitty's own build path (make a clip's project, open it, split, change a volume, export: passed) |
| Not done | `kitty/combined`'s feature branches (linked clips, display-gamma layers, reframe, phone preview, Other languages) are written against `concat-project` and must be ported to `concat-doc` before they can sit on v0.2.13; and the Clips Kitty app reads and writes `concat.json`'s timelines itself, which v0.2.13 no longer keeps there. The v0.2.14 port above did both |

### First trial: v0.2.12 (2026-11-20)

| | |
|---|---|
| Upstream taken | `v0.2.12` (995b2054, 2026-11-19): 78 commits after v0.2.11, of which 52 were new to this fork (it was cut from `main` at a7cda105, 26 commits after v0.2.11) |
| Files both sides had changed | 25 (Rust, Slint, the CI files and scripts) |
| Merged by Git on its own | 23 of them |
| Conflicted | 2 files, 1 hunk each (below) |
| Wall time, merge to a checked commit | about 4 minutes (21:18 to 21:22 EST): the merge, reading the two hunks and the upstream commits behind them, the two resolutions, a look at what else upstream changed in our files, `cargo fmt --check`, `cargo metadata` |
| Wall time, with the build and the desktop check | about 1 hour (21:18 to 22:19 EST), of which 41.5 minutes were the build on Actions |
| Build attempts | 1: run 44855595570 at 1fa05725, success (CI tests: concat-server 28, launch 6 and the others passed; the Windows smoke run passed, its export included, which failed on the runner before v0.2.12) |
| Tried | standalone (title, icon, file properties, Settings > About, data folder `com.clipskitty.editor`, Concat's folder untouched) and inside the Clips Kitty desktop app (open a clip, type in a caption, split, delete, export back to the clip, `host.close` saves, no `automation.json`): all as before |
| Commits | 1a74a02a (the merge), e10847f4 (`cargo fmt` on three of our files that were already unformatted before the merge) |

The two conflicts:

1. `src/crates/concat/src/platform.rs`, `DropHandler`'s window events.
   Upstream added safe start's two hooks (`window_drew` on a redraw,
   `window_touched` on a press, wheel, touch or real key; commit 2cd6ed6d,
   "a launch counts as started once its window has drawn or been used"), at
   the same place as our embed hooks (focus logging, Ctrl+F6, the key-press
   watch). Both kept, upstream's first: our Ctrl+F6 arm returns early, and a
   press there still counts as the window being used. Embedded, safe start
   has no mark (lib.rs skips it), so the hooks do nothing there.
2. `src/crates/concat/src/studio/edit.rs`, `Studio::save`. Upstream moved
   saves to a save lane of their own (`host::spawn_save`, commit 5b94f3d5,
   "saves and the monitor's frames no longer wait behind long jobs"), where
   a save still waiting is **replaced** by a newer one of the same project.
   Ours counted a save from hand-over to write for `host.state`'s `dirty`
   (`embed::save_began` / `save_ended` around the write). Kept upstream's
   lane; the count now rides on the job as a guard (`embed::save_held`,
   dropped after the write or with a replaced job), because a replaced job
   never runs and would have left the project "dirty" for good.

Merged without a conflict but read, because they touch what this file
lists:

- Safe start (lib.rs, new `start_watch.rs`): the 15-second mark became
  "drew for 3 s or was used". Our `!embed::active()` guard around the mark
  survived, so embedded starts still leave no mark and never start in
  software.
- New notice when no graphics driver is found (`start.noGraphicsDriver`,
  commit acc6367b): a toast once at start; its "Concat" reads "Clips Kitty
  Editor" through `i18n::t` like every other line. No change needed.
- One new Rust message naming Concat (`record.rs`, "is not a recording
  Concat wrote"): now says `brand::NAME`, as section 1 asks.
- `concat-render/src/memory.rs` logs "Concat uses N MB" per GPU heap: a log
  line only, left as upstream's.
- `ui/primitives/toast.slint`: not changed between a7cda105 and v0.2.12
  (the notice changes that touch it were already in the fork point).
- CI: ONNX Runtime now comes from Microsoft's NuGet package
  (`scripts/ci/onnxruntime.sh`, commit 4e006643); `build-windows.yml`
  already calls that script. Upstream's per-crate codegen units for the
  window crate (995b2054) sit beside our `CARGO_PROFILE_RELEASE_*` settings.
- The beat detection model (`beats` feature) is carried inside the
  program, so the bundle needs no new file.

What upstream changed that matters to Clips Kitty: GPU memory (each device
reports its memory, a frame whose GPU memory ran out is skipped instead of
crashing: cf9e4eee, 44621e7a), exports on a computer with no usable
graphics driver (the software adapter: drawing takes turns, frames drawn
on the CPU, a failing export finishes on the CPU: d860099d, 1bb3c376,
9bcef93d, 0f2cb5a0, 095f3853), saves no longer wait behind long jobs
(5b94f3d5), a clip whose sound outlasts its picture holds its last frame at
the join (96984be8), keyable width and height (1921b95c), and beats under
Audio > Sound (off until switched on).

- **README:** README.md is Clips Kitty Editor's own README. Concat's README is kept in docs/CONCAT-README.md as Concat writes it. `.gitattributes` marks README.md `merge=ours`, so a merge from Concat keeps ours: run `git config merge.ours.driver true` in the clone first (the weekly upstream check does). Copy Concat's new README into docs/CONCAT-README.md by hand if you want it current.

## Findings on "the first pause after launch is dropped"

Tried on build 44399491727 (Electron 31.7.7 host, the "Playback timer" test
project), polling who has the keyboard every 100 ms:

- After a click in the editor, the editor has the keyboard (30 of 30 polls).
- The first Space after launch starts playback, and within 100 ms the keyboard
  is on the host's top-level window (30 of 30 polls after it). The next Space
  goes to the host, so the pause is dropped. Seen in 3 runs of 3.
- After a second click in the editor, Space plays and pauses and the keyboard
  stays in the editor.

So the report holds, and the cause is that the first playback start moves the
keyboard to the host's window. Which call does that was not found from the
source (GUESS: something the first playback opens, such as the audio output,
activating the host's window). The editor's own code asks nothing of the
focus there. The fix is in embed code only: after a key pressed in the editor,
the editor watches for 0.5 s and takes the keyboard back if it went to the
host's window with nobody asking (`keep_focus_after_key` in `embed.rs`).
