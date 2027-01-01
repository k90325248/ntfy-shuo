<script setup lang="ts">
import type { ContextMenuItem } from '@nuxt/ui';
import type { Gap, Message } from '~/types/backend';
import { emojiOf, headlineOf, placeGaps, previewOf } from '~/utils/messages';

// The middle column (docs/requirements.md §3.9): the messages of what the left column has selected,
// with search and filters (§3.7).
const { t, locale } = useI18n();
const errorText = useErrorText();
const sources = useSources();
const history = useHistory();
const actions = useSourceActions();
const failed = useFailureToast();
const { gaps } = useGaps();
const { source, messages, loading, complete, failure, selected, minPriority, range, filtered } = history;

// A right click on a row brings what can be done to its message. One menu serves every row: which
// message it is for is settled as the click arrives, before the menu looks at it. Between the rows
// there is nothing to do, so the menu is off there.
const messageActions = useMessageActions();
const aimedId = ref<number | null>(null);
const menuOpen = ref(false);
const aimed = computed(() => messages.value.find((message) => message.id === aimedId.value));
function aim(event: MouseEvent) {
  const row = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-message-id]') : null;
  aimedId.value = row ? Number(row.dataset.messageId) : null;
}
const rowMenu = computed<ContextMenuItem[][]>(() => {
  const message = aimed.value;
  if (!message) return [];
  return [
    [
      {
        label: message.read ? t('messages.markUnread') : t('messages.markRead'),
        icon: message.read ? 'i-lucide-mail' : 'i-lucide-mail-open',
        onSelect: () => void messageActions.toggleRead(message)
      },
      {
        label: message.starred ? t('messages.unstar') : t('messages.star'),
        icon: 'i-lucide-star',
        onSelect: () => void messageActions.toggleStar(message)
      },
      { label: t('messages.copy'), icon: 'i-lucide-copy', onSelect: () => void messageActions.copy(message) }
    ],
    [
      {
        label: t('messages.delete'),
        icon: 'i-lucide-trash',
        color: 'error',
        onSelect: () => void messageActions.remove(message)
      }
    ]
  ];
});

const title = computed(() => {
  const shown = source.value;
  if (shown.kind === 'server') {
    const server = sources.serverOf(shown.serverId);
    return server ? hostOf(server.url) : t('sources.all');
  }
  if (shown.kind === 'subscription') {
    const topic = sources.subscriptionOf(shown.subscriptionId);
    return topic ? topic.displayName || topic.topic : t('sources.all');
  }
  return t(`sources.${shown.kind}`);
});
/** Whether every message in the list is of the same topic, so that naming it on each would be noise. */
const oneTopic = computed(() => source.value.kind === 'subscription');

// What is typed is searched for once the typing pauses.
const typed = ref(history.search.value);
watchDebounced(typed, (text) => (history.search.value = text), { debounce: 250 });
watch(history.search, (text) => {
  if (text !== typed.value) typed.value = text;
});

watch([source, history.search, minPriority, range], () => void history.load(), { immediate: true });

const priorities = computed(() => [
  { value: 0, label: t('filters.anyPriority') },
  ...[2, 3, 4, 5].map((priority) => ({
    value: priority,
    label: priority === 5 ? t('priority.5') : t('filters.priorityAtLeast', { priority: t(`priority.${priority}`) })
  }))
]);
const priorityChoice = computed({
  get: () => minPriority.value ?? 0,
  set: (priority: number) => (minPriority.value = priority || null)
});
const ranges = computed(() =>
  (['any', 'today', 'week', 'month'] as const).map((value) => ({ value, label: t(`filters.range.${value}`) }))
);

const scroller = useTemplateRef<HTMLElement>('scroller');
const sentinel = useTemplateRef<HTMLElement>('sentinel');
useIntersectionObserver(sentinel, ([entry]) => entry?.isIntersecting && void history.loadMore(), {
  root: scroller,
  rootMargin: '400px'
});
// A new list starts at its top.
watch([source, history.search, minPriority, range], () => scroller.value?.scrollTo({ top: 0 }));

async function move(step: 1 | -1) {
  await history.selectNeighbor(step);
  await nextTick();
  scroller.value?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
}

