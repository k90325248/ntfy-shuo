<script setup lang="ts">
// How urgent a message is, when it is not the usual: ntfy's priorities run from 1 to 5, 3 being
// what a message has when nothing is said.
const props = defineProps<{
  priority: number;
  /** Whether to say it in words as well. */
  labelled?: boolean;
}>();
const { t } = useI18n();

const mark = computed(
  () =>
    ({
      1: { icon: 'i-lucide-chevrons-down', color: 'text-dimmed' },
      2: { icon: 'i-lucide-chevron-down', color: 'text-muted' },
      4: { icon: 'i-lucide-chevron-up', color: 'text-warning' },
      5: { icon: 'i-lucide-chevrons-up', color: 'text-error' }
    })[props.priority]
);
</script>

<template>
  <span v-if="mark" class="inline-flex shrink-0 items-center gap-0.5" :class="mark.color">
    <UIcon :name="mark.icon" class="size-3.5" />
    <span v-if="labelled">{{ t(`priority.${priority}`) }}</span>
    <span v-else class="sr-only">{{ t(`priority.${priority}`) }}</span>
  </span>
</template>
