<script setup lang="ts">
import type { BackendError, Startup } from '~/types/backend';

// The frame every page sits in: the title bar, and under it the page in its layout. It is also
// where the app is asked how it started, once, whichever page is shown first.
useDesktopSetup();

const { t } = useI18n();
const errorText = useErrorText();
const sources = useSources();
const settings = useSettings();
const gaps = useGaps();
const updates = useUpdates();

/** Why the app could not set itself up, if it could not: there is then nothing to show but that. */
const failure = ref<BackendError | null>(null);
onMounted(async () => {
  let firstRun = false;
  try {
    ({ firstRun } = await backend<Startup>('startup'));
  } catch (error) {
    const failed = asBackendError(error);
    // In a plain browser there is no app to ask; the pages then show themselves empty.
    if (failed.kind !== 'noBackend') failure.value = failed;
  }
  await Promise.all([sources.refresh(), settings.refresh(), gaps.refresh(), updates.refresh()]);
  // Nobody has set the app up yet: the guide takes them through it (docs/requirements.md §3.12).
  if (firstRun) await navigateTo('/welcome', { replace: true });
});
</script>

<template>
  <div class="desktop-shell">
    <DesktopTitlebar />
    <main class="relative min-h-0 flex-1">
      <UEmpty
        v-if="failure"
        icon="i-lucide-circle-alert"
        :title="t('startup.failedTitle')"
        :description="errorText(failure)"
        variant="naked"
        class="h-full"
      >
        <template #body><ErrorDetail :detail="failure.detail" class="text-center" /></template>
      </UEmpty>
      <slot v-else />
    </main>
  </div>
</template>
