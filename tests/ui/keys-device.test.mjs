// The Keys tab's drawn-device rows (ui/settings/tabs/keys-device.js, profiles.js keysForSlots): changing a mouse's shape keeps only the
// extra-button keys the new drawing has a slot for. Run with: node --test tests/ui/keys-device.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keysForSlots } from '../../ui/settings/profiles.js';

test('a drawing without extra buttons keeps none of their keys', () => {
  assert.equal(keysForSlots({ side3: 'F13' }, []), undefined);
});

test('the keys of the slots the drawing has are kept', () => {
  assert.deepEqual(keysForSlots({ side3: 'F13', thumb: 'F14' }, ['side3', 'side4']), { side3: 'F13' });
});

test('no keys saved stays no keys', () => {
  assert.equal(keysForSlots(undefined, ['side3']), undefined);
});
