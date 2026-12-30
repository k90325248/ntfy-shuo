#!/bin/bash
# Makes the self-signed "Ntfy Shuo" certificate usable by codesign on a GitHub-hosted runner.
# For a disposable CI machine only: it trusts the certificate system-wide. Prints no secret.
set -euo pipefail
keychain="$RUNNER_TEMP/signing.keychain-db"
password="$(uuidgen)"
printf '%s' "$MACOS_CERTIFICATE_BASE64" | base64 --decode > "$RUNNER_TEMP/signing.p12"
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$RUNNER_TEMP/signing.p12" -k "$keychain" -P "$MACOS_CERTIFICATE_PASSWORD" \
  -T /usr/bin/codesign -T /usr/bin/security >/dev/null
rm -f "$RUNNER_TEMP/signing.p12"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
security list-keychains -d user -s "$keychain" "$HOME/Library/Keychains/login.keychain-db"
# A self-signed certificate counts as a valid signing identity only once it is trusted.
security find-certificate -c "Ntfy Shuo" -p "$keychain" > "$RUNNER_TEMP/signing.pem"
sudo security add-trusted-cert -d -r trustRoot -p codeSign -k /Library/Keychains/System.keychain "$RUNNER_TEMP/signing.pem"
security find-identity -v -p codesigning "$keychain" | grep -q '"Ntfy Shuo"'
