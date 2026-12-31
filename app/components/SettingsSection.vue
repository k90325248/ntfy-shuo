<script setup lang="ts">
// One block of the settings: what it is about in a line of its own, then its rows, which a line
// keeps apart. Each child is a row: a `SettingRow`, or anything with the class `settings-block`.
defineProps<{ title: string; description?: string }>();
</script>

<template>
  <UCard as="section" :ui="{ header: 'flex min-h-14 items-center gap-4 px-5 py-3 sm:px-5', body: 'p-0 sm:p-0' }">
    <template #header>
      <div class="flex min-w-0 flex-1 flex-col gap-0.5">
        <h2 class="text-highlighted truncate font-semibold">{{ title }}</h2>
        <p v-if="description" class="text-muted text-xs">{{ description }}</p>
      </div>
      <!-- What goes with the heading: a state, or what can be done to the whole block. -->
      <div v-if="$slots.aside" class="flex shrink-0 items-center gap-2"><slot name="aside" /></div>
    </template>
    <div class="divide-default divide-y"><slot /></div>
  </UCard>
</template>
