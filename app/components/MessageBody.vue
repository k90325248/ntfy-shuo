<script setup lang="ts">
import type { ContextMenuItem } from '@nuxt/ui';
import { linkify, renderMarkdown } from '~/utils/markdown';

// The text of a message: Markdown when the publisher said so, plain text with its addresses made
// into links otherwise. Links are opened by the app, which checks them; pictures are fetched by it.
const props = defineProps<{ body: string; markdown: boolean }>();
const { t } = useI18n();
const toast = useToast();
const failed = useFailureToast();
const { settings } = useSettings();
const openLink = useOpenLink();

const html = computed(() => (props.markdown ? renderMarkdown(props.body) : ''));
const segments = computed(() => (props.markdown ? [] : linkify(props.body)));
const rendered = useTemplateRef<HTMLElement>('rendered');

/** Gives the pictures in the rendered Markdown something to show. */
function loadImages() {
  for (const image of rendered.value?.querySelectorAll<HTMLImageElement>('img[data-remote-src]') ?? []) {
    const source = image.dataset.remoteSrc ?? '';
    delete image.dataset.remoteSrc;
    const asLink = () => {
      const link = document.createElement('a');
      link.href = source;
      link.textContent = image.alt || source;
      image.replaceWith(link);
    };
    if (source.startsWith('data:image/')) image.src = source;
    else if (!/^https?:\/\//i.test(source)) image.remove();
    else if (!settings.value.externalImages) asLink();
    else {
      image.hidden = true;
      remoteImage(source).then((objectUrl) => {
        image.src = objectUrl;
        image.hidden = false;
      }, asLink);
    }
  }
}
// The setting is watched too, so that turning pictures on or off shows at once: the HTML is
// rendered anew, since the pictures of the last rendering are spent.
const renderKey = computed(() => `${settings.value.externalImages}`);
watch([html, renderKey], loadImages, { flush: 'post' });
onMounted(loadImages);

function follow(event: MouseEvent) {
  // The right button asks for the menu below, not for the page.
  if (event.button === 2) return;
  const link = (event.target as HTMLElement).closest('a');
  if (!link) return;
  event.preventDefault();
  const address = link.getAttribute('href');
  if (address) void openLink(address);
}

// A right click on a link brings what can be done with it: which link is settled as the click
// arrives, before the menu looks at it. Off a link the menu is off, and text that is selected gets
// the system's "copy" (plugins/context-menu.client.ts).
const aimedLink = ref('');
function aim(event: MouseEvent) {
  const link = event.target instanceof Element ? event.target.closest('a') : null;
  aimedLink.value = link?.getAttribute('href') ?? '';
}
async function copyLink() {
  try {
    await backend('copy_text', { text: aimedLink.value });
    toast.add({ title: t('messages.copied'), icon: 'i-lucide-copy-check' });
  } catch (error) {
    failed(t('messages.copyFailed'), error);
  }
}
const linkMenu = computed<ContextMenuItem[]>(() => [
  { label: t('messages.openLink'), icon: 'i-lucide-external-link', onSelect: () => void openLink(aimedLink.value) },
  { label: t('messages.copyLink'), icon: 'i-lucide-copy', onSelect: () => void copyLink() }
]);
</script>

<template>
  <UContextMenu :items="linkMenu" :disabled="!aimedLink">
    <!-- eslint-disable vue/no-v-html -- markdown-it escapes any HTML in the text (utils/markdown.ts) -->
    <div
      v-if="markdown"
      ref="rendered"
      :key="renderKey"
      class="message-markdown selectable"
      @click="follow"
      @auxclick="follow"
      @contextmenu.capture="aim"
      v-html="html"
    />
    <!-- eslint-enable vue/no-v-html -->
    <p
      v-else
      class="selectable wrap-anywhere whitespace-pre-wrap"
      @click="follow"
      @auxclick="follow"
      @contextmenu.capture="aim"
    >
      <template v-for="(segment, index) in segments" :key="index">
        <a v-if="segment.link" :href="segment.link" class="text-primary hover:underline">{{ segment.text }}</a>
        <template v-else>{{ segment.text }}</template>
      </template>
    </p>
  </UContextMenu>
</template>
