//! Which XInput buttons changed between two readings, and its sticks and triggers as values: the plain logic of the XInput trial (gamepad/xinput.rs), with no
//! Windows call in it, so it is built and tested in every build.
//!
//! XInput hands back a 16-bit button word and the two triggers as 0 to 255. The trial keeps, for each controller, the
//! buttons pressed at the last reading as one bit set (`Pressed`): XInput's own button bits, plus two bits of ours for
//! the triggers (future-inputs.md §3).

use super::analog::{Control, Reading};
use super::names::{PadButton, TRIGGER_PRESSED_PERCENT, TRIGGER_RELEASED_PERCENT};

/// XInput serves at most four controllers (XUSER_MAX_COUNT in XInput.h).
pub const MAX_PADS: usize = 4;

/// How often a wake from controller input may also look at the empty XInput slots. Asking XInput about an empty slot is
/// slow, and a controller XInput can't read (a PlayStation pad sends about 250 reports a second for its motion sensors)
/// wakes the reader all the time; plugging in or out always looks at every slot.
pub const EMPTY_SLOT_CHECK: std::time::Duration = std::time::Duration::from_secs(1);

/// The slots to read on a wake: the connected ones, plus the empty ones when `check_empty` (a plug-in or unplug, or
/// EMPTY_SLOT_CHECK has passed, for an Xbox controller that XInput saw only after its plug-in notice).
pub fn slots_to_read(pads: &[Option<Pressed>; MAX_PADS], check_empty: bool) -> Vec<usize> {
    let mut slots = Vec::new();
    for (slot, pad) in pads.iter().enumerate() {
        if pad.is_some() || check_empty {
            slots.push(slot);
        }
    }
    slots
}

/// A trigger counts as pressed from half way of 255 and as released below 0.4 of it (names.rs), rounded up: 128 and 102.
const TRIGGER_PRESSED: u8 = percent_of_full_trigger(TRIGGER_PRESSED_PERCENT);
const TRIGGER_RELEASED: u8 = percent_of_full_trigger(TRIGGER_RELEASED_PERCENT);

const fn percent_of_full_trigger(percent: u64) -> u8 {
    (u8::MAX as u64 * percent).div_ceil(100) as u8
}

/// The buttons down at one reading: XInput's button bits as they are, plus TRIGGER_BITS.
pub type Pressed = u32;

const LEFT_TRIGGER_BIT: Pressed = 1 << 16;
const RIGHT_TRIGGER_BIT: Pressed = 1 << 17;

/// Each bit and its button. The XInput values are from XInput.h; Home (0x0400) is set only by the undocumented
/// XInputGetStateEx, which xinput.rs uses when Windows has it.
const BUTTON_BITS: [(Pressed, PadButton); 17] = [
    (0x0001, PadButton::Up),
    (0x0002, PadButton::Down),
    (0x0004, PadButton::Left),
    (0x0008, PadButton::Right),
    (0x0010, PadButton::Start),
    (0x0020, PadButton::Back),
    (0x0040, PadButton::LeftStick),
    (0x0080, PadButton::RightStick),
    (0x0100, PadButton::LeftBumper),
    (0x0200, PadButton::RightBumper),
    (0x0400, PadButton::Home),
    (0x1000, PadButton::South),
    (0x2000, PadButton::East),
    (0x4000, PadButton::West),
    (0x8000, PadButton::North),
    (LEFT_TRIGGER_BIT, PadButton::LeftTrigger),
    (RIGHT_TRIGGER_BIT, PadButton::RightTrigger),
];

/// The buttons down now, from XInput's reading and what was down `before` (the triggers need it to not flicker).
pub fn pressed(buttons: u16, left_trigger: u8, right_trigger: u8, before: Pressed) -> Pressed {
    let mut now = Pressed::from(buttons);
    if trigger_down(left_trigger, before & LEFT_TRIGGER_BIT != 0) {
        now |= LEFT_TRIGGER_BIT;
    }
    if trigger_down(right_trigger, before & RIGHT_TRIGGER_BIT != 0) {
        now |= RIGHT_TRIGGER_BIT;
    }
    now
}

fn trigger_down(value: u8, was_down: bool) -> bool {
    let threshold = if was_down { TRIGGER_RELEASED } else { TRIGGER_PRESSED };
    value >= threshold
}

