// =====================================================================================================================
//  Per-layout key edits: hidden keys, labels and moved keys, stored in settings.layout.profiles[layoutId].
// =====================================================================================================================
import { keysWithDevices } from './added-devices.js';
import { settings, layouts } from './state.js';

// ---------------------------------------------------------------------------------------------------------------------
// 4. Per-layout key edits
//    Every layout has its own hidden keys, labels and moved / resized keys in settings.layout.profiles[layoutId]:
//      { disabledKeys: [], labels: {}, layoutStyle: 'grid' (only when chosen),
//        styles: { shape: { positions: { KeyW: { x, y } }, sizes: { Space: { w } }, rotations: { KeyW: 15 } }, grid: { ... } } }
//    hidden keys and labels are shared by both layout styles; positions and sizes belong to one style each ("shape" =
//    the layout file's own shape, "grid" = even columns). Only keys the user moved, resized or turned are listed; every
//    other key stays where the layout file puts it. Units are key widths; angles are degrees, clockwise, and only the
//    shape style has them (docs/proposals/key-rotation.md).
// ---------------------------------------------------------------------------------------------------------------------
const EMPTY_PROFILE = () => ({ disabledKeys: [], labels: {} });

export const LAYOUT_STYLES = ['shape', 'grid'];

// Limits for positions and widths. Keep in step with MAX_POSITION, MIN_KEY_WIDTH and MAX_KEY_WIDTH in settings.rs.
export const MIN_POSITION = -100; // a key may sit left of or above the layout's own origin (the board is centered on the layout)
export const MAX_POSITION = 100;
export const MIN_KEY_WIDTH = 0.25;
export const MAX_KEY_WIDTH = 100;
// The furthest a key turns either way, and Snap's angle step. Keep in step with MAX_ANGLE in src-tauri/src/key_angles.rs.
export const MAX_ANGLE = 180;
export const ANGLE_SNAP = 15;

/** The layout with the devices the person added to it (added-devices.js) among its keys. */
export function withAddedDevices(layout) {
  const added = settings.layout.profiles?.[layout?.id]?.addedDevices;
  return added ? { ...layout, keys: keysWithDevices(layout.keys, added) } : layout;
}

/** The layout in use, added devices included. */
export const curLayout = () => withAddedDevices(layouts.find((l) => l.id === settings.layout.id) ?? layouts[0]);

/** Which layout style a saved profile uses: "grid" when chosen, otherwise the default "shape". */
export const styleOf = (profile) => (profile?.layoutStyle === 'grid' ? 'grid' : 'shape');

/**
 * For reading only: the profile with the positions and sizes of the layout style in use pulled up to the top. Always
 * has every part, even for settings saved by older versions. `id` picks another layout than the one in use (a card),
 * `style` another layout style.
 */
export const viewProf = (id = curLayout()?.id, style = styleOf(settings.layout.profiles[id])) => {
  const profile = settings.layout.profiles[id];
  const edits = profile?.styles?.[style] ?? {};
  return {
    disabledKeys: profile?.disabledKeys ?? [],
    labels: profile?.labels ?? {},
    hiddenInputs: profile?.hiddenInputs ?? [],
    layoutStyle: style,
    positions: edits.positions ?? {},
    sizes: edits.sizes ?? {},
    rotations: style === 'shape' ? (edits.rotations ?? {}) : {},
    // a drawn device's chosen drawing and its extra buttons' keys (src-tauri/src/device_keys.rs, tabs/keys-device.js)
    deviceDrawings: profile?.deviceDrawings ?? {},
    deviceKeys: profile?.deviceKeys ?? {},
  };
};

/** For changing hidden keys, labels and the layout style: creates the profile on the first edit. */
export const editProf = () => (settings.layout.profiles[curLayout().id] ??= EMPTY_PROFILE());

/** The moved or resized keys of the layout style in use, for changing (created when missing). */
function editStyle() {
  const profile = editProf();
  profile.styles ??= {};
  return (profile.styles[styleOf(profile)] ??= {});
}

/** Switch the current layout between the keyboard's own shape ('shape') and the Even grid ('grid'). Each keeps its own edits. */
export function setLayoutStyle(style) {
  const profile = editProf();
  if (style === 'grid') profile.layoutStyle = 'grid';
  else delete profile.layoutStyle;
  tidyProf();
}

/** The positions of moved keys in the layout style in use, for changing. */
export const editPositions = () => (editStyle().positions ??= {});

/** The widths of resized keys in the layout style in use, for changing. */
export const editSizes = () => (editStyle().sizes ??= {});

/** The angles of turned keys (the shape style only), for changing. */
const editRotations = () => (editStyle().rotations ??= {});

/** Put a device (its block name, Mouse) on the current layout: `place` is { x, y, w, h } in keys. */
export function addDevice(code, place) {
  const profile = editProf();
  profile.addedDevices = { ...profile.addedDevices, [code]: place };
}

