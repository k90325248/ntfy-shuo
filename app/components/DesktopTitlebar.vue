<script setup lang="ts">
const { t } = useI18n();
const route = useRoute();
const { native, platform, maximized, fullscreen, action } = useDesktop();
const macNative = computed(() => native.value && platform.value === 'macos');
const inSettings = computed(() => route.path.startsWith('/settings'));
const pageTitle = computed(() => (inSettings.value ? t('nav.settings') : t('nav.messages')));
</script>

<template>
  <header class="titlebar" :class="{ 'mac-native': macNative, 'mac-fullscreen': macNative && fullscreen }">
    <!-- Tauri drag regions already toggle maximize on double-click. -->
    <div data-tauri-drag-region class="titlebar-drag">
      <span data-tauri-drag-region>{{ t('app.name') }}</span>
      <span data-tauri-drag-region class="titlebar-separator">/</span>
      <span data-tauri-drag-region class="text-muted truncate">{{ pageTitle }}</span>
    </div>
    <div class="mx-3 flex shrink-0 items-center gap-2">
      <UTooltip :text="inSettings ? t('nav.backToMessages') : t('nav.settings')">
        <UButton
          :icon="inSettings ? 'i-lucide-inbox' : 'i-lucide-settings-2'"
          :to="inSettings ? '/' : '/settings'"
          color="neutral"
          variant="ghost"
          size="xs"
          class="size-7 justify-center"
          :aria-label="inSettings ? t('nav.backToMessages') : t('nav.settings')"
        />
      </UTooltip>
    </div>
    <!-- macOS draws its own window buttons over the left of the bar; Windows gets these. -->
    <div v-if="native && platform === 'windows'" class="window-controls">
      <UButton
        icon="i-lucide-minus"
        color="neutral"
        variant="ghost"
        class="h-full w-11 justify-center rounded-none"
        :aria-label="t('window.minimize')"
        @click="action('minimize')"
      />
      <UButton
        color="neutral"
        variant="ghost"
        class="h-full w-11 justify-center rounded-none"
        :aria-label="maximized ? t('window.restore') : t('window.maximize')"
        @click="action('toggleMaximize')"
      >
        <!-- Lucide's square and copy fill most of their canvas; these match the extent of its x. -->
        <template #leading>
          <svg
            viewBox="0 0 24 24"
            class="size-5 shrink-0"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <template v-if="maximized">
              <rect x="6" y="9" width="9" height="9" rx="1.5" />
              <path d="M9 9V7.5A1.5 1.5 0 0 1 10.5 6h6A1.5 1.5 0 0 1 18 7.5v6a1.5 1.5 0 0 1-1.5 1.5H15" />
            </template>
            <rect v-else x="6" y="6" width="12" height="12" rx="1.5" />
          </svg>
        </template>
      </UButton>
      <UButton
        icon="i-lucide-x"
        color="error"
        variant="ghost"
        class="h-full w-11 justify-center rounded-none"
        :aria-label="t('window.close')"
        @click="action('close')"
      />
    </div>
  </header>
</template>
