import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { notesIn } from '../app/utils/versions.ts';
import { projectVersion, repository } from '../scripts/release/common.mjs';
import { languages, releaseBody } from '../scripts/release/notes.mjs';

// The repository is named where the releases are written (scripts/release), where the app looks
// for updates (tauri.conf.json) and where the pages link to a version's notes (nuxt.config.ts).
test('the app looks for updates where the releases are published', () => {
  const tauri = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
  assert.deepEqual(tauri.plugins.updater.endpoints, [
    `https://github.com/${repository}/releases/latest/download/latest.json`
  ]);
  assert.match(readFileSync('nuxt.config.ts', 'utf8'), new RegExp(`repository: '${repository}'`));
});

// Every release says what is new in every language the app speaks (release-notes/). This fails as
// soon as the version is raised without its notes, long before a tag is pushed.
test('the version being built is described in every language of the app', () => {
  const version = projectVersion();
  assert.deepEqual(languages(), ['en', 'zh-TW']);
  const body = releaseBody(version);
  for (const language of languages()) {
    const written = readFileSync(`release-notes/${version}/${language}.md`, 'utf8').trim();
    // The app finds its own language's part in what GitHub shows (app/utils/versions.ts).
    assert.equal(notesIn(body, language), written);
    assert.ok(body.includes(readFileSync(`release-notes/install/${language}.md`, 'utf8').trim()));
  }
});

test('a version nobody described cannot be released', () => {
  assert.throws(() => releaseBody('99.0.0'), /every release is described in every language/);
});
