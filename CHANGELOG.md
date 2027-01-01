# Changelog

## 1.3.2 - 2027-01-01

- **Playback catch-up:** when video playback falls behind after a seek, resize or CPU hiccup, stale decoded frames are discarded instead of sliding the presentation clock forward and leaving video permanently delayed behind audio; end/error messages remain visible under an active drop budget.
- **Audio & cleanup hardening:** silent videos skip audio extraction entirely, in-flight FFmpeg helpers are tracked and terminated on exit, and partial temporary audio files are removed.
- **Resilient media loading:** mismatched file extensions are read by content sniffing, animated GIF/WebP honour orientation metadata, decoded frames are shared via `Arc`, and macOS `sips` temp conversions are cleaned up on failure and at exit.
- **Round & undo correctness:** an in-flight dealt card returns to the deck when saving mid-load (no lost card on exit), skipping while awaiting advances past the pending load, excluding while stepped back moves to the next forward item, excluding during a load is ignored, and saved-round folder comparison uses canonical deduplicated roots.
- **Clipboard without freezes:** `C` copies the current photo on a background thread with busy feedback and panic-safe error handling.
- **Dialogs & accessibility:** shared modal shell with vector close buttons, backdrop click-to-close, focus-ring painting, `Esc` closes the active dialog or exits fullscreen, the auto-deal countdown freezes while a dialog/drawer is open, and the Options drawer scrolls inside the height left after its fixed footer.
- **Platform polish:** restored window geometry is validated against real monitors (Windows enumeration, Linux `xrandr` on X11, sane bounds elsewhere), Windows reveal strips the `\\?\` prefix, Linux reveal uses FreeDesktop `ShowItems` before `xdg-open`, and the macOS bundle `CFBundleVersion` matches the app version.
- **Maintenance:** FFmpeg dialog remembers pending folders and resumes loading once FFmpeg is configured; recent-folder chips list only existing folders; dropped unused `eframe` persistence; updated `zbus` to 5.19.3; added regression tests for deck restore, history removal, extension sniffing, playback catch-up, drop-budget notices, and silent-video audio skipping; macOS Clippy build fix for the monitor-overlap helper.

## 1.3.1 - 2026-12-28

- **Zero-jitter round counter:** The dealt/total counter now paints inside a slot measured from the widest digit glyphs for the round size, so the progress bar and trailing badges stay fixed as counts grow (`9 → 10`, `99 → 100`).

## 1.3.0 - 2026-12-27

- **Refined Booth redesign:** streamlined header with elevated **Options** pill (sculpted gear icon), larger photo stage, responsive bottom status bar with live coral round progress bar, custom smooth primary CTA with embedded `Space` keycap badge, and recent-folder quick-start pills on the empty stage.
- **Unified typography & calm motion:** consolidated the app onto **Space Grotesk** (`Regular` + `Bold`) with a 7-step named type scale (`theme.rs`), baseline-aligned wordmark + tagline, matched `11px` / `24px` overlay pills, sentence-case dialog titles, dynamic Options drawer scroll height, calmer spinner/reveal/hover/press animations, and higher-contrast `MUTED_DIM` (`3.22:1` → `5.78:1` AA).
- **Slide-over Options drawer & safety:** animated right-edge drawer with dimmed backdrop, two-step reset-round confirmation, modernized FFmpeg modal card, version & FFmpeg readiness footer, and lossless **`Z` Undo** floating chip after skipping (`X`).
- **Multi-folder mixing & persistence:** **`+ Add`** in the top bar and **Options → + Add folder to mix…**, persistent/resumable mixed decks (`Settings::last_folders`, `SavedRound::folders`), and per-folder removal inside Options.
- **Playback & party QoL:** non-overlapping Auto-Deal countdown strip above the stage card, background photo lookahead preload, fullscreen auto-hide chrome (`2.5s` idle), optional subfolder badge, toggleable ambient edge glow, `←`/`→` photo navigation, `P` pause for animated GIF/WebP, double-click fullscreen toggle, and `?` shortcuts cheat-sheet modal.

## 1.2.1 - 2026-12-27

- Migrated `eframe` to `0.38.1`, `rfd` to `0.18.0`, `rand` to `0.10.5`, and `serde` to `1.0.230` (0 RUSTSEC vulnerabilities).
- Updated `cargo-deny-action` to `v2.1.5` and switched FFmpeg fetch to rolling BtbN LGPL builds with API digest verification.

## 1.2.0 - 2026-12-26

- Fixed stuck video scrub state when a seek fails, kept historical photo load failures from skewing the round counter, paused video audio while scanning a new folder, and guarded keyboard shortcuts while dialogs are open.
- Cached extracted video audio and duration per video so seeking, replaying, and looping reuse the same track via `rodio::Decoder::try_seek` without re-transcoding; added FFmpeg stderr/exit-status reporting, cancellation flags, perceptual volume scaling, and audio-clock frame sync.
- Added animated GIF and WebP playback (memory/frame-bounded), lossless downscaled HEIC/AVIF conversion via `sips` on macOS, and scaled FFmpeg photo decoding on Windows/Linux.
- Added **Options** dialog with media filter (`ALL` / `PHOTOS` / `VIDEOS`), auto-deal timer (`OFF` / `5S` / `10S` / `15S`), suspense toggle, video loop toggle, resume unfinished round (`session.json`), recent folders, and quick actions (`E` reveal, `C` copy photo, `X` skip for session).
- `Space` / **Deal** now steps forward through visited items after using `‹ BACK` / `Backspace` before drawing a new item, and the completion screen now shows an end-of-round recap.
- Implemented cross-platform window geometry persistence (`window_size`, `window_pos`, `window_maximized`) with atomic `settings.json` writes.
- Split CLI parsing, dialogs, and OS helpers into `cli.rs`, `dialogs.rs`, and `platform.rs`; deduplicated card rendering in `player.rs`; removed unused `SpaceGrotesk-Variable.ttf`; updated Linux `.deb` ALSA dependency to `libasound2t64 | libasound2`.

## 1.1.0 - 2026-12-23

- Fixed macOS DMG volume icon by creating the image as HFS+, applying `.VolumeIcon.icns` in a separate `-nobrowse` pass after Finder layout, and verifying `.VolumeIcon.icns`, `icnC`, and the `C` custom-icon flag on the final DMG.
- Hardened the Windows Inno Setup installer with 4-part `VersionInfoVersion` and legacy all-users (`HKLM`) cleanup before installing per-user.
- Standardized release asset filenames to `Photo-Roulette-<version>-macos-arm64.dmg`, `Photo-Roulette-<version>-windows-x64-setup.exe`, and `Photo-Roulette-<version>-linux-amd64.deb`.
- Release workflow dispatch input now accepts versions with or without a leading `v`.

## 1.0.1 - 2026-12-22

- Split `src/main.rs` into focused `player.rs` and `widgets.rs` modules with no behavior or output changes.
- Added CI badge and Contributing section to `README.md`, clarified version reset in `CHANGELOG.md`, and updated the workflow dispatch example in `release.yml`.

## 1.0.0 - 2026-12-18

- First 1.0 release. Releases now publish the macOS Apple Silicon (arm64) DMG, Windows x64 per-user setup wizard and Linux amd64 `.deb` installer, alongside GitHub's automatic source archives.
- macOS builds target Apple Silicon only; Intel Mac builds and future universal-build workflows were removed.
- Standardized installer metadata and documentation; README updated for the current packaging.

> **Version-reset note:** Releases prior to `1.0.0` (listed below) belong to the pre-reset `0.2.0`–`1.1.3` numbering line.

## 1.1.3 - 2026-12-16

- Refreshed the app icon with the new color roulette-wheel artwork (`PhotoRoulette-1024.png`, `PhotoRoulette-256.png`, `PhotoRoulette.icns`, `PhotoRoulette.ico`) used by the macOS app bundle, Linux desktop packages, Windows executable/installer and in-app window icon.
- Rebuilt `PhotoRoulette.icns` with all 10 macOS icon sizes (16–1024 px) for crisp Finder, Dock and DMG rendering.
- Bumped the version to 1.1.3 (`Cargo.toml`, `Cargo.lock`, `packaging/windows/PhotoRoulette.iss`) and refreshed README version references.

## 1.1.2 - 2026-12-14

- Standardized release engineering with the TeacherPro template:
  - Windows installer now builds as `Photo-Roulette-<version>-windows-x64-setup.exe`; releases publish `SHA256SUMS.txt`.
  - Installer metadata now includes `© 2026 Panagiotis Smponias`, publisher/homepage ARP URLs, and version info fields.
  - Installer closes the running app and any `{app}`-scoped `ffmpeg`/`ffprobe` helper processes during install and uninstall.
  - Documentation and license files now install under `licenses\` (legacy root copies are cleaned on upgrade), and `THIRD_PARTY_LICENSES.md` is bundled with all packages.
- Added `THIRD_PARTY_LICENSES.md` and removed the redundant FFmpeg recommendation from the Linux `.deb`.
- README now has an Installation section with unsigned Windows SmartScreen and macOS Gatekeeper notes, canonical artifact/checksum names, FFmpeg bundling build commands, CLI flag documentation, and minor accuracy fixes.
- Release workflow verifies the release tag matches `Cargo.toml`, `Cargo.lock`, and the Inno Setup script version.
- Windows and Linux FFmpeg fetches now pin the immutable BtbN `autobuild-2026-12-13-12-49` FFmpeg 9.1 LGPL assets (the rolling `latest` 9.0 asset was removed upstream).

## 1.1.1 - 2026-11-25

- Windows release builds are now GUI-subsystem binaries, so launching the app no longer opens a terminal window.
- Bundled ffmpeg/ffprobe helpers run without opening their own console windows.
- The Windows release smoke test now waits for the GUI binary and checks its exit code.

## 1.1.0 — 2026-11-25

- Release packages now bundle LGPL FFmpeg, so videos work without a separate install.
- macOS uses a universal LGPL build produced from source in CI (arm64 + x86_64, macOS 11+).
- Windows and Linux use pinned BtbN LGPL builds with SHA-256 verification.
- FFmpeg license and source/build information are included in every package.
- The app finds bundled FFmpeg next to the executable, in a `ffmpeg/` subfolder, or in `/usr/lib/photo-roulette/` on Linux; external FFmpeg is still supported for source builds.
- Release verification runs the bundled `ffmpeg`/`ffprobe` on each platform and checks the installed Windows package.
- Removed folder-name clutter from the window title and deal counter, and simplified the empty state by dropping the deck illustration.
- Replaced the decorative shuffle wheel with a clean loading spinner.

## 1.0.0 — 2026-11-25

The first stable release. The core feature set is complete; this release is
about trustworthy behavior, clear packaging, and automated checks.

- GUI smoke tests launch the real app, load an image, and exit cleanly on macOS, Windows, and Linux CI.
- Background scanning, settings persistence, volume/mute, back navigation, 1080p video, compact AAC audio, and the ffmpeg setup dialog from 0.4.0 are included.
- Stable 1.0 versioning and release artifacts with SHA-256 checksums.

## 0.4.0 — 2026-11-25

- Folder scanning now runs in the background with a live file count and a cancel button.
- Volume slider, `M` mute shortcut, and persisted volume.
- Back navigation: the `‹ BACK` button or `Backspace` returns to the previous item.
- Settings are remembered across launches: last folder, volume, filename overlay, and window geometry.
- Video is capped at 1920 px and small videos are no longer upscaled.
- Audio is extracted as compact AAC/M4A with a WAV fallback, so long videos no longer create giant temp files.
- A setup dialog can locate ffmpeg, remembers its path, and explains platform-specific install commands.
- HEIC/AVIF photos can be decoded through ffmpeg on Windows and Linux.
- Optional ffmpeg bundling hooks for all three platform packages.
- `--help` and `--version` CLI flags.
- Trimmed unused image features, removing an AVIF encoder dependency chain from the build.
- 17 tests, including a generated-video pipeline test, scan cancellation/progress, history, and settings.
- CI now runs `cargo deny`, a CLI smoke test, and package-content checks; releases publish SHA-256 checksums.
- Restart control redrawn with a clearer circular-arrow icon; pointer cursor over the player; app icon glow contained.
- Typography and spacing pass: smaller wordmark, consistent label sizes, compact volume control, and equal breathing room above and below the canvas.
- Removed the full-width panel separator lines so the rounded canvas border is the only divider.

## 0.3.0 — 2026-11-25

- Cross-platform video audio using `rodio` (macOS, Windows, Linux).
- ffmpeg remains the video decoder and is still installed separately.
- Seeking and in-place buffering keep the current video frame visible instead of reloading the stage.
- Play/pause icon centered and reduced in size; draggable timeline added.
- Restart control redrawn with a clear circular-arrow icon and no competing outer ring.
- App icon cleaned up so no glow bleeds outside the rounded square.

## 0.2.0 — 2026-11-25

The first public release.

- Import photos and videos from a folder, including subfolders.
- Random shuffle bag: every item is shown once per round, with fresh rounds afterwards.
- Photo support: JPEG, PNG, GIF, WebP, BMP, TIFF, QOI, TGA, HDR, EXR, and HEIC/AVIF on macOS.
- Video playback through ffmpeg: MP4, MOV, M4V, WMV, AVI, MKV, WebM, and more.
- Pause/resume by clicking the video, draggable timeline seeking, restart control, and `←`/`→` seeking.
- EXIF rotation, large-image downscaling, transparency, filename overlay, drag-and-drop, and fullscreen.
- Native macOS audio playback with `AVAudioPlayer`; Windows/Linux video frames play silently for now.
- macOS DMG, Windows Inno Setup installer, Linux `.deb` and portable tarball packaging.
- CI and tagged-release workflows for macOS, Windows, and Linux.
