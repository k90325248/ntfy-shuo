// The documentation site. Docus supplies the layout (Nuxt UI and Nuxt Content); the pages are the
// Markdown files in content/<language>/. It is a Nuxt project of its own that shares the
// repository's packages: `pnpm docs:dev` runs it, `pnpm docs:generate` renders it to static files.

// The site is published at https://k90325248.github.io/ntfy-shuo/. The sub-path is given when the
// site is built for GitHub Pages (NUXT_APP_BASE_URL); on a developer's machine it is `/`.
const origin = 'https://k90325248.github.io';
const base = `${(process.env.NUXT_APP_BASE_URL ?? '/').replace(/\/+$/, '')}/`;

export default defineNuxtConfig({
  extends: ['docus'],
  // Docus leaves loading @nuxtjs/i18n to a site that has more than one language.
  modules: ['@nuxtjs/i18n'],

  // The origin alone: the sub-path is added from the app's base address.
  site: { url: origin, name: 'Ntfy Shuo' },

  // Docus does not put the base address before the icon's, so it is done here.
  appConfig: {
    header: { logo: { favicon: `${base}icon.svg` } }
  },

  compatibilityDate: '2026-06-30',

  nitro: {
    prerender: {
      // A link to a page that does not exist stops the build. Docus lets it pass.
      failOnError: true,
      // page/index.html instead of page.html. GitHub Pages looks for the folder first, and a
      // folder of the same name exists (it holds the page's payload), so page.html is never found.
      autoSubfolderIndex: true
    }
  },

  // One folder of content per language, and every address starts with the language (Docus always
  // uses the prefix, in lowercase). The root has no page: modules/root-page.ts writes one that
  // sends the visitor on.
  i18n: {
    defaultLocale: 'en',
    locales: [
      { code: 'en', name: 'English' },
      { code: 'zh-TW', name: '繁體中文' }
    ]
  },

  // Static files have no server to answer an MCP client.
  mcp: { enabled: false },
  // No pictures for link previews. The ones Docus draws have no font for Chinese, so half of the
  // pages would be shown as rows of empty boxes.
  ogImage: { enabled: false },

  // A robots.txt only counts at the root of a domain, which this site does not have.
  robots: { robotsTxt: false }
});
