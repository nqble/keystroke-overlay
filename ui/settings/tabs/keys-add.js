// =====================================================================================================================
//  Add in the Keys tab's toolbar: puts a drawn mouse on any layout, built-in ones too, and turns the mouse input on. It
//  is saved with the layout's edits (addedDevices), so Undo, Reset and Export treat it like any other edit. Where it goes
//  and how it joins the layout's keys: added-devices.js. Its Shape and extra buttons: keys-device.js. Deleting it is in
//  profiles.js (removeAddedDevices).
// =====================================================================================================================
import { newDevicePlace } from '../added-devices.js';
import { MenuButton } from '../blocks.js';
import { placedBoxesFor } from '../editor/places.js';
import { toast } from '../helpers.js';
import { html } from '../html.js';
import { mouseOn, setMouseInput } from '../mouse-input.js';
import { changed } from '../preview.js';
import { addDevice, curLayout, showDevice, viewProf } from '../profiles.js';
import { setSelectedKey } from '../state.js';
import { TEXT } from '../text.js';
import { words } from '../words.js';

const WORDS = words('keysToolbar');

/** Turn the mouse input on when it is off, and say so. When it can't start, say why: the mouse is added all the same. */
async function turnMouseOn() {
  if (mouseOn()) return;
  try {
    await setMouseInput(true);
    toast(WORDS.mouseOn);
  } catch (problem) {
    toast(String(problem), true);
  }
}

/** Put the mouse on this layout, right of the keys that show, or show the one it has, and select it. */
async function addMouse(layoutId) {
  await turnMouseOn(); // first: it saves by itself, and must not be overtaken by the save below
  const layout = curLayout();
  if (layout.id !== layoutId) return; // another layout was picked meanwhile
  if (!layout.keys.some((key) => key.code === 'Mouse')) {
    const profile = viewProf();
    const shown = placedBoxesFor(layout, profile).filter((box) => !profile.disabledKeys.includes(box.code));
    addDevice('Mouse', newDevicePlace('Mouse', shown));
  }
  showDevice('Mouse', 'mouse');
  setSelectedKey('Mouse');
  changed(true);
}

/** The Add button and its menu. A mouse that already shows on the layout can't be added again. */
export function AddMenu({ layout, profile }) {
  const hasMouse = layout.keys.some((key) => key.code === 'Mouse');
  const shows = hasMouse && !profile.disabledKeys.includes('Mouse') && !profile.hiddenInputs.includes('mouse');
  const items = [
    { label: TEXT.deviceNames.Mouse, test: 'keys-add-mouse', disabled: shows, run: () => addMouse(layout.id) },
  ];
  return html`<${MenuButton} label=${WORDS.add} text=${WORDS.add} items=${items} test="keys-add-menu" />`;
}
