// Which settings are the newest. They reach the overlay in two ways: sent to it (a `cfg` message), or read by it
// (overlay.js refresh(), which also reads the layouts and fonts and so takes a moment). A setting changed during that
// moment is sent at once, and the older answer must not undo it. No imports, so the tests can load it on its own.

/** Keeps count of the settings sent and the reads started. */
export function createConfigReads() {
  let settingsSent = 0;
  let lastRead = 0;
  return {
    /** Call when settings were sent to the overlay. */
    sent() {
      settingsSent += 1;
    },
    /** Call before a read, then ask the returned read about its answer. */
    start() {
      lastRead += 1;
      const thisRead = lastRead;
      const sentBefore = settingsSent;
      return {
        /** False when another read started later: that one brings newer layouts. */
        isLatest: () => thisRead === lastRead,
        /** False when settings were sent during the read: those are newer than the ones it brings. */
        settingsAreNewest: () => sentBefore === settingsSent,
      };
    },
  };
}
