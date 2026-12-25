// =====================================================================================================================
//  Turning the mouse input on or off, for the General tab's Mouse card (tabs/general-mouse.js) and Add in the Keys tab
//  (tabs/keys-add.js). The command `set_mouse_input` starts or stops the capture and saves the setting itself, only after
//  the capture started, so a system without a method keeps it off.
// =====================================================================================================================
import { invoke } from './helpers.js';
import { settings } from './state.js';

/** Is the mouse input on, as saved? */
export const mouseOn = () => settings.inputs?.mouse?.enabled === true;

/** Turn the mouse input on or off. Throws the reason when the capture can't start; it then stays off. */
export async function setMouseInput(enabled) {
  await invoke('set_mouse_input', { enabled });
  settings.inputs ??= { mouse: {} };
  settings.inputs.mouse.enabled = enabled; // the command saved it; keep the window's copy the same
}
