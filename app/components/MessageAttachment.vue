<script setup lang="ts">
import type { AttachmentState, Message } from '~/types/backend';
import { isImage } from '~/utils/messages';

// The file that came with a message (docs/requirements.md §3.6): a picture is shown, anything else
// is named and opened when asked.
const props = defineProps<{ message: Message }>();
const { t, locale } = useI18n();
const toast = useToast();
const failed = useFailureToast();
const { platform } = useDesktop();

const attachment = computed(() => props.message.attachment!);
const state = ref<AttachmentState | null>(null);
/** The picture, once it is here to show. */
const picture = ref<string | null>(null);
const busy = ref(false);

function forget() {
  if (picture.value) URL.revokeObjectURL(picture.value);
  picture.value = null;
}

async function refresh() {
  const { id } = props.message;
  try {
    const current = await backend<AttachmentState>('attachment_state', { messageId: id });
    if (id !== props.message.id) return;
    state.value = current;
    if (current === 'downloaded' && isImage(attachment.value) && !picture.value) {
      const bytes = await backend<ArrayBuffer>('attachment_bytes', { messageId: id });
      if (id === props.message.id) picture.value = objectUrlOf(bytes);
    }
  } catch {
    if (id === props.message.id) state.value ??= 'remote';
  }
}

// The file belongs to one version of the message: a new version has a file of its own.
watch(
  () => [props.message.id, props.message.ntfyId],
  () => {
    forget();
    state.value = null;
    void refresh();
  },
  { immediate: true }
);
useBackendEvents((event) => {
  if (event.type === 'attachment' && event.messageId === props.message.id) void refresh();
});
onBeforeUnmount(forget);

const status = computed(() => {
  const size = attachment.value.size ? formatBytes(attachment.value.size, locale.value) : '';
  const where = state.value ? t(`attachment.state.${state.value}`) : '';
  return [size, where].filter(Boolean).join(' · ');
});

async function download() {
  busy.value = true;
  try {
    await backend('attachment_download', { messageId: props.message.id });
  } catch (error) {
    failed(t('attachment.downloadFailed'), error);
  } finally {
    busy.value = false;
    void refresh();
  }
}

async function open(reveal: boolean) {
  busy.value = true;
  try {
    const done = await backend<'opened' | 'revealed'>('attachment_open', { messageId: props.message.id, reveal });
    // The user asked to open it and was shown where it is instead: say why.
    if (done === 'revealed' && !reveal) toast.add({ title: t('attachment.revealedInstead'), icon: 'i-lucide-info' });
  } catch (error) {
    failed(t('attachment.openFailed'), error);
  } finally {
    busy.value = false;
    void refresh();
  }
}
</script>

<template>
  <div class="border-default bg-elevated/40 flex flex-col overflow-hidden rounded-md border">
    <button
      v-if="picture"
      type="button"
      class="bg-elevated flex justify-center"
      :aria-label="t('attachment.open')"
      @click="open(false)"
    >
      <img :src="picture" :alt="attachment.name" class="max-h-96 max-w-full object-contain" />
    </button>
    <div class="flex items-center gap-3 px-3 py-2.5">
      <UIcon :name="picture ? 'i-lucide-image' : 'i-lucide-paperclip'" class="text-muted size-5 shrink-0" />
      <div class="min-w-0 flex-1">
        <p class="truncate text-sm font-medium">{{ attachment.name }}</p>
        <p class="text-muted text-xs">{{ status }}</p>
      </div>
      <UIcon v-if="state === 'downloading'" name="i-lucide-loader-circle" class="text-muted size-4 animate-spin" />
      <template v-if="state === 'remote'">
        <UButton
          :label="t('attachment.download')"
          icon="i-lucide-download"
          color="neutral"
          variant="outline"
          size="sm"
          :loading="busy"
          @click="download"
        />
      </template>
      <template v-else-if="state === 'downloaded'">
        <UButton
          :label="t('attachment.open')"
          color="neutral"
          variant="outline"
          size="sm"
          :disabled="busy"
          @click="open(false)"
        />
        <UTooltip :text="t(`attachment.reveal.${platform === 'windows' ? 'windows' : 'macos'}`)">
          <UButton
            icon="i-lucide-folder-open"
            color="neutral"
            variant="ghost"
            size="sm"
            :disabled="busy"
            :aria-label="t(`attachment.reveal.${platform === 'windows' ? 'windows' : 'macos'}`)"
            @click="open(true)"
          />
        </UTooltip>
      </template>
    </div>
  </div>
</template>
