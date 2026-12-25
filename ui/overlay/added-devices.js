// The devices a person added to a layout with Add in the Keys tab (a mouse beside a full keyboard, say). They are saved
// with the layout's other edits (settings.layout.profiles[id].addedDevices, cleaned by src-tauri/src/device_keys.rs), not
// in the layout file, so a built-in layout can have one too. The Keys tab's own copy of this is
// ui/settings/added-devices.js (the settings window can't import from the overlay); tests/ui/added-devices.test.mjs
// checks they agree. No imports, so the tests can load it on its own.

/** The drawing an added device starts with; another Shape is saved like any other device's (deviceDrawings). */
const DRAWINGS = { Mouse: 'mouse', Controller: 'controller' };

/** The layout's keys plus the devices added to it. One the layout file already has is not drawn twice. */
export function keysWithDevices(keys, addedDevices) {
  const present = new Set(keys.map((key) => key.code));
  const added = Object.entries(addedDevices ?? {}).filter(([code]) => DRAWINGS[code] && !present.has(code));
  return [...keys, ...added.map(([code, place]) => ({ code, label: '', device: DRAWINGS[code], ...place }))];
}
