<script setup lang="ts">
import { listVersions, notesIn } from '~/utils/versions';

// The versions that have been published and what each says about itself (docs/requirements.md
// §3.9): the versions on the left, the chosen one on the right. GitHub is asked when this is shown.
const { t, locale } = useI18n();
const { appVersion, repository } = useRuntimeConfig().public;
const openLink = useOpenLink();
const { status } = useUpdates();
const { history, loading, load } = useReleaseHistory();
onMounted(() => void load());

const running = computed(() => status.value?.current ?? String(appVersion));
const versions = computed(() => listVersions(history.value?.releases ?? [], running.value));

/** The version the user picked. Until then, and when it is gone from the list, the running one. */
const picked = ref<string>();
const selected = computed(
  () =>
    versions.value.find((version) => version.version === picked.value) ??
    versions.value.find((version) => version.current)
);

const details = useTemplateRef<HTMLElement>('details');
function pick(version: string) {
  picked.value = version;
  details.value?.scrollTo({ top: 0 });
}

/** The day a version was published, if GitHub says when. */
function publishedOn(written: string | null) {
  const at = written ? Date.parse(written) : Number.NaN;
  return Number.isNaN(at) ? '' : dayOf(at / 1000, locale.value);
}

/** What there is to say about the list itself: GitHub could not be read just now. */
const note = computed(() => {
  const now = history.value;
  if (!now?.failure) return '';
  return now.fetchedAt
    ? t('releases.stale', { time: shortDateTime(now.fetchedAt, locale.value) })
    : t('releases.unreachable');
});

/** What the chosen version says, in the language of the pages where it is written in several. */
const notes = computed(() => (selected.value ? notesIn(selected.value.notes, locale.value) : ''));

/** What stands in for the notes of a version that has none to show. */
const placeholder = computed(() => {
  const version = selected.value;
  if (!version || notes.value) return '';
  if (!version.unlisted) return t('releases.noNotes');
  if (!history.value) return t('releases.loading');
  return history.value.fetchedAt ? t('releases.unlisted') : t('releases.notRead');
});

function openOnGitHub(version: string) {
  void openLink(`https://github.com/${repository}/releases/tag/v${version}`);
}
</script>

<template>
  <SettingsSection :title="t('releases.title')" :description="t('releases.description')">
    <template #aside>
      <span v-if="note" class="text-muted max-w-48 text-right text-xs" role="status">{{ note }}</span>
      <UButton
        :label="t('releases.refresh')"
        icon="i-lucide-refresh-cw"
        color="neutral"
        variant="outline"
        size="sm"
        :loading="loading"
        @click="load(true)"
      />
    </template>
    <div class="grid h-96 grid-cols-[11rem_minmax(0,1fr)]">
      <nav
        class="border-default flex min-h-0 flex-col gap-1 overflow-y-auto border-r p-2"
        :aria-label="t('releases.versions')"
      >
        <button
          v-for="version in versions"
          :key="version.version"
          type="button"
          class="release-row"
          :aria-current="version.version === selected?.version ? 'true' : undefined"
          @click="pick(version.version)"
        >
          <span class="flex items-center justify-between gap-2">
            <span class="font-medium">v{{ version.version }}</span>
            <UBadge v-if="version.current" :label="t('releases.current')" color="primary" variant="subtle" size="sm" />
          </span>
          <span v-if="publishedOn(version.publishedAt)" class="text-muted text-xs">
            {{ publishedOn(version.publishedAt) }}
          </span>
        </button>
      </nav>
      <div
        v-if="selected"
        ref="details"
        class="min-h-0 min-w-0 overflow-y-auto p-5"
        role="region"
        :aria-label="t('releases.notesOf', { version: selected.version })"
        tabindex="0"
      >
        <div class="mb-4 flex items-start gap-3">
          <div class="flex min-w-0 flex-1 flex-col gap-0.5">
            <h3 class="text-highlighted font-semibold wrap-anywhere">
              {{ selected.title || `${t('app.name')} ${selected.version}` }}
            </h3>
            <p v-if="publishedOn(selected.publishedAt)" class="text-muted text-xs">
              {{ t('releases.publishedOn', { date: publishedOn(selected.publishedAt) }) }}
            </p>
          </div>
          <UButton
            v-if="!selected.unlisted"
            :label="t('releases.openOnGitHub')"
            icon="i-lucide-external-link"
            color="neutral"
            variant="ghost"
            size="xs"
            @click="openOnGitHub(selected.version)"
          />
        </div>
        <MessageBody v-if="notes" :body="notes" markdown class="text-sm" />
        <p v-else class="text-muted text-sm">{{ placeholder }}</p>
      </div>
    </div>
  </SettingsSection>
</template>
