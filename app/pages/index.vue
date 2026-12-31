<script setup lang="ts">
// The messages (docs/requirements.md §3.9): the list in the middle, the selected message on the
// right. The sources on the left belong to the layout.
</script>

<template>
  <div class="flex min-w-0 flex-1">
    <MessageList />
    <MessageDetail />
  </div>
</template>