/** Make a device of the current layout show again, whether it was hidden by itself or with its whole input. */
export function showDevice(code, input) {
  const profile = editProf();
  profile.disabledKeys = profile.disabledKeys.filter((hidden) => hidden !== code);
  if (profile.hiddenInputs) profile.hiddenInputs = profile.hiddenInputs.filter((hidden) => hidden !== input);
  if (!profile.hiddenInputs?.length) delete profile.hiddenInputs;
  tidyProf();
}

/** Take added devices off the current layout again, with every edit of them. Returns the codes it removed. */
export function removeAddedDevices(codes) {
  const profile = editProf();
  const removed = codes.filter((code) => profile.addedDevices?.[code]);
  for (const code of removed) {
    delete profile.addedDevices[code];
    delete profile.labels[code];
    delete profile.deviceDrawings?.[code];
    if (code === 'Mouse') delete profile.deviceKeys; // only a mouse drawing has extra buttons
    for (const edits of Object.values(profile.styles ?? {})) for (const part of EDIT_PARTS) delete edits[part]?.[code];
  }
  profile.disabledKeys = profile.disabledKeys.filter((code) => !removed.includes(code));
  tidyProf();
  return removed;
}

/** The parts of a layout style's edits, each keyed by key code. */
const EDIT_PARTS = ['positions', 'sizes', 'rotations'];

/**
 * The extra-button keys a drawing can still show: only those of its own slots. The rest would stay saved with no row to
 * see or clear them, and keep the layout "customized" (Gaming, side3 = F13, then Standard).
 */
export function keysForSlots(deviceKeys, slots) {
  const kept = Object.entries(deviceKeys ?? {}).filter(([slot]) => slots.includes(slot));
  return kept.length ? Object.fromEntries(kept) : undefined;
}

/** True when a profile differs from the default in any way. */
function hasEdits(profile) {
  const styles = Object.values(profile.styles ?? {});
  const editedStyle = styles.some((edits) => EDIT_PARTS.some((part) => Object.keys(edits[part] ?? {}).length > 0));
  return (
    profile.disabledKeys?.length > 0 ||
    Object.keys(profile.labels ?? {}).length > 0 ||
    profile.layoutStyle === 'grid' ||
    Object.keys(profile.addedDevices ?? {}).length > 0 ||
    Object.keys(profile.deviceDrawings ?? {}).length > 0 ||
    Object.keys(profile.deviceKeys ?? {}).length > 0 ||
    editedStyle
  );
}

export const isCustom = (id) => {
  const profile = settings.layout.profiles[id];
  return !!profile && hasEdits(profile);
};

/** Forget an edited profile that no longer differs from the default, so "customized" only shows when it should. */
export function tidyProf() {
  const id = curLayout().id;
  const profile = settings.layout.profiles[id];
  if (!profile) return;
  for (const style of LAYOUT_STYLES) {
    const edits = profile.styles?.[style];
    if (!edits) continue;
    for (const part of EDIT_PARTS) if (!Object.keys(edits[part] ?? {}).length) delete edits[part];
    if (!Object.keys(edits).length) delete profile.styles[style];
  }
  if (profile.styles && !Object.keys(profile.styles).length) delete profile.styles;
  if (!Object.keys(profile.addedDevices ?? {}).length) delete profile.addedDevices;
  if (!Object.keys(profile.deviceDrawings ?? {}).length) delete profile.deviceDrawings;
  // the inputs hidden with the eye button (eye-button.js) live in the profile too but aren't an edit of the layout:
  // they don't make it "customized", and a profile holding them is kept
  const hidesInputs = profile.hiddenInputs?.length > 0;
  if (!hasEdits(profile) && !hidesInputs) delete settings.layout.profiles[id];
}

/** Forget the moved and resized keys of the layout style in use (hidden keys and labels stay). */
export function forgetStyleEdits() {
  const profile = editProf();
  delete profile.styles?.[styleOf(profile)];
  tidyProf();
}

/** Put these keys back where, as big as and as turned as the layout style in use has them. */
export function forgetKeyEdits(codes) {
  const edits = editStyle();
  for (const code of codes) for (const part of EDIT_PARTS) delete edits[part]?.[code];
  tidyProf();
}

/** The codes of the keys the user moved, resized or turned in the layout style in use. */
export const editedCodes = (profile) =>
  new Set([...Object.keys(profile.positions), ...Object.keys(profile.sizes), ...Object.keys(profile.rotations)]);

/** For JSON.stringify: every object with its names in alphabetical order. */
const namesInOrder = (name, value) =>
  value && typeof value === 'object' && !Array.isArray(value)
    ? Object.fromEntries(Object.entries(value).sort(([first], [second]) => (first < second ? -1 : 1)))
    : value;

/**
 * The layout's key edits as plain text (for undo and redo). "null" means the layout has no edits. The names are sorted:
 * the app sends the settings back in its own order, and that alone must not look like a change.
 */
export const profileSnapshot = (id) => JSON.stringify(settings.layout.profiles[id] ?? null, namesInOrder);

/** Put a snapshot from profileSnapshot() back as the layout's key edits. */
export function restoreProfile(id, snapshot) {
  const edits = JSON.parse(snapshot);
  if (edits === null) delete settings.layout.profiles[id];
  else settings.layout.profiles[id] = edits;
}

