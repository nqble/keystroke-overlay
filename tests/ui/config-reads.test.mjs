// The overlay never replaces newer settings with older ones (ui/overlay/config-reads.js).
// Run with: npm run test:ui
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createConfigReads } from '../../ui/overlay/config-reads.js';

test('settings read with nothing sent meanwhile are the newest', () => {
  const reads = createConfigReads();
  reads.sent();
  const read = reads.start();
  assert.equal(read.isLatest(), true);
  assert.equal(read.settingsAreNewest(), true);
});

test('settings sent during a read are newer than the ones it brings', () => {
  const reads = createConfigReads();
  const read = reads.start();
  reads.sent();
  assert.equal(read.settingsAreNewest(), false);
  assert.equal(read.isLatest(), true, 'its layouts still count');
});

test('only the read started last counts, whichever answers first', () => {
  const reads = createConfigReads();
  const first = reads.start();
  const second = reads.start();
  assert.equal(first.isLatest(), false);
  assert.equal(second.isLatest(), true);
});
