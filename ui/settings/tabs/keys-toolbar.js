// =====================================================================================================================
//  The toolbar above the keyboard in the Keys tab (Preact): undo and redo, Add (keys-add.js), the Snap, Grid and Hidden
//  keys switches, Close gaps and the Reset menu, and a status line. keys.js puts it on the page. Moving, aligning and spacing keys is done in
//  editor/arrange-bar.js (the bar that floats above the selection); the maths is in keys-arrange.js.
// =====================================================================================================================
import { MenuButton } from '../blocks.js';
import { toast } from '../helpers.js';
import { html } from '../html.js';
import { changed } from '../preview.js';
import {
  SNAP,
  editProf,
  editedCodes,
  forgetKeyEdits,
  forgetStyleEdits,
  gridShown,
  isCustom,
  removeAddedDevices,
  restoreProfile,
  showHiddenKeys,
  setKeyPos,
  snapStep,
  tidyProf,
  viewProf,
} from '../profiles.js';
import { confirmDialog } from '../dialogs.js';
import { selectedKeys, setSelectedKey, setSelectedKeys, settings } from '../state.js';
import { TEXT } from '../text.js';
import { words } from '../words.js';
import { AddMenu } from './keys-add.js';
import { clampMove, movedPositions } from './keys-arrange.js';
import { canRedo, canUndo, redo, undo } from './keys-history.js';
import { boardFor, placedBoxesFor, selectedBoxes } from '../editor/places.js';
import { closeGapsPositions } from './keys-board.js';

const WORDS = words('keysToolbar');

/** Save new positions ({ code: { x, y } }) for keys of this layout, then redraw. */
function applyPositions(layout, positions) {
  for (const key of layout.keys) {
    const position = positions[key.code];
    if (position) setKeyPos(key, position.x, position.y);
  }
  changed(true);
}

/** Move every selected key by (dx, dy) key units, keeping the group's shape and staying on the board. */
export function nudgeSelection(layout, dx, dy) {
  const boxes = selectedBoxes(layout);
  if (!boxes.length) return;
  // the board in saved places: its edges minus where the layout's own origin sits on it
  const frame = boardFor(layout, viewProf());
  const area = {
    minX: -frame.originX,
    minY: -frame.originY,
    maxX: frame.w - frame.originX,
    maxY: frame.h - frame.originY,
  };
  const allowed = clampMove(boxes, dx, dy, area);
  applyPositions(layout, movedPositions(boxes, allowed.dx, allowed.dy));
}

/** Save one of the Keys tab's remembered choices (settings.layout.editor) and redraw. */
function setEditorChoice(name, value) {
  settings.layout.editor = { ...settings.layout.editor, [name]: value };
  changed(true);
}

/** A switch in the toolbar: a button that stays pressed while it is on (aria-pressed tells screen readers). */
function Toggle({ label, on, tip, test, onClick }) {
  return html`<button
    type="button"
    class=${on ? 'toggle on' : 'toggle'}
    title=${tip}
    aria-pressed=${on ? 'true' : 'false'}
    data-test=${test}
    onClick=${onClick}
  >
    ${label}
  </button>`;
}

/** "Close gaps": in each row, slide the shown keys left into hidden keys' spots. Only keys that move are saved as moved. */
function closeGaps(layout) {
  const profile = viewProf();
  const hiddenCodes = new Set(profile.disabledKeys);
  const boxes = placedBoxesFor(layout, profile);
  const shown = boxes.filter((box) => !hiddenCodes.has(box.code));
  const devices = new Set(layout.keys.filter((key) => key.device).map((key) => key.code));
  const hidden = boxes.filter((box) => hiddenCodes.has(box.code) && !devices.has(box.code));
  const closed = closeGapsPositions(shown, hidden, devices);
  const positions = {};
  for (const box of shown) {
    const place = closed[box.code];
    if (place.x !== box.x) positions[box.code] = place;
  }
  if (!Object.keys(positions).length) {
    toast(TEXT.noGapsToClose);
    return;
  }
  applyPositions(layout, positions);
  toast(TEXT.gapsClosed);
}

/** The Reset menu's items: put selected keys, all keys, hidden keys or labels back, or reset the whole layout. */
// What each Reset menu item does; every one can be undone.
function putSelectedBack(codes) {
  forgetKeyEdits(codes);
  changed(true);
}
function putAllBack() {
  forgetStyleEdits();
  changed(true);
}
function showAllHidden() {
  editProf().disabledKeys = [];
  tidyProf();
  changed(true);
}
function resetAllLabels() {
  editProf().labels = {};
  tidyProf();
  changed(true);
}
function resetLayoutCompletely(layout) {
  confirmDialog({
    title: WORDS.resetTitle,
    body: TEXT.resetLayoutBody,
    confirmLabel: WORDS.resetConfirm,
    test: 'dialog-reset-layout-confirm',
    onConfirm: () => {
      delete settings.layout.profiles[layout.id];
      setSelectedKey(null);
      changed(true);
      toast(WORDS.layoutReset(layout.name));
      return true;
    },
  });
}

