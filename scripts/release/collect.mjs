// After `tauri build` on one platform: copies what gets published into release-assets/ under
// names without spaces, with a record of the update file and its signature for assemble.mjs.
//
//   node scripts/release/collect.mjs <target> <rust triple>
import { copyFileSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { projectVersion, targets } from './common.mjs';

const version = projectVersion();
const [target, triple] = process.argv.slice(2);
if (!targets.includes(target)) throw new Error(`Unsupported target ${target}`);

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory() ? (entry.name.endsWith('.app') ? [] : files(join(dir, entry.name))) : [join(dir, entry.name)]
  );
}
function only(paths, suffix) {
  const found = paths.filter((path) => path.endsWith(suffix));
  if (found.length !== 1) throw new Error(`Expected one ${suffix} file, found ${found.length}`);
  return found[0];
}

const built = files(`src-tauri/target/${triple}/release/bundle`);
const mac = target === 'darwin-aarch64';
// What the updater downloads: the app archive on macOS, the installer itself on Windows.
const suffix = mac ? '.app.tar.gz' : '-setup.exe';
const update = only(built, suffix);
const file = `Ntfy-Shuo_${version}_${target}${suffix}`;
mkdirSync('release-assets', { recursive: true });
copyFileSync(update, `release-assets/${file}`);
const signature = readFileSync(`${update}.sig`, 'utf8').trim();
writeFileSync(`release-assets/${target}.json`, JSON.stringify({ target, version, file, signature }));
if (mac) copyFileSync(only(built, '.dmg'), `release-assets/Ntfy-Shuo_${version}_${target}.dmg`);
