#!/bin/bash
# Installs the built DMG on a machine that has never seen the signing certificate, and reports
# whether macOS runs the app and registers its widget. Nobody can click on a CI machine, so this
# tests neither Gatekeeper's first-open dialog nor the notification permission prompt.
#
#   check-macos.sh <dmg>
set -uo pipefail
dmg="$1"
app="/Applications/Ntfy Shuo.app"
failed=0

echo "macOS $(sw_vers -productVersion) ($(uname -m))"
mount="$(mktemp -d)"
hdiutil attach "$dmg" -nobrowse -readonly -mountpoint "$mount" >/dev/null || exit 1
cp -R "$mount/Ntfy Shuo.app" /Applications/ || exit 1
hdiutil detach "$mount" >/dev/null

echo "::group::Signature"
codesign -dvv "$app" 2>&1 | grep -E 'Identifier|Authority|Signature|TeamIdentifier|flags'
codesign --verify --deep --strict "$app" 2>&1 && echo "signature: valid" || { echo "signature: INVALID"; failed=1; }
echo "Gatekeeper (expected to reject an app without an Apple signature):"
spctl --assess --type execute -vv "$app" 2>&1
echo "::endgroup::"

open "$app"
sleep 20
if pgrep -f "Ntfy Shuo.app/Contents/MacOS/ntfy-shuo" >/dev/null; then echo "app: running"; else echo "app: NOT running"; failed=1; fi
if pluginkit -m -v -p com.apple.widgetkit-extension 2>/dev/null | grep -i "ntfy-shuo"; then
  echo "widget: registered"
else
  echo "widget: NOT registered"
  failed=1
fi

echo "::group::Self-check"
"$app/Contents/MacOS/ntfy-shuo" --self-check || { echo "self-check: FAILED"; failed=1; }
echo "::endgroup::"

# What the system's own services said about the app. chronod is the widget service: whether it
# keeps the extension it was told about decides whether the widget is offered to the user.
echo "::group::System log about the app"
log show --last 3m --style compact --predicate '(process == "amfid" OR process == "chronod" OR process == "pkd" OR process == "usernoted" OR process == "syspolicyd") AND (eventMessage CONTAINS[c] "ntfy-shuo" OR eventMessage CONTAINS[c] "NtfyShuo" OR eventMessage CONTAINS[c] "Ntfy Shuo")' 2>/dev/null | tail -60
echo "::endgroup::"
echo "::group::Widget service log"
log show --last 3m --style compact --predicate 'process == "chronod"' 2>/dev/null | tail -200
echo "::endgroup::"
exit "$failed"
