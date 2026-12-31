import type { BackendError, BackendEvent, Counts, Server, Sources, Subscription } from '~/types/backend';

let refreshTimer: ReturnType<typeof setTimeout> | undefined;

/** The servers, their topics and how many messages wait in each: what the left column shows. */
export function useSources() {
  const servers = useState<Server[]>('sources-servers', () => []);
  const subscriptions = useState<Subscription[]>('sources-subscriptions', () => []);
  const counts = useState<Counts>('sources-counts', () => ({ unread: 0, starred: 0, subscriptions: [] }));
  /** Whether the first answer is in, so that "nothing yet" is not shown for "not asked yet". */
  const loaded = useState('sources-loaded', () => false);
  const failure = useState<BackendError | null>('sources-failure', () => null);

  async function refresh() {
    try {
      const sources = await backend<Sources>('sources');
      servers.value = sources.servers;
      subscriptions.value = sources.subscriptions;
      counts.value = sources.counts;
      failure.value = null;
    } catch (error) {
      failure.value = asBackendError(error);
    } finally {
      loaded.value = true;
    }
  }

  /** Refreshes soon, once for however many reasons arrive in the meantime. */
  function refreshSoon() {
    clearTimeout(refreshTimer);
    refreshTimer = setTimeout(() => void refresh(), 150);
  }

  function handle(event: BackendEvent) {
    if (event.type === 'connection') {
      const server = servers.value.find((server) => server.id === event.serverId);
      if (!server) return refreshSoon();
      const { type: _type, serverId: _serverId, ...connection } = event;
      server.connection = connection;
    } else if (event.type !== 'attachment') {
      refreshSoon();
    }
  }

  const unreadBySubscription = computed(
    () => new Map(counts.value.subscriptions.map((count) => [count.subscriptionId, count.unread]))
  );
  const unreadOf = (subscriptionId: number) => unreadBySubscription.value.get(subscriptionId) ?? 0;
  const subscriptionsOf = (serverId: number) =>
    subscriptions.value.filter((subscription) => subscription.serverId === serverId);
  const serverOf = (serverId: number) => servers.value.find((server) => server.id === serverId);
  const subscriptionOf = (subscriptionId: number) =>
    subscriptions.value.find((subscription) => subscription.id === subscriptionId);

  return {
    servers,
    subscriptions,
    counts,
    loaded,
    failure,
    refresh,
    refreshSoon,
    handle,
    unreadOf,
    subscriptionsOf,
    serverOf,
    subscriptionOf
  };
}
