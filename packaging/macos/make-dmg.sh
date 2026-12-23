#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

if [ "${UNIVERSAL:-0}" = "1" ]; then
    echo "UNIVERSAL=1 is no longer supported: Photo Roulette ships Apple Silicon (arm64) only." >&2
    exit 1
fi

VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)}"
ARCH="arm64"
APP="dist/Photo Roulette.app"
STAGE="dist/dmg-stage"
DMG="dist/Photo-Roulette-${VERSION}-macos-${ARCH}.dmg"
VOLNAME="Photo Roulette"
APP_NAME="Photo Roulette.app"
RW_DMG="dist/dmg-rw.dmg"

./make-app.sh

if ! command -v SetFile >/dev/null 2>&1 || ! command -v GetFileInfo >/dev/null 2>&1; then
    echo "SetFile/GetFileInfo are required to set and verify the DMG volume icon" >&2
    exit 1
fi

rm -rf "$STAGE" "$RW_DMG" "$DMG"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "$VOLNAME" -srcfolder "$STAGE" -fs HFS+ -ov -format UDRW "$RW_DMG" >/dev/null

MNT_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/roulette-dmg-mount.XXXXXX")"
ACTIVE_MNT=""
detach_dmg() {
    local target="$1"
    local attempt
    for attempt in 1 2 3 4 5 6 7 8 9 10; do
        if hdiutil detach "$target" >/dev/null 2>&1; then
            return 0
        fi
        sleep 1
    done
    hdiutil detach "$target" -force >/dev/null 2>&1 || return 1
}
cleanup() {
    if [ -n "$ACTIVE_MNT" ] && [ -d "$ACTIVE_MNT" ]; then
        detach_dmg "$ACTIVE_MNT" || true
    fi
    rm -rf "$MNT_ROOT"
}
trap cleanup EXIT

MOUNT_DIR="$MNT_ROOT/$VOLNAME"
mkdir -p "$MOUNT_DIR"
hdiutil attach "$RW_DMG" -readwrite -noverify -noautoopen -mountpoint "$MOUNT_DIR" >/dev/null
ACTIVE_MNT="$MOUNT_DIR"
layout_ok=0
for attempt in 1 2 3; do
    if osascript <<EOF
tell application "Finder"
  tell disk "$VOLNAME"
    open
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set the bounds of container window to {10, 274, 670, 674}
    set theViewOptions to the icon view options of container window
    set arrangement of theViewOptions to not arranged
    set icon size of theViewOptions to 128
    set text size of theViewOptions to 16
    set label position of theViewOptions to bottom
    set position of item "$APP_NAME" of container window to {180, 170}
    set position of item "Applications" of container window to {480, 170}
    update without registering applications
    delay 1
    close container window
  end tell
end tell
EOF
    then
        layout_ok=1
        break
    fi
    sleep 1
done
sync
if [ "$layout_ok" -ne 1 ]; then
    echo "Failed to apply Finder layout to $DMG" >&2
    exit 1
fi
detach_dmg "$MOUNT_DIR"
ACTIVE_MNT=""

# Apply the custom volume icon in a separate -nobrowse pass after Finder
# finishes writing .DS_Store, matching the Tauri DMG pipeline.
ICON_DIR="$MNT_ROOT/icon"
mkdir -p "$ICON_DIR"
hdiutil attach "$RW_DMG" -readwrite -noverify -noautoopen -nobrowse -mountpoint "$ICON_DIR" >/dev/null
ACTIVE_MNT="$ICON_DIR"
cp assets/PhotoRoulette.icns "$ICON_DIR/.VolumeIcon.icns"
SetFile -c icnC "$ICON_DIR/.VolumeIcon.icns"
SetFile -a C "$ICON_DIR"
sync
detach_dmg "$ICON_DIR"
ACTIVE_MNT=""

hdiutil convert "$RW_DMG" -format UDZO -imagekey zlib-level=9 -ov -o "$DMG" >/dev/null

# Verify the custom volume icon persisted into the final compressed DMG.
VERIFY_DIR="$MNT_ROOT/verify"
mkdir -p "$VERIFY_DIR"
hdiutil attach "$DMG" -readonly -nobrowse -noverify -noautoopen -mountpoint "$VERIFY_DIR" >/dev/null
ACTIVE_MNT="$VERIFY_DIR"
if [ ! -f "$VERIFY_DIR/.VolumeIcon.icns" ]; then
    echo "Final DMG is missing .VolumeIcon.icns: $DMG" >&2
    exit 1
fi
if ! GetFileInfo -a "$VERIFY_DIR" | grep -q 'C'; then
    echo "Final DMG volume root is missing the custom-icon attribute (C): $DMG" >&2
    exit 1
fi
if ! GetFileInfo -c "$VERIFY_DIR/.VolumeIcon.icns" | grep -q 'icnC'; then
    echo "Final DMG .VolumeIcon.icns is missing creator code icnC: $DMG" >&2
    exit 1
fi
detach_dmg "$VERIFY_DIR"
ACTIVE_MNT=""

rm -rf "$STAGE" "$RW_DMG"

echo "Built: $DMG"
