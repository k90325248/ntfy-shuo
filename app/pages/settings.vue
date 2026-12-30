<script setup lang="ts">
const { t } = useI18n();
const { appVersion } = useRuntimeConfig().public;
</script>

<template>
  <div class="h-full overflow-y-auto">
    <div class="mx-auto flex max-w-3xl flex-col gap-6 px-8 py-7">
      <h1 class="text-highlighted text-xl font-semibold">{{ t('settings.title') }}</h1>
      <UCard :ui="{ body: 'flex flex-col gap-4' }">
        <template #header>
          <h2 class="text-highlighted text-sm font-semibold">{{ t('settings.about') }}</h2>
        </template>
        <p class="text-toned text-sm">{{ t('app.description') }}</p>
        <dl class="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-2 text-sm">
          <dt class="text-muted">{{ t('settings.version') }}</dt>
          <dd>{{ appVersion }}</dd>
        </dl>
      </UCard>
    </div>
  </div>
</template>
