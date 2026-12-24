// The address the settings window loads again with, after a language change or a reset (ui/settings/reveal.js).
// Run with: npm run test:ui
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DONE_RESET, reloadAddress } from '../../ui/settings/reveal.js';

test('the window comes back on the tab asked for and says what was done', () => {
  const again = reloadAddress('http://tauri.localhost/?tab=style', 'general', DONE_RESET);
  assert.equal(again.searchParams.get('tab'), 'general');
  assert.equal(again.searchParams.get('done'), DONE_RESET);
});

test('a later reload does not say it again', () => {
  const again = reloadAddress(`http://tauri.localhost/?tab=general&done=${DONE_RESET}`, 'general');
  assert.equal(again.searchParams.has('done'), false);
});
