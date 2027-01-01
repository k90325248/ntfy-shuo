<script setup lang="ts">
// A failure in the program's own words. Those are English whatever the interface's language is, so
// they stay folded away under a heading in the user's language, for whoever wants to look or has
// to pass them on.
defineProps<{
  /** What the program said went wrong. */
  detail: string;
}>();

const { t } = useI18n();
</script>

<template>
  <details class="text-xs opacity-75">
    <summary class="cursor-pointer">{{ t('errors.detail') }}</summary>
    <p class="mt-1 wrap-anywhere select-text">{{ detail }}</p>
  </details>
</template>
