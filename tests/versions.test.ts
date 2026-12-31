import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Release } from '../app/types/backend.ts';
import { compareVersions, listVersions, notesIn } from '../app/utils/versions.ts';

const release = (version: string): Release => ({
  version,
  title: `Ntfy Shuo ${version}`,
  notes: `notes of ${version}`,
  publishedAt: '2026-01-01T00:00:00Z'
});

test('versions are compared number by number', () => {
  assert.ok(compareVersions('0.1.10', '0.1.9') > 0);
  assert.ok(compareVersions('0.2.0', '0.10.0') < 0);
  assert.equal(compareVersions('v1.2.3', '1.2.3'), 0);
  assert.ok(compareVersions('1.0.0', '0.99.99') > 0);
});

test('the running version is marked among the published ones', () => {
  const versions = listVersions([release('0.1.1'), release('0.1.0'), release('0.0.3')], '0.1.0');
  assert.deepEqual(
    versions.map(({ version, current, unlisted }) => ({ version, current, unlisted })),
    [
      { version: '0.1.1', current: false, unlisted: false },
      { version: '0.1.0', current: true, unlisted: false },
      { version: '0.0.3', current: false, unlisted: false }
    ]
  );
  assert.equal(versions[1]?.notes, 'notes of 0.1.0');
});

test('a running version GitHub does not list is listed where it belongs', () => {
  const versions = listVersions([release('0.0.10'), release('0.0.9')], '0.1.0');
  assert.deepEqual(
    versions.map(({ version, current, unlisted }) => ({ version, current, unlisted })),
    [
      { version: '0.1.0', current: true, unlisted: true },
      { version: '0.0.10', current: false, unlisted: false },
      { version: '0.0.9', current: false, unlisted: false }
    ]
  );
  assert.equal(listVersions([release('0.2.0'), release('0.0.9')], '0.1.0')[1]?.version, '0.1.0');
});

test('with nothing read there is the running version alone', () => {
  assert.deepEqual(listVersions([], '0.1.0'), [
    { version: '0.1.0', title: '', notes: '', publishedAt: null, current: true, unlisted: true }
  ]);
});

test('a release written in several languages is shown in one', () => {
  const written = [
    '## English',
    '',
    '<!-- notes:en -->',
    'What is new.',
    '<!-- /notes -->',
    '',
    'How to install.',
    '',
    '## 繁體中文',
    '',
    '<!-- notes:zh-TW -->',
    '這一版的新東西。',
    '<!-- /notes -->',
    '',
    '怎麼安裝。'
  ].join('\n');
  assert.equal(notesIn(written, 'zh-TW'), '這一版的新東西。');
  assert.equal(notesIn(written, 'en'), 'What is new.');
  // A language the release was not written in: English.
  assert.equal(notesIn(written, 'ja'), 'What is new.');
  // No English either: the first one there is.
  assert.equal(notesIn('<!-- notes:zh-TW -->\n只有中文\n<!-- /notes -->', 'ja'), '只有中文');
});

test('a release without marks is shown whole', () => {
  assert.equal(notesIn('A verification build.', 'zh-TW'), 'A verification build.');
  assert.equal(notesIn('', 'en'), '');
});
