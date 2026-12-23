#!/usr/bin/env bash
# Run from the repository root with the signed app and destination DMG.
set -euo pipefail
app=${1:?Expected Declutter.app path}
dmg=${2:?Expected output DMG path}
work=$(mktemp -d "$(dirname "$dmg")/layout.XXXXXXXX")
mount="/Volumes/Declutter-${work##*/}"

cleanup() {
  if [[ -d "$mount" ]]; then
    hdiutil detach "$mount" -quiet || return
  fi
  rm -rf "$work"
}
trap cleanup EXIT

mkdir -p "$work/root/.background"
ditto "$app" "$work/root/Declutter.app"
ln -s /Applications "$work/root/Applications"
cp macos/dmg-background.png "$work/root/.background/background.png"
chflags hidden "$work/root/.background"

hdiutil create -quiet -volname Declutter -srcfolder "$work/root" -fs HFS+ -format UDRW "$work/temp.dmg"
hdiutil attach "$work/temp.dmg" -quiet -readwrite -noverify -noautoopen -mountpoint "$mount"
chflags hidden "$mount/.fseventsd" 2>/dev/null || true

# Resolve the disk by path so an older Declutter installer can stay mounted.
osascript - "file://$mount/" <<'APPLESCRIPT'
on run argv
  set mountURL to item 1 of argv
  tell application "Finder"
    tell (first disk whose URL is mountURL)
      open
      delay 1

      set current view of container window to icon view
      set toolbar visible of container window to false
      set statusbar visible of container window to false
      set pathbar visible of container window to false
      set bounds of container window to {100, 100, 800, 692}

      set viewOptions to icon view options of container window
      set arrangement of viewOptions to not arranged
      set icon size of viewOptions to 104
      set text size of viewOptions to 13
      set background picture of viewOptions to file ".background:background.png"

      set position of item "Declutter.app" of container window to {189, 230}
      set position of item "Applications" of container window to {511, 230}
      update without registering applications
      delay 1
      close
    end tell
  end tell
end run
APPLESCRIPT

sync
hdiutil detach "$mount" -quiet
hdiutil convert "$work/temp.dmg" -quiet -format UDZO -imagekey zlib-level=9 -o "$dmg"
hdiutil verify "$dmg" -quiet
