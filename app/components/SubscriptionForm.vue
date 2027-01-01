<script setup lang="ts">
import * as v from 'valibot';
import type { BackendError, Subscription } from '~/types/backend';

// What is filled in to follow a topic on one of the servers (docs/requirements.md §3.1): in a
// dialog, and in the first-run guide.
const props = defineProps<{
  /** The server the topic is on, when that is known already. */
  serverId?: number;
  /** What the button that sends the form says, when not the usual. */
  submitLabel?: string;
  /** Whether the form can be backed out of. */
  cancelable?: boolean;
}>();
const emit = defineEmits<{ done: [subscription: Subscription]; cancel: [] }>();
/** Whether the form is waiting for the app's answer. */
const busy = defineModel<boolean>('busy', { default: false });

const { t } = useI18n();
const errorText = useErrorText();
const { servers } = useSources();

const state = reactive({
  serverId: props.serverId ?? servers.value[0]?.id,
  topic: ''
});
const serverItems = computed(() => servers.value.map((server) => ({ value: server.id, label: hostOf(server.url) })));

// What ntfy takes for a topic's name.
const schema = computed(() =>
  v.object({
    topic: v.pipe(
      requiredText(t('subscriptions.topic')),
      v.regex(/^[-_A-Za-z0-9]{1,64}$/, t('subscriptions.topicInvalid'))
    )
  })
);

const failure = ref<BackendError | null>(null);
watch(state, () => (failure.value = null));

async function submit() {
  busy.value = true;
  failure.value = null;
  try {
    emit(
      'done',
      await backend<Subscription>('subscription_add', { serverId: state.serverId, topic: state.topic.trim() })
    );
  } catch (error) {
    failure.value = asBackendError(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <!-- Not checked when a field loses the focus: the dialog gives its first field the focus as it
       opens, and whatever takes it away next (the menu that opened the dialog closing, a click on
       another window) would mark an untouched field as missing. -->
  <UForm
    :schema="schema"
    :state="state"
    :validate-on="['input', 'change']"
    class="flex flex-col gap-4"
    @submit="submit"
  >
    <UFormField v-if="serverItems.length > 1" :label="t('subscriptions.server')" name="serverId">
      <ShuoSelectMenu v-model="state.serverId" :items="serverItems" value-key="value" :disabled="busy" />
    </UFormField>
    <UFormField :label="t('subscriptions.topic')" name="topic" :help="t('subscriptions.topicHelp')">
      <ShuoInputText
        v-model="state.topic"
        autofocus
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        :disabled="busy"
      />
    </UFormField>
    <UAlert
      v-if="failure"
      color="error"
      variant="subtle"
      icon="i-lucide-circle-alert"
      :title="failure.kind === 'duplicate' ? t('subscriptions.duplicate') : errorText(failure)"
    >
      <template v-if="failure.kind !== 'duplicate'" #description><ErrorDetail :detail="failure.detail" /></template>
    </UAlert>
    <div class="flex justify-end gap-2 pt-1">
      <UButton
        v-if="cancelable"
        :label="t('common.cancel')"
        color="neutral"
        variant="outline"
        :disabled="busy"
        @click="emit('cancel')"
      />
      <UButton
        type="submit"
        :label="submitLabel ?? t('subscriptions.add')"
        :loading="busy"
        :disabled="!state.serverId"
      />
    </div>
  </UForm>
</template>
