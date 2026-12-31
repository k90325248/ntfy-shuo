<script setup lang="ts">
import type { MessageAction } from '~/types/backend';
import { emojiOf, headlineOf } from '~/utils/messages';

// The right column (docs/requirements.md §3.9): the selected message with its text, its file and
// its buttons (§3.4).
const { t, locale } = useI18n();
const toast = useToast();
const failed = useFailureToast();
const openLink = useOpenLink();
const sources = useSources();
const history = useHistory();
const { selected: message } = history;

const server = computed(() => (message.value ? sources.serverOf(message.value.serverId) : undefined));
const topic = computed(() => {
  if (!message.value) return '';
  return sources.subscriptionOf(message.value.subscriptionId)?.displayName || message.value.topic;
});
/** The tags that are words, not emoji: those go in front of the title. */
const labels = computed(() => message.value?.tags.filter((tag) => !tag.emoji) ?? []);

const actions = useMessageActions();
const toggleStar = () => actions.toggleStar(message.value!);
const toggleRead = () => actions.toggleRead(message.value!);
const remove = () => actions.remove(message.value!);
const copy = () => actions.copy(message.value!);

const actionIcons = { view: 'i-lucide-external-link', http: 'i-lucide-send', copy: 'i-lucide-copy' } as const;
/** What a button will do, said before it is pressed: an `http` button calls an address of the publisher's choosing. */
function hintOf(action: MessageAction) {
  if (action.action === 'http') return `${action.method.toUpperCase()} ${action.url}`;
  return action.action === 'view' ? action.url : t('messages.actions.copyHint');
}

/** The button whose work is under way. */
const running = ref<number | null>(null);
async function press(index: number) {
  const pressed = message.value!;
  const action = pressed.actions[index]!;
  running.value = index;
  try {
    const outcome = await backend<{ status: number | null; read: boolean }>('message_action', {
      messageId: pressed.id,
      index
    });
    if (action.action === 'http') {
      toast.add({
        title: t('messages.actions.httpDone', { label: action.label }),
        description: t('messages.actions.httpStatus', { status: outcome.status }),
        color: 'success',
        icon: 'i-lucide-circle-check'
      });
    } else if (action.action === 'copy') {
      toast.add({ title: t('messages.copied'), icon: 'i-lucide-copy-check' });
    }
    if (outcome.read) sources.refreshSoon();
  } catch (error) {
    failed(t('messages.actions.failed', { label: action.label }), error);
  } finally {
    running.value = null;
  }
}
</script>

<template>
  <UDashboardPanel id="message-detail">
    <template v-if="message">
      <UDashboardNavbar :toggle="false" :ui="{ root: 'px-4 sm:px-4' }">
        <template #left>
          <span class="text-muted truncate text-sm">
            <template v-if="server">{{ hostOf(server.url) }} / </template>{{ topic }}
          </span>
        </template>
        <template #right>
          <UTooltip :text="message.starred ? t('messages.unstar') : t('messages.star')">
            <UButton
              icon="i-lucide-star"
              :color="message.starred ? 'warning' : 'neutral'"
              variant="ghost"
              size="sm"
              :aria-label="message.starred ? t('messages.unstar') : t('messages.star')"
              :aria-pressed="message.starred"
              @click="toggleStar"
            />
          </UTooltip>
          <UTooltip :text="message.read ? t('messages.markUnread') : t('messages.markRead')">
            <UButton
              :icon="message.read ? 'i-lucide-mail' : 'i-lucide-mail-open'"
              color="neutral"
              variant="ghost"
              size="sm"
              :aria-label="message.read ? t('messages.markUnread') : t('messages.markRead')"
              @click="toggleRead"
            />
          </UTooltip>
          <UTooltip :text="t('messages.copy')">
            <UButton
              icon="i-lucide-copy"
              color="neutral"
              variant="ghost"
              size="sm"
              :aria-label="t('messages.copy')"
              @click="copy"
            />
          </UTooltip>
          <UTooltip :text="t('messages.delete')">
            <UButton
              icon="i-lucide-trash"
              color="neutral"
              variant="ghost"
              size="sm"
              :aria-label="t('messages.delete')"
              @click="remove"
            />
          </UTooltip>
        </template>
      </UDashboardNavbar>

      <article :key="message.id" class="selectable flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
        <header class="flex items-start gap-3">
          <RemoteImage v-if="message.icon" :src="message.icon" class="size-10 shrink-0 rounded-md object-cover" />
          <div class="flex min-w-0 flex-1 flex-col gap-1.5">
            <h1 class="text-highlighted text-lg leading-snug font-semibold wrap-anywhere">
              <span v-if="emojiOf(message)" class="me-1.5">{{ emojiOf(message) }}</span>{{
                message.title?.trim() || headlineOf(message)
              }}
            </h1>
            <p class="text-muted flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
              <time :datetime="new Date(message.time * 1000).toISOString()">
                {{ fullTime(message.time, locale) }}
              </time>
              <PriorityMark :priority="message.priority" labelled />
            </p>
            <p v-if="labels.length" class="flex flex-wrap gap-1.5">
              <UBadge
                v-for="tag in labels"
                :key="tag.name"
                :label="tag.name"
                color="neutral"
                variant="subtle"
                size="sm"
              />
            </p>
          </div>
        </header>

        <MessageBody :body="message.body" :markdown="message.markdown" class="text-[15px] leading-relaxed" />

        <MessageAttachment v-if="message.attachment" :message="message" />

        <div v-if="message.click || message.actions.length" class="flex flex-wrap gap-2">
          <UTooltip v-if="message.click" :text="message.click">
            <UButton
              :label="t('messages.openLink')"
              icon="i-lucide-external-link"
              color="neutral"
              variant="outline"
              @click="openLink(message.click)"
            />
          </UTooltip>
          <UTooltip v-for="(action, index) in message.actions" :key="index" :text="hintOf(action)">
            <UButton
              :label="action.label"
              :icon="actionIcons[action.action]"
              color="neutral"
              variant="outline"
              :loading="running === index"
              :disabled="running !== null"
              @click="press(index)"
            />
          </UTooltip>
        </div>
      </article>
    </template>

    <UEmpty
      v-else
      icon="i-lucide-mail-open"
      :title="t('messages.selectTitle')"
      :description="t('messages.selectDescription')"
      variant="naked"
      class="my-auto"
    />
  </UDashboardPanel>
</template>
