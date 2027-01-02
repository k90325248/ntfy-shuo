<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui';
import type { Source } from '~/composables/useHistory';
import type { Server, Subscription } from '~/types/backend';
import { sourceQuery } from '~/utils/sourceRoute';

// The left column (docs/requirements.md §3.9): everything, unread, starred, and each server with
// its topics and how many messages wait in them. It stays beside the settings too, where picking
// any of them leads back to the messages.
const { t } = useI18n();
const route = useRoute();
const { servers, counts, loaded, subscriptionsOf, unreadOf } = useSources();
const { source } = useHistory();
const actions = useSourceActions();

const fixed = computed<{ source: Source; label: string; icon: string; count: number }[]>(() => [
  { source: { kind: 'all' }, label: t('sources.all'), icon: 'i-lucide-inbox', count: 0 },
  { source: { kind: 'unread' }, label: t('sources.unread'), icon: 'i-lucide-mail', count: counts.value.unread },
  { source: { kind: 'starred' }, label: t('sources.starred'), icon: 'i-lucide-star', count: 0 }
]);

/** Whether the settings are what is shown beside this column: then none of the sources is. */
const inSettings = computed(() => route.path.startsWith('/settings'));

function isShown(candidate: Source) {
  if (inSettings.value) return false;
  const shown = source.value;
  if (shown.kind !== candidate.kind) return false;
  if (shown.kind === 'server') return shown.serverId === (candidate as typeof shown).serverId;
  if (shown.kind === 'subscription') return shown.subscriptionId === (candidate as typeof shown).subscriptionId;
  return true;
}

/**
 * Shows a source's messages, from wherever the user is. The source is part of the address
 * (plugins/source-route.client.ts), so that back in the title bar returns to the one before.
 */
async function pick(picked: Source) {
  await navigateTo({ path: '/', query: sourceQuery(picked) });
}

/** How a server's connection is doing, as a dot and in words. */
function statusOf(server: Server) {
  const { connection } = server;
  if (connection.state === 'connected') return { dot: 'bg-success', text: t('connection.connected') };
  if (connection.state === 'connecting') return { dot: 'bg-warning animate-pulse', text: t('connection.connecting') };
  if (connection.state === 'idle') return { dot: 'bg-accented', text: t('connection.idle') };
  if (connection.state === 'topicsRefused') return { dot: 'bg-error', text: t('connection.topicsRefused') };
  return { dot: 'bg-error', text: t(`connection.problem.${connection.problem}`) };
}

function serverMenu(server: Server): DropdownMenuItem[][] {
  return [
    [
      {
        label: t('subscriptions.add'),
        icon: 'i-lucide-plus',
        onSelect: () => void actions.addSubscription(server.id)
      },
      {
        label: t('servers.changeSignIn'),
        icon: 'i-lucide-key-round',
        onSelect: () => void actions.changeSignIn(server)
      }
    ],
    [
      {
        label: t('servers.remove'),
        icon: 'i-lucide-trash',
        color: 'error',
        onSelect: () => void actions.removeServer(server)
      }
    ]
  ];
}

function topicMenu(subscription: Subscription): DropdownMenuItem[][] {
  return [
    [
      {
        label: t('messages.markAllRead'),
        icon: 'i-lucide-check-check',
        onSelect: () => void actions.markSubscriptionRead(subscription)
      }
    ],
    [
      {
        label: t('subscriptions.clear'),
        icon: 'i-lucide-eraser',
        color: 'error',
        onSelect: () => void actions.clearSubscription(subscription)
      },
      {
        label: t('subscriptions.remove'),
        icon: 'i-lucide-bell-off',
        color: 'error',
        onSelect: () => void actions.removeSubscription(subscription)
      }
    ]
  ];
}
</script>

