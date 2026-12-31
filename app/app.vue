<script setup lang="ts">
import { en, zh_tw } from '@nuxt/ui/locale';

const { locale } = useI18n();
// Nuxt UI's own texts, and through them Shuo UI's, in the app's language.
const uiLocale = computed(() => (locale.value === 'zh-TW' ? zh_tw : en));
useHead({ htmlAttrs: { lang: locale } });
</script>

<template>
  <UApp :locale="uiLocale">
    <DesktopShell>
      <NuxtLayout>
        <NuxtPage />
      </NuxtLayout>
    </DesktopShell>
  </UApp>
</template>
