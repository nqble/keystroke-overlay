// Overlay core: builds the keyboard from a layout, listens on a WebSocket and
// toggles a `down` class per key. No timers or polling while connected - CSS
// transitions do all the animation work on the compositor.
import { animations, themes, easings, byId } from '/overlay/registry.js';
import { fitInBox, stagePad } from '/overlay/fit.js';
import { angleOf, turnedBox } from '/overlay/turn.js';
import { sceneView, watchObs } from '/overlay/obs-source.js';
import { structureKey } from '/overlay/structure.js';
import { hiddenInputsOf, inputKind } from '/overlay/input-kinds.js';
import { keysWithDevices } from '/overlay/added-devices.js';
import { drawDevice } from '/overlay/devices.js';
import { createConfigReads } from '/overlay/config-reads.js';
import { createMissingLayouts } from '/overlay/missing-layouts.js';
import { analogMarks, createAnalogParts } from '/overlay/analog.js';
import { createLitElements } from '/overlay/lit-elements.js';
import { createTaps } from '/overlay/taps.js';
import { isSettingsWindow } from '/overlay/preview-origin.js';

// What the overlay falls back to when the chosen font is not installed: the default font on Windows, then the system's
// own font (San Francisco on a Mac), so the keys look right on any computer that shows the overlay (OBS may run on
// another PC than the app). Must match the Mac fonts note in ui/settings/system-fonts.js.
const FONT_FALLBACKS = '"Segoe UI", system-ui, -apple-system, sans-serif';

// What the overlay says to the person looking at it in OBS. The menu path must match the settings window
// (ui/settings/tabs/general-connection.js).
const TEXT = {
  locked: '🔒 This OBS URL is out of date. Copy the new one from Keystroke Overlay (General → Connection).',
};

const params = new URLSearchParams(location.search);
const PREVIEW = params.has('preview') && window.parent !== window;

// Optional secure link: the address carries ?key=... and every data request / the WebSocket must repeat it.
const KEY = params.get('key');
const withKey = (u) => (KEY ? u + (u.includes('?') ? '&' : '?') + 'key=' + encodeURIComponent(KEY) : u);
function showLocked() {
  if (PREVIEW) parent.postMessage({ type: 'locked' }, '*');
  if (document.getElementById('locked')) return;
  const lockedNotice = document.createElement('div');
  lockedNotice.id = 'locked';
  lockedNotice.style.cssText =
    'position:fixed;left:8px;top:8px;max-width:420px;padding:8px 12px;border-radius:8px;' +
    'background:rgba(0,0,0,.78);color:#fff;font:14px/1.4 "Segoe UI",system-ui,sans-serif';
  lockedNotice.textContent = TEXT.locked;
  document.body.append(lockedNotice);
}
const getJson = async (url) => {
  const response = await fetch(withKey(url));
  if (response.status === 401) {
    showLocked();
    throw new Error('locked');
  }
  return response.json();
};
if (PREVIEW) document.body.classList.add('preview');
addEventListener('contextmenu', (e) => e.preventDefault());
addEventListener('selectstart', (e) => e.preventDefault());

const stage = document.getElementById('stage');
const root = document.documentElement;
let settings = null,
  layouts = [],
  fontFiles = [],
  structKey = '';
// The OBS scene on air, known only inside OBS (obs-source.js), and what its rule says: the layout to draw and whether
// to hide the keys. Never stored or sent.
let currentScene = null,
  drawnLayoutId = '',
  sceneHidden = false;
const keyEls = createLitElements(); // code -> the elements that light for it (lit-elements.js)
const analogParts = createAnalogParts(); // sticks and triggers of a drawn controller (analog.js)
const held = new Set(); // codes currently down (kept across rebuilds)
// A key that goes down and up in the same moment (a wheel notch, PrintScreen) still shows for MIN_TAP_MS (taps.js).
const taps = createTaps((code, down) => keyEls.light(code, down));
const configReads = createConfigReads(); // so an older answer never undoes newer settings (config-reads.js)

// ------------------------------------------------------------ module loading
async function loadModules() {
  const modulesJson = await getJson('/api/modules');
  // Themes are only listed in the settings window's Style tab, so OBS (which never asks for them) skips loading them.
  const urls = PREVIEW ? [...modulesJson.animations, ...modulesJson.themes] : modulesJson.animations;
  await Promise.all(
    urls.map((u) => import(u.startsWith('/user/') ? withKey(u) : u).catch((e) => console.warn('module failed', u, e))),
  );
}

