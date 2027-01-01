# Photo Roulette

<p align="center">
  <img src="assets/PhotoRoulette-256.png" width="120" alt="Photo Roulette icon">
</p>

A small desktop app for the group chat's worst photos — and videos. Point it at a folder, press **Deal the first one**, and it shows one random photo or video at a time. Every item is dealt exactly once per round, so nobody has to see the same cursed memory twice.

Everything stays local: no account, cloud service, upload or tracking.

[![CI](https://github.com/Panolix/Photo-Roulette/actions/workflows/ci.yml/badge.svg)](https://github.com/Panolix/Photo-Roulette/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-blue)](https://github.com/Panolix/Photo-Roulette/releases)
[![License: CC BY-NC-SA 4.0](https://img.shields.io/badge/License-CC_BY--NC--SA_4.0-blue.svg)](https://creativecommons.org/licenses/by-nc-sa/4.0/)

**[Download the latest release](https://github.com/Panolix/Photo-Roulette/releases/latest)**

**Current release: v1.3.2** — [release notes](docs/releases/v1.3.2.md)

<p align="center">
  <img src="docs/screenshot.webp" width="860" alt="Photo Roulette showing a sunset over the bay photo with its player controls, round progress and filename overlay">
</p>

**Deal a round** — one random photo or video at a time from a folder of 11 synthetic demo images. The footer tracks round progress, Back/Deal controls and shortcuts; the top bar opens Options, adds a folder to the mix or changes the folder.

<table align="center">
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/tulip-rows.webp" alt="Photo Roulette showing a brightly coloured tulip field illustration as the first item of a round" width="100%"><br>
      <b>Every item once per round</b><br>
      <sub>The shuffle bag deals each photo and video exactly once before a new round reshuffles the folder. A live progress bar, optional file-name badge and remembered volume keep the party moving.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/neon-after-rain.webp" alt="Photo Roulette showing a stylised neon city reflection scene with bokeh lights" width="100%"><br>
      <b>Stage, controls and shortcuts</b><br>
      <sub>The Refined Booth stage shows the current photo, round progress, file-name overlay, volume, Skip and Full screen controls. Options adds folder mixing, media filters, auto-deal timing and playback toggles.</sub>
    </td>
  </tr>
</table>

*(Screenshots use original synthetic demo images.)*

## Features

- **Shuffle bag rounds.** Every photo and video is dealt exactly once per round. Starting a new round reshuffles everything and avoids repeating the item that closed the previous round; stepping back through visited items never disturbs the remaining deck.
- **Photos, videos and animated images.** Folder scanning and decoding run in the background, with lookahead preloading for the next photo. Drag a folder or a pile of files onto the window to load it. Handles EXIF rotation, large images, transparency, HEIC/AVIF, animated GIF/WebP and many video formats (MP4, MOV, M4V, WMV, AVI, MKV, WebM, FLV, MPEG, 3GP).
- **Mix folders.** Add several folders to one round with **+ Add** or the Options drawer, remove individual sources from the active mix, and resume the same mixed round after relaunch.
- **Video controls.** Click to pause/play, drag the timeline to seek, restart without advancing the round, adjust volume or press `M` to mute. Audio is extracted once per video and cached for replay, silent videos skip audio extraction, and stale frames after a seek or hitch are discarded so video stays in sync.
- **Round navigation and rescue.** `‹ Back` / `Backspace` returns through dealt items without disturbing the round; `Space` / Deal steps forward through visited items before drawing a new card. Skip an item for the session with `X` and undo with `Z` within 10 seconds. Copy the current photo (`C`) in the background or reveal it in the file manager (`E`) without freezing the UI.
- **Party options.** The Options drawer holds the media filter (All / Photos / Videos), auto-deal timer (Off / 5s / 10s / 15s) with a countdown that pauses while dialogs are open, dramatic or instant suspense, video looping, resume-round, subfolder badge, ambient edge glow, reduce-motion and recent folders. `?` opens the shortcut cheat-sheet.
- **Stage and fullscreen.** Fullscreen mode auto-hides chrome after 2.5 seconds and uses floating overlays; filename badges are optional, volume is remembered, and window geometry is restored only to a connected monitor.
- **Remembers your setup.** Last folders, active mix, volume, overlay and badge preferences, media filter, auto-deal timer, playback toggles, custom FFmpeg path and window geometry are saved. Round progress and skips live in `session.json`.
- **Bundled FFmpeg in releases.** macOS, Windows and Linux packages include an LGPL FFmpeg build so video playback works offline; helper processes and temporary files are cleaned up on exit.

## Installation

Grab an installer from the [latest release](https://github.com/Panolix/Photo-Roulette/releases/latest):

| OS | Installer | Notes |
| --- | --- | --- |
| macOS (Apple Silicon) | `Photo-Roulette-<version>-macos-arm64.dmg` | Includes FFmpeg. Drag **Photo Roulette** into Applications. Ad-hoc signed, not notarized. |
| Windows x64 | `Photo-Roulette-<version>-windows-x64-setup.exe` | Includes FFmpeg. Per-user Inno Setup wizard, no admin rights required. Not code-signed. |
| Linux x86_64 (Debian/Ubuntu) | `Photo-Roulette-<version>-linux-amd64.deb` | Includes FFmpeg. Install with `sudo apt install ./Photo-Roulette-<version>-linux-amd64.deb`. |

Installers are larger than the app itself because they bundle FFmpeg for offline video playback.

> **Unsigned builds.** Windows SmartScreen may warn about an unknown publisher; choose **More info → Run anyway** if you downloaded the installer from this repository. On macOS, right-click → **Open** on first launch; if macOS reports the app as damaged, move `Photo Roulette.app` to `/Applications` and run `xattr -cr "/Applications/Photo Roulette.app"`, then open it normally.

## Video support

Release packages include [ffmpeg](https://ffmpeg.org/), so videos work without a separate install. The app looks for FFmpeg next to the executable, in its `ffmpeg/` subfolder, in common install locations and in `PATH`. A custom path chosen through **Locate ffmpeg** takes precedence over these defaults and is remembered.

Videos up to 1920 px at 30 fps are decoded; videos with audio get one cached AAC/M4A extraction (with a WAV fallback) reused for seeking, looping and replay. Supported formats include MP4, MOV, M4V, WMV, AVI, MKV, WebM, FLV, MPEG and 3GP. Animated GIF and WebP play in-window and can be paused with `P`.

Release builds use `packaging/ffmpeg/`: macOS builds an Apple Silicon (arm64) LGPL FFmpeg from source, while Windows and Linux download pinned BtbN LGPL builds and verify their SHA-256 checksums. The bundled builds are unmodified LGPL redistributions with license and source information included in each package — see [`packaging/ffmpeg/README.md`](packaging/ffmpeg/README.md).

## Controls

| Action | How |
| --- | --- |
| Import / change folder | Button in the top right, or drop a folder on the window |
| Mix multiple folders | `+ Add` in the top bar, or **Options → + Add folder to mix…** |
| Deal the next item | Big button, or press `Space` / `→` (steps forward first after going back) |
| Go back one item | `‹ Back`, `Backspace`, or `←` on photos |
| Exit fullscreen | `Esc` (when no dialog is open) |
| Pause / play video or GIF | Click the video, or press `P` (replays ended video; pauses animated GIF/WebP) |
| Seek video | Drag the timeline, or use `←` / `→` (±5s) |
| Restart video | Circular arrow on the video, or press `R` |
| Mute / unmute | `M`, or the volume slider |
| Fullscreen (auto-hides chrome) | `F`, double-click photo/stage, or the fullscreen button |
| Open the folder picker | `Cmd+O` / `Ctrl+O` |
| Reveal current file | `E`, or **Options → Reveal (E)** |
| Copy current photo | `C`, or **Options → Copy photo (C)** |
| Skip item for session | `X`, `Skip` in the status bar, or **Options → Skip for session (X)** |
| Undo last skip | `Z`, or click **Z Undo** in the floating toast (10s window) |
| Shortcuts cheat-sheet | `?`, or **Options → Shortcuts (?)** |
| Options, badges & recent folders | **Options** pill in the top bar (slide-over drawer) |

## Build from source

You need a recent stable Rust toolchain: <https://rustup.rs>

```sh
git clone https://github.com/Panolix/Photo-Roulette.git
cd Photo-Roulette
cargo run --release

# Or start with one or more folders/files already loaded
cargo run --release -- ~/Pictures/photos
```

Platform build requirements:

- **macOS:** Xcode Command Line Tools.
- **Windows:** Microsoft C++ Build Tools.
- **Linux:** the usual OpenGL/X11/Wayland development packages used by `eframe`/`winit`, plus `pkg-config` and `libasound2-dev` for audio.

The release build is recommended; debug builds decode photos and video at debug speed.

```sh
photo-roulette [FOLDER_OR_FILE ...]  # optionally load folders/files on startup
photo-roulette -h | --help           # show usage and controls
photo-roulette -V | --version        # print the version
photo-roulette --smoke-test [FOLDER] # open, verify startup, and exit (CI)
```

Source builds do not include FFmpeg; install it separately (for example `brew install ffmpeg`, `winget install Gyan.FFmpeg` or `sudo apt install ffmpeg`) or build the bundle. The `PHOTO_ROULETTE_DISABLE_FFMPEG` environment variable disables FFmpeg discovery for tests.

## Releases and packaging

Tagged releases are built by GitHub Actions: the workflow builds the macOS DMG, Windows installer and Linux `.deb`, then publishes those three installers to the GitHub release. The build verifies that the tag matches `Cargo.toml`, `Cargo.lock` and the Inno Setup script version.

```sh
git tag -a vX.Y.Z -m "Photo Roulette vX.Y.Z"
git push origin vX.Y.Z
```

The packaging scripts live under `packaging/` (`packaging/macos/make-dmg.sh`, `packaging/windows/PhotoRoulette.iss`, `packaging/linux/build-packages.sh`, and the FFmpeg fetch/build scripts in `packaging/ffmpeg/`). The workflows are in `.github/workflows/ci.yml` and `.github/workflows/release.yml`.

## Media formats and settings

Photos: JPG, PNG, GIF, WebP, BMP, TIFF, QOI, TGA, HDR, EXR and more. On macOS, HEIC/HEIF and AVIF are supported through ImageIO; on Windows and Linux they go through FFmpeg when available (bundled in release packages). HEIC support depends on the FFmpeg build including an HEIF decoder.

Folders are scanned recursively; hidden folders and macOS photo libraries/app bundles are ignored. Unreadable files are skipped automatically. Scanning can be cancelled and never blocks the window.

Settings are stored as JSON in the platform config directory (`~/Library/Application Support/com.panolix.photoroulette/settings.json` on macOS, `%APPDATA%\PhotoRoulette\settings.json` on Windows, `~/.config/photo-roulette/settings.json` on Linux) and hold recent folders, active mix, volume, overlay and badge preferences, media filter, auto-deal timer, playback toggles, custom FFmpeg path and window geometry. Current round progress and skipped items are kept in `session.json` beside it. Delete those files to reset.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo deny check
cargo audit
```

`cargo-deny` and `cargo-audit` are optional local tools (`cargo install cargo-deny cargo-audit`); CI enforces the dependency policy with `cargo deny check`.

The test suite covers the shuffle bag, folder scanning and cancellation, settings/history, and a generated-video pipeline test (skipped automatically if FFmpeg is not installed). CI also launches the real GUI with `--smoke-test` on macOS and Linux; Windows CI runners only expose OpenGL 1.1, so Windows GUI validation needs a real desktop.

## Known limitations

- macOS builds target Apple Silicon (arm64) only; Intel Macs are not supported.
- macOS app builds are ad-hoc signed and not notarized; Windows installers are unsigned.
- Video controls support play/pause, seek, restart and volume, but not speed or subtitles.
- HEIC on Windows/Linux depends on the bundled FFmpeg build including an HEIF decoder. macOS always supports it through ImageIO.
- No RAW/PSD support.
- The app does not modify or delete anything in the imported folder.
- Installers are larger than the app because they include FFmpeg.

## Contributing

Bug reports and pull requests are welcome via [GitHub Issues](https://github.com/Panolix/Photo-Roulette/issues). Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` before opening a PR; contributions are accepted under [CLA.md](CLA.md).

## Credits and license

- **Archivo Black** (Omnibus-Type) and **Space Grotesk** (Florian Karsten) — SIL Open Font License.
- **Bootstrap Icons** — MIT License (restart glyph).
- Video decoding via [ffmpeg](https://ffmpeg.org/), bundled as an LGPL build; built with [egui](https://github.com/emilk/egui) / eframe.
- A full third-party component and license list is in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md); release packages bundle these texts under `licenses/`.

Photo Roulette is licensed under [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) — see [LICENSE](LICENSE). It is source-available, not open source: you may use, modify and share it for non-commercial purposes with attribution to **Panagiotis Smponias**, a link back to this repository, a note of your changes and the same license. Commercial use requires a paid license — see [COMMERCIAL.md](COMMERCIAL.md). See [NOTICE](NOTICE) for attribution and trademark terms.

Made by Panagiotis Smponias · [@Panolix](https://github.com/Panolix) · [cityframe-photography.com](https://cityframe-photography.com)
