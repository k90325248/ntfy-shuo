<script setup lang="ts">
defineProps<{
  title: string;
  description?: string;
  /** What the button that goes ahead says. */
  confirm: string;
  /** Whether going ahead destroys something. */
  destructive?: boolean;
}>();
const emit = defineEmits<{ close: [confirmed: boolean] }>();
const { t } = useI18n();
// Nothing is destroyed because the user looked away.
onDialogsDismissed(() => emit('close', false));
</script>

<template>
  <UModal :title="title" :description="description" :close="false" :ui="{ footer: 'justify-end' }">
    <template #footer>
      <UButton :label="t('common.cancel')" color="neutral" variant="outline" @click="emit('close', false)" />
      <UButton :label="confirm" :color="destructive ? 'error' : 'primary'" @click="emit('close', true)" />
    </template>
  </UModal>
</template>
