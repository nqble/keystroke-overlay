//! Kani proofs for the macOS key filter. How they work and how to run them: tests/README.md, "Proofs of the key
//! filters".
//!
//! Each proof starts from any state the filter can be in, lets one thing happen, and checks that the rules
//! (`check_rules`) still hold. The filter starts out following them (`it_starts_with_nothing_held`), and no single thing
//! that happens can break them, so no series of events can either, however long it is.

use super::super::proof_overlay::{ShownKeys, KEY_COUNT};
use super::*;
use std::mem::forget;

/// Two keys, as macOS key codes. The filter only asks whether two key codes are the same, so they stand for any two
/// keys. (There are no keyboards here: macOS does not say which one a key is on.)
const KEYS: [u16; KEY_COUNT] = [122, 120];
const NAMES: [&str; KEY_COUNT] = ["F1", "F2"];

/// Every state the filter can be in with two keys: which are held, in the order of its list. The one thing left out is
/// the same key held twice: the proofs show that it never comes to that.
#[derive(Clone, Copy)]
enum State {
    NothingHeld,
    Only(usize),
    Both { first: usize },
}
const STATES: [State; 5] = [
    State::NothingHeld,
    State::Only(0),
    State::Only(1),
    State::Both { first: 0 },
    State::Both { first: 1 },
];

impl State {
    fn is_held(self, key: usize) -> bool {
        match self {
            State::NothingHeld => false,
            State::Only(only) => key == only,
            State::Both { .. } => true,
        }
    }

    fn filter(self) -> MacKeyFilter {
        let (first, count) = match self {
            State::NothingHeld => (0, 0),
            State::Only(only) => (only, 1),
            State::Both { first } => (first, 2),
        };
        let entry = |key: usize| (KEYS[key], NAMES[key]);
        let mut held = Vec::from([entry(first), entry(1 - first)]);
        held.truncate(count);
        MacKeyFilter { held }
    }

    /// The overlay in this state: it shows a key as down exactly when the filter holds it.
    fn overlay(self) -> ShownKeys {
        ShownKeys::new(NAMES, [self.is_held(0), self.is_held(1)])
    }
}

/// The rules, checked after something happened. `should_be_held` is what should be held now.
///
/// 1. A key is never in the filter's list twice. Twice would leave it stuck, because a release takes out one entry.
/// 2. The list holds exactly the keys it should, each with its own name, and nothing else.
/// 3. The overlay shows a key as down exactly while the filter holds it (and `ShownKeys::follow` checks that presses and
///    releases alternate).
fn check_rules(filter: &MacKeyFilter, overlay: &ShownKeys, should_be_held: [bool; KEY_COUNT]) {
    for key in 0..KEY_COUNT {
        let is_this_key = |&&held: &&(u16, &str)| held == (KEYS[key], NAMES[key]);
        let times_held = filter.held.iter().filter(is_this_key).count();
        assert!(times_held <= 1, "rule 1: a key held twice");
        assert!(
            (times_held == 1) == should_be_held[key],
            "rule 2: the wrong keys are held"
        );
        assert!(
            overlay.is_down(key) == should_be_held[key],
            "rule 3: the overlay shows something else"
        );
    }
    let keys_expected = should_be_held[0] as usize + should_be_held[1] as usize;
    assert!(filter.held.len() == keys_expected, "rule 2: something else is held");
}

/// Whatever macOS sends, naming the key never crashes the capture thread: every possible key code is covered.
#[kani::proof]
fn naming_a_key_never_panics() {
    let name = code_name(kani::any());
    kani::cover!(name.is_some(), "a key with a name");
    kani::cover!(name.is_none(), "a key without a name");
}

/// The state every series of events starts from is one of `STATES`.
#[kani::proof]
fn it_starts_with_nothing_held() {
    assert!(MacKeyFilter::default().held.is_empty());
}

/// Any press keeps the rules, whatever macOS answers about which keys are really down (see `check_event`).
#[kani::proof]
#[kani::unwind(6)]
fn a_press_keeps_the_rules() {
    check_event_in_each_state(true);
}

/// Any release does too. (Its own proof, so they can run side by side.)
#[kani::proof]
#[kani::unwind(6)]
fn a_release_keeps_the_rules() {
    check_event_in_each_state(false);
}