// ------------------------------------------------------------ rendering
function fontFaceCss(files) {
  return files
    .map((fileName) => {
      const fam = fileName.replace(/\.[^.]+$/, '');
      const fmt = { ttf: 'truetype', otf: 'opentype', woff: 'woff', woff2: 'woff2' }[
        fileName.split('.').pop().toLowerCase()
      ];
      const url = withKey('/fonts/' + encodeURIComponent(fileName));
      return `@font-face{font-family:"${fam}";src:url("${url}")${fmt ? ` format("${fmt}")` : ''};font-display:block}`;
    })
    .join('\n');
}

function applyVars(nextSettings) {
  const st = nextSettings.style,
    an = nextSettings.animation;
  const set = (k, v) => root.style.setProperty(k, v);
  set('--fill', st.keyFill);
  set('--fill-on', st.keyFillPressed);
  set('--bc', st.borderColor);
  set('--bc-on', st.borderColorPressed);
  set('--bw', st.borderWidth + 'px');
  set('--radius', st.radius + 'px');
  set('--font', `"${st.fontFamily}", ${FONT_FALLBACKS}`);
  set('--fs', st.fontSize + 'px');
  set('--fw', st.fontWeight);
  set('--tc', st.textColor);
  set('--tc-on', st.textColorPressed);
  set('--glow-color', st.glowColor);
  set('--glow-size', st.glowSize + 'px');
  set('--opacity', st.opacity);
  for (const [name, value] of Object.entries(animationVars(an, st))) set(name, value);
}

/**
 * What an animation file asks for, as the CSS variables overlay.css animates with. The settings window's animation
 * cards use the same variables (sent with the registry), so each card shows the file's own animation.
 */
function animationVars(an, st) {
  const anim = animations.get(an.type) || animations.get('none');
  const spec = anim?.apply({ ms: an.speed, intensity: an.intensity, style: st }) ?? {};
  const user = an.easing !== 'default' ? easings.get(an.easing)?.css : null;
  const pressSpec = spec.press ?? {};
  const releaseSpec = spec.release ?? {};
  return {
    '--t-idle': spec.idle ?? 'none',
    '--t-down': spec.down ?? 'none',
    '--glow-down': spec.glow ?? 0,
    '--ms-down': (pressSpec.ms ?? an.speed * 0.6) + 'ms',
    '--ease-down': user ?? pressSpec.ease ?? 'ease-out',
    '--ms-up': (releaseSpec.ms ?? an.speed) + 'ms',
    '--ease-up': user ?? releaseSpec.ease ?? 'ease-out',
  };
}

// How the animation cards in the settings window demo each animation: the default speed and strength, so the cards
// compare like for like (the live preview shows the user's own speed). Default values: settings.rs.
const DEMO_ANIMATION = { speed: 120, intensity: 1, easing: 'default' };

// Each layout keeps its own disabled keys, custom labels, and moved and resized keys
// (settings.layout.profiles[layoutId]). Positions and sizes belong to a layout style: "shape" (the layout file's own
// shape) or "grid" (every key one key wide in even columns).
function profileOf(nextSettings, layout) {
  const savedProfile = nextSettings.layout.profiles?.[layout?.id] ?? {};
  const layoutStyle = savedProfile.layoutStyle === 'grid' ? 'grid' : 'shape';
  const edits = savedProfile.styles?.[layoutStyle] ?? {};
  return {
    disabledKeys: savedProfile.disabledKeys ?? [],
    labels: savedProfile.labels ?? {},
    layoutStyle,
    positions: edits.positions ?? {},
    sizes: edits.sizes ?? {},
    rotations: edits.rotations ?? {},
    hiddenInputs: [...hiddenInputsOf(savedProfile, nextSettings.inputs)], // a list, not a Set, so structureKey sees a change
    // a drawn device's chosen drawing and its extra buttons' keys (src-tauri/src/device_keys.rs)
    deviceDrawings: savedProfile.deviceDrawings ?? {},
    deviceKeys: savedProfile.deviceKeys ?? {},
    addedDevices: savedProfile.addedDevices ?? {}, // devices added in the Keys tab (added-devices.js)
  };
}

// The widest a resized key may be, in key widths. Keep in step with MAX_KEY_WIDTH in settings.rs and profiles.js.
const MAX_KEY_WIDTH = 100;

