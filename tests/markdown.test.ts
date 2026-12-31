import assert from 'node:assert/strict';
import { test } from 'node:test';
import { linkify, renderMarkdown } from '../app/utils/markdown.ts';

test('markdown becomes HTML', () => {
  const html = renderMarkdown('# Deploy\n\n**api** is up\nsecond line\n\n- one\n- two\n\n`code`');
  assert.match(html, /<h1>Deploy<\/h1>/);
  assert.match(html, /<strong>api<\/strong> is up<br>\s*second line/);
  assert.match(html, /<li>one<\/li>/);
  assert.match(html, /<code>code<\/code>/);
  assert.match(renderMarkdown('see https://example.com/a?b=1 now'), /<a href="https:\/\/example\.com\/a\?b=1">/);
});

test('nothing a publisher writes runs in the window', () => {
  const html = renderMarkdown(
    [
      '<script>alert(1)</script>',
      '<img src=x onerror=alert(1)>',
      '<a href="javascript:alert(1)">x</a>',
      '[click](javascript:alert(1))',
      '[click](vbscript:x)',
      '[file](file:///etc/passwd)',
      '[data](data:text/html;base64,PHNjcmlwdD4=)'
    ].join('\n\n')
  );
  // The HTML is shown as the text it is.
  assert.doesNotMatch(html, /<script|<img src|<a href="javascript/i);
  assert.match(html, /&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
  // The links that could do harm are left as text.
  assert.doesNotMatch(html, /href="(javascript|vbscript|file|data):/i);
});

test('a picture is left for the app to fetch', () => {
  const html = renderMarkdown('![a "cat"](https://example.com/cat.png?a=1&b=2)');
  assert.equal(
    html.trim(),
    '<p><img data-remote-src="https://example.com/cat.png?a=1&amp;b=2" alt="a &quot;cat&quot;"></p>'
  );
  assert.doesNotMatch(html, /\ssrc=/);
});

test('addresses in plain text become links', () => {
  assert.deepEqual(linkify('see https://example.com/a?b=1, then mail me'), [
    { text: 'see ' },
    { text: 'https://example.com/a?b=1', link: 'https://example.com/a?b=1' },
    { text: ', then mail me' }
  ]);
  assert.deepEqual(linkify('http://192.168.1.10:8080/x'), [
    { text: 'http://192.168.1.10:8080/x', link: 'http://192.168.1.10:8080/x' }
  ]);
  // A word with a dot in it is not an address, and neither is anything a link could do harm with.
  for (const text of ['readme.md is ready', 'version 1.2.3', '<b>bold</b>', 'javascript:alert(1)', '']) {
    assert.deepEqual(linkify(text), text ? [{ text }] : [], text);
  }
});
