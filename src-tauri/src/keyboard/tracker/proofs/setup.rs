//! What the proofs of the Windows key tracker (../proofs.rs) share: the keys, the overlay that receives the events, the
//! states to start from and the rules to check afterwards.

use super::super::super::proof_overlay::{ShownKeys, KEY_COUNT};
use super::super::*;
use std::mem::{forget, transmute_copy, ManuallyDrop};
use std::sync::mpsc::{channel, SendError};

/// A key as Windows reports it.
#[derive(Clone, Copy)]
pub(super) struct RawKey {
    pub(super) virtual_key: u32,
    pub(super) scancode: u32,
    pub(super) extended: bool,
    pub(super) name: &'static str,
}
/// The key each event is about. It makes no difference which of the two keys that is: every state of both is tried.
pub(super) const ESCAPE: RawKey = RawKey {
    virtual_key: 0x1B,
    scancode: 0x01,
    extended: false,
    name: "Escape",
};
/// The other key.
pub(super) const DIGIT_1: RawKey = RawKey {
    virtual_key: 0x31,
    scancode: 0x02,
    extended: false,
    name: "Digit1",
};
/// The one key the tracker treats differently: a release without a press shows as a tap.
pub(super) const PRINT_SCREEN: RawKey = RawKey {
    virtual_key: 0x2C,
    scancode: 0x37,
    extended: true,
    name: "PrintScreen",
};

/// Escape and Digit1 are in the first slots, so the proofs need a table of only three, which is much quicker than one of
/// all of them. (`every_named_key_has_a_slot` is about the real size.)
pub(super) const SLOTS: [usize; KEY_COUNT] = [1, 2];
const TABLE_SIZE: usize = 3;

/// Two keyboards, numbered 0 and 1: enough for one to hold a key while the other lets go of it.
const DEVICE_COUNT: usize = 2;
/// Which keyboards hold a key.
pub(super) type Holders = [bool; DEVICE_COUNT];
pub(super) const NOBODY: Holders = [false, false];

/// Every way a key can be held: the keyboards holding it, in the order of the tracker's list. (Never one twice: the
/// proofs show that it never comes to that.)
pub(super) const HOLDER_LISTS: [&[DeviceId]; 5] = [&[], &[0], &[1], &[0, 1], &[1, 0]];

/// The overlay the tracker sends to. Static, because the stand-in for `Sender::send` has no other way to reach it.
static mut OVERLAY: ShownKeys = ShownKeys::new(["", ""], [false, false]);

/// Takes the place of `Sender::send`, whose lock-free queue is far too much for Kani: the overlay gets the event right
/// away. (The real queue is Rust's own, and keeps the order.)
pub(super) fn send_to_overlay<T>(_tx: &Sender<T>, event: T) -> Result<(), SendError<T>> {
    // SAFETY: the tracker only sends `KeyEvent`s, so T is KeyEvent. Proofs have one thread, so nothing else uses OVERLAY.
    unsafe {
        let event: KeyEvent = transmute_copy(&event);
        (*&raw mut OVERLAY).follow(event);
    }
    Ok(())
}

pub(super) fn overlay() -> &'static ShownKeys {
    // SAFETY: as above. The proofs only look at it when the tracker is done sending.
    unsafe { &*&raw const OVERLAY }
}

/// The other key, before something happens: up, or down and in the tracker's list before or after the first key.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Other {
    Up,
    HeldFirst,
    HeldLast,
}
/// Every state of the other key, each with what Windows answers when the tracker asks whether it is really down.
pub(super) const OTHERS: [(Other, bool); 5] = [
    (Other::Up, true),
    (Other::HeldFirst, true),
    (Other::HeldFirst, false),
    (Other::HeldLast, true),
    (Other::HeldLast, false),
];

/// The tracker before the thing that happens, with a note of who holds what to compare with afterwards.
pub(super) struct Before {
    pub(super) tracker: KeyTracker,
    pub(super) holders: [Holders; KEY_COUNT],
}

impl Before {
    /// `key` and Digit1 are in these slots, Digit1 first in the tracker's list if `other_is_first`. When the tracker asks
    /// Windows whether a key is down, the answers are `really_down`.
    pub(super) fn new(
        key: RawKey,
        slots: [HeldSlot; KEY_COUNT],
        other_is_first: bool,
        really_down: [bool; KEY_COUNT],
    ) -> Self {
        let [(key_slot, key_holders), (other_slot, other_holders)] = slots;
        let is_held = [key_slot.is_some(), other_slot.is_some()];
        let mut held = if other_is_first || !is_held[0] {
            Vec::from([SLOTS[1], SLOTS[0]])
        } else {
            Vec::from(SLOTS)
        };
        held.truncate(is_held[0] as usize + is_held[1] as usize);
        // SAFETY: proofs have one thread, so nothing else uses OVERLAY.
        unsafe { OVERLAY = ShownKeys::new([key.name, DIGIT_1.name], is_held) };
        let answer = move |virtual_key| really_down[(virtual_key == DIGIT_1.virtual_key) as usize];
        Self {
            tracker: KeyTracker {
                down: Vec::from([None, key_slot, other_slot]),
                held,
                key_is_down: Some(Box::new(answer)),
            },
            holders: [key_holders, other_holders],
        }
    }
}

