<script setup lang="ts">
import type { NavigationMenuItem } from '@nuxt/ui';

const { t } = useI18n();

// The main window (docs/requirements.md §3.9): sources on the left, the message list in the
// middle, the selected message on the right.
const sources = computed<NavigationMenuItem[]>(() => [
  { label: t('sources.all'), icon: 'i-lucide-inbox', active: true },
  { label: t('sources.unread'), icon: 'i-lucide-mail' },
  { label: t('sources.starred'), icon: 'i-lucide-star' }
]);
</script>

<template>
  <UDashboardGroup storage="local" storage-key="main-window" unit="px">
    <UDashboardSidebar
      id="sources"
      resizable
      :collapsible="false"
      :toggle="false"
      :default-size="220"
      :min-size="180"
      :max-size="320"
      :ui="{ body: 'gap-5 py-3' }"
    >
      <nav :aria-label="t('sources.title')">
        <UNavigationMenu :items="sources" orientation="vertical" class="w-full" />
      </nav>
      <section>
        <h2 class="text-muted px-2.5 pb-1.5 text-xs font-medium">{{ t('sources.servers') }}</h2>
        <p class="text-dimmed px-2.5 text-sm">{{ t('sources.noServers') }}</p>
      </section>
    </UDashboardSidebar>

    <UDashboardPanel id="message-list" resizable :default-size="360" :min-size="280" :max-size="520">
      <template #header>
        <UDashboardNavbar :title="t('messages.listTitle')" :toggle="false" />
      </template>
      <template #body>
        <UEmpty
          icon="i-lucide-inbox"
          :title="t('messages.emptyTitle')"
          :description="t('messages.emptyDescription')"
          :actions="[{ label: t('nav.settings'), icon: 'i-lucide-settings-2', to: '/settings' }]"
          variant="naked"
          class="my-auto"
        />
      </template>
    </UDashboardPanel>

    <UDashboardPanel id="message-detail">
      <template #header>
        <UDashboardNavbar :title="t('messages.detailTitle')" :toggle="false" />
      </template>
      <template #body>
        <UEmpty
          icon="i-lucide-mail-open"
          :title="t('messages.selectTitle')"
          :description="t('messages.selectDescription')"
          variant="naked"
          class="my-auto"
        />
      </template>
    </UDashboardPanel>
  </UDashboardGroup>
</template>
