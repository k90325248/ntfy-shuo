import type { Source } from '~/composables/useHistory';

// The source whose messages are shown is part of the address of the messages page: /?show=unread,
// /?server=3, /?topic=12. Back and forward then walk through the sources that were looked at.

/** The query that names a source. */
export function sourceQuery(source: Source): Record<string, string> {
  if (source.kind === 'server') return { server: String(source.serverId) };
  if (source.kind === 'subscription') return { topic: String(source.subscriptionId) };
  return { show: source.kind };
}

const idOf = (value: unknown) => (typeof value === 'string' && /^[1-9]\d*$/.test(value) ? Number(value) : null);

/** The source a query names, if it names one. */
export function sourceOfQuery(query: Record<string, unknown>): Source | null {
  const topic = idOf(query.topic);
  if (topic !== null) return { kind: 'subscription', subscriptionId: topic };
  const server = idOf(query.server);
  if (server !== null) return { kind: 'server', serverId: server };
  const { show } = query;
  return show === 'all' || show === 'unread' || show === 'starred' ? { kind: show } : null;
}

/** Whether two sources are the same one. */
export function sameSource(first: Source, second: Source) {
  return JSON.stringify(sourceQuery(first)) === JSON.stringify(sourceQuery(second));
}