/// Kani takes both answers to every `kani::any()`, so it checks every combination of these loops.
fn check_event_in_each_state(down: bool) {
    for state in STATES {
        for key in 0..KEY_COUNT {
            for other_is_really_down in [false, true] {
                if kani::any() {
                    return check_event(state, key, down, other_is_really_down);
                }
            }
        }
    }
}

/// Lets one press or release happen. Afterwards the key of the event is held exactly if it was a press: macOS is not
/// asked about that key, because it has not counted the event yet. The other key is held only if it was before and macOS
/// says it is really down, so a key whose release was missed does not stay held past the next event. (An event of a key
/// without a name has its own proof, `a_key_without_a_name_keeps_the_rules`.)
fn check_event(state: State, key: usize, down: bool, other_is_really_down: bool) {
    let mut filter = state.filter();
    let mut overlay = state.overlay();
    let other = 1 - key;
    let still_down = |keycode: u16| {
        assert!(keycode == KEYS[other], "macOS is asked about the key of the event");
        other_is_really_down
    };

    let events = filter.handle(KEYS[key], down, &still_down);

    for &event in &events {
        overlay.follow(event);
    }
    let mut should_be_held = [down; KEY_COUNT];
    should_be_held[other] = state.is_held(other) && other_is_really_down;
    check_rules(&filter, &overlay, should_be_held);
    let changes_something = state.is_held(key) != down;
    let let_go_of_other = state.is_held(other) && !should_be_held[other];
    let events_needed = changes_something as usize + let_go_of_other as usize;
    assert!(events.len() == events_needed, "one event per change, and no others");
    kani::cover!(
        changes_something,
        "a press of a key that is up, or a release of one that is down"
    );
    kani::cover!(
        state.is_held(key) == down && events.is_empty(),
        "an event that changes nothing"
    );
    kani::cover!(let_go_of_other, "a stuck key let go");
    kani::cover!(should_be_held[other], "a key that is really held stays held");
    forget(filter);
    forget(events);
}

/// An event of a key without a name shows nothing itself, but lets go of stuck keys like any other: afterwards a key is
/// held only if it was before and macOS says it is really down. Only a press is tried: the filter leaves before it looks at
/// the direction.
#[kani::proof]
#[kani::unwind(6)]
fn a_key_without_a_name_keeps_the_rules() {
    for state in STATES {
        for first_is_really_down in [false, true] {
            for second_is_really_down in [false, true] {
                if kani::any() {
                    return check_unnamed_event(state, [first_is_really_down, second_is_really_down]);
                }
            }
        }
    }
}

fn check_unnamed_event(state: State, really_down: [bool; KEY_COUNT]) {
    const KEY_WITHOUT_A_NAME: u16 = 200;
    let mut filter = state.filter();
    let mut overlay = state.overlay();
    let still_down = |keycode: u16| {
        if keycode == KEYS[0] {
            return really_down[0];
        }
        really_down[1]
    };

    let events = filter.handle(KEY_WITHOUT_A_NAME, true, &still_down);

    for &event in &events {
        overlay.follow(event);
    }
    let should_be_held = [state.is_held(0) && really_down[0], state.is_held(1) && really_down[1]];
    check_rules(&filter, &overlay, should_be_held);
    kani::cover!(events.len() == KEY_COUNT, "two stuck keys let go at once");
    kani::cover!(
        events.is_empty() && should_be_held[0],
        "a key that is really held stays held"
    );
    forget(filter);
    forget(events);
}

/// Letting go of everything, when the tap was switched off, leaves nothing held. Each key that was held gets exactly one
/// release, and a key that was not gets none.
#[kani::proof]
#[kani::unwind(6)]
fn letting_go_of_everything_keeps_the_rules() {
    for state in STATES {
        if kani::any() {
            let mut filter = state.filter();
            let mut overlay = state.overlay();
            let events = filter.release_all();
            for &event in &events {
                overlay.follow(event);
            }
            check_rules(&filter, &overlay, [false, false]);
            kani::cover!(events.len() == KEY_COUNT, "both keys released");
            forget(filter);
            forget(events);
            return;
        }
    }
}
