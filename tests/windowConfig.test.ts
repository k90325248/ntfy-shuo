import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const windowsOf = (file: string): Record<string, unknown>[] =>
  JSON.parse(readFileSync(`src-tauri/${file}`, 'utf8')).app.windows;

// A system's own file replaces the list of windows as a whole instead of adding to it. What is
// left out there is lost: the window once opened by itself when the app started at login, because
// `visible` was only in the shared file.
test("each system's window keeps the settings all systems share", () => {
  const shared = windowsOf('tauri.conf.json');
  assert.equal(shared[0]?.visible, false);
  for (const system of ['macos', 'windows']) {
    const own = windowsOf(`tauri.${system}.conf.json`);
    assert.equal(own.length, shared.length);
    for (const [index, settings] of shared.entries()) {
      assert.deepEqual({ ...own[index], ...settings }, own[index], system);
    }
  }
});
