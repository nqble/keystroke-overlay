// The overlay reads its layout list again once for each layout it doesn't know (ui/overlay/missing-layouts.js).
// Run with: npm run test:ui
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createMissingLayouts } from '../../ui/overlay/missing-layouts.js';

const KNOWN = [{ id: 'tkl' }];

test('a layout made after the list was read asks for the list once', () => {
  const missing = createMissingLayouts();
  assert.equal(missing.mustReadAgain('mine', KNOWN), true);
  assert.equal(missing.mustReadAgain('mine', KNOWN), false);
});

test('a known layout, or none, never asks', () => {
  const missing = createMissingLayouts();
  assert.equal(missing.mustReadAgain('tkl', KNOWN), false);
  assert.equal(missing.mustReadAgain('', KNOWN), false);
});

test('two layouts missing at once ask once each, not without end', () => {
  const missing = createMissingLayouts();
  let reads = 0;
  // each read draws again, which looks up the chosen layout and then the scene rule's
  for (let draw = 0; draw < 10; draw++) {
    for (const id of ['chosen', 'from-a-rule']) if (missing.mustReadAgain(id, KNOWN)) reads += 1;
  }
  assert.equal(reads, 2);
});
