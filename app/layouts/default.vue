<script setup lang="ts">
useDesktopSetup();
</script>

<template>
  <div class="desktop-shell">
    <DesktopTitlebar />
    <main class="relative min-h-0 flex-1">
      <slot />
    </main>
  </div>
</template>