<template>
  <UDashboardSidebar
    id="sources"
    resizable
    :collapsible="false"
    :toggle="false"
    :default-size="230"
    :min-size="190"
    :max-size="340"
    :ui="{ body: 'gap-4 px-2 py-3', footer: 'px-2 py-2' }"
  >
    <nav :aria-label="t('sources.title')" class="flex flex-col gap-0.5">
      <button
        v-for="item in fixed"
        :key="item.source.kind"
        type="button"
        class="source-row"
        :aria-current="isShown(item.source) ? 'true' : undefined"
        @click="pick(item.source)"
      >
        <UIcon :name="item.icon" class="size-4 shrink-0" />
        <span class="truncate">{{ item.label }}</span>
        <span v-if="item.count" class="source-count">{{ item.count }}</span>
      </button>
    </nav>

    <section v-for="server in servers" :key="server.id" class="flex flex-col gap-0.5">
      <!-- A right click on a row brings the same menu as its "more" button. -->
      <UContextMenu :items="serverMenu(server)">
        <div class="source-item is-server">
          <button
            type="button"
            class="source-row font-medium"
            :aria-current="isShown({ kind: 'server', serverId: server.id }) ? 'true' : undefined"
            @click="pick({ kind: 'server', serverId: server.id })"
          >
            <UTooltip :text="statusOf(server).text">
              <span class="flex size-4 shrink-0 items-center justify-center">
                <span class="size-2 rounded-full" :class="statusOf(server).dot" />
              </span>
            </UTooltip>
            <span class="truncate">{{ hostOf(server.url) }}</span>
            <UTooltip v-if="!server.encrypted" :text="t('servers.unencryptedTitle')">
              <UIcon name="i-lucide-lock-open" class="text-warning size-3.5 shrink-0" />
            </UTooltip>
          </button>
          <div class="source-tools">
            <UTooltip :text="t('subscriptions.add')">
              <UButton
                icon="i-lucide-plus"
                color="neutral"
                variant="ghost"
                size="xs"
                :aria-label="t('subscriptions.add')"
                @click="actions.addSubscription(server.id)"
              />
            </UTooltip>
            <UDropdownMenu :items="serverMenu(server)" :content="{ align: 'start' }">
              <UButton
                icon="i-lucide-ellipsis"
                color="neutral"
                variant="ghost"
                size="xs"
                :aria-label="t('common.more')"
              />
            </UDropdownMenu>
          </div>
        </div>
      </UContextMenu>

      <p
        v-if="server.connection.state === 'disconnected' && server.connection.problem === 'unauthorized'"
        class="px-2.5 pb-1 text-xs"
      >
        <UButton
          :label="t('servers.signInAgain')"
          color="error"
          variant="link"
          size="xs"
          class="p-0"
          @click="actions.changeSignIn(server)"
        />
      </p>

      <UContextMenu v-for="topic in subscriptionsOf(server.id)" :key="topic.id" :items="topicMenu(topic)">
        <div class="source-item">
          <button
            type="button"
            class="source-row ps-8.5"
            :aria-current="isShown({ kind: 'subscription', subscriptionId: topic.id }) ? 'true' : undefined"
            @click="pick({ kind: 'subscription', subscriptionId: topic.id })"
          >
            <span class="truncate">{{ topic.displayName || topic.topic }}</span>
            <UTooltip v-if="topic.problem === 'forbidden'" :text="t('subscriptions.forbidden')">
              <UIcon name="i-lucide-lock" class="text-error size-3.5 shrink-0" />
            </UTooltip>
            <span v-if="unreadOf(topic.id)" class="source-count">
              {{ unreadOf(topic.id) }}
            </span>
          </button>
          <div class="source-tools">
            <UDropdownMenu :items="topicMenu(topic)" :content="{ align: 'start' }">
              <UButton
                icon="i-lucide-ellipsis"
                color="neutral"
                variant="ghost"
                size="xs"
                :aria-label="t('common.more')"
              />
            </UDropdownMenu>
          </div>
        </div>
      </UContextMenu>
      <p v-if="!subscriptionsOf(server.id).length" class="text-dimmed ps-8.5 pe-2 text-xs">
        {{ t('sources.noTopics') }}
      </p>
    </section>

    <p v-if="loaded && !servers.length" class="text-dimmed px-2.5 text-sm">{{ t('sources.noServers') }}</p>

    <template #footer>
      <div class="flex w-full flex-col gap-0.5">
        <button type="button" class="source-row" @click="actions.addServer()">
          <UIcon name="i-lucide-plus" class="size-4 shrink-0" />
          <span class="truncate">{{ t('servers.add') }}</span>
        </button>
        <NuxtLink to="/settings" class="source-row" :aria-current="inSettings ? 'page' : undefined">
          <UIcon name="i-lucide-settings-2" class="size-4 shrink-0" />
          <span class="truncate">{{ t('nav.settings') }}</span>
        </NuxtLink>
      </div>
    </template>
  </UDashboardSidebar>
</template>
