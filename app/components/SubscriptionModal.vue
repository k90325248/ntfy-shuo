<script setup lang="ts">
import type { Subscription } from '~/types/backend';

// Follows a topic on one of the servers, in a dialog.
defineProps<{
  /** The server the topic is on, when that is known already. */
  serverId?: number;
}>();
const emit = defineEmits<{ close: [subscription?: Subscription] }>();

const { t } = useI18n();
const busy = ref(false);
onDialogsDismissed(() => {
  if (!busy.value) emit('close');
});
</script>

<template>
  <UModal :title="t('subscriptions.addTitle')" :description="t('subscriptions.addDescription')" :dismissible="!busy">
    <template #body>
      <SubscriptionForm
        v-model:busy="busy"
        :server-id="serverId"
        cancelable
        @done="emit('close', $event)"
        @cancel="emit('close')"
      />
    </template>
  </UModal>
</template>
