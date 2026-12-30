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

# Opens the widget gallery from the desktop's context menu, searches it for the app, and saves
# screenshots, since nobody can look at the machine. The menu needs a real right-click: the
# accessibility API's "show menu" opens nothing on the desktop.
gallery() {
  osascript -e 'tell application "System Events" to set visible of (first process whose bundle identifier is "com.k90325248.ntfy-shuo") to false' 2>&1 | tail -1
  cat > "$work/click.swift" <<'SWIFT'
import CoreGraphics
import Foundation
// click <left|right> <x> <y>, in screen points
let arguments = CommandLine.arguments
let right = arguments[1] == "right"
let point = CGPoint(x: Double(arguments[2])!, y: Double(arguments[3])!)
CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
usleep(200_000)
for type in right ? [CGEventType.rightMouseDown, .rightMouseUp] : [CGEventType.leftMouseDown, .leftMouseUp] {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: right ? .right : .left)?.post(tap: .cghidEventTap)
    usleep(150_000)
}
SWIFT
  xcrun swiftc -O -o "$work/click" "$work/click.swift" 2>&1 | tail -3
  sleep 2

  # The widget gallery belongs to Notification Center, which CI images may keep switched off.
  echo "::group::Notification Center"
  local domain="gui/$(id -u)" service="com.apple.notificationcenterui.agent"
  echo "before: $(pgrep -lf 'NotificationCenter.app' | head -1 || true)"
  launchctl print-disabled "$domain" 2>/dev/null | grep -i -E 'notificationcenter|chronod|widget' || echo "nothing about it is disabled"
  if ! pgrep -f 'NotificationCenter.app' >/dev/null; then
    # As the login session's own agent, so that Finder's "Edit Widgets" request reaches it
    launchctl enable "$domain/$service" 2>&1 | tail -1
    launchctl bootstrap "$domain" /System/Library/LaunchAgents/com.apple.notificationcenterui.plist 2>&1 | tail -1
    launchctl kickstart "$domain/$service" 2>&1 | tail -1
    sleep 10
    launchctl print "$domain/$service" 2>&1 | grep -E '^\s*(state|pid) =' | head -3
    echo "after: $(pgrep -lf 'NotificationCenter.app' | head -1 || echo 'still not running')"
    # Let the widget service look at the app again now that its host runs
    remove
    install
    observe with-notification-center
    osascript -e 'tell application "System Events" to set visible of (first process whose bundle identifier is "com.k90325248.ntfy-shuo") to false' 2>&1 | tail -1
  fi
  echo "::endgroup::"

  echo "::group::gallery"
  "$work/click" right 60 400
  sleep 2
  shot 1-menu
  # The menu item, through accessibility if the open menu can be found, else where macOS 15 and 26
  # both draw it on a 1024x768 screen
  clicked="$(osascript <<'OSA' 2>&1 | tail -1
tell application "System Events" to tell process "Finder"
  repeat with place in {"process", "group", "scroll area"}
    try
      if place as text is "process" then
        click (first menu item of menu 1 whose name starts with "Edit Widgets")
      else if place as text is "group" then
        click (first menu item of menu 1 of group 1 of scroll area 1 whose name starts with "Edit Widgets")
      else
        click (first menu item of menu 1 of scroll area 1 whose name starts with "Edit Widgets")
      end if
      return "clicked through accessibility: " & place
    end try
  end repeat
  return "not found through accessibility"
end tell
OSA
)"
  echo "$clicked"
  case "$clicked" in clicked*) ;; *) "$work/click" left 130 490 ;; esac
  sleep 7
  shot 2-gallery
  osascript -e 'tell application "System Events" to keystroke "Ntfy"' 2>&1 | tail -1
  sleep 5
  shot 3-search
  # The same answer as text: everything in the gallery that names the app
  osascript <<'OSA' 2>&1 | tail -8
tell application "System Events"
  set owners to name of every process whose name contains "Notification" or name contains "Widget"
  log "processes: " & (owners as text)
  repeat with owner in owners
    tell process (owner as text)
      set hits to {}
      repeat with w in windows
        repeat with element in (entire contents of w)
          repeat with field in {"name", "value", "description"}
            try
              if field as text is "name" then
                set t to (name of element) as text
              else if field as text is "value" then
                set t to (value of element) as text
              else
                set t to (description of element) as text
              end if
              if t contains "Ntfy" and hits does not contain t then set end of hits to t
            end try
          end repeat
        end repeat
      end repeat
      log (owner as text) & " windows: " & (count of windows) & ", mentions of the app: " & (count of hits)
      repeat with hit in hits
        log "  " & hit
      end repeat
    end tell
  end repeat
end tell
OSA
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
