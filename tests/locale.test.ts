import assert from 'node:assert/strict';
import { test } from 'node:test';
import { systemLocale } from '../app/utils/locale.ts';

test('a Chinese system gets Traditional Chinese, whatever the variant', () => {
  assert.equal(systemLocale(['zh-TW', 'en-US']), 'zh-TW');
  assert.equal(systemLocale(['zh-Hant-HK']), 'zh-TW');
  assert.equal(systemLocale(['zh-CN', 'en']), 'zh-TW');
});

test('an English system gets English', () => {
  assert.equal(systemLocale(['en-GB', 'zh-TW']), 'en');
});

test('the most preferred language the app has wins', () => {
  assert.equal(systemLocale(['ja-JP', 'zh-TW', 'en-US']), 'zh-TW');
  assert.equal(systemLocale(['de-DE', 'EN-us']), 'en');
});

test('a system with neither language gets English', () => {
  assert.equal(systemLocale(['ja-JP', 'ko-KR']), 'en');
  assert.equal(systemLocale([]), 'en');
});
