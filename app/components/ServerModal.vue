<script setup lang="ts">
import type { Server } from '~/types/backend';

// Adds a server, or changes how one is signed in to, in a dialog.
defineProps<{
  /** The server to sign in to again. Without one, a server is added. */
  server?: Server;
}>();
const emit = defineEmits<{ close: [server?: Server] }>();

const { t } = useI18n();
const busy = ref(false);
onDialogsDismissed(() => {
  if (!busy.value) emit('close');
});
</script>

<template>
  <UModal
    :title="server ? t('servers.signInTitle', { server: hostOf(server.url) }) : t('servers.addTitle')"
    :description="server ? t('servers.signInDescription') : t('servers.addDescription')"
    :dismissible="!busy"
  >
    <template #body>
      <ServerForm
        v-model:busy="busy"
        :server="server"
        cancelable
        @done="emit('close', $event)"
        @cancel="emit('close')"
      />
    </template>
  </UModal>
</template>
