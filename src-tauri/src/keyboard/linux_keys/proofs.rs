//! Kani proofs for the Linux key filter. How they work and how to run them: tests/README.md, "Proofs of the key
//! filters".
//!
//! Each proof starts from any state the filter can be in, lets one thing happen, and checks that the rules
//! (`check_rules`) still hold. The filter starts out following them (`it_starts_with_nothing_held`), and no single thing
//! that happens can break them, so no series of events can either, however long it is.

use super::super::proof_overlay::{ShownKeys, KEY_COUNT};
use super::*;
use std::mem::forget;

/// Two keys, as evdev key codes. The filter only asks whether two names are the same, so they stand for any two keys.
const KEYS: [u32; KEY_COUNT] = [59, 60];
const NAMES: [&str; KEY_COUNT] = ["F1", "F2"];
/// Two keyboards, numbered 0 and 1: enough for one to hold a key while the other lets go of it.
const DEVICE_COUNT: usize = 2;
/// Both keyboards hold both keys.
const MOST_HELD: usize = KEY_COUNT * DEVICE_COUNT;

/// Which keyboard holds which key: `held[key][device]`.
type HeldKeys = [[bool; DEVICE_COUNT]; KEY_COUNT];

/// The filter before the thing that happens, with a note of what it holds to compare with afterwards.
struct Before {
    filter: KeyFilter,
    held: HeldKeys,
}

impl Before {
    /// Any state in which `count` keys are held, by these keyboards (the rest of `devices` is not used): any keys, in any
    /// order. The first is always key 0, because it makes no difference which of the two is called that. The one state
    /// left out is a keyboard holding the same key twice: the proofs show that it never comes to that.
    fn any(count: usize, devices: [DeviceId; MOST_HELD]) -> Self {
        let keys = [0, any_key(), any_key(), any_key()];
        let mut held: HeldKeys = [[false; DEVICE_COUNT]; KEY_COUNT];
        for i in 0..count {
            kani::assume(!held[keys[i]][devices[i]]);
            held[keys[i]][devices[i]] = true;
        }
        let entry = |i: usize| (NAMES[keys[i]], devices[i]);
        let mut list = Vec::from([entry(0), entry(1), entry(2), entry(3)]);
        list.truncate(count);
        Self {
            filter: KeyFilter { held: list },
            held,
        }
    }
}

fn any_key() -> usize {
    kani::any::<bool>() as usize
}

fn any_device() -> DeviceId {
    kani::any::<bool>() as DeviceId
}

/// An overlay that shows a key as down exactly when a keyboard holds it.
fn overlay_showing(held: HeldKeys) -> ShownKeys {
    ShownKeys::new(NAMES, held.map(|holders| holders[0] || holders[1]))
}

/// The rules, checked after something happened. `should_be_held` is what the keyboards hold now.
///
/// 1. A keyboard holds a key at most once: the same (key, keyboard) pair is never in the filter's list twice. (The key
///    itself is there once per keyboard holding it.) Twice would leave it stuck, because a release takes out one pair.
/// 2. The list holds exactly the pairs it should, and nothing else.
/// 3. The overlay shows a key as down exactly while at least one keyboard holds it. Together with `ShownKeys::follow`
///    (presses and releases alternate) this means only the first keyboard to press a key makes a press, and only the
///    last one to let go makes a release.
fn check_rules(filter: &KeyFilter, overlay: &ShownKeys, should_be_held: HeldKeys) {
    let (key, device) = (any_key(), any_device());
    let pair = (NAMES[key], device);
    let times_held = filter.held.iter().filter(|&&held| held == pair).count();
    assert!(times_held <= 1, "rule 1: a keyboard holds a key twice");
    assert!(
        (times_held == 1) == should_be_held[key][device],
        "rule 2: the wrong keys are held"
    );
    let pairs_expected = should_be_held.map(|holders| holders[0] as usize + holders[1] as usize);
    assert!(
        filter.held.len() == pairs_expected[0] + pairs_expected[1],
        "rule 2: something else is held"
    );
    let is_held = should_be_held[key][0] || should_be_held[key][1];
    assert!(
        overlay.is_down(key) == is_held,
        "rule 3: the overlay shows something else"
    );
}

/// Whatever Linux sends, naming the key never crashes the capture thread: every possible key code is covered.
#[kani::proof]
fn naming_a_key_never_panics() {
    let name = code_name(kani::any());
    kani::cover!(name.is_some(), "a key with a name");
    kani::cover!(name.is_none(), "a key without a name");
}

/// The state every series of events starts from is one of those `Before::any` describes.
#[kani::proof]
fn it_starts_with_nothing_held() {
    assert!(KeyFilter::default().held.is_empty());
}

