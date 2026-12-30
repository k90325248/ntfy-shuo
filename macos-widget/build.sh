#!/bin/zsh
# Builds the widget extension (.appex) with swiftc, without an Xcode project, and signs it with
# the app's identity. The right-click settings (App Intents) need Xcode's
# appintentsmetadataprocessor, so full Xcode must be installed and selected (xcode-select).
# Tauri runs this before bundling (scripts/build-widget.mjs) and copies the result into the app's
# Contents/PlugIns (bundle.macOS.files).
#
#   build.sh <app identifier> <version> <signing identity>
set -euo pipefail
cd "${0:A:h}"

IDENTIFIER="$1"
VERSION="$2"
IDENTITY="$3"
MODULE="NtfyShuoWidget"
DEPLOYMENT="14.0"
TARGET="arm64-apple-macos$DEPLOYMENT"
APPEX="build/$MODULE.appex"
BINARY="$APPEX/Contents/MacOS/$MODULE"
WORK="build/intermediates"
SOURCES=(Widget/*.swift)

rm -rf build
mkdir -p "$APPEX/Contents/MacOS" "$APPEX/Contents/Resources" "$WORK"

# The settings' options come from constant values the compiler emits; the protocols gathered are
# Xcode's defaults (SWIFT_EMIT_CONST_VALUE_PROTOCOLS).
print -r -- '["AppIntent","EntityQuery","AppEntity","TransientEntity","AppEnum","AppShortcutProviding","AppShortcutsProvider","AnyResolverProviding","AppIntentsPackage","DynamicOptionsProvider","_IntentValueRepresentable","_AssistantIntentsProvider","_GenerativeFunctionExtractable","IntentValueQuery","Resolver"]' > "$WORK/protocols.json"

# The entry point must be _NSExtensionMain (Xcode's default for extensions): it sets up the
# extension environment and then calls @main. Without it the widget crashes in ExtensionFoundation.
xcrun swiftc -O -wmo -parse-as-library -application-extension -target "$TARGET" -module-name "$MODULE" \
  -framework WidgetKit -framework SwiftUI -framework Foundation -framework AppIntents \
  -emit-const-values-path "$WORK/$MODULE.swiftconstvalues" \
  -Xfrontend -const-gather-protocols-file -Xfrontend "$WORK/protocols.json" \
  -Xlinker -e -Xlinker _NSExtensionMain \
  -o "$BINARY" "${SOURCES[@]}"

# Contents/Resources/Metadata.appintents, from which the system shows the right-click options
print -rl -- "${SOURCES[@]:a}" > "$WORK/sources.txt"
print -r -- "${WORK:a}/$MODULE.swiftconstvalues" > "$WORK/constvalues.txt"
: > "$WORK/metadata.txt"
xcrun appintentsmetadataprocessor \
  --toolchain-dir "$(xcode-select -p)/Toolchains/XcodeDefault.xctoolchain" \
  --module-name "$MODULE" --sdk-root "$(xcrun --sdk macosx --show-sdk-path)" \
  --xcode-version "$(xcodebuild -version | awk '/Build version/ {print $3}')" \
  --platform-family macOS --deployment-target "$DEPLOYMENT" --target-triple "$TARGET" \
  --bundle-identifier "$IDENTIFIER.widget" --output "$APPEX/Contents/Resources" --binary-file "$BINARY" \
  --source-file-list "$WORK/sources.txt" --swift-const-vals-list "$WORK/constvalues.txt" \
  --metadata-file-list "$WORK/metadata.txt" --static-metadata-file-list "$WORK/metadata.txt" \
  --compile-time-extraction --deployment-aware-processing --no-app-shortcuts-localization
rm -rf "$WORK"

cp Widget/Info.plist "$APPEX/Contents/Info.plist"
plutil -replace CFBundleIdentifier -string "$IDENTIFIER.widget" "$APPEX/Contents/Info.plist"
plutil -replace CFBundleShortVersionString -string "$VERSION" "$APPEX/Contents/Info.plist"
# The system rereads a widget's sizes and description only when CFBundleVersion changes, so it
# differs on every build.
plutil -replace CFBundleVersion -string "$(date +%Y%m%d%H%M%S)" "$APPEX/Contents/Info.plist"

codesign --force --options runtime --timestamp=none --sign "$IDENTITY" \
  --entitlements Widget/Widget.entitlements "$APPEX"
codesign --verify --strict "$APPEX"
echo "widget: $APPEX ($IDENTIFIER.widget $VERSION, signed with $IDENTITY)"
