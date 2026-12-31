import assert from 'node:assert/strict';
import { test } from 'node:test';
import { formatBytes, hostOf, listTime } from '../app/utils/format.ts';

test('sizes are written in the unit that keeps them short', () => {
  assert.equal(formatBytes(0, 'en'), '0 B');
  assert.equal(formatBytes(1023, 'en'), '1,023 B');
  assert.equal(formatBytes(1024, 'en'), '1 KB');
  assert.equal(formatBytes(1536, 'en'), '1.5 KB');
  assert.equal(formatBytes(5 * 1024 * 1024, 'en'), '5 MB');
  assert.equal(formatBytes(123.4 * 1024 * 1024, 'en'), '123 MB');
});

test('a server is named by its address without the scheme', () => {
  assert.equal(hostOf('https://ntfy.sh'), 'ntfy.sh');
  assert.equal(hostOf('http://192.168.1.10:8080'), '192.168.1.10:8080');
  assert.equal(hostOf('https://example.com/ntfy'), 'example.com/ntfy');
  assert.equal(hostOf('not an address'), 'not an address');
});

test('a list shows less of a moment the older it is', () => {
  const now = new Date(2026, 11, 30, 15, 0, 0).getTime();
  const at = (...date: [number, number, number, number, number]) => new Date(...date).getTime() / 1000;
  assert.equal(listTime(at(2026, 11, 30, 9, 5), 'en', now), '09:05');
  assert.equal(listTime(at(2026, 11, 30, 0, 0), 'en', now), '00:00');
  assert.equal(listTime(at(2026, 11, 29, 23, 59), 'en', now), 'Tue');
  assert.equal(listTime(at(2026, 11, 24, 0, 0), 'en', now), 'Thu');
  assert.equal(listTime(at(2026, 11, 23, 23, 59), 'en', now), '12/23');
  assert.equal(listTime(at(2025, 11, 30, 12, 0), 'en', now), '12/30/2025');
  assert.equal(listTime(at(2026, 11, 23, 23, 59), 'zh-TW', now), '12/23');
});
