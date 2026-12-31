<script setup lang="ts">
// Replaces Docus's own: the app's icon beside its name. Docus shows either a logo or the name.
const appConfig = useAppConfig();
const icon = `${useRuntimeConfig().app.baseURL}icon.svg`;
</script>

<template>
  <span class="flex items-center gap-2">
    <img :src="icon" alt="" width="28" height="28" class="size-7 shrink-0" />
    <span>{{ appConfig.header?.title }}</span>
  </span>
</template>