/// Any press or release of either key on either keyboard keeps the rules, while no key, one or two are held.
#[kani::proof]
#[kani::unwind(6)]
fn an_event_with_up_to_two_held_keeps_the_rules() {
    for count in 0..=2 {
        if kani::any() {
            let (event, held) = check_one_event(count);
            kani::cover!(event.is_some_and(|event| event.down), "a press");
            kani::cover!(event.is_some_and(|event| !event.down), "a release");
            kani::cover!(
                event.is_none() && held[0] == [true, true],
                "a second keyboard presses a held key"
            );
            return;
        }
    }
}

/// The same while three or all four pairs are held. (Its own proof, so they can run side by side.)
#[kani::proof]
#[kani::unwind(6)]
fn an_event_with_more_held_keeps_the_rules() {
    for count in 3..=MOST_HELD {
        if kani::any() {
            let (event, held) = check_one_event(count);
            kani::cover!(event.is_some(), "a release");
            kani::cover!(
                held == [[true; DEVICE_COUNT]; KEY_COUNT],
                "both keyboards hold both keys"
            );
            return;
        }
    }
}

/// Lets one press or release happen while `count` keys are held, and checks the rules. Returns the event the overlay got
/// and what is held now.
fn check_one_event(count: usize) -> (Option<KeyEvent>, HeldKeys) {
    let mut before = Before::any(count, [any_device(), any_device(), any_device(), any_device()]);
    let mut overlay = overlay_showing(before.held);
    let (key, device, down) = (any_key(), any_device(), kani::any());

    // Two calls with a fixed key code instead of one with either: much quicker, because Kani then knows the name.
    let event = if key == 0 {
        before.filter.handle(device, KEYS[0], down)
    } else {
        before.filter.handle(device, KEYS[1], down)
    };

    if let Some(event) = event {
        overlay.follow(event);
    }
    let mut should_be_held = before.held;
    should_be_held[key][device] = down;
    check_rules(&before.filter, &overlay, should_be_held);
    forget(before);
    (event, should_be_held)
}

/// Unplugging a keyboard that holds up to two keys, or none, keeps the rules: it holds nothing any more, what the other
/// one holds is untouched, and a key only it held gets exactly one release (any other key gets none).
#[kani::proof]
#[kani::unwind(6)]
fn unplugging_with_up_to_two_held_keeps_the_rules() {
    for first in 0..DEVICE_COUNT {
        for second in 0..DEVICE_COUNT {
            for count in 0..=2 {
                if kani::any() {
                    let (event_count, held) = check_unplugging(count, [first, second, 0, 0]);
                    kani::cover!(event_count == KEY_COUNT, "both keys released");
                    kani::cover!(event_count == 0 && held[0][1], "the other keyboard still holds the key");
                    return;
                }
            }
        }
    }
}

/// The same while three pairs are held: every way to divide them over the keyboards.
#[kani::proof]
#[kani::unwind(7)]
fn unplugging_with_three_held_keeps_the_rules() {
    const DIVISIONS: [[DeviceId; MOST_HELD]; 6] = [
        [0, 0, 1, 0],
        [0, 1, 0, 0],
        [1, 0, 0, 0],
        [0, 1, 1, 0],
        [1, 0, 1, 0],
        [1, 1, 0, 0],
    ];
    check_unplugging_each(3, DIVISIONS);
}

/// The same while both keyboards hold both keys, in every order.
#[kani::proof]
#[kani::unwind(7)]
fn unplugging_with_all_held_keeps_the_rules() {
    const DIVISIONS: [[DeviceId; MOST_HELD]; 6] = [
        [0, 0, 1, 1],
        [0, 1, 0, 1],
        [0, 1, 1, 0],
        [1, 0, 0, 1],
        [1, 0, 1, 0],
        [1, 1, 0, 0],
    ];
    check_unplugging_each(MOST_HELD, DIVISIONS);
}

fn check_unplugging_each(count: usize, divisions: [[DeviceId; MOST_HELD]; 6]) {
    for i in 0..divisions.len() {
        if kani::any() {
            let (event_count, _) = check_unplugging(count, divisions[i]);
            kani::cover!(event_count == 0, "the other keyboard still holds the keys");
            return;
        }
    }
}

/// Unplugs keyboard 0 (it makes no difference which of the two is called that) and checks the rules. Returns how many
/// events the overlay got and what is held now. `devices` is written out by the caller, not left to Kani: knowing how many
/// keys stay makes the difference between seconds and running out of memory.
fn check_unplugging(count: usize, devices: [DeviceId; MOST_HELD]) -> (usize, HeldKeys) {
    let mut before = Before::any(count, devices);
    let mut overlay = overlay_showing(before.held);

    let events = before.filter.forget_device(0);

    for &event in &events {
        overlay.follow(event);
    }
    let should_be_held = [[false, before.held[0][1]], [false, before.held[1][1]]];
    check_rules(&before.filter, &overlay, should_be_held);
    forget(before);
    forget(events);
    (overlay.event_count(), should_be_held)
}
