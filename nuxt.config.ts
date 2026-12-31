import packageJson from './package.json';

// https://nuxt.com/docs/api/configuration/nuxt-config
export default defineNuxtConfig({
  modules: ['@nuxt/eslint', '@nuxt/ui', '@shuo/ui', '@vueuse/nuxt', '@nuxtjs/i18n'],

  // The pages run inside Tauri's webview only: no server renders them.
  ssr: false,

  devtools: { enabled: false },

  css: ['~/assets/css/main.css'],
  // Light and dark follow the system (docs/requirements.md §2.2); there is no switch in the app.
  colorMode: { preference: 'system', fallback: 'light' },
  // No web fonts: the app only connects to the user's servers, GitHub and what messages link to (§4.2).
  ui: { fonts: false },
  runtimeConfig: { public: { appVersion: packageJson.version, repository: 'k90325248/ntfy-shuo' } },
  // Avoids "EMFILE: too many open files" from watching the Rust build directory.
  ignore: ['**/src-tauri/**'],

  // A port of its own, so the app's dev server does not fight another project's over 3000.
  devServer: { port: 3210 },

  compatibilityDate: '2026-06-30',

  vite: {
    // Prebundle at startup what pages import later, so opening them never stops for a dependency
    // optimization and reload during development.
    optimizeDeps: {
      include: ['@tauri-apps/api/core', '@tauri-apps/api/event', '@tauri-apps/api/window']
    },
    // Better support for Tauri CLI output
    clearScreen: false,
    // Signing secrets use TAURI_* in CI; never expose that prefix to the webview.
    envPrefix: ['VITE_'],
    server: {
      // Tauri requires a consistent port
      strictPort: true
    }
  },

  eslint: {
    config: {
      stylistic: {
        commaDangle: 'never',
        braceStyle: '1tbs'
      }
    }
  },

  i18n: {
    // One window, no URLs to share: the language is not part of the route.
    strategy: 'no_prefix',
    defaultLocale: 'en',
    // The app picks the language itself (plugins/locale.client.ts), from the system's.
    detectBrowserLanguage: false,
    locales: [
      { code: 'zh-TW', language: 'zh-TW', name: '繁體中文', file: 'zh-TW.json' },
      { code: 'en', language: 'en', name: 'English', file: 'en.json' }
    ]
  },

  icon: {
    // Icons are bundled with the app instead of fetched from the Iconify API (§4.2).
    provider: 'none',
    clientBundle: {
      scan: true,
      // What the scan does not find: the icons named only in .ts files, and the ones Nuxt UI and
      // Shuo UI use by themselves (a dialog's close button, a menu's check mark and the like).
      icons: [
        ...['inbox', 'mail', 'star', 'circle-alert', 'triangle-alert', 'info', 'copy-check', 'circle-check'],
        ...['arrow-down', 'arrow-left', 'arrow-right', 'arrow-up', 'arrow-up-right', 'calendar', 'check'],
        ...['chevron-down', 'chevron-left', 'chevron-right', 'chevron-up', 'chevrons-left', 'chevrons-right'],
        ...['circle-x', 'clock', 'copy', 'download', 'ellipsis', 'eye', 'eye-off', 'file', 'folder', 'folder-open'],
        ...['grip-vertical', 'hash', 'lightbulb', 'list', 'loader-circle', 'menu', 'minus', 'monitor', 'moon'],
        ...['panel-left-close', 'panel-left-open', 'paperclip', 'pencil', 'plus', 'rotate-ccw', 'search'],
        ...['square', 'sun', 'terminal', 'trash', 'upload', 'x', 'refresh-cw']
      ].map((name) => `lucide:${name}`)
    }
  }
});