/// The largest value of a stick axis and of a trigger (XInput.h: SHORT and BYTE).
const STICK_FULL: f32 = 32767.0;
const TRIGGER_FULL: f32 = 255.0;

/// A reading's sticks and triggers, scaled for the overlay: sticks from -1 to 1 with down positive (XInput counts up as
/// positive, so y is turned over), triggers from 0 to 1.
pub fn readings(sticks: [i16; 4], left_trigger: u8, right_trigger: u8) -> [Reading; 4] {
    let axis = |index: usize| (f32::from(sticks[index]) / STICK_FULL).clamp(-1.0, 1.0);
    [
        Reading::Stick(Control::LeftStick, axis(0), -axis(1)),
        Reading::Stick(Control::RightStick, axis(2), -axis(3)),
        Reading::Trigger(Control::LeftTrigger, f32::from(left_trigger) / TRIGGER_FULL),
        Reading::Trigger(Control::RightTrigger, f32::from(right_trigger) / TRIGGER_FULL),
    ]
}

/// The buttons that changed, each with whether it is now down. Bits with no button (XInput's unused ones) are ignored.
pub fn changes(before: Pressed, now: Pressed) -> Vec<(PadButton, bool)> {
    let changed = before ^ now;
    let mut list = Vec::new();
    for (bit, button) in BUTTON_BITS {
        if changed & bit != 0 {
            list.push((button, now & bit != 0));
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u16 = 0x1000;
    const LB: u16 = 0x0100;
    const HOME: u16 = 0x0400;

    #[test]
    fn a_press_and_a_release_are_seen() {
        let down = pressed(A, 0, 0, 0);
        assert_eq!(changes(0, down), vec![(PadButton::South, true)]);
        let up = pressed(0, 0, 0, down);
        assert_eq!(changes(down, up), vec![(PadButton::South, false)]);
    }

    #[test]
    fn nothing_changed_means_no_events() {
        let down = pressed(A | LB, 0, 0, 0);
        assert!(changes(down, pressed(A | LB, 0, 0, down)).is_empty());
    }

    #[test]
    fn home_is_named_when_the_ex_reading_has_it() {
        assert_eq!(changes(0, pressed(HOME, 0, 0, 0)), vec![(PadButton::Home, true)]);
    }

    #[test]
    fn a_trigger_presses_at_half_way_and_lets_go_below_four_tenths() {
        assert_eq!(pressed(0, 127, 0, 0), 0, "just under half way is not pressed");
        let down = pressed(0, 128, 0, 0);
        assert_eq!(changes(0, down), vec![(PadButton::LeftTrigger, true)]);
        assert_eq!(pressed(0, 110, 0, down), down, "resting between the two stays pressed");
        assert_eq!(
            changes(down, pressed(0, 101, 0, down)),
            vec![(PadButton::LeftTrigger, false)]
        );
    }

    #[test]
    fn sticks_turn_over_y_and_triggers_scale_to_one() {
        let [left, right, left_trigger, right_trigger] = readings([32767, 32767, -32768, 0], 0, 255);
        assert_eq!(
            left,
            Reading::Stick(Control::LeftStick, 1.0, -1.0),
            "pushed up and right"
        );
        assert_eq!(right, Reading::Stick(Control::RightStick, -1.0, -0.0), "left, clamped");
        assert_eq!(left_trigger, Reading::Trigger(Control::LeftTrigger, 0.0));
        assert_eq!(right_trigger, Reading::Trigger(Control::RightTrigger, 1.0));
    }

    #[test]
    fn a_wake_reads_only_the_connected_slots_unless_the_empty_ones_are_due() {
        let pads = [None, Some(0), None, None];
        assert_eq!(slots_to_read(&pads, false), vec![1]);
        assert_eq!(slots_to_read(&pads, true), vec![0, 1, 2, 3]);
        assert!(
            slots_to_read(&[None; MAX_PADS], false).is_empty(),
            "no controller: XInput is not asked"
        );
    }

    #[test]
    fn unused_xinput_bits_are_ignored() {
        assert!(changes(0, pressed(0x0800, 0, 0, 0)).is_empty());
    }
}
