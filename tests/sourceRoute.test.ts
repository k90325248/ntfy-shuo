import assert from 'node:assert/strict';
import { test } from 'node:test';
import { sameSource, sourceOfQuery, sourceQuery } from '../app/utils/sourceRoute.ts';

test('a source is named in the address and read back from it', () => {
  const sources = [
    { kind: 'all' },
    { kind: 'unread' },
    { kind: 'starred' },
    { kind: 'server', serverId: 3 },
    { kind: 'subscription', subscriptionId: 12 }
  ] as const;
  for (const source of sources) assert.deepEqual(sourceOfQuery(sourceQuery(source)), source);
  assert.deepEqual(sourceQuery({ kind: 'subscription', subscriptionId: 12 }), { topic: '12' });
});

test('an address that names no source, or names one badly, names none', () => {
  assert.equal(sourceOfQuery({}), null);
  assert.equal(sourceOfQuery({ tab: 'about' }), null);
  assert.equal(sourceOfQuery({ show: 'everything' }), null);
  assert.equal(sourceOfQuery({ topic: '0' }), null);
  assert.equal(sourceOfQuery({ topic: '1e3' }), null);
  assert.equal(sourceOfQuery({ server: ['1', '2'] }), null);
});

test('two sources are told apart', () => {
  assert.ok(sameSource({ kind: 'server', serverId: 3 }, { kind: 'server', serverId: 3 }));
  assert.ok(!sameSource({ kind: 'server', serverId: 3 }, { kind: 'subscription', subscriptionId: 3 }));
  assert.ok(!sameSource({ kind: 'all' }, { kind: 'unread' }));
});
