<script setup lang="ts">
const { t } = useI18n();
const route = useRoute();
const { native, platform, maximized, fullscreen, action } = useDesktop();
const macNative = computed(() => native.value && platform.value === 'macos');
const inSettings = computed(() => route.path.startsWith('/settings'));
/** The first-run guide: there is nowhere else to go until it is done or skipped. */
const inGuide = computed(() => route.path.startsWith('/welcome'));
const { status: update } = useUpdates();
const pages = useNavigationHistory();
const pageTitle = computed(() =>
  inGuide.value ? t('nav.welcome') : inSettings.value ? t('nav.settings') : t('nav.messages')
);

/**
 * The backdrop of a dialog lies over the title bar, which still has to move the window. A press on
 * the backdrop there closes nothing, and the backdrop is a drag region itself for that press: that is
 * what Tauri's own listener on `document` looks for. On Windows the window's buttons, which are part
 * of the bar, work through the backdrop as well. Back, forward and the button for a newer version do
 * not: they lead away from the page the dialog belongs to.
 */
const bar = useTemplateRef<HTMLElement>('bar');
/** The window button a press began on, until the click that ends it. */
let pressedButton: HTMLElement | undefined;
const isOver = (element: Element, { clientX, clientY }: MouseEvent) => {
  const box = element.getBoundingClientRect();
  return clientX >= box.left && clientX < box.right && clientY >= box.top && clientY < box.bottom;
};
const backdropOf = ({ target }: Event) =>
  native.value && target instanceof HTMLElement && target.dataset.slot === 'overlay' ? target : null;
const onCoveredBar = (event: MouseEvent) => !!bar.value && !!backdropOf(event) && isOver(bar.value, event);
const windowButtonAt = (event: MouseEvent) =>
  [...(bar.value?.querySelectorAll<HTMLElement>('.window-controls button') ?? [])].find((button) =>
    isOver(button, event)
  );
// Heard on the window before anything on `document`: the dialog's "pressed outside" and Tauri's listener.
const first = { capture: true };
useEventListener(
  'pointerdown',
  (event) => {
    if (onCoveredBar(event)) event.stopPropagation();
  },
  first
);
useEventListener(
  'mousedown',
  (event) => {
    const covered = onCoveredBar(event);
    pressedButton = covered && event.button === 0 ? windowButtonAt(event) : undefined;
    // The focus stays in the dialog.
    if (pressedButton) event.preventDefault();
    backdropOf(event)?.toggleAttribute('data-tauri-drag-region', covered && !pressedButton);
  },
  first
);
useEventListener(
  'click',
  (event) => {
    const button = pressedButton;
    pressedButton = undefined;
    if (button && onCoveredBar(event) && windowButtonAt(event) === button) button.click();
  },
  first
);
</script>

<template>
  <header ref="bar" class="titlebar" :class="{ 'mac-native': macNative, 'mac-fullscreen': macNative && fullscreen }">
    <!-- Back and forward among the pages. The guide has nowhere to go back to. -->
    <nav v-if="!inGuide" class="titlebar-navigation" :aria-label="t('nav.history')">
      <UTooltip :text="t('nav.back')">
        <!-- The tooltip shows on the disabled button as well. -->
        <span class="inline-flex">
          <UButton
            icon="i-lucide-arrow-left"
            color="neutral"
            variant="ghost"
            size="xs"
            class="size-7 justify-center"
            :aria-label="t('nav.back')"
            :disabled="!pages.canBack.value"
            @click="pages.back"
          />
        </span>
      </UTooltip>
      <UTooltip :text="t('nav.forward')">
        <span class="inline-flex">
          <UButton
            icon="i-lucide-arrow-right"
            color="neutral"
            variant="ghost"
            size="xs"
            class="size-7 justify-center"
            :aria-label="t('nav.forward')"
            :disabled="!pages.canForward.value"
            @click="pages.forward"
          />
        </span>
      </UTooltip>
    </nav>
    <!-- Tauri drag regions already toggle maximize on double-click. -->
    <div data-tauri-drag-region class="titlebar-drag">
      <span data-tauri-drag-region>{{ t('app.name') }}</span>
      <span data-tauri-drag-region class="titlebar-separator">/</span>
      <span data-tauri-drag-region class="text-muted truncate">{{ pageTitle }}</span>
    </div>
    <!-- A newer version is waiting: the button leads to where it is installed. -->
    <UButton
      v-if="!inGuide && update?.supported && update.available"
      :label="t('updates.badge')"
      icon="i-lucide-download"
      :to="{ path: '/settings', query: { tab: 'about' } }"
      color="primary"
      variant="soft"
      size="xs"
      class="mx-3 shrink-0"
    />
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
