//! Kani proofs for the Windows key tracker. How they work and how to run them: tests/README.md, "Proofs of the key
//! filters".
//!
//! Each proof starts from any state the tracker can be in, lets one thing happen, and checks that the rules
//! (`check_rules`) still hold. The tracker starts out following them (the ordinary test `a_new_tracker_holds_nothing`),
//! and no single thing that happens can break them, so no series of events can either, however long it is.
//!
//! "A key" here is a slot of the tracker's table: one place on the keyboard (`slot_index`), whatever its name. Windows
//! can report two places with the same name (F13 with a scancode and without one). The overlay only knows names, so
//! while both are held it gets two presses, and the first release shows the key as up. These proofs do not cover that.

mod setup;

use super::super::proof_overlay::KEY_COUNT;
use super::*;
use setup::*;

/// Whatever Windows sends, a key that has a name has a slot in the table, so looking it up never crashes the capture
/// thread. Covers every virtual key, every scancode and both values of the extended flag.
#[kani::proof]
#[kani::unwind(12)]
fn every_named_key_has_a_slot() {
    let (virtual_key, scancode, extended) = (kani::any(), kani::any(), kani::any());
    let Some(name) = code_name(virtual_key, scancode, extended) else {
        return;
    };
    let slot = slot_index(name, virtual_key, scancode, extended);
    assert!(slot < SLOT_COUNT);
    kani::cover!(slot >= NO_SCANCODE_SLOTS, "a key without a scancode");
    kani::cover!(slot == PAUSE_SLOT, "Pause");
}

/// A press on a keyboard that was not holding the key: that keyboard holds it now too.
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
fn a_new_press_keeps_the_rules() {
    check_event_in_each_state(true, &[&[], &[1]], kani::any());
}

/// A press on a keyboard already holding the key, and Windows says it was down before: key repeat, nothing changes.
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
fn a_repeated_press_keeps_the_rules() {
    check_event_in_each_state(true, &[&[0], &[0, 1], &[1, 0]], true);
}

/// The same, but Windows says the key was up before: its release was missed, so it is let go and pressed again.
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
fn a_press_after_a_missed_release_keeps_the_rules() {
    check_event_in_each_state(true, &[&[0]], false);
}

/// The same while the other keyboard was holding the key too: Windows says it is up, so that one let go as well.
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
fn a_press_after_two_missed_releases_keeps_the_rules() {
    check_event_in_each_state(true, &[&[0, 1], &[1, 0]], false);
}

/// A release on a keyboard holding the key: it does not hold it any more.
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
fn a_release_keeps_the_rules() {
    check_event_in_each_state(false, &[&[0], &[0, 1], &[1, 0]], kani::any());
}

/// A release on a keyboard that was not holding the key: nothing changes.
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
fn a_release_without_a_press_keeps_the_rules() {
    check_event_in_each_state(false, &[&[], &[1]], kani::any());
}

/// One press or release of Escape on keyboard 0, with Escape held as each of `holder_lists` says and the other key in
/// every state. Kani takes both answers to every `kani::any()`, so it checks every combination of these loops.
fn check_event_in_each_state(down: bool, holder_lists: &[&[DeviceId]], was_really_down: bool) {
    let tx = sender();
    for i in 0..holder_lists.len() {
        for (other, other_is_really_down) in OTHERS {
            if kani::any() {
                let really_down = [was_really_down, other_is_really_down];
                return check_event(ESCAPE, down, holder_lists[i], other, really_down, &tx);
            }
        }
    }
}

/// Lets one press or release of `key` on keyboard 0 happen, and checks the rules. The other key stays held only if
/// Windows says it is really down, so a key whose release was missed does not stay held past the next event. The overlay
/// gets one event for each key that goes down or up, and two (a release and a press, or a press and a release) for a press
/// after a missed release and for PrintScreen's tap.
fn check_event(
    key: RawKey,
    down: bool,
    holder_list: &[DeviceId],
    other: Other,
    really_down: [bool; KEY_COUNT],
    tx: &Sender<KeyEvent>,
) {
    let Before { mut tracker, holders } = Before::new(
        key,
        [slot_of_key(key, holder_list), slot_of_other(other)],
        other == Other::HeldFirst,
        really_down,
    );

    tracker.handle(0, key.virtual_key, key.scancode, key.extended, down, tx);

    let missed_a_release = down && holders[0][0] && !really_down[0];
    let is_tap = !down && holders[0] == NOBODY && key.name == PRINT_SCREEN.name;
    let mut should_hold = holders;
    if missed_a_release {
        should_hold[0] = NOBODY;
    }
    should_hold[0][0] = down;
    if !really_down[1] {
        should_hold[1] = NOBODY;
    }
    check_rules(tracker, [key, DIGIT_1], should_hold);
    let changes = |key: usize| (holders[key] == NOBODY) != (should_hold[key] == NOBODY);
    let events_for_key = if missed_a_release || is_tap {
        2
    } else {
        changes(0) as usize
    };
    let events_needed = events_for_key + changes(1) as usize;
    assert!(
        overlay().event_count() == events_needed,
        "one event per change, and no others"
    );
    kani::cover!(
        holders[1] == [true, true] && really_down[1],
        "the other key held on both keyboards"
    );
    kani::cover!(
        holders[1] != NOBODY && !really_down[1],
        "the other key let go: its release was missed"
    );
}

