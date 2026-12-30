#!/bin/bash
# CI experiment, for a machine that has never seen the signing certificate: does the system's
# widget service keep the app's widget, and does the widget gallery offer it?
#
#   probe-widget.sh <dmg>            the same app under three signatures (self-signed and
#                                    untrusted, ad-hoc, self-signed and trusted), with what the
#                                    widget service logs about each
#   probe-widget.sh <dmg> gallery    screenshots of the widget gallery searched for the app
#
# Changes system trust settings and drives the screen: for a disposable CI machine only.
set -uo pipefail
dmg="$1"
app="/Applications/Ntfy Shuo.app"
appex="$app/Contents/PlugIns/NtfyShuoWidget.appex"
out="$PWD/probe-output"
work="$(mktemp -d)"
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
mkdir -p "$out"
echo "macOS $(sw_vers -productVersion) ($(uname -m))"

install() {
  local mount
  mount="$(mktemp -d)"
  hdiutil attach "$dmg" -nobrowse -readonly -mountpoint "$mount" >/dev/null
  cp -R "$mount/Ntfy Shuo.app" /Applications/
  hdiutil detach "$mount" >/dev/null
}

remove() {
  pkill -f "Ntfy Shuo.app/Contents/MacOS/ntfy-shuo"
  sleep 1
  pluginkit -r "$appex" 2>/dev/null
  "$lsregister" -u "$app" 2>/dev/null
  rm -rf "$app"
  sleep 5
}

# Opens the app and prints what the widget service logged about it since.
observe() {
  local label="$1" started
  started="$(date '+%Y-%m-%d %H:%M:%S')"
  open "$app"
  sleep 25
  echo "::group::$label: widget service"
  codesign -dvv "$app" 2>&1 | grep -E 'Authority|Signature=|flags'
  pluginkit -m -v -p com.apple.widgetkit-extension 2>/dev/null | grep -i ntfy-shuo || echo "pluginkit: not registered"
  log show --start "$started" --style compact --predicate 'process == "chronod" AND eventMessage CONTAINS[c] "ntfy-shuo"' 2>/dev/null |
    cut -c1-420 | tee "$out/$label-chronod.log" | grep -E 'Added extensions|purging instead|Purging|Ignoring|rror' | head -30
  echo "lines logged: $(wc -l < "$out/$label-chronod.log" | tr -d ' ')"
  echo "::endgroup::"
}

shot() {
  screencapture -x "$out/$1.png"
  sips -Z 1280 "$out/$1.png" >/dev/null 2>&1
}

escape() {
  osascript -e 'tell application "System Events" to key code 53' -e 'delay 1' -e 'tell application "System Events" to key code 53' >/dev/null 2>&1
  sleep 2
}

# With a context menu open on the desktop: picks "Edit Widgets…" by typing its name, then
# searches the gallery for the app.
pick_and_search() {
  local label="$1"
  shot "$label-1-menu"
  osascript -e 'tell application "System Events" to keystroke "Edit W"' -e 'delay 1' -e 'tell application "System Events" to key code 36' 2>&1 | tail -1
  sleep 6
  shot "$label-2-gallery"
  osascript -e 'tell application "System Events" to keystroke "Ntfy"' 2>&1 | tail -1
  sleep 4
  shot "$label-3-search"
  escape
}

# Three ways to open the widget gallery, each with screenshots, since nobody can look at the
# machine: the desktop's context menu through the accessibility API, a real right-click, and the
# "Edit Widgets" button at the bottom of Notification Center.
gallery() {
  osascript -e 'tell application "System Events" to set visible of (first process whose bundle identifier is "com.k90325248.ntfy-shuo") to false' 2>&1 | tail -1
  sleep 2

  echo "::group::gallery A: accessibility"
  osascript <<'OSA' 2>&1 | tail -12
tell application "System Events"
  tell process "Finder"
    set frontmost to true
    delay 1
    log (get role of every UI element of scroll area 1)
    try
      perform action "AXShowMenu" of group 1 of scroll area 1
    on error message
      log "group 1: " & message
      perform action "AXShowMenu" of scroll area 1
    end try
    delay 2
  end tell
end tell
OSA
  pick_and_search A
  echo "::endgroup::"

  echo "::group::gallery B: right-click"
  cat > "$work/rightclick.swift" <<'SWIFT'
import CoreGraphics
import Foundation
let point = CGPoint(x: 60, y: 400)
for type in [CGEventType.rightMouseDown, .rightMouseUp] {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .right)?.post(tap: .cghidEventTap)
    usleep(150_000)
}
SWIFT
  xcrun swiftc -O -o "$work/rightclick" "$work/rightclick.swift" 2>&1 | tail -3
  "$work/rightclick"
  sleep 2
  pick_and_search B
  echo "::endgroup::"

  echo "::group::gallery C: Notification Center"
  osascript <<'OSA' 2>&1 | tail -12
tell application "System Events"
  tell process "ControlCenter"
    log (get description of every menu bar item of menu bar 1)
    click (first menu bar item of menu bar 1 whose description contains "Clock")
  end tell
  delay 3
  tell process "NotificationCenter"
    set found to false
    repeat with element in (entire contents of window 1)
      try
        if (role of element is "AXButton") and ((name of element as text) contains "Edit Widgets" or (description of element as text) contains "Edit Widgets") then
          click element
          set found to true
          exit repeat
        end if
      end try
    end repeat
    log "Edit Widgets button found: " & found
  end tell
end tell
OSA
  sleep 6
  shot "C-2-gallery"
  osascript -e 'tell application "System Events" to keystroke "Ntfy"' 2>&1 | tail -1
  sleep 4
  shot "C-3-search"
  escape
  echo "::endgroup::"
}

if [ "${2:-variants}" = gallery ]; then
  install
  observe untrusted
  gallery
else
  install
  observe untrusted

  remove
  install
  codesign --force -s - --options runtime --timestamp=none --entitlements macos-widget/Widget/Widget.entitlements "$appex"
  codesign --force -s - --options runtime --timestamp=none "$app"
  observe adhoc

  remove
  install
  codesign -d --extract-certificates="$work/cert" "$app" 2>/dev/null
  openssl x509 -inform DER -in "$work/cert0" -out "$work/cert.pem"
  sudo security add-trusted-cert -d -r trustRoot -p codeSign -k /Library/Keychains/System.keychain "$work/cert.pem"
  observe trusted
fi
ls -la "$out"