async function markAllRead() {
  try {
    await history.markAllRead();
  } catch (error) {
    failed(t('messages.markAllReadFailed'), error);
  }
}

const topicOf = (message: Message) => {
  const topic = sources.subscriptionOf(message.subscriptionId);
  return topic?.displayName || message.topic;
};

/**
 * The stretches in which messages may have been missed, each at its place among the messages
 * (docs/requirements.md §9). Only where the list shows all of a server's or a topic's messages: among
 * the results of a search or a filter, what is not there says nothing.
 */
const gapsAt = computed(() => {
  const shown = source.value;
  if (history.search.value.trim() || filtered.value || shown.kind === 'unread' || shown.kind === 'starred') {
    return new Map<number, Gap[]>();
  }
  const relevant = gaps.value.filter((gap) => {
    if (!sources.serverOf(gap.serverId)) return false;
    if (shown.kind === 'server') return gap.serverId === shown.serverId;
    if (shown.kind !== 'subscription') return true;
    const topic = sources.subscriptionOf(shown.subscriptionId);
    // A topic followed only after the gap had nothing to miss in it.
    return topic?.serverId === gap.serverId && topic.createdAt <= gap.toTime;
  });
  return placeGaps(messages.value, relevant, complete.value);
});
const gapText = (gap: Gap) =>
  t('messages.gap', {
    from: shortDateTime(gap.fromTime, locale.value),
    to: shortDateTime(gap.toTime, locale.value),
    server: hostOf(sources.serverOf(gap.serverId)?.url ?? '')
  });

/** What the list has to say when it is empty, and what the user can do about it. */
const empty = computed(() => {
  if (failure.value && failure.value.kind !== 'noBackend') return 'failed';
  if (history.search.value.trim() || filtered.value) return 'nothingFound';
  if (!sources.servers.value.length) return 'noServers';
  if (!sources.subscriptions.value.length) return 'noTopics';
  return 'noMessages';
});
</script>

