import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Message } from '../app/types/backend.ts';
import {
  emojiOf,
  headlineOf,
  isImage,
  matchesFilter,
  placeGaps,
  placeMessage,
  previewOf
} from '../app/utils/messages.ts';

function message(change: Partial<Message> = {}): Message {
  return {
    id: 1,
    serverId: 1,
    subscriptionId: 1,
    topic: 'alerts',
    ntfyId: 'abc',
    sequenceId: 'abc',
    time: 1000,
    receivedAt: 1000,
    title: null,
    body: 'Disk almost full',
    markdown: false,
    priority: 3,
    tags: [],
    click: null,
    icon: null,
    actions: [],
    attachment: null,
    read: false,
    starred: false,
    ...change
  };
}

test('a message is listed where the filter wants it', () => {
  const one = message({ serverId: 2, subscriptionId: 7, priority: 4, time: 500 });
  assert.ok(matchesFilter(one, {}));
  assert.ok(matchesFilter(one, { serverId: 2, subscriptionId: 7, unread: true, minPriority: 4, from: 500 }));
  assert.ok(!matchesFilter(one, { serverId: 1 }));
  assert.ok(!matchesFilter(one, { subscriptionId: 8 }));
  assert.ok(!matchesFilter(one, { starred: true }));
  assert.ok(!matchesFilter({ ...one, read: true }, { unread: true }));
  assert.ok(!matchesFilter(one, { minPriority: 5 }));
  assert.ok(!matchesFilter(one, { from: 501 }));
  assert.ok(!matchesFilter(one, { until: 500 }));
  // Only the app can say what a search finds.
  assert.ok(!matchesFilter(one, { text: 'disk' }));
});

test('a message takes its place in a list sorted newest first', () => {
  const ids = (list: Message[]) => list.map((entry) => entry.id);
  const list = [message({ id: 5, time: 300 }), message({ id: 4, time: 200 }), message({ id: 2, time: 100 })];

  assert.deepEqual(ids(placeMessage(list, message({ id: 9, time: 400 }), false)), [9, 5, 4, 2]);
  assert.deepEqual(ids(placeMessage(list, message({ id: 3, time: 200 }), false)), [5, 4, 3, 2]);
  assert.deepEqual(ids(placeMessage(list, message({ id: 6, time: 200 }), false)), [5, 6, 4, 2]);
  // Older than everything loaded: it is listed only if nothing is left to load.
  assert.deepEqual(ids(placeMessage(list, message({ id: 1, time: 50 }), false)), [5, 4, 2]);
  assert.deepEqual(ids(placeMessage(list, message({ id: 1, time: 50 }), true)), [5, 4, 2, 1]);
  assert.deepEqual(ids(placeMessage([], message({ id: 1 }), true)), [1]);

  // A new version takes the place of the old one, wherever that now is.
  const updated = placeMessage(list, message({ id: 2, time: 350, body: 'again' }), false);
  assert.deepEqual(ids(updated), [2, 5, 4]);
  assert.equal(updated[0]!.body, 'again');
  const last = placeMessage(list, message({ id: 2, time: 100, read: true }), false);
  assert.deepEqual(ids(last), [5, 4, 2]);
  assert.equal(last[2]!.read, true);
});

test('a list names a message by its title or the start of its text', () => {
  assert.equal(headlineOf(message({ title: ' Backup ', body: 'done' })), 'Backup');
  assert.equal(headlineOf(message({ body: '\n\nFirst line\nSecond line' })), 'First line');
  assert.equal(headlineOf(message({ body: '   ' })), 'alerts');
  assert.equal(
    headlineOf(message({ markdown: true, body: '## **Deploy** finished\nsee [the log](https://x.test)' })),
    'Deploy finished'
  );

  assert.equal(previewOf(message({ title: 'Backup', body: 'done\nin 3 minutes' })), 'done in 3 minutes');
  assert.equal(previewOf(message({ body: 'First line\nSecond line\n\nThird' })), 'Second line Third');
  assert.equal(previewOf(message({ body: 'Only line' })), '');
  assert.equal(
    previewOf(message({ title: 'Deploy', markdown: true, body: '- `api` is **up**\n- see [the log](https://x.test)' })),
    'api is up see the log'
  );
  // Not Markdown: the marks are the text.
  assert.equal(previewOf(message({ title: 'Math', body: '2 * 3 * 4' })), '2 * 3 * 4');
});

test('tags that stand for an emoji go in front of the title', () => {
  assert.equal(
    emojiOf(message({ tags: [{ name: 'warning', emoji: '⚠️' }, { name: 'backup' }, { name: 'tada', emoji: '🎉' }] })),
    '⚠️🎉'
  );
  assert.equal(emojiOf(message()), '');
});

test('only pictures the window can show are shown', () => {
  assert.ok(isImage({ name: 'cat.PNG' }));
  assert.ok(isImage({ name: 'attachment.bin', type: 'image/jpeg' }));
  assert.ok(!isImage({ name: 'cat.png', type: 'text/html' }));
  assert.ok(!isImage({ name: 'drawing.svg' }));
  assert.ok(!isImage({ name: 'drawing.svg', type: 'image/svg+xml' }));
  assert.ok(!isImage({ name: 'report.pdf' }));
  assert.ok(!isImage({ name: 'png' }));
});

test('a gap is shown above the newest message from before it', () => {
  const list = [{ time: 500 }, { time: 400 }, { time: 200 }, { time: 100 }];
  const gap = (id: number, fromTime: number) => ({ id, fromTime });
  const places = (gaps: { id: number; fromTime: number }[], complete = true) =>
    [...placeGaps(list, gaps, complete)].map(([at, shown]) => [at, shown.map((one) => one.id)]);

  assert.deepEqual(places([gap(1, 300)]), [[2, [1]]]);
  // A message from the very second the connection was last alive came before the gap.
  assert.deepEqual(places([gap(1, 400)]), [[1, [1]]]);
  // Nothing has arrived since: the gap is the latest there is to say.
  assert.deepEqual(places([gap(1, 900)]), [[0, [1]]]);
  // Older than everything: below the last message, once it is known to be the last.
  assert.deepEqual(places([gap(1, 50)]), [[4, [1]]]);
  assert.deepEqual(places([gap(1, 50)], false), []);
  assert.deepEqual(places([gap(1, 300), gap(2, 250), gap(3, 450)]), [
    [2, [1, 2]],
    [1, [3]]
  ]);
  // No message at all: the gap is still worth saying, once the list is known to be empty.
  assert.deepEqual([...placeGaps([], [gap(1, 300)], true)], [[0, [gap(1, 300)]]]);
  assert.deepEqual([...placeGaps([], [gap(1, 300)], false)], []);
});
