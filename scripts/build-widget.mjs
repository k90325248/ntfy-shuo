// Builds the macOS desktop widget (macos-widget/) right before Tauri bundles the app;
// bundle.macOS.files then copies it into Contents/PlugIns. The widget takes the app's identifier
// (its own is that plus `.widget`), version and signing identity. APPLE_SIGNING_IDENTITY overrides
// the configured identity, as it does for Tauri itself.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

if (process.platform !== 'darwin') process.exit(0);
const config = (file) => JSON.parse(readFileSync(new URL(`../src-tauri/${file}`, import.meta.url), 'utf8'));
const { identifier, version } = config('tauri.conf.json');
const identity = process.env.APPLE_SIGNING_IDENTITY || config('tauri.macos.conf.json').bundle.macOS.signingIdentity;
execFileSync(new URL('../macos-widget/build.sh', import.meta.url).pathname, [identifier, version, identity], {
  stdio: 'inherit'
});
