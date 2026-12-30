// =====================================================================================================================
//  The devices a person added to a layout with Add in the Keys tab (tabs/keys-add.js), as plain logic: the layout with
//  them in it, and where a new one goes. They are saved in settings.layout.profiles[id].addedDevices as
//  { Mouse: { x, y, w, h } } (cleaned by src-tauri/src/device_keys.rs). The overlay's copy of keysWithDevices is
//  ui/overlay/added-devices.js (the settings window can't import from the overlay); tests/ui/added-devices.test.mjs
//  checks they agree. No imports, so the tests can load it on its own.
// =====================================================================================================================

/** The drawing an added device starts with; another Shape is saved like any other device's (deviceDrawings). */
const DRAWINGS = { Mouse: 'mouse', Controller: 'controller' };

/** A new device's size, in keys: the mouse as in the WASD + mouse layout, with two decimals as the app saves it. */
export const DEVICE_SIZES = { Mouse: { w: 1.88, h: 3 } };

/** The space left between the keys and a new device, in keys (as in the WASD + mouse layout). */
const GAP = 0.75;
/** New devices sit on quarter keys, like everything Snap places. */
const PLACE_STEP = 0.25;

/** The layout's keys plus the devices added to it. One the layout file already has is not drawn twice. */
export function keysWithDevices(keys, addedDevices) {
  const present = new Set(keys.map((key) => key.code));
  const added = Object.entries(addedDevices ?? {}).filter(([code]) => DRAWINGS[code] && !present.has(code));
  return [...keys, ...added.map(([code, place]) => ({ code, label: '', device: DRAWINGS[code], ...place }))];
}

/** Where a new device goes: right of everything in `boxes` and level with their middle; the corner of an empty board. */
export function newDevicePlace(code, boxes) {
  const size = DEVICE_SIZES[code];
  if (!boxes.length) return { x: 0, y: 0, ...size };
  const right = Math.max(...boxes.map((box) => box.x + box.w));
  const top = Math.min(...boxes.map((box) => box.y));
  const bottom = Math.max(...boxes.map((box) => box.y + box.h));
  const x = Math.ceil((right + GAP) / PLACE_STEP) * PLACE_STEP;
  const y = Math.round((top + (bottom - top - size.h) / 2) / PLACE_STEP) * PLACE_STEP;
  return { x, y, ...size };
}
