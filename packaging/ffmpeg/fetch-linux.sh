#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

VERSION="9.1"
RELEASE_TAG="autobuild-2026-12-13-12-49"
ASSET="ffmpeg-n9.1-34-g0cad0744d7-linux64-lgpl-shared-9.1.tar.xz"
URL="https://github.com/BtbN/FFmpeg-Builds/releases/download/${RELEASE_TAG}/${ASSET}"
SHA256="77fe692a5c1c86316ef7beb8dc9d4e67dcf42d459fc86fcdd264cf92004e9692"
DEST="${1:-packaging/linux/ffmpeg}"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

curl -fsSL "$URL" -o "$TMP/ffmpeg.tar.xz"
if command -v sha256sum >/dev/null 2>&1; then
    printf '%s  %s\n' "$SHA256" "$TMP/ffmpeg.tar.xz" | sha256sum -c -
else
    printf '%s  %s\n' "$SHA256" "$TMP/ffmpeg.tar.xz" | shasum -a 256 -c -
fi
tar -xJf "$TMP/ffmpeg.tar.xz" -C "$TMP"

ROOT="$(find "$TMP" -maxdepth 1 -type d -name 'ffmpeg-*' | head -n 1)"
if [ -z "$ROOT" ] || [ ! -x "$ROOT/bin/ffmpeg" ]; then
    echo "Could not find the extracted ffmpeg build." >&2
    exit 1
fi

rm -rf "$DEST"
mkdir -p "$DEST/bin" "$DEST/lib"
cp -a "$ROOT/bin/ffmpeg" "$ROOT/bin/ffprobe" "$DEST/bin/"
cp -a "$ROOT/lib/." "$DEST/lib/"
cp "$ROOT/LICENSE.txt" "$DEST/LICENSE.txt"
cat > "$DEST/SOURCE.txt" <<EOF
FFmpeg $VERSION (LGPL shared build)
Built by BtbN/FFmpeg-Builds: https://github.com/BtbN/FFmpeg-Builds
Release: $RELEASE_TAG
Source: https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz
Download: $URL
SHA-256: $SHA256

The binary is redistributed unmodified. See LICENSE.txt (LGPL) and
https://ffmpeg.org/ for the corresponding source.
EOF

if [ "$(uname -s)" = "Linux" ]; then
    LD_LIBRARY_PATH="$DEST/lib" "$DEST/bin/ffmpeg" -version | head -n 1
else
    echo "Prepared $DEST (run the binary check on Linux)."
fi
