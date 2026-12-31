<script setup lang="ts">
// Whether there is a newer version of the app (docs/requirements.md §9), as a block of the
// settings. Nothing is downloaded before the user presses the button.
const { t, locale } = useI18n();
const { repository } = useRuntimeConfig().public;
const failed = useFailureToast();
const openLink = useOpenLink();
const { status, check, install } = useUpdates();

const idle = computed(() => status.value?.phase === 'idle');
/** A look that failed: nothing is known about a newer version, and nothing was being installed. */
const checkFailed = computed(() => Boolean(status.value?.failure) && status.value?.failedStep === 'check');
/** How far the download is, in percent, once the size is known. */
const percent = computed(() => {
  const now = status.value;
  if (now?.phase !== 'downloading' || !now.total) return null;
  return Math.min(100, Math.floor((now.downloaded / now.total) * 100));
});

const line = computed(() => {
  const now = status.value;
  if (!now) return '';
  if (!now.supported) return t('updates.unsupported');
  const version = now.available ?? '';
  if (now.phase === 'checking') return t('updates.checking');
  if (now.phase === 'installing') return t('updates.installing');
  if (now.phase === 'downloading') {
    return percent.value === null
      ? t('updates.downloading', { version })
      : t('updates.downloadingPercent', { version, percent: percent.value });
  }
  if (now.available) return t('updates.available', { version });
  // "This is the latest version" above "the check failed" would say two things at once.
  if (checkFailed.value) return t('updates.unknown');
  return now.checkedAt ? t('updates.upToDate') : t('updates.notChecked');
});
const lastChecked = computed(() =>
  status.value?.checkedAt ? t('updates.lastChecked', { time: fullTime(status.value.checkedAt, locale.value) }) : ''
);

function checkNow() {
  check().catch((error) => failed(t('updates.checkFailed'), error));
}

function installNow() {
  // A failure is in the status as well; the toast is for whoever has scrolled away.
  install().catch((error) => failed(t('updates.failed'), error));
}

function showReleaseNotes() {
  const version = status.value?.available;
  if (version) void openLink(`https://github.com/${repository}/releases/tag/v${version}`);
}
</script>

<template>
  <SettingsSection :title="t('updates.title')" :description="t('updates.description')">
    <div v-if="status" class="settings-block flex flex-col gap-4">
      <div class="flex items-center gap-4">
        <div class="flex min-w-0 flex-1 flex-col gap-1" role="status">
          <p class="text-sm" :class="status.available && idle ? 'text-highlighted font-medium' : ''">{{ line }}</p>
          <p v-if="lastChecked && idle" class="text-muted text-xs">{{ lastChecked }}</p>
        </div>
        <div v-if="status.supported" class="flex shrink-0 flex-wrap justify-end gap-2">
          <UButton
            v-if="status.available"
            :label="t('updates.releaseNotes')"
            icon="i-lucide-external-link"
            color="neutral"
            variant="ghost"
            size="sm"
            @click="showReleaseNotes"
          />
          <UButton
            :label="t('updates.check')"
            icon="i-lucide-refresh-cw"
            color="neutral"
            variant="outline"
            size="sm"
            :loading="status.phase === 'checking'"
            :disabled="!idle"
            @click="checkNow"
          />
          <UButton
            v-if="status.available"
            :label="t('updates.install')"
            icon="i-lucide-download"
            size="sm"
            :loading="status.phase === 'downloading' || status.phase === 'installing'"
            :disabled="!idle"
            @click="installNow"
          />
        </div>
      </div>
      <UProgress v-if="status.phase === 'downloading'" :model-value="percent" size="sm" />
      <UProgress v-else-if="status.phase === 'installing'" size="sm" />
      <UAlert
        v-if="status.failure && idle"
        color="warning"
        variant="subtle"
        icon="i-lucide-triangle-alert"
        :title="checkFailed ? t('updates.checkFailed') : t('updates.failed')"
        :ui="{ description: 'wrap-anywhere' }"
      >
        <template #description>
          <p v-if="checkFailed">{{ t('updates.checkFailedHint') }}</p>
          <p :class="checkFailed ? 'text-xs opacity-75' : ''">{{ status.failure }}</p>
        </template>
      </UAlert>
    </div>
  </SettingsSection>
</template>
