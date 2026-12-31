// The root of the site has no page: every address starts with a language, and nothing is rendered
// for the root when it does. A static host would answer it with "not found", so a page is written
// there once the others are rendered. It sends the visitor on to the language they chose last
// time (the cookie @nuxtjs/i18n leaves), else to the first language of their browser that the
// site has, else to the default language.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { defineNuxtModule } from '@nuxt/kit';

/** The part of the i18n options this module reads. */
interface Languages {
  defaultLocale?: string;
  locales?: (string | { code: string; name?: string })[];
}

/** The page: a script that leaves at once, and links for whoever has scripts turned off. */
export function rootPage(base: string, origin: string, fallback: string, languages: { code: string; name: string }[]) {
  const codes = languages.map((language) => language.code);
  // A browser's "zh-Hant-TW" or "en-GB" is matched by its first part when the whole is not there.
  const script = `(function () {
  var have = ${JSON.stringify(codes)};
  var chosen = (document.cookie.match(/(?:^|; )i18n_redirected=([^;]+)/) || [])[1];
  var wanted = [chosen].concat(navigator.languages || [navigator.language]);
  var to = ${JSON.stringify(fallback)};
  for (var i = 0; i < wanted.length; i++) {
    var tag = String(wanted[i] || '').toLowerCase();
    if (!tag) continue;
    var found = have.indexOf(tag) >= 0 ? tag : have.filter(function (code) {
      return code.split('-')[0] === tag.split('-')[0];
    })[0];
    if (found) { to = found; break; }
  }
  location.replace(${JSON.stringify(base)} + to + location.search + location.hash);
})();`;
  const links = languages
    .map((language) => `<li><a href="${base}${language.code}" lang="${language.code}">${language.name}</a></li>`)
    .join('\n      ');
  return `<!doctype html>
<html lang="${fallback}">
  <head>
    <meta charset="utf-8">
    <title>Ntfy Shuo</title>
    <link rel="canonical" href="${origin}${base}${fallback}">
    <noscript><meta http-equiv="refresh" content="0; url=${base}${fallback}"></noscript>
    <script>${script}</script>
  </head>
  <body>
    <ul>
      ${links}
    </ul>
  </body>
</html>
`;
}

export default defineNuxtModule({
  meta: { name: 'root-page' },
  setup(_options, nuxt) {
    nuxt.hook('nitro:init', (nitro) => {
      nitro.hooks.hook('prerender:done', () => {
        const options = nuxt.options as typeof nuxt.options & { i18n?: Languages; site?: { url?: string } };
        // Docus writes the languages in lowercase in every address.
        const languages = (options.i18n?.locales ?? []).map((locale) => {
          const code = (typeof locale === 'string' ? locale : locale.code).toLowerCase();
          return { code, name: (typeof locale === 'object' && locale.name) || code };
        });
        if (!languages.length) return;
        const fallback = (options.i18n?.defaultLocale ?? languages[0]!.code).toLowerCase();
        const origin = options.site?.url ? new URL(options.site.url).origin : '';
        const page = rootPage(nitro.options.baseURL, origin, fallback, languages);
        writeFileSync(join(nitro.options.output.publicDir, 'index.html'), page);
      });
    });
  }
});
