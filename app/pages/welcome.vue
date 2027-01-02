<script setup lang="ts">
import type { StepperItem } from '@nuxt/ui';
import type { Server, Subscription } from '~/types/backend';

// The first-run guide (docs/requirements.md §3.12): a server, a topic, the notifications, and
// staying in the background. Each step does its part at once; nothing waits for the last one.
definePageMeta({ layout: 'guide' });
const { t } = useI18n();
const failed = useFailureToast();
const sources = useSources();
const history = useHistory();
const { platform } = useDesktop();
const { autostart, refresh: refreshAutostart, set: setAutostart } = useAutostart();

// A guide that was left halfway goes on where it stopped: what is there already is not asked for
// again.
const server = ref<Server | null>(sources.servers.value[0] ?? null);
const subscription = ref<Subscription | null>(sources.subscriptions.value[0] ?? null);
const step = ref(subscription.value ? 2 : server.value ? 1 : 0);
/** Starting at login is what keeps the messages coming: on unless the user says otherwise. */
const startAtLogin = ref(true);
const finishing = ref(false);

const steps = computed<StepperItem[]>(() => [
  { title: t('welcome.steps.server.title'), icon: 'i-lucide-server' },
  { title: t('welcome.steps.topic.title'), icon: 'i-lucide-rss' },
  { title: t('welcome.steps.notifications.title'), icon: 'i-lucide-bell' },
  { title: t('welcome.steps.background.title'), icon: 'i-lucide-power' }
]);

onMounted(refreshAutostart);

async function serverAdded(added: Server) {
  server.value = added;
  await sources.refresh();
  step.value = 1;
}

async function subscribed(added: Subscription) {
  subscription.value = added;
  await sources.refresh();
  step.value = 2;
}

/** Leaves the guide for good, with or without its last step's choice. */
async function finish(completed: boolean) {
  finishing.value = true;
  try {
    if (completed && startAtLogin.value && autostart.value?.available) {
      // Not being able to is no reason to keep the user here: the settings offer it again.
      await setAutostart(true).catch((error) => failed(t('settings.saveFailed'), error));
    }
    await backend('onboarding_finish').catch(() => undefined);
    if (subscription.value) history.show({ kind: 'subscription', subscriptionId: subscription.value.id });
    await navigateTo('/', { replace: true });
  } finally {
    finishing.value = false;
  }
}
</script>

<template>
  <div class="h-full overflow-y-auto">
    <div class="mx-auto flex max-w-xl flex-col gap-6 px-8 py-10">
      <header class="flex items-start gap-4">
        <div class="flex min-w-0 flex-1 flex-col gap-1">
          <h1 class="text-highlighted text-xl font-semibold">{{ t('welcome.title') }}</h1>
          <p class="text-muted text-sm">{{ t('welcome.description') }}</p>
        </div>
        <UButton
          :label="t('welcome.skip')"
          color="neutral"
          variant="ghost"
          size="sm"
          :disabled="finishing"
          @click="finish(false)"
        />
      </header>

      <!-- It shows where the user is; the steps are taken in order, by doing them. -->
      <!-- Screen readers get one line instead: the stepper says its own in English, whatever the language. -->
      <p class="sr-only" role="status">
        {{ t('welcome.progress', { step: step + 1, total: steps.length, title: steps[step]?.title ?? '' }) }}
      </p>
      <div aria-hidden="true">
        <UStepper :model-value="step" :items="steps" size="sm" disabled />
      </div>

      <UCard :ui="{ body: 'flex flex-col gap-4' }">
        <template v-if="step === 0">
          <p class="text-muted text-sm">{{ t('welcome.steps.server.description') }}</p>
          <ServerForm :submit-label="t('common.next')" @done="serverAdded" />
        </template>

        <template v-else-if="step === 1">
          <p class="text-muted text-sm">
            {{ t('welcome.steps.topic.description', { server: server ? hostOf(server.url) : '' }) }}
          </p>
          <SubscriptionForm :server-id="server?.id" :submit-label="t('common.next')" @done="subscribed" />
        </template>

        <template v-else-if="step === 2">
          <p class="text-muted text-sm">{{ t('welcome.steps.notifications.description') }}</p>
          <NotificationPermission />
          <div class="flex justify-end pt-1">
            <UButton :label="t('common.next')" @click="step = 3" />
          </div>
        </template>

        <template v-else>
          <p class="text-muted text-sm">{{ t('welcome.steps.background.description') }}</p>
          <p class="text-toned text-sm">
            {{ t(`settings.background.${platform === 'windows' ? 'windows' : 'macos'}`) }}
          </p>
          <ShuoSwitch
            v-model="startAtLogin"
            :label="t('settings.autostart')"
            :description="
              autostart && !autostart.available
                ? t('settings.autostartUnavailable')
                : t('settings.autostartDescription')
            "
            :disabled="!autostart?.available"
          />
          <div class="flex justify-end pt-1">
            <UButton :label="t('welcome.finish')" :loading="finishing" @click="finish(true)" />
          </div>
        </template>
      </UCard>
    </div>
  </div>
</template>
