// =====================================================================================================================
//  The General tab's Controller card (docs/proposals/controllers.md, "Settings window"): one switch that shows one game
//  controller's buttons. The command `set_gamepad_input` starts or stops the capture and saves the setting itself, only
//  after the capture started, so a system without a method (any but Windows, Linux and macOS) keeps the switch off and
//  shows why.
//  Built like the Mouse card (general-mouse.js).
// =====================================================================================================================
import { Note, Section, Switch } from '../blocks.js';
import { invoke, toast } from '../helpers.js';
import { html, useState } from '../html.js';
import { settings } from '../state.js';
import { words } from '../words.js';

const WORDS = words('generalGamepad');

/** Is the controller input on, as saved? */
const gamepadOn = () => settings.inputs?.gamepad?.enabled === true;

export function GamepadInput() {
  const [on, setOn] = useState(gamepadOn());
  const [error, setError] = useState(null);
  const turn = async (want) => {
    try {
      await invoke('set_gamepad_input', { enabled: want });
      settings.inputs ??= {};
      settings.inputs.gamepad ??= {};
      settings.inputs.gamepad.enabled = want; // the command saved it; keep the window's copy the same
      setOn(want);
      setError(null);
    } catch (problem) {
      // the capture could not start: the switch stays off
      setOn(gamepadOn());
      setError(String(problem));
      toast(String(problem), true);
    }
  };
  return html`<${Section} title=${WORDS.title} test="general-gamepad">
    <${Switch} label=${WORDS.switch} checked=${on} onChange=${turn} test="gamepad-switch" />
    ${error ? html`<div class="errnote" data-test="gamepad-error">${error}</div>` : null}
    <${Note} text=${WORDS.note} />
  <//>`;
}
