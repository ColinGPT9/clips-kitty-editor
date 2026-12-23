# Clips Kitty Editor

The video editor built into [Clips Kitty](https://github.com/ColinGPT9/clips-studio), the free desktop app that turns long videos into short clips on your own PC.

In Clips Kitty you open a clip on the **Editor** page, and this editor opens inside the Clips Kitty window. You cut it on a timeline, add captions, text, keyframes and effects, and export it. The finished file goes back to the clip in your Clips Kitty Library.

> Clips Kitty Editor comes with Clips Kitty and is made only to be used inside it. If you want a video editor of its own, get [Concat](https://github.com/jub0t/Concat).

![Clips Kitty Editor inside the Clips Kitty window: the media list, the preview, the details panel and a timeline with captions](.github/readme/editor-in-clips-kitty.png)

*Clips Kitty Editor on the Editor page of Clips Kitty, with a test video open.*

## Based on Concat

Clips Kitty Editor is a modified build of [Concat](https://github.com/jub0t/Concat), the free, open-source video editor by [jub0t](https://github.com/jub0t). Almost everything in it is Concat's work. Thank you to Concat's author and contributors.

- **Licence:** AGPL-3.0-or-later, the same as Concat. See [LICENSE](LICENSE).
- **Not affiliated:** this build is not made, checked or endorsed by Concat's authors. Please do not report its problems to Concat.
- **Why another name:** Concat's [TRADEMARK.md](TRADEMARK.md) asks that a modified build carry its own name and icon, so that nobody mistakes it for official Concat. So this build is called Clips Kitty Editor and uses Clips Kitty's icon. The name Concat appears only where it states a fact: this credit, Settings > About, the licence and notice files, and the source code.

Concat's own README is [docs/CONCAT-README.md](docs/CONCAT-README.md) in this repository, kept as Concat writes it. Its download links, builds and support channels are Concat's, not this build's.

## What this build changes

The full list, with the files each change touches, is in [PATCHES.md](PATCHES.md). In short:

- **Name, icon and colours.** The window, the program (`clips-kitty-editor.exe`) and every sentence on screen say "Clips Kitty Editor". The colours are Clips Kitty's navy and blue.
- **Its own settings folder** (`com.clipskitty.editor`), so it never shares or moves the files of a Concat on the same PC.
- **No update page.** Concat's update page would install Concat over this editor, so it is switched off. Clips Kitty updates the editor with its own releases.
- **Runs inside another window** (Windows only). Started with `--embed`, the editor draws inside Clips Kitty's window and Clips Kitty steers it over a local, token-protected connection: where it sits, which project is open, where exports go, and when to save and close.
- **Clips Kitty's shortcuts.** Inside Clips Kitty, single-letter shortcuts are moved to Ctrl chords, so typing never edits the timeline by accident.
- **A few bug fixes** that apply outside Clips Kitty too, such as typing in a text box's padding and the real file size after an export.

This build is not meant to be started by itself.

## How Clips Kitty uses it

Clips Kitty starts the editor with `--embed` when you open the Editor page, opens the clip's project in it, and tells it to save its export back to that clip. When you leave the page or close Clips Kitty, the editor saves your project and closes. The connection between them is described in [PATCHES.md](PATCHES.md), section 6.

## Screenshots

![Editing one caption: its words, font and style in the panel on the right](.github/readme/caption-editing.png)

*Each caption is its own text item. Select one to change its words, font and style.*

![The Shortcuts settings, where the one-letter shortcuts use Ctrl](.github/readme/ctrl-shortcuts.png)

*Inside Clips Kitty, shortcuts use Ctrl, so typing in a caption never edits the timeline.*

## Build it

Clips Kitty's own setup comes with the finished build, so building it is only for people who work on it.

The Windows build is made by GitHub Actions: [.github/workflows/build-windows.yml](.github/workflows/build-windows.yml). Start it by hand from the Actions tab. It uploads the editor, its libraries and its notices as an artifact.

To build it yourself, you need what Concat needs: Rust (the version in `src/rust-toolchain.toml`), the FFmpeg development libraries, ONNX Runtime, cmake and a C++ compiler. The build workflow shows every step on Windows. Then:

```sh
cd src
cargo build --release -p concat
```

The program is `src/target/release/clips-kitty-editor.exe`. Concat's [CONTRIBUTING.md](CONTRIBUTING.md) explains the source tree and the checks.

## Updates from Concat

Concat's new releases are merged into this build, never rebased, with [PATCHES.md](PATCHES.md) as the map (its section "Updating from Concat"). Once a week a GitHub Actions job ([upstream-check.yml](.github/workflows/upstream-check.yml)) tries the newest Concat release against this build and reports whether it merges and builds. It changes nothing itself.

The branch with this build is `kitty/embed`. The `main` branch is an untouched copy of Concat's.

## Report a problem

Please report problems with Clips Kitty Editor on [Clips Kitty's issues](https://github.com/ColinGPT9/clips-studio/issues), not on Concat's.

## Licence and notices

- [LICENSE](LICENSE): the GNU Affero General Public License, version 3 or later. This repository is the complete source of the editor that Clips Kitty ships.
- [LICENSING.md](LICENSING.md): Concat's licensing terms, kept as Concat writes them. Its commercial licence is offered by Concat's owner for Concat; this build is offered under AGPL-3.0-or-later.
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md): the libraries, fonts and models inside, each under its own licence. It ships with every build.
- [TRADEMARK.md](TRADEMARK.md): Concat's trademark policy. The Concat name and logo belong to their owner and are not part of this build's branding.
- [PATCHES.md](PATCHES.md): what this build changes. It ships with every build.
