import type { Release } from '~/types/backend';

/** A version in the list of the settings: a published one, or the one that is running. */
export interface ListedVersion extends Release {
  /** This copy of the app is this version. */
  current: boolean;
  /** GitHub does not list it: a version that was not published, or was taken back. */
  unlisted: boolean;
}

const numbersOf = (version: string) =>
  version
    .trim()
    .replace(/^v/, '')
    .split(/[.+-]/)
    .slice(0, 3)
    .map((part) => Number.parseInt(part, 10) || 0);

/** Which of two versions is the newer: above zero when it is the first. */
export function compareVersions(first: string, second: string): number {
  const [left, right] = [numbersOf(first), numbersOf(second)];
  for (let index = 0; index < 3; index++) {
    const difference = (left[index] ?? 0) - (right[index] ?? 0);
    if (difference) return difference;
  }
  return 0;
}

/**
 * What a release says in one language. A release written in several marks each of them
 * (scripts/release/notes.mjs): `<!-- notes:zh-TW -->` … `<!-- /notes -->`. The language asked for is
 * given, else English, else the first one there is. A release without marks is given whole.
 */
export function notesIn(notes: string, language: string): string {
  const written = new Map<string, string>();
  for (const [, marked, text] of notes.matchAll(/<!--\s*notes:([\w-]+)\s*-->([\s\S]*?)<!--\s*\/notes\s*-->/g)) {
    if (marked && !written.has(marked)) written.set(marked, (text ?? '').trim());
  }
  if (!written.size) return notes;
  return written.get(language) ?? written.get('en') ?? [...written.values()][0]!;
}

/**
 * The versions to list, newest first: what GitHub lists, and the running one wherever it belongs
 * among them, also when GitHub does not list it.
 */
export function listVersions(published: readonly Release[], running: string): ListedVersion[] {
  const versions: ListedVersion[] = published.map((release) => ({
    ...release,
    current: compareVersions(release.version, running) === 0,
    unlisted: false
  }));
  if (!versions.some((version) => version.current)) {
    versions.push({ version: running, title: '', notes: '', publishedAt: null, current: true, unlisted: true });
  }
  return versions.sort((first, second) => compareVersions(second.version, first.version));
}
