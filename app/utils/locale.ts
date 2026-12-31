/** The languages the app is translated into (docs/requirements.md §2.3). */
export const appLocales = ['zh-TW', 'en'] as const;
export type AppLocale = (typeof appLocales)[number];

/**
 * The app's language for a system that prefers `languages`, most preferred first: the first one the
 * app has. Every Chinese variant gets Traditional Chinese, the only Chinese there is; a system with
 * neither Chinese nor English gets English.
 */
export function systemLocale(languages: readonly string[]): AppLocale {
  for (const language of languages) {
    const primary = language.toLowerCase().split('-')[0];
    if (primary === 'zh') return 'zh-TW';
    if (primary === 'en') return 'en';
  }
  return 'en';
}