/** A key as it is drawn: the layout style's place and width, unless the user moved or resized it. */
function placedKey(layoutKey, layout, prof) {
  const inGrid = prof.layoutStyle === 'grid' && !layoutKey.device; // a drawn device keeps its own place and size
  const base = (inGrid && layout.grid?.[layoutKey.code]) || layoutKey;
  const moved = prof.positions[layoutKey.code];
  const baseWidth = inGrid ? 1 : (layoutKey.w ?? 1);
  const resized = prof.sizes[layoutKey.code]?.w;
  const width = resized === undefined ? baseWidth : Math.min(MAX_KEY_WIDTH, Math.max(Math.min(1, baseWidth), resized));
  const baseHeight = layoutKey.h ?? 1;
  const resizedHeight = prof.sizes[layoutKey.code]?.h;
  const height =
    resizedHeight === undefined
      ? baseHeight
      : Math.min(MAX_KEY_WIDTH, Math.max(Math.min(1, baseHeight), resizedHeight));
  const r = angleOf(layoutKey.code, layoutKey.r, prof.layoutStyle, prof.rotations);
  return { ...layoutKey, x: moved?.x ?? base.x, y: moved?.y ?? base.y, w: width, h: height, r };
}

/** The area the keys cover, turned keys included (turn.js): its top-left corner and size, in pixels. */
function overlayBounds(keys, pitch, gap) {
  // With none turned, these are the keys' own rectangles.
  const boxes = keys.map((k) => turnedBox(k.x * pitch, k.y * pitch, k.w * pitch - gap, k.h * pitch - gap, k.r));
  const minLeft = Math.min(...boxes.map((b) => b.left)),
    minTop = Math.min(...boxes.map((b) => b.top));
  const width = Math.max(...boxes.map((b) => b.right)) - minLeft,
    height = Math.max(...boxes.map((b) => b.bottom)) - minTop;
  return { minLeft, minTop, width, height };
}

/** One key's element: its glow and two faces (idle and pressed), placed inside the bounds. */
function keyElement(layoutKey, label, style, bounds) {
  const { keySize, gap, fontSize } = style,
    pitch = keySize + gap;
  const keyWidth = (layoutKey.w ?? 1) * pitch - gap,
    keyHeight = (layoutKey.h ?? 1) * pitch - gap;
  const el = document.createElement('div');
  el.className = 'key';
  el.dataset.code = layoutKey.code;
  el.style.cssText = `left:${layoutKey.x * pitch - bounds.minLeft}px;top:${layoutKey.y * pitch - bounds.minTop}px;width:${keyWidth}px;height:${keyHeight}px`;
  if (layoutKey.r) el.style.setProperty('--r', `${layoutKey.r}deg`); // overlay.css turns the face and glow
  if (layoutKey.device) {
    el.classList.add('device'); // a drawn mouse or controller: devices.js fills it with its picture
    return el;
  }
  // Shrink long labels to fit narrow keys.
  const fit = Math.min(1, (keyWidth - 10) / Math.max(1, [...label].length * fontSize * 0.62));
  const mk = (cls) => {
    const face = document.createElement('div');
    face.className = 'face ' + cls;
    const sp = document.createElement('span');
    sp.textContent = label;
    if (fit < 1) sp.style.setProperty('--f', fit.toFixed(3));
    face.appendChild(sp);
    return face;
  };
  const glow = document.createElement('div');
  glow.className = 'glow';
  el.append(glow, mk('idle'), mk('on'));
  return el;
}

/** A file's text from this app's server (with the secure link's key), or null when it isn't there. */
const getText = async (url) => {
  const response = await fetch(withKey(url));
  return response.ok ? response.text() : null;
};

/** A drawn device's parts light up like keys, together with a key of the layout that has the same code. */
function lightableParts(parts) {
  for (const [code, part] of parts) {
    keyEls.add(code, part);
    if (held.has(code)) part.classList.add('down');
    for (const [kind, name] of analogMarks(part)) analogParts.add(kind, name, part);
  }
}