export const SNAP = 0.25; // the default snap step, and the one "Tidy up" always uses (a quarter key)
export const FINE_STEP = 0.05; // how far the arrow buttons move a key while snapping is off

/**
 * The snap step in use: the one chosen in the Keys tab (saved in settings.layout.editor), or a whole key in the Even grid
 * layout style (when Snap is on). 0 means Snap is off.
 */
export function snapStep() {
  const chosen = settings.layout.editor?.snap ?? SNAP;
  return chosen > 0 && viewProf().layoutStyle === 'grid' ? 1 : chosen;
}

export const gridShown = () => settings.layout.editor?.grid ?? false;

/** Whether the Keys tab shows the keys that are hidden in the overlay (dimmed). */
export const showHiddenKeys = () => settings.layout.editor?.showHidden ?? true;

/** How far one press of an arrow button or arrow key moves keys: the snap step, or a fine step when snapping is off. */
export const nudgeStep = () => snapStep() || FINE_STEP;

/** Round to the nearest snap step (the chosen one unless told otherwise). With snapping off the value is unchanged. */
export const snap = (v, step = snapStep()) => (step === 0 ? v : Math.round(v / step) * step);

export const round2 = (v) => Math.round(v * 100) / 100;

/** Where the layout style puts a key before the user moves it: the layout file's place, or its place in the even grid. */
export function basePosition(key, style, layout = curLayout()) {
  const place = style === 'grid' ? layout?.grid?.[key.code] : null;
  return place ?? { x: key.x, y: key.y };
}

/**
 * How wide the layout style makes a key before the user resizes it: as the layout file has it, or 1 in the even grid.
 * A drawn device (a mouse) keeps its own width in the grid too, as the overlay draws it (overlay.js placedKey).
 */
export const baseWidth = (key, style) => (style === 'grid' && !key.device ? 1 : (key.w ?? 1));

/** Where a key is drawn: its saved position if the user moved it, otherwise where the layout style puts it. */
export const keyPos = (key, profile, layout = curLayout()) =>
  profile.positions[key.code] ?? basePosition(key, profile.layoutStyle, layout);

/** How tall the layout makes a key before the user resizes it. */
export const baseHeight = (key) => key.h ?? 1;

/** How tall a key is drawn: its saved height if the user resized it, otherwise the layout's height. */
export const keyHeight = (key, profile) => profile.sizes[key.code]?.h ?? baseHeight(key);

/** How wide a key is drawn: its saved width if the user resized it, otherwise the layout style's width. */
export const keyWidth = (key, profile) => profile.sizes[key.code]?.w ?? baseWidth(key, profile.layoutStyle);

/** Save a key's position (dropping the entry when it is back where the layout style puts it). */
export function setKeyPos(key, x, y) {
  const style = styleOf(editProf());
  const base = basePosition(key, style);
  x = round2(x);
  y = round2(y);
  if (Math.abs(x - base.x) < 1e-6 && Math.abs(y - base.y) < 1e-6) delete editPositions()[key.code];
  else editPositions()[key.code] = { x, y };
  tidyProf();
}

/** Save one part ('w' or 'h') of a key's size, dropping it (and the whole entry when empty) once it is back to `base`. */
function setSize(key, part, value, base) {
  const sizes = editSizes();
  const entry = { ...sizes[key.code] };
  value = round2(value);
  if (Math.abs(value - base) < 1e-6) delete entry[part];
  else entry[part] = value;
  if (Object.keys(entry).length) sizes[key.code] = entry;
  else delete sizes[key.code];
  tidyProf();
}

/** Save a key's width (dropping it when it is back to the layout style's own width). */
export const setKeyWidth = (key, w) => setSize(key, 'w', w, baseWidth(key, styleOf(editProf())));

/** Save a key's height (dropping it when it is back to the layout's own height). */
export const setKeyHeight = (key, h) => setSize(key, 'h', h, baseHeight(key));

/** How the layout style turns a key before the user does: the layout file's angle, and never in the even grid. */
export const baseAngle = (key, style) => (style === 'grid' ? 0 : (key.r ?? 0));

/**
 * The angle a key is drawn at, in degrees clockwise: the user's turn, else the layout's. Keep in step with angleOf in
 * ui/overlay/turn.js (the overlay can't import from the settings window).
 */
export const keyAngle = (key, profile) => profile.rotations[key.code] ?? baseAngle(key, profile.layoutStyle);

/** Save a key's angle (the shape style only), dropping it when it is back to the layout's own angle. */
export function setKeyAngle(key, degrees) {
  const style = styleOf(editProf());
  if (style !== 'shape' || !Number.isFinite(degrees)) return;
  const angle = Math.round(Math.max(-MAX_ANGLE, Math.min(MAX_ANGLE, degrees)) * 10) / 10;
  if (Math.abs(angle - baseAngle(key, style)) < 1e-6) delete editRotations()[key.code];
  else editRotations()[key.code] = angle;
  tidyProf();
}
