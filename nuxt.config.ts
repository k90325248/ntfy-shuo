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
  runtimeConfig: { public: { appVersion: packageJson.version } },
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
      // Named only in .ts files, which the scan skips.
      icons: ['lucide:inbox', 'lucide:mail', 'lucide:star', 'lucide:settings-2', 'lucide:info']
    }
  }
});
