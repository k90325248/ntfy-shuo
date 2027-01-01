<script setup lang="ts">
import * as v from 'valibot';
import type { BackendError, Server, SignIn } from '~/types/backend';

// What is filled in to add a server, or to change how one is signed in to (docs/requirements.md
// §3.1, §4.1): in a dialog, and in the first-run guide.
const props = defineProps<{
  /** The server to sign in to again. Without one, a server is added. */
  server?: Server;
  /** What the button that sends the form says, when not the usual. */
  submitLabel?: string;
  /** Whether the form can be backed out of. */
  cancelable?: boolean;
}>();
const emit = defineEmits<{ done: [server: Server]; cancel: [] }>();
/** Whether the form is waiting for the app's answer. */
const busy = defineModel<boolean>('busy', { default: false });

const { t } = useI18n();
const errorText = useErrorText();

type Method = SignIn['method'];
const state = reactive({
  address: props.server?.url ?? 'https://ntfy.sh',
  method: (props.server?.auth === 'token'
    ? 'token'
    : props.server && props.server.auth !== 'none'
      ? 'password'
      : 'anonymous') as Method,
  username: props.server?.username ?? '',
  password: '',
  token: ''
});

// An address, a name or a token is not prose: the system leaves it as it was typed, without
// completing, capitalizing or correcting it (macOS turned "tester" into "Tester").
const asTyped = { autocomplete: 'off', autocapitalize: 'off', autocorrect: 'off', spellcheck: false } as const;

const methods = computed(() => [
  { value: 'anonymous', label: t('servers.methodAnonymous') },
  { value: 'password', label: t('servers.methodPassword') },
  { value: 'token', label: t('servers.methodToken') }
]);

const optional = v.optional(v.string());
const schema = computed(() =>
  v.object({
    address: requiredText(t('servers.address')),
    username: state.method === 'password' ? requiredText(t('servers.username')) : optional,
    password: state.method === 'password' ? requiredText(t('servers.password')) : optional,
    token: state.method === 'token' ? requiredText(t('servers.token')) : optional
  })
);

/** Whether what is exchanged with the server could be read on the way. */
const unencrypted = computed(() => state.address.trim().toLowerCase().startsWith('http://'));

const failure = ref<BackendError | null>(null);
/** The server issues no access tokens: signing in means keeping the password, which is the user's call. */
const askToKeepPassword = ref(false);

watch(state, () => {
  failure.value = null;
  askToKeepPassword.value = false;
});

async function submit(keepPassword: boolean) {
  const signIn: SignIn =
    state.method === 'password'
      ? { method: 'password', username: state.username.trim(), password: state.password, keepPassword }
      : state.method === 'token'
        ? { method: 'token', token: state.token }
        : { method: 'anonymous' };
  busy.value = true;
  failure.value = null;
  try {
    const server = props.server
      ? await backend<Server>('server_sign_in', { serverId: props.server.id, signIn })
      : await backend<Server>('server_add', { address: state.address, signIn });
    emit('done', server);
  } catch (error) {
    const failed = asBackendError(error);
    if (failed.kind === 'tokensUnsupported') askToKeepPassword.value = true;
    else failure.value = failed;
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <!-- Not checked when a field loses the focus, for the reason given in SubscriptionForm.vue. -->
  <UForm
    :schema="schema"
    :state="state"
    :validate-on="['input', 'change']"
    class="flex flex-col gap-4"
    @submit="submit(false)"
  >
    <UFormField v-if="!server" :label="t('servers.address')" name="address">
      <ShuoInputText
        v-model="state.address"
        placeholder="https://ntfy.sh"
        autofocus
        v-bind="asTyped"
        :disabled="busy"
      />
    </UFormField>
    <UAlert
      v-if="unencrypted"
      color="warning"
      variant="subtle"
      icon="i-lucide-triangle-alert"
      :title="t('servers.unencryptedTitle')"
      :description="t('servers.unencryptedDescription')"
    />

    <UFormField :label="t('servers.method')" name="method">
      <ShuoRadioGroup v-model="state.method" :items="methods" orientation="horizontal" :disabled="busy" />
    </UFormField>

    <template v-if="state.method === 'password'">
      <UFormField :label="t('servers.username')" name="username">
        <ShuoInputText v-model="state.username" v-bind="asTyped" :disabled="busy" />
      </UFormField>
      <UFormField :label="t('servers.password')" name="password" :help="t('servers.passwordHelp')">
        <ShuoInputText v-model="state.password" mask autocomplete="off" :disabled="busy" />
      </UFormField>
    </template>
    <UFormField v-else-if="state.method === 'token'" :label="t('servers.token')" name="token">
      <ShuoInputText v-model="state.token" mask placeholder="tk_…" v-bind="asTyped" :disabled="busy" />
      <template #help>{{ t('servers.tokenHelp') }}</template>
    </UFormField>

    <UAlert
      v-if="askToKeepPassword"
      color="warning"
      variant="subtle"
      icon="i-lucide-key-round"
      :title="t('servers.keepPasswordTitle')"
      :description="t('servers.keepPasswordDescription')"
      :actions="[
        { label: t('servers.keepPassword'), color: 'warning', loading: busy, onClick: () => submit(true) },
        {
          label: t('common.cancel'),
          color: 'neutral',
          variant: 'outline',
          onClick: () => (askToKeepPassword = false)
        }
      ]"
    />
    <UAlert v-if="failure" color="error" variant="subtle" icon="i-lucide-circle-alert" :title="errorText(failure)">
      <template #description><ErrorDetail :detail="failure.detail" /></template>
    </UAlert>

    <div class="flex justify-end gap-2 pt-1">
      <UButton
        v-if="cancelable"
        :label="t('common.cancel')"
        color="neutral"
        variant="outline"
        :disabled="busy"
        @click="emit('cancel')"
      />
      <UButton
        type="submit"
        :label="submitLabel ?? (server ? t('servers.signIn') : t('servers.add'))"
        :loading="busy"
        :disabled="askToKeepPassword"
      />
    </div>
  </UForm>
</template>
