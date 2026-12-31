import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { appLocales } from '../app/utils/locale.ts';

type Messages = { [key: string]: string | Messages };

/** Every message's path, such as `nav.settings`. */
function keys(messages: Messages, prefix = ''): string[] {
  return Object.entries(messages).flatMap(([key, value]) =>
    typeof value === 'string' ? [prefix + key] : keys(value, `${prefix}${key}.`)
  );
}

const load = (locale: string): Messages =>
  JSON.parse(readFileSync(new URL(`../i18n/locales/${locale}.json`, import.meta.url), 'utf8'));

test('every language has the same messages', () => {
  const [first, ...rest] = appLocales.map((locale) => ({ locale, keys: keys(load(locale)).sort() }));
  for (const other of rest) assert.deepEqual(other.keys, first!.keys, `${other.locale} differs from ${first!.locale}`);
});

test('no message is empty', () => {
  for (const locale of appLocales) {
    const messages = load(locale);
    const read = (path: string) =>
      path.split('.').reduce<string | Messages>((at, key) => (at as Messages)[key]!, messages);
    for (const key of keys(messages)) assert.notEqual((read(key) as string).trim(), '', `${locale}: ${key}`);
  }
});
