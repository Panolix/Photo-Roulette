# Third-Party Components & Licenses

Photo Roulette itself is licensed under CC BY-NC-SA 4.0 (see `LICENSE`). The
following third-party components are used at runtime or bundled with release
packages.

## Bundled components

### FFmpeg (video decoding, frame extraction, audio extraction)

- License: LGPL-2.1-or-later (built with `--disable-gpl --disable-nonfree`).
- macOS: built from FFmpeg 9.0 source by `packaging/ffmpeg/build-macos.sh`
  (see that script for the source archive's SHA-256 checksum).
- Windows/Linux: pinned BtbN FFmpeg-Builds LGPL shared builds downloaded by
  `packaging/ffmpeg/fetch-windows.ps1` and `packaging/ffmpeg/fetch-linux.sh`,
  verified by SHA-256.
- Distribution: bundled in release packages (not in source builds).
- Source: <https://ffmpeg.org/releases/ffmpeg-9.0.tar.xz> (macOS),
  <https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz> (Windows/Linux), and
  <https://github.com/BtbN/FFmpeg-Builds>.
- License text and exact source/build info are bundled as
  `FFMPEG-LICENSE.txt` and `FFMPEG-SOURCE.txt`.
- The bundled binaries are unmodified. Do not replace them with GPL builds for
  redistribution without meeting the GPL's requirements.

### Fonts

- **Archivo Black** — Copyright 2017 The Archivo Black Project Authors
  (<https://github.com/Omnibus-Type/ArchivoBlack>). SIL Open Font License 1.1;
  license text in `assets/fonts/OFL-ArchivoBlack.txt` (bundled as
  `OFL-ArchivoBlack.txt`).
- **Space Grotesk** — Copyright 2020 The Space Grotesk Project Authors
  (<https://github.com/floriankarsten/space-grotesk>). SIL Open Font License
  1.1; license text in `assets/fonts/OFL-SpaceGrotesk.txt` (bundled as
  `OFL-SpaceGrotesk.txt`).

### Icons

- **Bootstrap Icons** (restart glyph) — Copyright (c) 2019-2024 The Bootstrap
  Authors. MIT License; license text in
  `assets/icons/LICENSE-bootstrap-icons.txt` (bundled as
  `LICENSE-bootstrap-icons.txt`).

### Audio libraries

- **rodio** and **cpal** — MIT OR Apache-2.0.
- **Symphonia** audio decoders (used through rodio) — MPL-2.0.
- See `Cargo.lock` for the exact pinned versions.

### Rust dependencies

All Rust crates are pinned in `Cargo.lock` (`eframe`/`egui`, `image`, `rand`,
`rfd`, `serde`, `serde_json`, and transitive dependencies). Their licenses are
listed in their respective crate metadata; the dependency license set is
checked with `cargo deny` using `deny.toml`.

## Bundled license files

- **Windows installer** (`<install dir>\licenses\`): `LICENSE`, `NOTICE`,
  `COMMERCIAL.md`, `CLA.md`, `THIRD_PARTY_LICENSES.md`, `README.md`,
  `OFL-ArchivoBlack.txt`, `OFL-SpaceGrotesk.txt`,
  `LICENSE-bootstrap-icons.txt`, and when FFmpeg is bundled
  `FFMPEG-LICENSE.txt` and `FFMPEG-SOURCE.txt`.
- **macOS app** (`Photo Roulette.app/Contents/Resources/licenses/`):
  `LICENSE.txt`, `NOTICE.md`, `COMMERCIAL.md`, `CLA.md`,
  `THIRD_PARTY_LICENSES.md`, `OFL-ArchivoBlack.txt`, `OFL-SpaceGrotesk.txt`,
  `LICENSE-bootstrap-icons.txt`, and when FFmpeg is bundled
  `FFMPEG-LICENSE.txt` and `FFMPEG-SOURCE.txt`.
- **Linux `.deb`** (`/usr/share/doc/photo-roulette/`): `README.md`, `LICENSE`,
  `NOTICE`, `COMMERCIAL.md`, `CLA.md`, `THIRD_PARTY_LICENSES.md`,
  `OFL-ArchivoBlack.txt`, `OFL-SpaceGrotesk.txt`,
  `LICENSE-bootstrap-icons.txt`, and when FFmpeg is bundled
  `FFMPEG-LICENSE.txt` and `FFMPEG-SOURCE.txt`.
- **Linux portable tarball**: the same files in the portable root folder plus
  `FFMPEG-LICENSE.txt` and `FFMPEG-SOURCE.txt` under `ffmpeg/` when FFmpeg is
  bundled.
