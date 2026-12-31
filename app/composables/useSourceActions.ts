import { LazyServerModal, LazySubscriptionModal } from '#components';
import type { Server, Subscription } from '~/types/backend';

type Modals = ReturnType<typeof createModals>;
let modals: Modals | undefined;

function createModals() {
  const overlay = useOverlay();
  return { server: overlay.create(LazyServerModal), subscription: overlay.create(LazySubscriptionModal) };
}

/** What the user can do to servers and topics, wherever it is offered: the left column, the settings. */
export function useSourceActions() {
  const { t } = useI18n();
  const toast = useToast();
  const confirm = useConfirm();
  const failed = useFailureToast();
  const sources = useSources();
  const history = useHistory();
  modals ??= createModals();
  const { server: serverModal, subscription: subscriptionModal } = modals;

  /** Whether the list shows messages of one of these topics, or of this server. */
  function showsAnyOf(subscriptions: Subscription[], serverId?: number) {
    const source = history.source.value;
    if (source.kind === 'server') return source.serverId === serverId;
    if (source.kind === 'subscription') return subscriptions.some((topic) => topic.id === source.subscriptionId);
    return false;
  }

  async function addSubscription(serverId?: number) {
    const subscription = await subscriptionModal.open({ serverId });
    if (!subscription) return;
    await sources.refresh();
    history.source.value = { kind: 'subscription', subscriptionId: subscription.id };
  }

  /** Adds a server, and goes on to its first topic: a server alone delivers nothing. */
  async function addServer() {
    const server = await serverModal.open({});
    if (!server) return;
    await sources.refresh();
    await addSubscription(server.id);
  }

  async function changeSignIn(server: Server) {
    if (await serverModal.open({ server })) await sources.refresh();
  }

  async function removeServer(server: Server) {
    const topics = sources.subscriptionsOf(server.id);
    const confirmed = await confirm({
      title: t('servers.removeTitle', { server: hostOf(server.url) }),
      // Only a token the app had the server issue is revoked: one the user supplied is theirs to keep.
      description: t(
        server.auth === 'issued' ? 'servers.removeDescriptionRevoking' : 'servers.removeDescription',
        { topics: topics.length },
        topics.length
      ),
      confirm: t('servers.remove'),
      destructive: true
    });
    if (!confirmed) return;
    try {
      const revocation = await backend<'notNeeded' | 'revoked' | 'failed'>('server_remove', { serverId: server.id });
      if (showsAnyOf(topics, server.id)) history.source.value = { kind: 'all' };
      await Promise.all([sources.refresh(), history.load()]);
      if (revocation === 'failed') {
        toast.add({
          title: t('servers.tokenNotRevokedTitle'),
          description: t('servers.tokenNotRevokedDescription'),
          color: 'warning',
          icon: 'i-lucide-triangle-alert',
          duration: 0
        });
      }
    } catch (error) {
      failed(t('servers.removeFailed'), error);
    }
  }

  async function removeSubscription(subscription: Subscription) {
    const confirmed = await confirm({
      title: t('subscriptions.removeTitle', { topic: subscription.topic }),
      description: t('subscriptions.removeDescription'),
      confirm: t('subscriptions.remove'),
      destructive: true
    });
    if (!confirmed) return;
    try {
      await backend('subscription_remove', { subscriptionId: subscription.id });
      if (showsAnyOf([subscription])) history.source.value = { kind: 'server', serverId: subscription.serverId };
      await Promise.all([sources.refresh(), history.load()]);
    } catch (error) {
      failed(t('subscriptions.removeFailed'), error);
    }
  }

  async function clearSubscription(subscription: Subscription) {
    const confirmed = await confirm({
      title: t('subscriptions.clearTitle', { topic: subscription.topic }),
      description: t('subscriptions.clearDescription'),
      confirm: t('subscriptions.clear'),
      destructive: true
    });
    if (!confirmed) return;
    try {
      history.drop(await backend<number[]>('subscription_clear', { subscriptionId: subscription.id }));
      await sources.refresh();
    } catch (error) {
      failed(t('subscriptions.clearFailed'), error);
    }
  }

  async function markSubscriptionRead(subscription: Subscription) {
    try {
      const changed = await backend<number[]>('messages_mark_all_read', {
        filter: { subscriptionId: subscription.id }
      });
      for (const message of history.messages.value) if (changed.includes(message.id)) message.read = true;
      await sources.refresh();
    } catch (error) {
      failed(t('messages.markAllReadFailed'), error);
    }
  }

  return {
    addServer,
    addSubscription,
    changeSignIn,
    removeServer,
    removeSubscription,
    clearSubscription,
    markSubscriptionRead
  };
}
