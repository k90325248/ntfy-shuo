#!/usr/bin/env bash
# Draws the icons the app shows in the menu bar (macOS) and the tray (Windows) from their
# sources in design/tray. Run it after changing one of those; the results are committed.
#
#   scripts/tray-icons.sh
set -euo pipefail

cd "$(dirname "$0")/.."
out=src-tauri/icons/tray
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"

# The menu bar is 22 points high, the tray 16 pixels: both drawn at twice that, for sharp screens.
draw() { # name, size
  pnpm --silent tauri icon "design/tray/$1.svg" --output "$work/$1" --png "$2" > /dev/null
  mv "$work/$1/$2x$2.png" "$out/$1.png"
}

draw mac 44
draw mac-down 44
draw win 32
draw win-unread 32
draw win-down 32
draw win-down-unread 32
ls -l "$out"
