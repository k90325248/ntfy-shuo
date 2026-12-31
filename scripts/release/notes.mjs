// What a release says about itself on GitHub: for every language the app speaks, what is new in
// this version (release-notes/<version>/<language>.md) and how to install it
// (release-notes/install/<language>.md). The app shows what is new in its own language: the marks
// around it are what it looks for (app/utils/versions.ts).
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { projectVersion } from './common.mjs';

/** What each language calls itself, as the heading of its part. */
const names = { 'en': 'English', 'zh-TW': '繁體中文' };

/** The languages the app speaks, English first. */
export function languages() {
  return readdirSync('i18n/locales')
    .filter((file) => file.endsWith('.json'))
    .map((file) => file.slice(0, -'.json'.length))
    .sort((first, second) => (first === 'en' ? -1 : second === 'en' ? 1 : first.localeCompare(second)));
}

function read(path) {
  const text = existsSync(path) ? readFileSync(path, 'utf8').trim() : '';
  if (!text) throw new Error(`${path} is missing or empty: every release is described in every language`);
  if (/<!--\s*\/?notes/.test(text)) throw new Error(`${path} must not carry the marks this script adds`);
  return text;
}

/** The whole text of the release of `version`. It fails when a language has nothing to say. */
export function releaseBody(version) {
  return languages()
    .map((language) => {
      const name = names[language];
      if (!name) throw new Error(`scripts/release/notes.mjs does not know what ${language} calls itself`);
      const changes = read(`release-notes/${version}/${language}.md`);
      const install = read(`release-notes/install/${language}.md`);
      return `## ${name}\n\n<!-- notes:${language} -->\n${changes}\n<!-- /notes -->\n\n${install}\n`;
    })
    .join('\n');
}

// Run by itself, it writes the text of this version's release to the file it is given.
if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const target = process.argv[2];
  if (!target) throw new Error('Usage: node scripts/release/notes.mjs <file to write>');
  writeFileSync(target, releaseBody(projectVersion()));
}
