<script setup lang="ts">
// The main window (docs/requirements.md §3.9): the sources stay on the left, whatever is shown
// beside them, the messages or the settings. Picking a source is the way back to the messages.
</script>

<template>
  <UDashboardGroup storage="local" storage-key="main-window" unit="px">
    <SourceList />
    <slot />
  </UDashboardGroup>
</template>