function build(nextSettings, layout) {
  stage.textContent = '';
  keyEls.clear();
  analogParts.clear();
  if (!layout) return;
  const prof = profileOf(nextSettings, layout);
  const off = new Set(prof.disabledKeys);
  // a key is drawn unless it is hidden by itself or its whole input is hidden or off (input-kinds.js)
  const hiddenInputs = new Set(prof.hiddenInputs);
  const drawn = (layoutKey) => !off.has(layoutKey.code) && !hiddenInputs.has(inputKind(layoutKey.code));
  // A key the user moved is drawn at its saved position; every other key stays where the layout file puts it. The
  // overlay's size below comes from the keys actually drawn (their positions and widths), so a compact layout is a
  // compact overlay in OBS.
  const keys = keysWithDevices(layout.keys, prof.addedDevices)
    .filter(drawn)
    .map((layoutKey) => placedKey(layoutKey, layout, prof));
  if (!keys.length) {
    reportSize(0, 0);
    return;
  }
  const { keySize, gap } = nextSettings.style;
  const bounds = overlayBounds(keys, keySize + gap, gap);
  const frag = document.createDocumentFragment();
  const devices = [];
  for (const layoutKey of keys) {
    const label = prof.labels[layoutKey.code] ?? layoutKey.label ?? '';
    const el = keyElement(layoutKey, label, nextSettings.style, bounds);
    if (held.has(layoutKey.code)) el.classList.add('down');
    frag.appendChild(el);
    keyEls.add(layoutKey.code, el);
    if (layoutKey.device) devices.push([el, layoutKey]);
  }
  stage.appendChild(frag);
  for (const [el, layoutKey] of devices) {
    const shown = { ...layoutKey, device: prof.deviceDrawings[layoutKey.code] ?? layoutKey.device };
    drawDevice(el, shown, getText, prof.deviceKeys, lightableParts);
  }
  stage.style.width = bounds.width + 'px';
  stage.style.height = bounds.height + 'px';
  reportSize(bounds.width, bounds.height);
}

function reportSize(width, height) {
  const sc = settings.style.scale;
  const pad = stagePad(settings.style.glowSize, sc);
  const size = { w: Math.ceil(width * sc + pad * 2), h: Math.ceil(height * sc + pad * 2) };
  window.__size = size;
  placeStage();
  if (PREVIEW) parent.postMessage({ type: 'size', ...size }, '*');
}

/**
 * Scale the keyboard to fit the OBS source's box and center it, so a box that doesn't match the suggested size (or a
 * layout wider than the box) still shows the whole keyboard. In the settings window's preview the frame is already
 * the suggested size, so nothing changes there. Runs only when the keys are rebuilt or the box is resized.
 */
function placeStage() {
  const size = window.__size;
  if (!size) return;
  const box = PREVIEW ? size : { w: innerWidth, h: innerHeight };
  const { fit, x, y } = fitInBox(size, box);
  const pad = stagePad(settings.style.glowSize, settings.style.scale);
  stage.style.left = stage.style.top = '0px';
  stage.style.transform = `translate(${x + pad * fit}px, ${y + pad * fit}px) scale(${settings.style.scale * fit})`;
}
addEventListener('resize', placeStage);

const missingLayouts = createMissingLayouts();
/** A layout we should draw is not in our list: it was created or imported after we loaded. Re-read the list (once per id). */
function reloadIfMissing(id) {
  if (missingLayouts.mustReadAgain(id, layouts)) refresh();
}
function apply(nextSettings) {
  settings = nextSettings;
  reloadIfMissing(nextSettings.layout.id);
  const view = sceneView(nextSettings, currentScene, layouts);
  reloadIfMissing(view.wanted); // a scene rule's layout
  drawnLayoutId = view.layoutId;
  sceneHidden = view.hidden;
  showStage();
  const layout = layouts.find((l) => l.id === drawnLayoutId) ?? layouts[0];
  const key = structureKey(layout, profileOf(nextSettings, layout), nextSettings.style);
  applyVars(nextSettings);
  if (key !== structKey) {
    structKey = key;
    build(nextSettings, layout);
  }
}

// ------------------------------------------------------------ key state
let paused = false; // tray "Pause overlay": show nothing, ignore keys
function setPaused(shouldPause) {
  paused = shouldPause;
  showStage();
  if (shouldPause) releaseAll();
}
// Pause wins over a scene rule; a scene rule only hides the keys (held keys stay known, so nothing sticks).
function showStage() {
  stage.style.visibility = paused || sceneHidden ? 'hidden' : '';
}
function setKey(code, down) {
  if (paused && down) return;
  if (down) {
    held.add(code);
    taps.press(code);
  } else {
    held.delete(code);
    taps.release(code); // a tap shows for MIN_TAP_MS; any other key is released at once
  }
}
/** Everything held right now (the `snap` message): the keys, and the sticks and triggers not at rest. */
function snapshot(list, analog = []) {
  const want = new Set(list);
  for (const code of [...held]) if (!want.has(code)) setKey(code, false);
  for (const code of want) setKey(code, true);
  analogParts.centerAll();
  for (const message of analog) setAnalog(message);
}
function setAnalog(message) {
  if (!paused) analogParts.set(message);
}
function releaseAll() {
  // everything goes dark at once (pause, a lost connection): no tap is kept waiting
  held.clear();
  taps.clear();
  keyEls.darkenAll();
  analogParts.centerAll();
}

