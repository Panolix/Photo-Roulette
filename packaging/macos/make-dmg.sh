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
DMG="dist/Photo-Roulette-${VERSION}-macOS-${ARCH}.dmg"
VOLNAME="Photo Roulette"
APP_NAME="Photo Roulette.app"
RW_DMG="dist/dmg-rw.dmg"

./make-app.sh

rm -rf "$STAGE" "$RW_DMG" "$DMG"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
cp assets/PhotoRoulette.icns "$STAGE/.VolumeIcon.icns"
if command -v SetFile >/dev/null 2>&1; then
    SetFile -c icnC "$STAGE/.VolumeIcon.icns" || true
    SetFile -a C "$STAGE" || true
fi

hdiutil create -volname "$VOLNAME" -srcfolder "$STAGE" -ov -format UDRW "$RW_DMG" >/dev/null

MNT_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/roulette-dmg-mount.XXXXXX")"
MOUNT_DIR="$MNT_ROOT/$VOLNAME"
mkdir -p "$MOUNT_DIR"
hdiutil attach "$RW_DMG" -readwrite -noverify -noautoopen -mountpoint "$MOUNT_DIR" >/dev/null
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
    set background color of theViewOptions to {65535, 65535, 65535}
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
hdiutil detach "$MOUNT_DIR" >/dev/null 2>&1 || true
rm -rf "$MNT_ROOT"
if [ "$layout_ok" -ne 1 ]; then
    echo "Failed to apply Finder layout to $DMG" >&2
    exit 1
fi

hdiutil convert "$RW_DMG" -format UDZO -imagekey zlib-level=9 -ov -o "$DMG" >/dev/null
rm -rf "$STAGE" "$RW_DMG"

echo "Built: $DMG"
