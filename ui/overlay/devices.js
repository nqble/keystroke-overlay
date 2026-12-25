// =====================================================================================================================
//  Drawn devices on the overlay (docs/proposals/drawn-devices.md): a layout entry with a `device` field, named Mouse or
//  Controller, is drawn as a picture of that device instead of a key. A drawing is one file, ui/overlay/devices/<id>.svg;
//  each part that lights up carries a data-code (MouseLeft, WheelUp, PadA), the body the class device-body. The overlay
//  needs only that file (offering it as a Shape in the Keys tab: docs/EXTENDING.md §4). overlay.js places the block like a key and lights the parts like keys ('down');
//  parts marked data-stick or data-trigger also move with the controller's values (analog.js). The looks are in
//  overlay.css. Plain DOM, no library.
// =====================================================================================================================

const SVG_NS = 'http://www.w3.org/2000/svg';
/** The drawing each block uses when its own is missing. */
const DEFAULT_DRAWINGS = { Mouse: 'mouse', Controller: 'controller' };
const drawings = new Map(); // drawing id -> Promise of its SVG text, or null when there is no such file

/** The drawing a device block asks for, as the path to fetch, and the one to fall back on. */
export function drawingPaths(layoutKey) {
  const fallback = DEFAULT_DRAWINGS[layoutKey.code] ?? 'mouse';
  const own = layoutKey.device || fallback;
  return [`/overlay/devices/${own}.svg`, `/overlay/devices/${fallback}.svg`];
}

/** One drawing's text, fetched once (`getText` is overlay.js's fetch, which adds the secure link's key). */
function drawingText(path, getText) {
  if (!drawings.has(path))
    drawings.set(
      path,
      getText(path).catch(() => null),
    );
  return drawings.get(path);
}

/** The marks that move to a part's group: its code, and a stick's or trigger's name (analog.js). */
const GROUP_MARKS = ['data-code', 'data-stick', 'data-trigger'];

/**
 * Each lit part becomes a group holding two copies, idle and pressed, so a press only fades opacity (CLAUDE.md). A
 * trigger gets a third copy that fills with how far it is pressed (a scale, overlay.css); a stick's whole group moves.
 */
function wrapPart(part) {
  const group = part.ownerDocument.createElementNS(SVG_NS, 'g');
  group.setAttribute('class', 'part');
  for (const mark of GROUP_MARKS) {
    if (part.hasAttribute(mark)) group.setAttribute(mark, part.getAttribute(mark));
    part.removeAttribute(mark);
  }
  part.replaceWith(group);
  const pressed = part.cloneNode(true);
  part.setAttribute('class', 'part-idle');
  pressed.setAttribute('class', 'part-on');
  group.append(part);
  if (group.hasAttribute('data-trigger')) {
    const fill = part.cloneNode(true);
    fill.setAttribute('class', 'part-fill');
    group.append(fill);
  }
  group.append(pressed);
}

/**
 * An extra button (a part with a data-slot, docs/design/future-inputs.md §2) lights up with the key assigned to it in
 * `deviceKeys` ({ side3: 'F13' }), so it takes that key's code; one with no key yet is left out of the overlay.
 */
export function assignExtraButtons(svg, deviceKeys) {
  for (const extra of svg.querySelectorAll('[data-slot]')) {
    const code = deviceKeys[extra.getAttribute('data-slot')];
    if (!code) {
      extra.remove();
      continue;
    }
    extra.setAttribute('data-code', code);
    extra.removeAttribute('data-slot');
  }
}

/** Puts the drawing in `shell` and returns its parts as [code, part] pairs (two extra buttons may share a code).
 *  Scripts, outside pictures and anything that could run code are taken out first: a drawing is only shapes. */
function insertDrawing(shell, text, deviceKeys) {
  const svg = new DOMParser().parseFromString(text, 'image/svg+xml').documentElement;
  if (svg.nodeName !== 'svg') return new Map();
  for (const unsafe of svg.querySelectorAll('script, foreignObject, image, use, a')) unsafe.remove();
  assignExtraButtons(svg, deviceKeys);
  for (const part of svg.querySelectorAll('[data-code]')) wrapPart(part);
  shell.append(document.importNode(svg, true));
  const groups = [...shell.querySelectorAll('g.part')];
  return groups.map((group) => [group.getAttribute('data-code'), group]);
}

/**
 * Fills a device block with its drawing and calls `onParts(parts)` with its [code, part] pairs, once loaded; `deviceKeys`
 * says which key each extra button follows. Nothing happens when the block was replaced meanwhile (the overlay rebuilt
 * its keys).
 */
export async function drawDevice(shell, layoutKey, getText, deviceKeys, onParts) {
  const [own, fallback] = drawingPaths(layoutKey);
  const text = (await drawingText(own, getText)) ?? (await drawingText(fallback, getText));
  if (!text || !shell.isConnected) return;
  onParts(insertDrawing(shell, text, deviceKeys));
}
