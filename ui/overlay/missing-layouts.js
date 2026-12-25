// A layout the overlay should draw but doesn't know was made after it read its list, so overlay.js reads the list again:
// once for each id, because an id whose file is gone would otherwise be asked for without end. Two can be missing at
// once (the chosen layout and an OBS scene rule's), so every id asked for is remembered, not only the last one.
// No imports, so the tests can load it on its own.

export function createMissingLayouts() {
  const askedFor = new Set();
  return {
    /** True when the layout list must be read again because layout `id` isn't in it (only the first time for an id). */
    mustReadAgain(id, layouts) {
      if (!id || askedFor.has(id) || layouts.some((layout) => layout.id === id)) return false;
      askedFor.add(id);
      return true;
    },
  };
}
