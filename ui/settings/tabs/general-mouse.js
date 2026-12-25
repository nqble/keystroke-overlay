// =====================================================================================================================
//  The General tab's Mouse card (docs/proposals/mouse-input.md, Settings window UI): one switch that shows the mouse
//  buttons and wheel (mouse-input.js). When the capture can't start, the switch stays off and shows why. The app never
//  sees where the pointer is, and the note says so.
// =====================================================================================================================
import { Note, Section, Switch } from '../blocks.js';
import { toast } from '../helpers.js';
import { html, useState } from '../html.js';
import { mouseOn, setMouseInput } from '../mouse-input.js';
import { words } from '../words.js';

const WORDS = words('generalMouse');

export function MouseInput() {
  const [on, setOn] = useState(mouseOn());
  const [error, setError] = useState(null);
  const turn = async (want) => {
    try {
      await setMouseInput(want);
      setOn(want);
      setError(null);
    } catch (problem) {
      // the capture could not start: the switch stays off
      setOn(mouseOn());
      setError(String(problem));
      toast(String(problem), true);
    }
  };
  return html`<${Section} title=${WORDS.title} test="general-mouse">
    <${Switch} label=${WORDS.switch} checked=${on} onChange=${turn} test="mouse-switch" />
    ${error ? html`<div class="errnote" data-test="mouse-error">${error}</div>` : null}
    <${Note} text=${WORDS.note} />
  <//>`;
}
