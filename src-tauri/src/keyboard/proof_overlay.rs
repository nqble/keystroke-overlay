//! A stand-in for the overlay, used only by the Kani proofs of the three key filters (`linux_keys/proofs.rs`,
//! `macos_keys/proofs.rs`, `tracker/proofs.rs`). It is never part of the app: it exists only while Kani runs
//! (`#[cfg(kani)]`). What the proofs are, how they work and how to run them: tests/README.md, "Proofs of the key filters".

use super::KeyEvent;

/// How many different keys each proof uses. Two is enough for one key to get in the way of another.
pub const KEY_COUNT: usize = 2;

/// What the overlay shows for the keys of one proof, following the events a filter sends.
pub struct ShownKeys {
    names: [&'static str; KEY_COUNT],
    down: [bool; KEY_COUNT],
    event_count: usize,
}

impl ShownKeys {
    /// An overlay that shows the keys marked in `down` as down, and the others as up.
    pub const fn new(names: [&'static str; KEY_COUNT], down: [bool; KEY_COUNT]) -> Self {
        Self {
            names,
            down,
            event_count: 0,
        }
    }

    /// Follow one event. Fails the proof when it breaks "presses and releases of a key strictly alternate, starting with
    /// a press": a press of a key already shown as down, or a release of a key that is not.
    pub fn follow(&mut self, event: KeyEvent) {
        let key = if event.code == self.names[0] { 0 } else { 1 };
        assert!(event.code == self.names[key], "an event of a key nobody touched");
        assert!(event.down != self.down[key], "two presses or two releases in a row");
        self.down[key] = event.down;
        self.event_count += 1;
    }

    /// Is this key (its place in `names`) shown as down?
    pub fn is_down(&self, key: usize) -> bool {
        self.down[key]
    }

    /// How many events there were.
    pub fn event_count(&self) -> usize {
        self.event_count
    }
}