/// A slot of the table, and who holds the key in it.
type HeldSlot = (Option<Held>, Holders);

/// The slot of a key held by these keyboards.
pub(super) fn slot_of_key(key: RawKey, holder_list: &[DeviceId]) -> HeldSlot {
    let (devices, holders) = match *holder_list {
        [] => return (None, NOBODY),
        [only] => (Vec::from([only]), [only == 0, only == 1]),
        [first, second, ..] => (Vec::from([first, second]), [true, true]),
    };
    (Some(held_by(key, devices)), holders)
}

/// The slot of the other key. Held by either keyboard or both, in any order: that is left to Kani, because what happens
/// to the first key does not depend on it.
pub(super) fn slot_of_other(other: Other) -> HeldSlot {
    if other == Other::Up {
        return (None, NOBODY);
    }
    let first: DeviceId = kani::any::<bool>() as DeviceId;
    let both: bool = kani::any();
    let mut devices = Vec::from([first, 1 - first]);
    devices.truncate(1 + both as usize);
    (
        Some(held_by(DIGIT_1, devices)),
        [both || first == 0, both || first == 1],
    )
}

fn held_by(key: RawKey, devices: Vec<DeviceId>) -> Held {
    Held {
        virtual_key: key.virtual_key,
        name: key.name,
        devices,
    }
}

/// A sender for the tracker. Nothing arrives at the other end (`send_to_overlay`), and it is never cleaned up, which
/// would only cost Kani time.
pub(super) fn sender() -> ManuallyDrop<Sender<KeyEvent>> {
    let (tx, rx) = channel();
    forget(rx);
    ManuallyDrop::new(tx)
}

/// The rules, checked after something happened. `should_hold` says who should hold each key now.
///
/// 1. The table (`down`) and the list of held slots (`held`) agree: whichever slot you look at, it is in the list exactly
///    once if a key is down there, and not at all if none is. So a key is never held twice, and the stuck-key check,
///    which only walks the list, misses no key.
/// 2. The table holds exactly the keys it should, each held by exactly the keyboards it should be, each counted once.
/// 3. The overlay shows a key as down exactly while at least one keyboard holds it. Together with `ShownKeys::follow`
///    (presses and releases alternate) this means only the first keyboard to press a key makes a press, and only the
///    last one to let go makes a release.
pub(super) fn check_rules(tracker: KeyTracker, keys: [RawKey; KEY_COUNT], should_hold: [Holders; KEY_COUNT]) {
    for slot in 0..TABLE_SIZE {
        let times_in_list = tracker.held.iter().filter(|&&held| held == slot).count();
        let is_down = tracker.down[slot].is_some();
        assert!(times_in_list <= 1, "rule 1: a slot is in the list twice");
        assert!(
            (times_in_list == 1) == is_down,
            "rule 1: the table and the list disagree"
        );
    }
    assert!(tracker.down[0].is_none(), "rule 2: something else is held");
    for key in 0..KEY_COUNT {
        let is_held = should_hold[key] != NOBODY;
        check_slot(&tracker.down[SLOTS[key]], keys[key], should_hold[key]);
        assert!(
            overlay().is_down(key) == is_held,
            "rule 3: the overlay shows something else"
        );
    }
    forget(tracker);
}

/// Rule 2 for one slot.
fn check_slot(slot: &Option<Held>, key: RawKey, should_hold: Holders) {
    let Some(held) = slot else {
        assert!(should_hold == NOBODY, "rule 2: a held key is missing");
        return;
    };
    assert!(should_hold != NOBODY, "rule 2: a key is held that should not be");
    assert!(
        held.virtual_key == key.virtual_key && held.name == key.name,
        "rule 2: another key"
    );
    let holder_count = should_hold[0] as usize + should_hold[1] as usize;
    assert!(
        held.devices.len() == holder_count,
        "rule 2: the wrong number of keyboards"
    );
    let is_listed = |device| held.devices[0] == device || (holder_count == 2 && held.devices[1] == device);
    assert!(is_listed(0) == should_hold[0], "rule 2: keyboard 0");
    assert!(is_listed(1) == should_hold[1], "rule 2: keyboard 1");
}
