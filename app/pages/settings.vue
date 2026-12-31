<script setup lang="ts">
import type { TabsItem } from '@nuxt/ui';
import type { Server } from '~/types/backend';
import appIcon from '~~/src-tauri/icons/128x128@2x.png';

// The settings (docs/requirements.md §3.9): a page of its own beside the sources, one column in the
// middle under its own heading. Each tab is a few blocks (SettingsSection.vue), each with a heading
// and a row for every setting (SettingRow.vue). The rules for notifications (§3.5) come with 0.2;
// until then that tab says whether the system shows notifications at all.
const { t, locale } = useI18n();
const { appVersion } = useRuntimeConfig().public;
const updates = useUpdates();
const route = useRoute();
const confirm = useConfirm();
const failed = useFailureToast();
const { servers, subscriptionsOf, unreadOf } = useSources();
const { settings, save } = useSettings();
const actions = useSourceActions();
const { platform } = useDesktop();
const { autostart, refresh: refreshAutostart, set: setAutostart } = useAutostart();
onMounted(refreshAutostart);

const tabs = computed<TabsItem[]>(() => [
  { label: t('settings.servers'), icon: 'i-lucide-server', slot: 'servers', value: 'servers' },
  { label: t('settings.subscriptions'), icon: 'i-lucide-rss', slot: 'subscriptions', value: 'subscriptions' },
  { label: t('settings.notifications'), icon: 'i-lucide-bell', slot: 'notifications', value: 'notifications' },
  { label: t('settings.general'), icon: 'i-lucide-sliders-horizontal', slot: 'general', value: 'general' },
  { label: t('settings.about'), icon: 'i-lucide-info', slot: 'about', value: 'about' }
]);

/**
 * The tab that is open. It is part of the address: a link can name one (the notice of a newer
 * version opens "about"), and back and forward in the title bar walk through the tabs as well.
 */
const tab = computed({
  get: () => {
    const wanted = route.query.tab;
    return typeof wanted === 'string' && tabs.value.some((item) => item.value === wanted) ? wanted : 'servers';
  },
  set: (wanted: string) => {
    if (wanted !== tab.value) void navigateTo({ path: route.path, query: { tab: wanted } });
  }
});

/** How the app signs in to a server, in words. */
function signInOf(server: Server) {
  if (server.auth === 'none') return t('servers.signedInAs.none');
  if (server.auth === 'token') {
    return server.username
      ? t('servers.signedInAs.token', { username: server.username })
      : t('servers.signedInAs.tokenUnnamed');
  }
  if (server.auth === 'basic') return t('servers.signedInAs.basic', { username: server.username });
  return server.tokenExpiresAt
    ? t('servers.signedInAs.issuedUntil', {
        username: server.username,
        date: dayOf(server.tokenExpiresAt, locale.value)
      })
    : t('servers.signedInAs.issued', { username: server.username });
}

function statusOf(server: Server) {
  const { connection } = server;
  if (connection.state === 'disconnected') {
    return { color: 'error' as const, text: t(`connection.problem.${connection.problem}`), detail: connection.detail };
  }
  const color =
    connection.state === 'connected' ? 'success' : connection.state === 'connecting' ? 'warning' : 'neutral';
  return { color: color as 'success' | 'warning' | 'neutral', text: t(`connection.${connection.state}`), detail: '' };
}

const retentions = computed(() => [
  ...[7, 30, 90].map((days) => ({ value: days, label: t('settings.retentionDays', { days }) })),
  { value: 0, label: t('settings.retentionForever') }
]);
const retention = computed({
  get: () => settings.value.retentionDays ?? 0,
  set: (days: number) => void changeRetention(days || null)
});

async function changeRetention(days: number | null) {
  const before = settings.value.retentionDays;
  if (days === before) return;
  // A shorter period deletes at once what is older than it: not something to do by a slip of the hand.
  if (days !== null && (before === null || days < before)) {
    const confirmed = await confirm({
      title: t('settings.retentionShorterTitle', { days }),
      description: t('settings.retentionShorterDescription', { days }),
      confirm: t('settings.retentionShorterConfirm'),
      destructive: true
    });
    if (!confirmed) return;
  }
  try {
    await save({ retentionDays: days });
  } catch (error) {
    failed(t('settings.saveFailed'), error);
  }
}