// ------------------------------------------------------------ data + socket
async function loadFonts() {
  fontFiles = await getJson('/api/fonts');
  document.getElementById('fonts').textContent = fontFaceCss(fontFiles);
  // Ensure custom fonts are ready before measuring/painting.
  await Promise.all(fontFiles.map((f) => document.fonts.load(`16px "${f.replace(/\.[^.]+$/, '')}"`).catch(() => {})));
}
/** Read the settings, layouts and fonts again, and redraw. */
async function refresh() {
  const read = configReads.start();
  const [cfg, ly] = await Promise.all([getJson('/api/config'), getJson('/api/layouts')]);
  if (!read.isLatest()) return;
  layouts = ly;
  await loadFonts();
  if (!read.isLatest()) return;
  if (read.settingsAreNewest()) {
    apply(cfg.settings);
    setPaused(!!cfg.paused);
  } else apply(settings); // newer ones came meanwhile: keep them, and draw them with the new layouts
}

let ws,
  retry = 0;
function connect() {
  // The settings window's preview says so, so the app's "Live in OBS" status counts only OBS (server.rs is_preview).
  const address = PREVIEW ? `ws://${location.host}/ws?preview=1` : `ws://${location.host}/ws`;
  ws = new WebSocket(withKey(address));
  ws.onopen = () => {
    if (retry > 0) refresh(); // a layout or font changed while disconnected was never announced to this page
    retry = 0;
  };
  ws.onmessage = (socketEvent) => {
    const message = JSON.parse(socketEvent.data);
    if (message.t === 'd') setKey(message.k, true);
    else if (message.t === 'u') setKey(message.k, false);
    else if (message.t === 'snap') snapshot(message.down, message.analog);
    else if (message.t === 'a') setAnalog(message);
    // settings arrive inline: no HTTP round trips
    else if (message.t === 'cfg') {
      if (message.s) {
        configReads.sent();
        apply(message.s);
        setPaused(!!message.paused);
      } else refresh();
    }
    // fonts/layouts changed: re-fetch those
    else if (message.t === 'assets') refresh();
  };
  ws.onclose = () => {
    releaseAll(); // never leave keys stuck if the app goes away
    setTimeout(connect, Math.min(5000, 500 * ++retry)); // only runs while disconnected
  };
}

// ------------------------------------------------------------ settings-window preview bridge
if (PREVIEW) {
  addEventListener('message', async (messageEvent) => {
    if (messageEvent.source !== parent || !isSettingsWindow(messageEvent.origin)) return;
    const message = messageEvent.data || {};
    if (message.type === 'cfg') {
      configReads.sent();
      apply(message.settings);
    } else if (message.type === 'refresh') await refresh();
    else if (message.type === 'getRegistry') {
      parent.postMessage(
        {
          type: 'registry',
          animations: byId(animations).map((a) => ({
            id: a.id,
            name: a.name,
            description: a.description ?? '',
            usesIntensity: !!a.usesIntensity,
            demo: animationVars({ ...DEMO_ANIMATION, type: a.id }, settings?.style ?? {}),
          })),
          themes: byId(themes).map((t) => ({ id: t.id, name: t.name, style: t.style, animation: t.animation })),
          easings: [...easings.values()].map((x) => ({ id: x.id, name: x.name })),
          layouts: layouts.map((l) => ({ id: l.id, name: l.name })),
        },
        messageEvent.origin, // only the settings window that asked can read the answer
      );
    }
  });
  // Click keys in the preview to test the look without typing.
  stage.addEventListener('pointerdown', (e) => {
    const target = /** @type {Element} */ (e.target);
    // a drawn device's part (devices.js) is tested on its own; the rest of a device does nothing
    const part = target.closest('g.part');
    if (part) return setKey(part.getAttribute('data-code'), true);
    const keyElement = /** @type {HTMLElement | null} */ (target.closest('.key:not(.device)'));
    if (keyElement) setKey(keyElement.dataset.code, true);
  });
  addEventListener('pointerup', () => releaseAll());
}

await loadModules();
await refresh();
connect();
// The live preview always shows the chosen layout, so only a page OBS loads follows OBS scenes.
if (!PREVIEW) {
  watchObs(window, {
    onScene: (name) => {
      currentScene = name;
      if (settings) apply(settings);
    },
  });
}
if (PREVIEW) parent.postMessage({ type: 'ready' }, '*');
