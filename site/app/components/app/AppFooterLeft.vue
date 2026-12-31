<script setup lang="ts">
// Replaces Docus's own, which only has a year.
const { locale } = useDocusI18n();
const text = computed(() =>
  locale.value.startsWith('zh')
    ? 'Ntfy Shuo 與 ntfy 官方無關。以 MIT 授權釋出。'
    : 'Ntfy Shuo is not affiliated with ntfy. Released under the MIT license.'
);
</script>

<template>
  <div class="text-muted text-sm">{{ text }}</div>
</template>
