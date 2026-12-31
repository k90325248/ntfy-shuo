import type { BackendEvent, Gap } from '~/types/backend';

/**
 * The stretches of time in which messages may have been missed (docs/requirements.md §9): the app
 * was away from a server for longer than the server keeps messages. The list points them out.
 */
export function useGaps() {
  const gaps = useState<Gap[]>('gaps', () => []);

  async function refresh() {
    try {
      gaps.value = await backend<Gap[]>('gaps');
    } catch {
      // Without a history there is nothing to point out.
    }
  }

  function handle(event: BackendEvent) {
    if (event.type === 'messagesMissed') {
      if (!gaps.value.some((gap) => gap.id === event.gap.id)) gaps.value = [event.gap, ...gaps.value];
    } else if (event.type === 'resync' || event.type === 'messagesRemoved') {
      // The old ones go with the messages of their time.
      void refresh();
    }
  }

  return { gaps, refresh, handle };
}