const externalImages = computed({
  get: () => settings.value.externalImages,
  set: (shown: boolean) =>
    void save({ externalImages: shown }).catch((error) => failed(t('settings.saveFailed'), error))
});
const disconnectNotice = computed({
  get: () => settings.value.disconnectNotice,
  set: (told: boolean) =>
    void save({ disconnectNotice: told }).catch((error) => failed(t('settings.saveFailed'), error))
});
const startAtLogin = computed({
  get: () => autostart.value?.enabled ?? false,
  set: (enabled: boolean) => void setAutostart(enabled).catch((error) => failed(t('settings.saveFailed'), error))
});
</script>

<template>
  <div class="min-w-0 flex-1 overflow-y-auto">
    <div class="mx-auto flex max-w-3xl flex-col gap-6 px-8 py-8">
      <header class="flex flex-col gap-1.5">
        <h1 class="text-highlighted text-2xl font-semibold">{{ t('settings.title') }}</h1>
        <p class="text-muted text-sm">{{ t('settings.description') }}</p>
      </header>

      <UTabs v-model="tab" :items="tabs" variant="link" :ui="{ content: 'flex flex-col gap-5 pt-5' }">
        <template #servers>
          <SettingsSection v-for="server in servers" :key="server.id" :title="hostOf(server.url)">
            <template #aside>
              <UBadge :label="statusOf(server).text" :color="statusOf(server).color" variant="subtle" />
            </template>
            <div class="settings-block flex flex-col gap-4">
              <dl class="selectable grid grid-cols-[max-content_minmax(0,1fr)] gap-x-8 gap-y-2.5 text-sm">
                <dt class="text-muted">{{ t('servers.address') }}</dt>
                <dd class="wrap-anywhere">{{ server.url }}</dd>
                <dt class="text-muted">{{ t('servers.method') }}</dt>
                <dd>{{ signInOf(server) }}</dd>
              </dl>
              <UAlert
                v-if="!server.encrypted"
                color="warning"
                variant="subtle"
                icon="i-lucide-lock-open"
                :title="t('servers.unencryptedTitle')"
                :description="t('servers.unencryptedDescription')"
              />
              <p v-if="statusOf(server).detail" class="text-muted text-xs wrap-anywhere">
                {{ statusOf(server).detail }}
              </p>
            </div>
            <div class="settings-block flex flex-wrap gap-2">
              <UButton
                :label="t('servers.changeSignIn')"
                icon="i-lucide-key-round"
                color="neutral"
                variant="outline"
                size="sm"
                @click="actions.changeSignIn(server)"
              />
              <UButton
                :label="t('servers.remove')"
                icon="i-lucide-trash"
                color="error"
                variant="outline"
                size="sm"
                @click="actions.removeServer(server)"
              />
            </div>
          </SettingsSection>
          <p v-if="!servers.length" class="text-muted text-sm">{{ t('sources.noServers') }}</p>
          <UButton :label="t('servers.add')" icon="i-lucide-plus" class="self-start" @click="actions.addServer()" />
        </template>

        <template #subscriptions>
          <SettingsSection v-for="server in servers" :key="server.id" :title="hostOf(server.url)">
            <template #aside>
              <UButton
                :label="t('subscriptions.add')"
                icon="i-lucide-plus"
                color="neutral"
                variant="outline"
                size="sm"
                @click="actions.addSubscription(server.id)"
              />
            </template>
            <ul class="divide-default divide-y">
              <li
                v-for="topic in subscriptionsOf(server.id)"
                :key="topic.id"
                class="flex min-h-14 items-center gap-3 px-5 py-2.5"
              >
                <div class="flex min-w-0 flex-1 items-center gap-2">
                  <span class="truncate text-sm font-medium">{{ topic.displayName || topic.topic }}</span>
                  <UBadge
                    v-if="topic.problem === 'forbidden'"
                    :label="t('subscriptions.forbiddenShort')"
                    color="error"
                    variant="subtle"
                    size="sm"
                  />
                  <span v-if="unreadOf(topic.id)" class="text-muted text-xs">
                    {{ t('subscriptions.unread', { count: unreadOf(topic.id) }) }}
                  </span>
                </div>
                <UButton
                  :label="t('subscriptions.clear')"
                  color="neutral"
                  variant="ghost"
                  size="sm"
                  @click="actions.clearSubscription(topic)"
                />
                <UButton
                  :label="t('subscriptions.remove')"
                  color="error"
                  variant="ghost"
                  size="sm"
                  @click="actions.removeSubscription(topic)"
                />
              </li>
              <li v-if="!subscriptionsOf(server.id).length" class="text-muted px-5 py-4 text-sm">
                {{ t('sources.noTopics') }}
              </li>
            </ul>
          </SettingsSection>
          <p v-if="!servers.length" class="text-muted text-sm">{{ t('settings.subscriptionsNeedServer') }}</p>
        </template>

        <template #notifications>
          <NotificationPermission section />
          <SettingsSection :title="t('settings.sections.connection')">
            <SettingRow
              v-slot="row"
              toggle
              :title="t('notifications.disconnectNotice')"
              :description="t('notifications.disconnectNoticeDescription')"
            >
              <ShuoSwitch
                v-model="disconnectNotice"
                :aria-labelledby="row.labelledBy"
                :aria-describedby="row.describedBy"
              />
            </SettingRow>
          </SettingsSection>
        </template>

        <template #general>
          <SettingsSection :title="t('settings.sections.startup')">
            <SettingRow
              v-slot="row"
              toggle
              :title="t('settings.autostart')"
              :description="
                autostart && !autostart.available
                  ? t('settings.autostartUnavailable')
                  : t('settings.autostartDescription')
              "
            >
              <ShuoSwitch
                v-model="startAtLogin"
                :disabled="!autostart?.available"
                :aria-labelledby="row.labelledBy"
                :aria-describedby="row.describedBy"
              />
            </SettingRow>
            <p class="settings-block text-muted flex gap-2.5 text-sm">
              <UIcon name="i-lucide-info" class="mt-0.5 size-4 shrink-0" />
              <span>{{ t(`settings.background.${platform === 'windows' ? 'windows' : 'macos'}`) }}</span>
            </p>
          </SettingsSection>
          <SettingsSection :title="t('settings.sections.messages')">
            <SettingRow v-slot="row" :title="t('settings.retention')" :description="t('settings.retentionDescription')">
              <ShuoSelectMenu
                v-model="retention"
                :items="retentions"
                value-key="value"
                :clear="false"
                :search-input="false"
                :aria-labelledby="row.labelledBy"
                :aria-describedby="row.describedBy"
                class="w-36"
              />
            </SettingRow>
            <SettingRow
              v-slot="row"
              toggle
              :title="t('settings.externalImages')"
              :description="t('settings.externalImagesDescription')"
            >
              <ShuoSwitch
                v-model="externalImages"
                :aria-labelledby="row.labelledBy"
                :aria-describedby="row.describedBy"
              />
            </SettingRow>
          </SettingsSection>
        </template>

        <template #about>
          <UpdatePanel />
          <ReleaseHistory />
          <UCard as="section" :ui="{ body: 'flex items-center gap-4 px-5 py-4 sm:px-5 sm:py-4' }">
            <img :src="appIcon" alt="" class="size-12 shrink-0" />
            <div class="flex min-w-0 flex-1 flex-col gap-0.5">
              <h2 class="text-highlighted font-semibold">{{ t('app.name') }}</h2>
              <p class="text-muted text-sm">{{ t('app.description') }}</p>
            </div>
            <span class="text-muted shrink-0 text-sm">v{{ updates.status.value?.current ?? appVersion }}</span>
          </UCard>
        </template>
      </UTabs>
    </div>
  </div>
</template>