function resetMenuItems(layout, profile) {
  const selectedCodes = [...selectedKeys];
  const edited = editedCodes(profile);
  return [
    {
      label: WORDS.putSelectedBack,
      test: 'keys-put-selected-back',
      disabled: !selectedCodes.some((code) => edited.has(code)),
      run: () => putSelectedBack(selectedCodes),
    },
    {
      label: WORDS.putAllBack,
      test: 'keys-reset-positions',
      disabled: !Object.keys(profile.positions).length && !Object.keys(profile.sizes).length,
      run: putAllBack,
    },
    {
      label: WORDS.showAllHidden,
      test: 'keys-enable-all',
      disabled: !profile.disabledKeys.length,
      run: showAllHidden,
    },
    {
      label: WORDS.resetAllLabels,
      test: 'keys-reset-labels',
      disabled: !Object.keys(profile.labels).length,
      run: resetAllLabels,
    },
    { separator: true },
    {
      label: WORDS.resetCompletely,
      test: 'keys-revert',
      danger: true,
      disabled: !isCustom(layout.id),
      run: () => resetLayoutCompletely(layout),
    },
  ];
}

/** A small named group of controls in the toolbar (screen readers announce its name). */
function ToolGroup({ label, children }) {
  return html`<div class="toolgroup" role="group" aria-label=${label} data-test="key-tool-group">${children}</div>`;
}

/** The Hidden keys switch: show or hide the dimmed keys that are hidden in the overlay (hidden ones are dropped from the selection). */
function toggleHiddenKeys(profile, on) {
  if (on) {
    const hidden = new Set(profile.disabledKeys);
    setSelectedKeys([...selectedKeys].filter((code) => !hidden.has(code)));
  }
  setEditorChoice('showHidden', !on);
}

/** Undo the last change to this layout's keys (same as the Undo button). */
export const undoLastChange = (layout) => stepHistory(layout, undo);

/** Redo the change that was just undone (same as the Redo button). */
export const redoLastChange = (layout) => stepHistory(layout, redo);

/**
 * Hide every selected key in the overlay (they stay clickable here, so they can be shown again). A device added with Add
 * is taken off the layout instead, as it isn't one of the layout's own keys.
 */
export function hideSelection() {
  const removed = removeAddedDevices([...selectedKeys]);
  setSelectedKeys([...selectedKeys].filter((code) => !removed.includes(code)));
  const edits = editProf();
  const hidden = new Set(edits.disabledKeys);
  for (const code of selectedKeys) hidden.add(code);
  edits.disabledKeys = [...hidden];
  tidyProf();
  changed(true);
}

/** Put back the edits from one step earlier (undo) or later (redo), then redraw. */
function stepHistory(layout, step) {
  const snapshot = step();
  if (snapshot === null) return;
  restoreProfile(layout.id, snapshot);
  changed(true);
}

/** Undo and Redo. Their tips say why one is grayed out. */
function HistoryButtons({ layout }) {
  return html`<button
      type="button"
      data-test="key-undo"
      disabled=${!canUndo()}
      title=${canUndo() ? WORDS.undo : WORDS.nothingToUndo}
      onClick=${() => undoLastChange(layout)}
    >
      ${WORDS.undo}
    </button>
    <button
      type="button"
      data-test="key-redo"
      disabled=${!canRedo()}
      title=${canRedo() ? WORDS.redo : WORDS.nothingToRedo}
      onClick=${() => redoLastChange(layout)}
    >
      ${WORDS.redo}
    </button>`;
}

/** The line at the far right of the toolbar: how many keys are moved or hidden, and how many overlap. */
function StatusLine({ profile, overlapCount }) {
  const moved = editedCodes(profile).size;
  const overlap = overlapCount > 0 ? html` · <span class="danger-text">${WORDS.overlap(overlapCount)}</span>` : null;
  // aria-live: read out after a change
  return html`<p class="keystatus" data-test="key-status" aria-live="polite">
    ${WORDS.status(moved, profile.disabledKeys.length)}${overlap}
  </p>`;
}

/** The View group: the Snap, Grid and Hidden keys switches. */
function ViewToggles({ profile }) {
  const snapOn = snapStep() > 0;
  const gridOn = gridShown();
  const hiddenOn = showHiddenKeys();
  return html`<${ToolGroup} label=${WORDS.view}>
    <${Toggle}
      label=${WORDS.snap}
      on=${snapOn}
      tip=${TEXT.snapHelp}
      test="key-snap"
      onClick=${() => setEditorChoice('snap', snapOn ? 0 : SNAP)}
    />
    <${Toggle}
      label=${WORDS.grid}
      on=${gridOn}
      tip=${TEXT.gridHelp}
      test="key-grid"
      onClick=${() => setEditorChoice('grid', !gridOn)}
    />
    <${Toggle}
      label=${WORDS.hiddenKeys}
      on=${hiddenOn}
      tip=${TEXT.showHiddenHelp}
      test="key-show-hidden"
      onClick=${() => toggleHiddenKeys(profile, hiddenOn)}
    />
  <//>`;
}

/** The toolbar above the keyboard: undo and redo, Add, the Snap, Grid and Hidden keys switches, tidying, and the status line. */
export function KeysToolbar({ layout, profile, overlapCount }) {
  return html`<div class="keytools" data-test="key-toolbar">
    <${ToolGroup} label=${WORDS.history}><${HistoryButtons} layout=${layout} /><//>
    <${ToolGroup} label=${WORDS.add}><${AddMenu} layout=${layout} profile=${profile} /><//>
    <${ViewToggles} profile=${profile} />
    <${ToolGroup} label=${WORDS.tidy}>
      <button type="button" data-test="keys-tidy" title=${TEXT.closeGapsHelp} onClick=${() => closeGaps(layout)}>
        ${WORDS.closeGaps}
      </button>
      <${MenuButton}
        label=${WORDS.reset}
        text=${WORDS.reset}
        items=${resetMenuItems(layout, profile)}
        test="keys-reset-menu"
      />
    <//>
    <${StatusLine} profile=${profile} overlapCount=${overlapCount} />
  </div>`;
}
