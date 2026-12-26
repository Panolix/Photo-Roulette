#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

VERSION="9.1"
RELEASE_TAG="latest"
ASSET="ffmpeg-n9.1-latest-linux64-lgpl-shared-9.1.tar.xz"
API_URL="https://api.github.com/repos/BtbN/FFmpeg-Builds/releases/tags/${RELEASE_TAG}"
DEST="${1:-packaging/linux/ffmpeg}"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# BtbN rebuilds its rolling "latest" release daily under stable asset names,
# while the dated autobuild releases are pruned after about ten days. Resolve
# the asset URL and its SHA-256 digest from the GitHub API at fetch time so the
# pinned asset name keeps working after daily rebuilds.
CURL=(-fsSL -H "Accept: application/vnd.github+json" -H "User-Agent: photo-roulette-fetch")
if [ -n "${GITHUB_TOKEN:-}" ]; then
    CURL+=(-H "Authorization: Bearer ${GITHUB_TOKEN}")
elif [ -n "${GH_TOKEN:-}" ]; then
    CURL+=(-H "Authorization: Bearer ${GH_TOKEN}")
fi

curl "${CURL[@]}" "$API_URL" -o "$TMP/release.json"

read_asset_field() {
    local field="$1"
    if command -v jq >/dev/null 2>&1; then
        jq -er --arg name "$ASSET" --arg field "$field" \
            '.assets[] | select(.name == $name) | .[$field] // empty' "$TMP/release.json"
    elif command -v python3 >/dev/null 2>&1; then
        python3 - "$TMP/release.json" "$ASSET" "$field" <<'PY'
import json
import sys

path, name, field = sys.argv[1:4]
with open(path, encoding="utf-8") as fh:
    release = json.load(fh)
asset = next((item for item in release.get("assets", []) if item.get("name") == name), None)
value = asset.get(field) if asset else None
if not value:
    sys.exit(1)
print(value)
PY
    else
        echo "jq or python3 is required to read the GitHub release metadata." >&2
        exit 1
    fi
}

URL="$(read_asset_field browser_download_url)" || {
    echo "Asset ${ASSET} was not found in ${API_URL}." >&2
    exit 1
}
DIGEST="$(read_asset_field digest)" || {
    echo "GitHub did not report a SHA-256 digest for ${ASSET}." >&2
    exit 1
}
UPDATED="$(read_asset_field updated_at || true)"

case "$DIGEST" in
    sha256:*) SHA256="${DIGEST#sha256:}" ;;
    *)
        echo "Unexpected digest for ${ASSET}: ${DIGEST}" >&2
        exit 1
        ;;
esac
if ! printf '%s' "$SHA256" | grep -Eq '^[0-9a-fA-F]{64}$'; then
    echo "Unexpected SHA-256 digest for ${ASSET}: ${DIGEST}" >&2
    exit 1
fi
SHA256="$(printf '%s' "$SHA256" | tr 'A-F' 'a-f')"

curl -fsSL -H "User-Agent: photo-roulette-fetch" "$URL" -o "$TMP/ffmpeg.tar.xz"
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
Release: $RELEASE_TAG (rolling build; asset last updated ${UPDATED:-unknown})
Asset: $ASSET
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
