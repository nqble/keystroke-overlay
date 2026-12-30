// The overlay page after a lost connection (ui/overlay/overlay.js). The page only runs in a browser, so this reads its
// source.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

test('a page that reconnects reads the layouts and fonts again, and the first connection does not', () => {
  const source = readFileSync(new URL('../../ui/overlay/overlay.js', import.meta.url), 'utf8');
  assert.match(source, /ws\.onopen = \(\) => \{[^}]*if \(retry > 0\) refresh\(\);[^}]*retry = 0;/);
});
