// The "Releases" page of each language has a title and opening words like any other page, and
// below them what is new in every version. That part is written from release-notes/, where each
// version is described once per language (docs/release.md): the same text goes into the GitHub
// release and is what the app shows under Settings › About, so it is not written a third time by
// hand. It is written again whenever the site is built or served. The pages stay in the
// repository, so that "Edit this page" has something to open; tests/site.test.ts fails when they
// have fallen behind the notes.
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { defineNuxtModule } from '@nuxt/kit';

const repository = 'https://github.com/k90325248/ntfy-shuo';

/**
 * The page's file in the folder of every language. It is inside a section, not beside the
 * sections: with more than one language, Docus shows its landing page at every address that has
 * a single part after the language.
 */
export const pageName = '4.help/2.releases.md';

/** How the line starts below which a page is written from the notes. */
export const marker = '<!-- release-notes:';

/** The link under each version. A language that is not here gets the English one. */
const downloads: Record<string, string> = {
  'en': 'Downloads for {version}',
  'zh-tw': '{version} 的下載'
};

/** "0.10.0" comes before "0.9.0": the newest version is first. */
function newestFirst(a: string, b: string) {
  const [x, y] = [a, b].map((version) => version.split('.').map(Number));
  for (let at = 0; at < 3; at++) {
    if (x![at] !== y![at]) return (y![at] ?? 0) - (x![at] ?? 0);
  }
  return 0;
}

/** The versions that are described, newest first. */
export function describedVersions(notesDir: string) {
  if (!existsSync(notesDir)) return [];
  return readdirSync(notesDir)
    .filter((name) => /^\d+\.\d+\.\d+$/.test(name))
    .sort(newestFirst);
}

/** What one language says about every version. Fails when a version lacks that language. */
export function releaseNotes(notesDir: string, language: string) {
  const link = downloads[language.toLowerCase()] ?? downloads.en!;
  return describedVersions(notesDir)
    .map((version) => {
      const file = readdirSync(join(notesDir, version)).find(
        (name) => name.toLowerCase() === `${language.toLowerCase()}.md`
      );
      const notes = file ? readFileSync(join(notesDir, version, file), 'utf8').trim() : '';
      if (!notes) throw new Error(`release-notes/${version} has no notes in ${language}`);
      const label = link.replace('{version}', version);
      return `## ${version}\n\n${notes}\n\n[${label}](${repository}/releases/tag/v${version})`;
    })
    .join('\n\n');
}

/** A page with everything below its marked line written again from the notes. */
export function withReleaseNotes(page: string, notesDir: string, language: string) {
  const at = page.indexOf(marker);
  if (at < 0) throw new Error(`The Releases page in ${language} has lost the line that starts with ${marker}`);
  const end = page.indexOf('\n', at);
  const kept = (end < 0 ? page : page.slice(0, end)).trimEnd();
  const notes = releaseNotes(notesDir, language);
  return notes ? `${kept}\n\n${notes}\n` : `${kept}\n`;
}

export default defineNuxtModule({
  meta: { name: 'release-notes' },
  setup(_options, nuxt) {
    const notesDir = resolve(nuxt.options.rootDir, '../release-notes');
    const contentDir = join(nuxt.options.rootDir, 'content');
    for (const language of readdirSync(contentDir, { withFileTypes: true })) {
      if (!language.isDirectory()) continue;
      const path = join(contentDir, language.name, pageName);
      const before = readFileSync(path, 'utf8');
      const after = withReleaseNotes(before, notesDir, language.name);
      // Left alone when nothing changed, so that a served site does not see a change of its own.
      if (after !== before) writeFileSync(path, after);
    }
  }
});
