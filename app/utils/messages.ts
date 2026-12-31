// What a list of messages needs to know about its messages, without asking the app. Nothing here
// knows about Nuxt, so that the tests can run it as it is.
import type { Message, MessageFilter } from '../types/backend';

/** Whether `a` comes before `b` in a list: newest first, and of two from the same second the one stored last. */
export function isNewer(a: Pick<Message, 'time' | 'id'>, b: Pick<Message, 'time' | 'id'>): boolean {
  return a.time > b.time || (a.time === b.time && a.id > b.id);
}

/**
 * Whether a message belongs in the list a filter describes. A filter that searches for words cannot
 * be judged here: the search is the app's.
 */
export function matchesFilter(message: Message, filter: MessageFilter): boolean {
  if (filter.text) return false;
  if (filter.serverId !== undefined && message.serverId !== filter.serverId) return false;
  if (filter.subscriptionId !== undefined && message.subscriptionId !== filter.subscriptionId) return false;
  if (filter.unread && message.read) return false;
  if (filter.starred && !message.starred) return false;
  if (filter.minPriority !== undefined && message.priority < filter.minPriority) return false;
  if (filter.from !== undefined && message.time < filter.from) return false;
  if (filter.until !== undefined && message.time >= filter.until) return false;
  return true;
}

/**
 * Puts a message where it belongs in a list that is sorted newest first, in place of the version of
 * it that is there, if any. A message older than everything in a list that has more to load is left
 * out: it comes with its page.
 */
export function placeMessage(list: Message[], message: Message, complete: boolean): Message[] {
  const others = list.filter((other) => other.id !== message.id);
  const at = others.findIndex((other) => isNewer(message, other));
  if (at === -1) return complete || others.length < list.length ? [...others, message] : others;
  return [...others.slice(0, at), message, ...others.slice(at)];
}

/** The emoji of a message's tags, as they go in front of its title. */
export function emojiOf(message: Pick<Message, 'tags'>): string {
  return message.tags
    .map((tag) => tag.emoji)
    .filter(Boolean)
    .join('');
}

/** Markdown as it reads without its marks: close enough for a line in a list. */
function withoutMarks(text: string): string {
  return text
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/^\s{0,3}(#{1,6}|>|[-*+]|\d+\.)\s+/, '')
    .replace(/[*_`~]+/g, '');
}

function linesOf(message: Pick<Message, 'body' | 'markdown'>): string[] {
  return message.body
    .split('\n')
    .map((line) => (message.markdown ? withoutMarks(line) : line).trim())
    .filter((line) => line !== '');
}

/** What a message is called in a list: its title, or else the start of its text. */
export function headlineOf(message: Pick<Message, 'title' | 'body' | 'markdown' | 'topic'>): string {
  return message.title?.trim() || linesOf(message)[0] || message.topic;
}

/** What a list shows of a message under its headline: the text, or what is left of it. */
export function previewOf(message: Pick<Message, 'title' | 'body' | 'markdown'>): string {
  const lines = linesOf(message);
  return (message.title?.trim() ? lines : lines.slice(1)).join(' ').slice(0, 240);
}

const IMAGE_EXTENSIONS = ['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif', 'bmp'];

/** Whether a file is a picture the window can show, going by what the server said and by its name. */
export function isImage(file: { name: string; type?: string }): boolean {
  const extension = file.name.includes('.') ? file.name.split('.').pop()!.toLowerCase() : '';
  if (file.type) return /^image\/(png|jpeg|gif|webp|avif|bmp)$/i.test(file.type.trim());
  return IMAGE_EXTENSIONS.includes(extension);
}

/**
 * Where the gaps go in a list of messages, newest first: for each place in the list (the index of
 * the message it is shown above, or the list's length for below the last one) the gaps shown there.
 * A gap sits above the newest message from before it began: what was missed would have come between
 * the two. `complete` says whether the list has been loaded to its end; until it has, a gap older
 * than everything loaded is not placed, since older messages are still to come.
 */
export function placeGaps<G extends { fromTime: number }>(
  messages: { time: number }[],
  gaps: G[],
  complete: boolean
): Map<number, G[]> {
  const places = new Map<number, G[]>();
  for (const gap of gaps) {
    let at = messages.findIndex((message) => message.time <= gap.fromTime);
    if (at === -1) {
      if (!complete) continue;
      at = messages.length;
    }
    places.set(at, [...(places.get(at) ?? []), gap]);
  }
  return places;
}
