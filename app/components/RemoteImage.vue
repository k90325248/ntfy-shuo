<script setup lang="ts">
// A picture from anywhere on the web, fetched by the app (composables/useRemoteImage.ts). Shows
// nothing while it loads, when it cannot be had, and when external images are turned off.
const props = defineProps<{ src: string; alt?: string }>();
const { settings } = useSettings();

const shown = ref<string | null>(null);
watch(
  [() => props.src, () => settings.value.externalImages],
  async ([src, allowed]) => {
    shown.value = null;
    if (!allowed) return;
    try {
      const objectUrl = await remoteImage(src);
      if (src === props.src) shown.value = objectUrl;
    } catch {
      // Nothing to show.
    }
  },
  { immediate: true }
);
</script>

<template>
  <img v-if="shown" :src="shown" :alt="alt ?? ''" />
</template>