<template>
  <UDashboardPanel id="message-list" resizable :default-size="380" :min-size="300" :max-size="560">
    <UDashboardNavbar :title="title" :toggle="false" :ui="{ root: 'px-3.5 sm:px-3.5' }">
      <template #right>
        <UTooltip :text="t('messages.markAllRead')">
          <UButton
            icon="i-lucide-check-check"
            color="neutral"
            variant="ghost"
            size="sm"
            :disabled="!messages.some((message) => !message.read)"
            :aria-label="t('messages.markAllRead')"
            @click="markAllRead"
          />
        </UTooltip>
        <UPopover :content="{ align: 'end' }">
          <UTooltip :text="t('filters.title')">
            <UChip :show="filtered" size="sm" inset>
              <UButton
                icon="i-lucide-list-filter"
                color="neutral"
                variant="ghost"
                size="sm"
                :aria-label="t('filters.title')"
              />
            </UChip>
          </UTooltip>
          <template #content>
            <div class="flex w-72 flex-col gap-4 p-4">
              <UFormField :label="t('filters.priority')">
                <ShuoSelectMenu
                  v-model="priorityChoice"
                  :items="priorities"
                  value-key="value"
                  :clear="false"
                  :search-input="false"
                />
              </UFormField>
              <UFormField :label="t('filters.time')">
                <ShuoSelectMenu
                  v-model="range"
                  :items="ranges"
                  value-key="value"
                  :clear="false"
                  :search-input="false"
                />
              </UFormField>
              <UButton
                :label="t('filters.reset')"
                color="neutral"
                variant="outline"
                size="sm"
                :disabled="!filtered"
                class="self-end"
                @click="((minPriority = null), (range = 'any'))"
              />
            </div>
          </template>
        </UPopover>
      </template>
    </UDashboardNavbar>

    <div class="border-default border-b px-3 py-2">
      <UInput
        v-model="typed"
        icon="i-lucide-search"
        :placeholder="t('messages.search')"
        size="md"
        class="w-full"
        :ui="{ trailing: 'pe-1' }"
        @keydown.esc="typed = ''"
      >
        <template v-if="typed" #trailing>
          <UButton
            icon="i-lucide-x"
            color="neutral"
            variant="link"
            size="sm"
            :aria-label="t('messages.clearSearch')"
            @click="typed = ''"
          />
        </template>
      </UInput>
    </div>

    <UContextMenu v-model:open="menuOpen" :items="rowMenu" :disabled="!aimed">
      <div
        ref="scroller"
        class="min-h-0 flex-1 overflow-y-auto outline-none"
        tabindex="0"
        role="listbox"
        :aria-label="title"
        @keydown.down.prevent="move(1)"
        @keydown.up.prevent="move(-1)"
        @contextmenu.capture="aim"
      >
        <template v-for="(message, index) in messages" :key="message.id">
          <p v-for="gap in gapsAt.get(index)" :key="`gap-${gap.id}`" class="gap-row" role="note">
            <UIcon name="i-lucide-unplug" class="mt-0.5 size-3.5 shrink-0" />
            <span>{{ gapText(gap) }}</span>
          </p>
          <button
            type="button"
            role="option"
            tabindex="-1"
            class="message-row"
            :data-message-id="message.id"
            :data-menu="menuOpen && aimedId === message.id ? '' : undefined"
            :aria-selected="selected?.id === message.id"
            @click="history.select(message)"
          >
            <span class="mt-1.5 size-2 shrink-0 rounded-full" :class="message.read ? '' : 'bg-primary'" />
            <span class="flex min-w-0 flex-1 flex-col gap-0.5">
              <span class="flex items-baseline gap-2">
                <span class="truncate" :class="message.read ? 'text-default' : 'text-highlighted font-semibold'">
                  <span v-if="emojiOf(message)" class="me-1">{{ emojiOf(message) }}</span>{{ headlineOf(message) }}
                </span>
                <span class="text-muted ms-auto shrink-0 text-xs">{{ listTime(message.time, locale) }}</span>
              </span>
              <span v-if="previewOf(message)" class="text-muted line-clamp-2 text-[13px] leading-snug">
                {{ previewOf(message) }}
              </span>
              <span class="text-dimmed flex items-center gap-1.5 text-xs">
                <span v-if="!oneTopic" class="truncate">{{ topicOf(message) }}</span>
                <PriorityMark :priority="message.priority" />
                <UIcon v-if="message.attachment" name="i-lucide-paperclip" class="size-3.5 shrink-0" />
                <UIcon v-if="message.actions.length" name="i-lucide-mouse-pointer-click" class="size-3.5 shrink-0" />
                <UIcon v-if="message.starred" name="i-lucide-star" class="text-warning ms-auto size-3.5 shrink-0" />
              </span>
            </span>
          </button>
        </template>
        <p v-for="gap in gapsAt.get(messages.length)" :key="`gap-${gap.id}`" class="gap-row" role="note">
          <UIcon name="i-lucide-unplug" class="mt-0.5 size-3.5 shrink-0" />
          <span>{{ gapText(gap) }}</span>
        </p>

        <div ref="sentinel" class="h-px" />
        <div v-if="loading" class="text-muted flex justify-center py-4">
          <UIcon name="i-lucide-loader-circle" class="size-5 animate-spin" />
        </div>

        <UEmpty
          v-if="!loading && !messages.length && sources.loaded.value"
          :icon="
            empty === 'failed'
              ? 'i-lucide-circle-alert'
              : empty === 'nothingFound'
                ? 'i-lucide-search-x'
                : 'i-lucide-inbox'
          "
          :title="t(`messages.empty.${empty}.title`)"
          :description="empty === 'failed' ? errorText(failure) : t(`messages.empty.${empty}.description`)"
          variant="naked"
          class="px-6 py-12"
        >
          <template v-if="empty === 'failed' && failure" #body>
            <ErrorDetail :detail="failure.detail" class="text-center" />
          </template>
          <template v-if="empty === 'noServers' || empty === 'noTopics'" #actions>
            <UButton
              v-if="empty === 'noServers'"
              :label="t('servers.add')"
              icon="i-lucide-plus"
              @click="actions.addServer()"
            />
            <UButton v-else :label="t('subscriptions.add')" icon="i-lucide-plus" @click="actions.addSubscription()" />
          </template>
        </UEmpty>
        <p v-else-if="complete && messages.length > 20" class="text-dimmed py-4 text-center text-xs">
          {{ t('messages.end') }}
        </p>
      </div>
    </UContextMenu>
  </UDashboardPanel>
</template>
