// Sets the project's version in every place that must agree on it (see common.mjs).
//
//   node scripts/release/bump.mjs 0.1.1
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { languages } from './notes.mjs';

const version = process.argv[2];
if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version ?? ''))
  throw new Error('Usage: node scripts/release/bump.mjs <major.minor.patch>');

/** Replaces the one place in a file that a pattern finds; anything else means the file has changed shape. */
function rewrite(path, pattern, replacement) {
  const before = readFileSync(path, 'utf8');
  const found = before.match(new RegExp(pattern.source, pattern.flags.replace('g', '') + 'g')) ?? [];
  if (found.length !== 1) throw new Error(`${path}: expected one match of ${pattern}, found ${found.length}`);
  writeFileSync(path, before.replace(pattern, replacement));
}

rewrite('package.json', /^ {2}"version": "[^"]+"/m, `  "version": "${version}"`);
rewrite('src-tauri/tauri.conf.json', /^ {2}"version": "[^"]+"/m, `  "version": "${version}"`);
// The workspace's version, which every crate takes.
rewrite('src-tauri/Cargo.toml', /^version = "[^"]+"/m, `version = "${version}"`);
for (const crate of ['ntfy-shuo', 'ntfy-shuo-core', 'ntfy-shuo-notify', 'ntfy-shuo-secrets']) {
  rewrite('src-tauri/Cargo.lock', new RegExp(`(name = "${crate}"\\r?\\nversion = )"[^"]+"`), `$1"${version}"`);
}
// What is new in this version is written in every language the app speaks (notes.mjs). The files
// start empty, which the tests and the release refuse: a version does not go out undescribed.
mkdirSync(`release-notes/${version}`, { recursive: true });
const notes = languages().map((language) => `release-notes/${version}/${language}.md`);
for (const path of notes) if (!existsSync(path)) writeFileSync(path, '');
console.log(
  `Version ${version}. Write what is new in ${notes.join(' and ')}, commit, then tag v${version} to release.`
);
