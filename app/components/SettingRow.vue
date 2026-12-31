<script setup lang="ts">
// One setting in a block of the settings: what it is on the left, its control on the right. The
// control takes its name and its description from the text: the slot says where they are. With
// `toggle` the row holds a switch, and a press anywhere on the row is a press on it.
defineProps<{ title: string; description?: string; toggle?: boolean }>();
const id = useId();
</script>

<template>
  <component :is="toggle ? 'label' : 'div'" class="setting-row">
    <span class="flex min-w-0 flex-1 flex-col gap-1">
      <span :id="`${id}-title`" class="text-default text-sm font-medium">{{ title }}</span>
      <span v-if="description" :id="`${id}-description`" class="text-muted text-sm">{{ description }}</span>
    </span>
    <span class="flex shrink-0 items-center">
      <slot :labelled-by="`${id}-title`" :described-by="description ? `${id}-description` : undefined" />
    </span>
  </component>
</template>