/// PrintScreen, of which Windows only reports the release: it shows as a press and a release, and nothing is held.
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
#[kani::stub(slot_index, print_screen_or_digit_1)]
fn a_print_screen_release_shows_as_a_tap() {
    let tx = sender();
    for (other, other_is_really_down) in OTHERS {
        if kani::any() {
            let really_down = [kani::any(), other_is_really_down];
            return check_event(PRINT_SCREEN, false, &[], other, really_down, &tx);
        }
    }
}

/// Takes the place of `slot_index` in the PrintScreen proof: PrintScreen is far down the real table, which would have to
/// be that long.
fn print_screen_or_digit_1(name: &str, _virtual_key: u32, _scancode: u32, _extended: bool) -> usize {
    if name == PRINT_SCREEN.name {
        SLOTS[0]
    } else {
        SLOTS[1]
    }
}

/// The stuck-key timer: afterwards only keys are held that Windows says are really down.
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
fn the_stuck_key_timer_keeps_the_rules() {
    let tx = sender();
    for (other, other_is_really_down) in OTHERS {
        for is_held in [false, true] {
            for is_really_down in [false, true] {
                if kani::any() {
                    let holder_list: &[DeviceId] = if is_held { &[0] } else { &[] };
                    return check_timer(holder_list, other, [is_really_down, other_is_really_down], &tx);
                }
            }
        }
    }
}

fn check_timer(holder_list: &[DeviceId], other: Other, really_down: [bool; KEY_COUNT], tx: &Sender<KeyEvent>) {
    let slots = [slot_of_key(ESCAPE, holder_list), slot_of_other(other)];
    let Before { mut tracker, holders } = Before::new(ESCAPE, slots, other == Other::HeldFirst, really_down);

    tracker.reconcile(tx);

    let should_hold = |key: usize| if really_down[key] { holders[key] } else { NOBODY };
    check_rules(tracker, [ESCAPE, DIGIT_1], [should_hold(0), should_hold(1)]);
    kani::cover!(overlay().event_count() == KEY_COUNT, "both keys let go");
    kani::cover!(
        holders[0] != NOBODY && really_down[0],
        "a key that is really down stays held"
    );
}

/// Unplugging a keyboard while at most one keyboard holds Escape: the unplugged one holds nothing any more, what the
/// other one holds is untouched, and a key only the unplugged one held gets exactly one release (any other gets none).
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
fn unplugging_keeps_the_rules() {
    check_unplugging_with_each(&[&[], &[0], &[1]]);
}

/// The same while both hold Escape. (Its own proof, so they can run side by side.)
#[kani::proof]
#[kani::unwind(12)]
#[kani::stub(std::sync::mpsc::Sender::send, send_to_overlay)]
fn unplugging_with_a_key_held_on_both_keeps_the_rules() {
    check_unplugging_with_each(&[&[0, 1], &[1, 0]]);
}

fn check_unplugging_with_each(holder_lists: &[&[DeviceId]]) {
    let tx = sender();
    for i in 0..holder_lists.len() {
        for j in 0..HOLDER_LISTS.len() {
            if kani::any() {
                return check_unplugging(holder_lists[i], HOLDER_LISTS[j], &tx);
            }
        }
    }
}

/// Unplugs keyboard 0 (it makes no difference which of the two is called that) and checks the rules. Windows is not asked
/// anything here, so any answer will do.
fn check_unplugging(holder_list: &[DeviceId], other_list: &[DeviceId], tx: &Sender<KeyEvent>) {
    let slots = [slot_of_key(ESCAPE, holder_list), slot_of_key(DIGIT_1, other_list)];
    let Before { mut tracker, holders } = Before::new(ESCAPE, slots, false, [kani::any(), kani::any()]);

    tracker.forget_device(0, tx);

    check_rules(
        tracker,
        [ESCAPE, DIGIT_1],
        [[false, holders[0][1]], [false, holders[1][1]]],
    );
    let released = overlay().event_count();
    kani::cover!(released == 1, "a key released");
    kani::cover!(
        released == 0 && holders[1] == [true, true],
        "the other keyboard still holds a key"
    );
}
