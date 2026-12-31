import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { brokenLinks, samePages } from '../scripts/docs-check.mjs';
import { repository } from '../scripts/release/common.mjs';
import { languages } from '../scripts/release/notes.mjs';
import { describedVersions, marker, pageName, releaseNotes, withReleaseNotes } from '../site/modules/release-notes.ts';
import { rootPage } from '../site/modules/root-page.ts';

/** The documentation site's languages: the folders of its content. */
const siteLanguages = readdirSync('site/content', { withFileTypes: true })
  .filter((entry) => entry.isDirectory())
  .map((entry) => entry.name)
  .sort();

/** A folder of release notes, removed again when the test is over. */
function notesOf(versions: Record<string, Record<string, string>>, t: { after: (fn: () => void) => void }) {
  const dir = mkdtempSync(join(tmpdir(), 'release-notes-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const [version, notes] of Object.entries(versions)) {
    mkdirSync(join(dir, version));
    for (const [language, text] of Object.entries(notes)) writeFileSync(join(dir, version, `${language}.md`), text);
  }
  return dir;
}

test('the site speaks the languages of the app', () => {
  assert.deepEqual(
    siteLanguages,
    languages()
      .map((language) => language.toLowerCase())
      .sort()
  );
});

// The pages of one language are the pages of the other: a page that exists in one only would
// leave the language switch with nowhere to go.
test('every language of the site has the same pages', () => {
  const pagesOf = (language: string) =>
    (readdirSync(join('site/content', language), { recursive: true }) as string[])
      .map((path) => path.replaceAll('\\', '/'))
      .filter((path) => path.endsWith('.md') || path.endsWith('.yml'))
      .sort();
  const [first, ...others] = siteLanguages;
  for (const language of others) assert.deepEqual(pagesOf(language), pagesOf(first!));
});

test('the site names the repository the releases are published in', () => {
  const address = `https://github.com/${repository}`;
  assert.ok(readFileSync('site/app/app.config.ts', 'utf8').includes(`url: '${address}'`));
  assert.ok(readFileSync('site/modules/release-notes.ts', 'utf8').includes(`const repository = '${address}'`));
});

test('the newest version is first, and only versions count', (t) => {
  const dir = notesOf(
    { '0.9.0': { en: 'Nine.' }, '0.10.0': { en: 'Ten.' }, '0.9.1': { en: 'Nine one.' }, 'install': { en: 'How.' } },
    t
  );
  assert.deepEqual(describedVersions(dir), ['0.10.0', '0.9.1', '0.9.0']);
  assert.deepEqual(describedVersions(join(dir, 'nothing-here')), []);
});

test('each version shows its notes in the language of the page', (t) => {
  const dir = notesOf(
    { '0.1.0': { 'en': 'First.\n', 'zh-TW': '第一版。\n' }, '0.2.0': { 'en': 'Second.', 'zh-TW': '第二版。' } },
    t
  );
  assert.equal(
    releaseNotes(dir, 'zh-tw'),
    [
      '## 0.2.0\n\n第二版。\n\n[0.2.0 的下載](https://github.com/k90325248/ntfy-shuo/releases/tag/v0.2.0)',
      '## 0.1.0\n\n第一版。\n\n[0.1.0 的下載](https://github.com/k90325248/ntfy-shuo/releases/tag/v0.1.0)'
    ].join('\n\n')
  );
  assert.match(releaseNotes(dir, 'en'), /^## 0\.2\.0\n\nSecond\.\n\n\[Downloads for 0\.2\.0\]/);
});

test('a version that one language does not describe stops the site', (t) => {
  const dir = notesOf({ '0.1.0': { 'en': 'First.', 'zh-TW': '  \n' } }, t);
  assert.throws(() => releaseNotes(dir, 'zh-tw'), /release-notes\/0\.1\.0 has no notes in zh-tw/);
});

test('a page keeps its own words and gets the notes below the marked line', (t) => {
  const dir = notesOf({ '0.1.0': { en: 'First.' } }, t);
  const line = `${marker} written from the notes -->`;
  const page = `---\ntitle: Releases\n---\n\nOpening words.\n\n${line}\n\n## 0.0.1\n\nOld.\n`;
  const written = withReleaseNotes(page, dir, 'en');
  assert.ok(written.startsWith(`---\ntitle: Releases\n---\n\nOpening words.\n\n${line}\n\n## 0.1.0\n\nFirst.\n\n`));
  assert.ok(!written.includes('Old.'));
  // Writing it again changes nothing.
  assert.equal(withReleaseNotes(written, dir, 'en'), written);
  assert.throws(() => withReleaseNotes('---\ntitle: Releases\n---\n', dir, 'en'), /has lost the line/);
});

// The Releases pages are in the repository with the notes already in them. They are written again
// by every build of the site, so this only fails when the notes changed and no build followed.
test('the Releases pages say what release-notes/ says', () => {
  for (const language of siteLanguages) {
    const path = join('site/content', language, pageName);
    const page = readFileSync(path, 'utf8');
    assert.equal(
      withReleaseNotes(page, 'release-notes', language),
      page,
      `${path} is behind release-notes/: run "pnpm docs:generate" and commit the page`
    );
  }
});

test('the first address of the site leads to a language', () => {
  const page = rootPage('/ntfy-shuo/', 'https://example.org', 'en', [
    { code: 'en', name: 'English' },
    { code: 'zh-tw', name: '繁體中文' }
  ]);
  assert.match(page, /var have = \["en","zh-tw"\];/);
  assert.match(page, /var to = "en";/);
  assert.match(page, /location\.replace\("\/ntfy-shuo\/" \+ to \+ location\.search \+ location\.hash\)/);
  // Without scripts: the default language, and a link to each.
  assert.ok(page.includes('<meta http-equiv="refresh" content="0; url=/ntfy-shuo/en">'));
  assert.ok(page.includes('<a href="/ntfy-shuo/zh-tw" lang="zh-tw">繁體中文</a>'));
  assert.ok(page.includes('<link rel="canonical" href="https://example.org/ntfy-shuo/en">'));
});

test('a link inside the site has to lead to a page and to a heading', () => {
  const rendered = new Map([
    [
      'en/usage',
      [
        '<a href="/docs/en/install#macos">fine</a>',
        '<a class="x" href="/docs/zh-tw/install/#%E5%AE%89%E8%A3%9D">fine, written as a browser sends it</a>',
        '<a href="/docs/en/install#linux">no such heading</a>',
        '<a href="/docs/en/gone">no such page</a>',
        '<a href="/docs/icon.svg">a file</a>',
        '<a href="/docs/missing.png">no such file</a>',
        '<a href="https://example.org/docs/en/gone">another site</a>',
        '<a href="#here">this page</a>'
      ].join('')
    ],
    ['en/install', '<h2 id="macos">macOS</h2>'],
    ['zh-tw/install', '<h2 id="安裝">安裝</h2>']
  ]);
  const { broken, checked } = brokenLinks(rendered, '/docs/', (path: string) => path === 'icon.svg');
  assert.equal(checked, 6);
  assert.deepEqual(broken, [
    'en/usage: /docs/en/install#linux (no such heading)',
    'en/usage: /docs/en/gone (no such page)',
    'en/usage: /docs/missing.png (no such page)'
  ]);
});

// What a page at the top of a language's folder turns into: the landing page, at its address.
test('two addresses that show one page are found', () => {
  const page = (title: string, description: string) =>
    `<title>${title}</title><meta name="description" content="${description}">`;
  const rendered = new Map([
    ['en', page('Ntfy Shuo', 'A desktop client.')],
    ['en/releases', page('Ntfy Shuo', 'A desktop client.')],
    ['en/help/releases', page('Releases', 'What is new.')],
    // The same words in another language's pages are another page.
    ['zh-tw', page('Ntfy Shuo', 'A desktop client.')]
  ]);
  assert.deepEqual(samePages(rendered), ['en = en/releases']);
});
