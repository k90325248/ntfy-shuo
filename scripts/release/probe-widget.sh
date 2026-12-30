#!/bin/bash
# CI experiment, for a machine that has never seen the signing certificate: does the system's
# widget service keep the app's widget, and does the widget gallery offer it? Installs the same
# app under three signatures (self-signed and untrusted, ad-hoc, self-signed and trusted), logs
# what the widget service says about each, and takes a screenshot of the gallery searched for
# the app. Changes system trust settings: for a disposable CI machine only.
#
#   probe-widget.sh <dmg>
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

# Opens the widget gallery from the desktop's context menu, searches for the app, and saves a
# screenshot.
gallery() {
  local label="$1"
  echo "::group::$label: gallery"
  osascript <<'OSA' 2>&1 | tail -5
tell application "System Events"
  tell process "Finder"
    set frontmost to true
    delay 1
    perform action "AXShowMenu" of scroll area 1
    delay 1
    set names to name of every menu item of menu 1 of scroll area 1
    log names
    click (first menu item of menu 1 of scroll area 1 whose name starts with "Edit Widgets")
  end tell
  delay 5
  keystroke "Ntfy"
  delay 4
end tell
OSA
  screencapture -x "$out/$label-gallery.png"
  sips -Z 1600 "$out/$label-gallery.png" >/dev/null 2>&1
  osascript -e 'tell application "System Events" to key code 53' -e 'delay 1' -e 'tell application "System Events" to key code 53' 2>&1 | tail -1
  sleep 2
  echo "::endgroup::"
}

install
observe untrusted
gallery untrusted

remove
install
codesign --force -s - --options runtime --timestamp=none --entitlements macos-widget/Widget/Widget.entitlements "$appex"
codesign --force -s - --options runtime --timestamp=none "$app"
observe adhoc
gallery adhoc

remove
install
codesign -d --extract-certificates="$work/cert" "$app" 2>/dev/null
openssl x509 -inform DER -in "$work/cert0" -out "$work/cert.pem"
sudo security add-trusted-cert -d -r trustRoot -p codeSign -k /Library/Keychains/System.keychain "$work/cert.pem"
observe trusted
gallery trusted
ls -la "$out"
