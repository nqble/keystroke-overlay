// Devices added to a layout with Add in the Keys tab (ui/settings/added-devices.js and the overlay's copy,
// ui/overlay/added-devices.js): a mouse on any layout, where a new one goes, and that it is saved, shown again and taken
// off like any other edit (ui/settings/profiles.js). Run with: node --test tests/ui/added-devices.test.mjs
import { beforeEach, test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { keysWithDevices as inOverlay } from '../../ui/overlay/added-devices.js';
import { DEVICE_SIZES, keysWithDevices, newDevicePlace } from '../../ui/settings/added-devices.js';
import {
  LAYOUT_STYLES,
  addDevice,
  curLayout,
  editProf,
  editedCodes,
  isCustom,
  profileSnapshot,
  removeAddedDevices,
  restoreProfile,
  setLayoutStyle,
  showDevice,
  viewProf,
  withAddedDevices,
} from '../../ui/settings/profiles.js';
import { placedBoxesFor, placeNewDevice } from '../../ui/settings/editor/places.js';
import { overlappingCodes } from '../../ui/settings/tabs/keys-board.js';
import { setLayouts, setSettings, settings } from '../../ui/settings/state.js';

const FOLDER = new URL('../../ui/overlay/layouts/', import.meta.url);
const layoutFiles = readdirSync(FOLDER)
  .filter((name) => name.endsWith('.json'))
  .map((name) => ({ id: name.replace('.json', ''), ...JSON.parse(readFileSync(new URL(name, FOLDER), 'utf8')) }))
  .filter((layout) => Array.isArray(layout.keys));
const boxesOf = (keys) => keys.map((key) => ({ x: key.x, y: key.y, w: key.w ?? 1, h: key.h ?? 1 }));
const PLACE = { x: 4, y: 0, w: 1.875, h: 3 };

beforeEach(() => {
  setLayouts([{ id: 'mine', name: 'Mine', keys: [{ code: 'KeyW', x: 0, y: 0 }] }]);
  setSettings({ layout: { id: 'mine', profiles: {} } });
});

test('the overlay and the settings window add the same blocks', () => {
  const keys = [{ code: 'KeyW', x: 0, y: 0 }];
  const cases = [undefined, {}, { Mouse: PLACE }, { Mouse: PLACE, Controller: PLACE }, { KeyA: PLACE }];
  for (const added of cases) assert.deepEqual(inOverlay(keys, added), keysWithDevices(keys, added));
  assert.deepEqual(inOverlay(keys, { Mouse: PLACE }).at(-1), { code: 'Mouse', label: '', device: 'mouse', ...PLACE });
});

test('a layout with its own mouse never gets a second one, and only devices are added', () => {
  const own = [{ code: 'Mouse', device: 'mouse', x: 0, y: 0 }];
  assert.deepEqual(keysWithDevices(own, { Mouse: PLACE }), own);
  assert.deepEqual(keysWithDevices([], { KeyA: PLACE }), []);
});

test('on every built-in layout a new mouse lands right of the keys, touching none, on a quarter key', () => {
  assert.ok(layoutFiles.length > 5);
  for (const layout of layoutFiles) {
    const boxes = boxesOf(layout.keys);
    const place = newDevicePlace('Mouse', boxes);
    for (const box of boxes) assert.ok(place.x >= box.x + box.w, layout.id);
    assert.ok(Number.isInteger(place.x * 4), layout.id);
    assert.ok(Number.isInteger(place.y * 4), layout.id);
  }
});

test('a new mouse covers no key in either layout style, whichever is in use and whichever is wider', () => {
  const near = { x: 1, y: 0 };
  const far = { x: 3.25, y: 0 };
  const cases = [
    { shape: far, grid: near },
    { shape: near, grid: far },
  ];
  for (const { shape, grid } of cases) {
    for (const added of LAYOUT_STYLES) {
      const keys = [
        { code: 'KeyW', x: 0, y: 0 },
        { code: 'PageUp', ...shape },
      ];
      setLayouts([{ id: 'mine', name: 'Mine', keys, grid: { KeyW: { x: 0, y: 0 }, PageUp: grid } }]);
      setSettings({ layout: { id: 'mine', profiles: {} } });
      setLayoutStyle(added);
      placeNewDevice('Mouse');
      assert.equal(editedCodes(viewProf()).size, 0, 'a new mouse does not count as moved');
      for (const style of LAYOUT_STYLES) {
        setLayoutStyle(style);
        assert.deepEqual([...overlappingCodes(placedBoxesFor(curLayout(), viewProf()))], [], `${added}, ${style}`);
      }
    }
  }
});

test('an empty board gets the mouse in its corner', () => {
  assert.deepEqual(newDevicePlace('Mouse', []), { x: 0, y: 0, ...DEVICE_SIZES.Mouse });
});

test('the added mouse is saved with the layout, makes it customized, and undoes', () => {
  const before = profileSnapshot('mine');
  addDevice('Mouse', PLACE);
  assert.deepEqual(
    curLayout().keys.map((key) => key.code),
    ['KeyW', 'Mouse'],
  );
  assert.equal(isCustom('mine'), true);
  assert.deepEqual(settings.layout.profiles.mine.addedDevices, { Mouse: PLACE });
  restoreProfile('mine', before);
  assert.deepEqual(
    curLayout().keys.map((key) => key.code),
    ['KeyW'],
  );
});

test('the app sends the settings back with the names in another order, and that is no change to undo', () => {
  addDevice('Mouse', newDevicePlace('Mouse', [{ x: 0, y: 0, w: 1, h: 1 }]));
  const before = profileSnapshot('mine');
  const { x, y, w, h } = settings.layout.profiles.mine.addedDevices.Mouse;
  const rounded = Math.round(w * 100) / 100; // as clean_layout_key in src-tauri/src/sanitize.rs saves it
  settings.layout.profiles.mine = { addedDevices: { Mouse: { h, w: rounded, x, y } }, disabledKeys: [], labels: {} };
  assert.equal(profileSnapshot('mine'), before);
});

test('only the layout it was added to has it, and the layout file itself is untouched', () => {
  setLayouts([
    { id: 'mine', name: 'Mine', keys: [{ code: 'KeyW', x: 0, y: 0 }] },
    { id: 'other', name: 'Other', keys: [{ code: 'KeyA', x: 0, y: 0 }] },
  ]);
  addDevice('Mouse', PLACE);
  assert.equal(withAddedDevices({ id: 'other', keys: [] }).keys.length, 0);
  settings.layout.id = 'other';
  assert.deepEqual(
    curLayout().keys.map((key) => key.code),
    ['KeyA'],
  );
});

test('a hidden mouse shows again, hidden by itself or with the eye button, and other hidden things stay', () => {
  addDevice('Mouse', PLACE);
  Object.assign(editProf(), { disabledKeys: ['KeyW', 'Mouse'], hiddenInputs: ['mouse', 'keyboard'] });
  showDevice('Mouse', 'mouse');
  assert.deepEqual(viewProf().disabledKeys, ['KeyW']);
  assert.deepEqual(viewProf().hiddenInputs, ['keyboard']);
});

test('removing an added mouse takes every edit of it along and leaves the rest', () => {
  addDevice('Mouse', PLACE);
  Object.assign(editProf(), {
    disabledKeys: ['KeyW', 'Mouse'],
    labels: { Mouse: 'Mine', KeyW: 'Up' },
    deviceDrawings: { Mouse: 'mouse-gaming' },
    deviceKeys: { side3: 'F13' },
    styles: { shape: { positions: { Mouse: { x: 9, y: 9 } }, sizes: { Mouse: { w: 3 } } } },
  });
  assert.deepEqual(removeAddedDevices(['Mouse', 'KeyW']), ['Mouse']);
  assert.deepEqual(settings.layout.profiles.mine, { disabledKeys: ['KeyW'], labels: { KeyW: 'Up' } });
});

test('a mouse that belongs to the layout file is not removed', () => {
  setLayouts([{ id: 'mine', name: 'Mine', keys: [{ code: 'Mouse', device: 'mouse', x: 0, y: 0 }] }]);
  assert.deepEqual(removeAddedDevices(['Mouse']), []);
  assert.equal(curLayout().keys.length, 1);
});
