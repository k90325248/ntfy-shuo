<script setup lang="ts">
// Whether the system shows the app's notifications, and what the user can do about it: in the
// first-run guide (docs/requirements.md §3.12) and, with `section`, as a block of the settings.
defineProps<{ section?: boolean }>();
// What both have below the heading.
const [DefineActions, Actions] = createReusableTemplate();
const { t } = useI18n();
const failed = useFailureToast();
const toast = useToast();
const notifications = useNotifications();

// Asked when this is shown, whether or not the window has the focus then. The user may also change
// it in the system's settings, which is where the app sends them to: asked again whenever the window
// comes back to the front.
const windowFocused = useWindowFocus();
onMounted(() => void notifications.refresh());
watch(windowFocused, (focused) => focused && void notifications.refresh());

const permission = computed(() => {
  const state = notifications.permission.value;
  if (state === null) return { label: t('notifications.status.checking'), color: 'neutral' as const, hint: '' };
  const colors = { allowed: 'success', notAsked: 'warning', denied: 'error', unavailable: 'neutral' } as const;
  return {
    label: t(`notifications.status.${state}`),
    color: colors[state],
    hint: state === 'allowed' ? '' : t(`notifications.hint.${state}`)
  };
});

const asking = ref(false);
async function allow() {
  asking.value = true;
  try {
    await notifications.allow();
  } catch (error) {
    failed(t('notifications.title'), error);
  } finally {
    asking.value = false;
  }
}

const testing = ref(false);
async function sendTest() {
  testing.value = true;
  try {
    await notifications.sendTest();
    toast.add({ title: t('notifications.testSent'), color: 'success', icon: 'i-lucide-circle-check' });
  } catch (error) {
    failed(t('notifications.testFailed'), error);
  } finally {
    testing.value = false;
  }
}

function openSystemSettings() {
  notifications.openSystemSettings().catch((error) => failed(t('errors.linkTitle'), error));
}
</script>

<template>
  <DefineActions>
    <UAlert
      v-if="permission.hint"
      :color="permission.color === 'error' ? 'warning' : 'neutral'"
      variant="subtle"
      icon="i-lucide-info"
      :description="permission.hint"
    />
    <div class="flex flex-wrap gap-2">
      <UButton
        v-if="notifications.permission.value === 'notAsked'"
        :label="t('notifications.allow')"
        icon="i-lucide-bell-ring"
        size="sm"
        :loading="asking"
        @click="allow"
      />
      <UButton
        v-if="notifications.permission.value === 'denied'"
        :label="t('notifications.openSettings')"
        icon="i-lucide-external-link"
        size="sm"
        @click="openSystemSettings"
      />
      <UButton
        :label="t('notifications.sendTest')"
        icon="i-lucide-send"
        color="neutral"
        variant="outline"
        size="sm"
        :disabled="notifications.permission.value === null || notifications.permission.value === 'unavailable'"
        :loading="testing"
        @click="sendTest"
      />
    </div>
  </DefineActions>

  <SettingsSection v-if="section" :title="t('notifications.title')" :description="t('notifications.description')">
    <template #aside>
      <UBadge :label="permission.label" :color="permission.color" variant="subtle" />
    </template>
    <div class="settings-block flex flex-col gap-4"><Actions /></div>
  </SettingsSection>
  <div v-else class="flex flex-col gap-4">
    <div class="flex items-start gap-3">
      <div class="flex min-w-0 flex-1 flex-col gap-1">
        <h2 class="text-highlighted font-semibold">{{ t('notifications.title') }}</h2>
        <p class="text-muted text-sm">{{ t('notifications.description') }}</p>
      </div>
      <UBadge :label="permission.label" :color="permission.color" variant="subtle" />
    </div>
    <Actions />
  </div>
</template>
