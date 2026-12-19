// The overlay's sticks and triggers (ui/overlay/analog.js): an `a` message moves the parts marked with its control, a
// part drawn later starts where the control is, and centerAll puts everything back at rest.
// Run with: node --test tests/ui/analog.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { analogMarks, createAnalogParts } from '../../ui/overlay/analog.js';

/** A stand-in for a part: its CSS variables, and the marks a drawing gave it. */
function fakePart(marks = {}) {
  const variables = new Map();
  return {
    variables,
    style: { setProperty: (name, value) => variables.set(name, value) },
    getAttribute: (name) => marks[name] ?? null,
  };
}

test('a stick message moves the stick, a trigger message fills the trigger', () => {
  const parts = createAnalogParts();
  const stick = fakePart();
  const trigger = fakePart();
  parts.add('stick', 'PadStickL', stick);
  parts.add('trigger', 'PadRT', trigger);
  parts.set({ t: 'a', k: 'PadStickL', x: 0.42, y: -1 });
  parts.set({ t: 'a', k: 'PadRT', v: 0.8 });
  assert.equal(stick.variables.get('--stick-x'), '0.42');
  assert.equal(stick.variables.get('--stick-y'), '-1');
  assert.equal(trigger.variables.get('--trigger'), '0.8');
});

test('a part drawn after the message starts in place, and centerAll puts everything at rest', () => {
  const parts = createAnalogParts();
  parts.set({ t: 'a', k: 'PadStickR', x: 1, y: 0 });
  const stick = fakePart();
  parts.add('stick', 'PadStickR', stick);
  assert.equal(stick.variables.get('--stick-x'), '1');
  parts.centerAll();
  assert.equal(stick.variables.get('--stick-x'), '0');
  const later = fakePart();
  parts.add('stick', 'PadStickR', later);
  assert.equal(later.variables.size, 0, 'nothing remembered after centering');
});

test('a message for a control with no part changes nothing', () => {
  const parts = createAnalogParts();
  const stick = fakePart();
  parts.add('stick', 'PadStickL', stick);
  parts.set({ t: 'a', k: 'PadLT', v: 1 });
  assert.equal(stick.variables.size, 0);
});

test("a part's marks name its stick or trigger", () => {
  assert.deepEqual(analogMarks(fakePart({ 'data-stick': 'PadStickL' })), [['stick', 'PadStickL']]);
  assert.deepEqual(analogMarks(fakePart({ 'data-trigger': 'PadLT' })), [['trigger', 'PadLT']]);
  assert.deepEqual(analogMarks(fakePart()), []);
});
