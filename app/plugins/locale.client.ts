import { systemLocale } from '~/utils/locale';

// The interface follows the system's language (docs/requirements.md §2.3).
export default defineNuxtPlugin(async (nuxtApp) => {
  await nuxtApp.$i18n.setLocale(systemLocale(navigator.languages));
});
