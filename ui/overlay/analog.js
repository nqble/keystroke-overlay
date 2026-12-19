// Sticks and triggers that move on a drawn controller (docs/design/future-inputs.md §3, the `a` message). A drawing marks
// them with data-stick="PadStickL" or data-trigger="PadLT" (devices.js keeps the mark on the part's group); this register
// sets each part's CSS variables, --stick-x and --stick-y (-1 to 1) or --trigger (0 to 1), and overlay.css turns them
// into a transform. Plain logic with no page code, so tests/ui/analog.test.mjs runs it.

/** The variables a stick and a trigger set, and their value at rest. */
const STICK_X = '--stick-x';
const STICK_Y = '--stick-y';
const TRIGGER = '--trigger';
const AT_REST = '0';

/** An empty register: `add` a part for a control, `set` an `a` message, `centerAll` puts everything back at rest. */
export function createAnalogParts() {
  const sticks = new Map(); // control name -> the parts that move with it
  const triggers = new Map(); // control name -> the parts that fill with it
  const last = new Map(); // control name -> its last message, so a part drawn later starts in place

  const partsOf = (byName, name) => byName.get(name) ?? [];

  const show = (part, message) => {
    if ('v' in message) {
      part.style.setProperty(TRIGGER, String(message.v));
      return;
    }
    part.style.setProperty(STICK_X, String(message.x));
    part.style.setProperty(STICK_Y, String(message.y));
  };

  const add = (kind, name, part) => {
    const byName = kind === 'stick' ? sticks : triggers;
    byName.set(name, [...partsOf(byName, name), part]);
    if (last.has(name)) show(part, last.get(name));
  };

  const set = (message) => {
    last.set(message.k, message);
    const parts = [...partsOf(sticks, message.k), ...partsOf(triggers, message.k)];
    for (const part of parts) show(part, message);
  };

  const centerAll = () => {
    last.clear();
    for (const parts of sticks.values()) {
      for (const part of parts) show(part, { x: AT_REST, y: AT_REST });
    }
    for (const parts of triggers.values()) {
      for (const part of parts) show(part, { v: AT_REST });
    }
  };

  const clear = () => {
    sticks.clear();
    triggers.clear();
  };

  return { add, set, centerAll, clear };
}

/** The analog marks of a drawn part's group: [kind, control name] pairs ('stick' or 'trigger'). */
export function analogMarks(group) {
  const marks = [];
  const stick = group.getAttribute('data-stick');
  const trigger = group.getAttribute('data-trigger');
  if (stick) marks.push(['stick', stick]);
  if (trigger) marks.push(['trigger', trigger]);
  return marks;
}
