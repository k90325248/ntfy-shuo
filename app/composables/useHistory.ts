import type { BackendError, BackendEvent, Message, MessageFilter } from '~/types/backend';
import { matchesFilter, placeMessage } from '~/utils/messages';

/** What the left column has selected: whose messages the list shows. */
export type Source =
  | { kind: 'all' | 'unread' | 'starred' }
  | { kind: 'server'; serverId: number }
  | { kind: 'subscription'; subscriptionId: number };

/** How far back the list goes. */
export type TimeRange = 'any' | 'today' | 'week' | 'month';

const PAGE_SIZE = 50;
const DAY = 24 * 60 * 60;

/** Counts the lists asked for, so that an answer to a list no longer wanted is dropped. */
let generation = 0;

/** The message list and the message it has selected: what the middle and right columns show. */
export function useHistory() {
  const sources = useSources();

  const source = useState<Source>('history-source', () => ({ kind: 'all' }));
  const search = useState('history-search', () => '');
  const minPriority = useState<number | null>('history-min-priority', () => null);
  const range = useState<TimeRange>('history-range', () => 'any');

  const messages = useState<Message[]>('history-messages', () => []);
  const loading = useState('history-loading', () => false);
  /** Whether everything the filter lists has been loaded. */
  const complete = useState('history-complete', () => false);
  const failure = useState<BackendError | null>('history-failure', () => null);
  const selected = useState<Message | null>('history-selected', () => null);
  /** The filter the list on screen was loaded with. */
  const loadedFilter = useState<MessageFilter>('history-loaded-filter', () => ({}));

  function currentFilter(): MessageFilter {
    const filter: MessageFilter = {};
    const from = source.value;
    if (from.kind === 'unread') filter.unread = true;
    else if (from.kind === 'starred') filter.starred = true;
    else if (from.kind === 'server') filter.serverId = from.serverId;
    else if (from.kind === 'subscription') filter.subscriptionId = from.subscriptionId;
    if (search.value.trim()) filter.text = search.value.trim();
    if (minPriority.value !== null) filter.minPriority = minPriority.value;
    if (range.value === 'today') filter.from = todayStart();
    else if (range.value === 'week') filter.from = Math.floor(Date.now() / 1000) - 7 * DAY;
    else if (range.value === 'month') filter.from = Math.floor(Date.now() / 1000) - 30 * DAY;
    return filter;
  }

  const filtered = computed(() => minPriority.value !== null || range.value !== 'any');

  /** Loads the list from its start. */
  async function load() {
    const mine = ++generation;
    const filter = currentFilter();
    loading.value = true;
    try {
      const page = await backend<Message[]>('messages', { filter, before: null, limit: PAGE_SIZE });
      if (mine !== generation) return;
      messages.value = page;
      complete.value = page.length < PAGE_SIZE;
      loadedFilter.value = filter;
      failure.value = null;
    } catch (error) {
      if (mine !== generation) return;
      messages.value = [];
      complete.value = true;
      failure.value = asBackendError(error);
    } finally {
      if (mine === generation) loading.value = false;
    }
  }

  /** Loads the page after the last one. */
  async function loadMore() {
    const last = messages.value.at(-1);
    if (!last || loading.value || complete.value) return;
    const mine = generation;
    loading.value = true;
    try {
      const page = await backend<Message[]>('messages', {
        filter: loadedFilter.value,
        before: { time: last.time, id: last.id },
        limit: PAGE_SIZE
      });
      if (mine !== generation) return;
      const known = new Set(messages.value.map((message) => message.id));
      messages.value = [...messages.value, ...page.filter((message) => !known.has(message.id))];
      complete.value = page.length < PAGE_SIZE;
    } catch (error) {
      if (mine === generation) failure.value = asBackendError(error);
    } finally {
      if (mine === generation) loading.value = false;
    }
  }

  /** Changes messages wherever they are shown. */
  function patch(ids: number[], change: Partial<Message>) {
    const changed = new Set(ids);
    messages.value = messages.value.map((message) => (changed.has(message.id) ? { ...message, ...change } : message));
    if (selected.value && changed.has(selected.value.id)) selected.value = { ...selected.value, ...change };
  }

  /** Takes messages out of what is shown. */
  function drop(ids: number[]) {
    const gone = new Set(ids);
    messages.value = messages.value.filter((message) => !gone.has(message.id));
    if (selected.value && gone.has(selected.value.id)) selected.value = null;
  }

  async function setRead(ids: number[], read: boolean) {
    if (!ids.length) return;
    await backend('messages_set_read', { ids, read });
    patch(ids, { read });
    sources.refreshSoon();
  }

  /** Shows a message on the right. Looking at a message reads it. */
  async function select(message: Message | null) {
    selected.value = message;
    if (message && !message.read) await setRead([message.id], true);
  }

  /** Selects the message `step` places after the selected one, or the first one. */
  async function selectNeighbor(step: 1 | -1) {
    const list = messages.value;
    if (!list.length) return;
    const at = selected.value ? list.findIndex((message) => message.id === selected.value!.id) : -1;
    const next = at === -1 ? list[0]! : list[Math.min(list.length - 1, Math.max(0, at + step))]!;
    if (next.id !== selected.value?.id) await select(next);
  }

  async function setStarred(message: Message, starred: boolean) {
    await backend('message_set_starred', { id: message.id, starred });
    patch([message.id], { starred });
    sources.refreshSoon();
  }

  /** Deletes a message, and moves on to the one after it if it was the one shown. */
  async function remove(message: Message) {
    await backend('messages_delete', { ids: [message.id] });
    const at = messages.value.findIndex((other) => other.id === message.id);
    const neighbor = at === -1 ? undefined : (messages.value[at + 1] ?? messages.value[at - 1]);
    const wasSelected = selected.value?.id === message.id;
    drop([message.id]);
    sources.refreshSoon();
    if (wasSelected && neighbor) await select(neighbor);
  }

  /** Marks everything in the list as read, loaded yet or not. */
  async function markAllRead() {
    const changed = await backend<number[]>('messages_mark_all_read', { filter: loadedFilter.value });
    patch(changed, { read: true });
    sources.refreshSoon();
  }

  /** Shows one message, whatever the list is showing now: for a notification that was clicked. */
  async function open(id: number) {
    const message = await backend<Message | null>('message', { id });
    if (!message) return;
    if (!messages.value.some((other) => other.id === id)) {
      source.value = { kind: 'all' };
      search.value = '';
      minPriority.value = null;
      range.value = 'any';
      await load();
    }
    await select(message);
  }

  /** Shows what a source holds, unfiltered: for the heading of a topic's notifications. */
  function show(next: Source) {
    source.value = next;
    search.value = '';
    minPriority.value = null;
    range.value = 'any';
    selected.value = null;
  }

  function handle(event: BackendEvent) {
    if (event.type === 'message' || event.type === 'messageCleared') {
      const { message } = event;
      const shown = messages.value.some((other) => other.id === message.id);
      const isSelected = selected.value?.id === message.id;
      if (shown || matchesFilter(message, loadedFilter.value)) {
        messages.value = placeMessage(messages.value, message, complete.value);
      }
      if (isSelected) {
        selected.value = message;
        // A new version arrives unread; the user is looking at it.
        if (!message.read) void setRead([message.id], true);
      }
    } else if (event.type === 'messageDeleted') {
      drop([event.messageId]);
    } else if (event.type === 'messagesRemoved') {
      drop(event.messageIds);
    } else if (event.type === 'resync') {
      void load();
    }
  }

  return {
    source,
    search,
    minPriority,
    range,
    filtered,
    messages,
    loading,
    complete,
    failure,
    selected,
    load,
    loadMore,
    select,
    selectNeighbor,
    setRead,
    setStarred,
    remove,
    markAllRead,
    drop,
    open,
    show,
    handle
  };
}
