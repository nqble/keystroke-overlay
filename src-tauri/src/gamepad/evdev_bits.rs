//! What a Linux controller's input events mean as controller buttons: the plain logic of the Linux method
//! (gamepad/linux_devices.rs), with no system call in it, so it is built and tested in every build.
//!
//! Linux drivers report a controller as event codes (linux/input-event-codes.h, explained in the kernel's
//! Documentation/input/gamepad.rst): a key code for each button, the D-pad as a "hat" axis or as four key codes, and the
//! triggers as an axis each (or as two key codes on controllers whose triggers only click).
//!
//! **The X and Y buttons.** The kernel's codes 0x133 and 0x134 are named both `BTN_NORTH`/`BTN_WEST` and `BTN_X`/`BTN_Y`,
//! and drivers disagree on which name they mean. The Xbox drivers (xpad, and the virtual controller Steam makes) send
//! 0x133 for X, the left button. Sony's drivers follow the place: 0x133 for Triangle, the top button. So which button
//! 0x133 is depends on the maker (`FaceLayout`); controllers from other makers are taken as Xbox-style, like the rest of
//! the app.

use super::names::PadButton;

/// Event codes of linux/input-event-codes.h.
pub const BTN_SOUTH: u16 = 0x130;
const BTN_EAST: u16 = 0x131;
const BTN_0X133: u16 = 0x133; // BTN_NORTH, also called BTN_X (see the header)
const BTN_0X134: u16 = 0x134; // BTN_WEST, also called BTN_Y
const BTN_TL: u16 = 0x136;
const BTN_TR: u16 = 0x137;
pub const BTN_TL2: u16 = 0x138;
pub const BTN_TR2: u16 = 0x139;
const BTN_SELECT: u16 = 0x13a;
const BTN_START: u16 = 0x13b;
const BTN_MODE: u16 = 0x13c;
const BTN_THUMBL: u16 = 0x13d;
const BTN_THUMBR: u16 = 0x13e;
const BTN_DPAD_UP: u16 = 0x220;
const BTN_DPAD_DOWN: u16 = 0x221;
const BTN_DPAD_LEFT: u16 = 0x222;
const BTN_DPAD_RIGHT: u16 = 0x223;

/// Axes: the left stick's X (every controller has one), the right stick, the triggers and the D-pad as a hat.
pub const ABS_X: u16 = 0x00;
pub const ABS_Z: u16 = 0x02;
pub const ABS_RX: u16 = 0x03;
pub const ABS_RY: u16 = 0x04;
pub const ABS_RZ: u16 = 0x05;
pub const ABS_GAS: u16 = 0x09;
pub const ABS_BRAKE: u16 = 0x0a;
pub const ABS_HAT0X: u16 = 0x10;
pub const ABS_HAT0Y: u16 = 0x11;

/// How many bits one word of a capability bitmap in /sys has (the kernel's `long`, the same size as ours).
const BITMAP_WORD_BITS: usize = usize::BITS as usize;

/// Whether a capability bitmap as /sys shows it (`/sys/class/input/event5/device/capabilities/key`: hex words separated
/// by spaces, the highest bits first) has `bit` set. Those files can be read by everyone, so a device the app may not
/// open can still be told apart: a locked keyboard is not a reason to ask for the input group, a locked controller is.
pub fn bitmap_has(bitmap: &str, bit: u16) -> bool {
    let words: Vec<&str> = bitmap.split_whitespace().rev().collect(); // lowest bits first
    let Some(word) = words.get(usize::from(bit) / BITMAP_WORD_BITS) else {
        return false;
    };
    let Ok(value) = u64::from_str_radix(word, 16) else {
        return false;
    };
    value & (1 << (usize::from(bit) % BITMAP_WORD_BITS)) != 0
}

/// evdev event values for a button: 1 is a press, 0 a release (2, a repeat, is not sent by controllers).
const BUTTON_RELEASED: i32 = 0;
const BUTTON_PRESSED: i32 = 1;

/// The USB maker number of Sony, whose drivers name the face buttons by place (see the header).
const SONY: u16 = 0x054c;

/// Which button the kernel's codes 0x133 and 0x134 are on this controller.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FaceLayout {
    /// 0x133 is X (left), 0x134 is Y (top): the Xbox drivers.
    Letters,
    /// 0x133 is the top button, 0x134 the left one: Sony's drivers.
    Places,
}

pub fn face_layout(vendor: u16) -> FaceLayout {
    if vendor == SONY {
        FaceLayout::Places
    } else {
        FaceLayout::Letters
    }
}

/// The button of a key code, or None for a code that is not a controller button.
pub fn button_for_code(code: u16, layout: FaceLayout) -> Option<PadButton> {
    let button = match code {
        BTN_SOUTH => PadButton::South,
        BTN_EAST => PadButton::East,
        BTN_0X133 if layout == FaceLayout::Letters => PadButton::West,
        BTN_0X133 => PadButton::North,
        BTN_0X134 if layout == FaceLayout::Letters => PadButton::North,
        BTN_0X134 => PadButton::West,
        BTN_TL => PadButton::LeftBumper,
        BTN_TR => PadButton::RightBumper,
        BTN_TL2 => PadButton::LeftTrigger,
        BTN_TR2 => PadButton::RightTrigger,
        BTN_SELECT => PadButton::Back,
        BTN_START => PadButton::Start,
        BTN_MODE => PadButton::Home,
        BTN_THUMBL => PadButton::LeftStick,
        BTN_THUMBR => PadButton::RightStick,
        BTN_DPAD_UP => PadButton::Up,
        BTN_DPAD_DOWN => PadButton::Down,
        BTN_DPAD_LEFT => PadButton::Left,
        BTN_DPAD_RIGHT => PadButton::Right,
        _ => return None,
    };
    Some(button)
}

/// A button event: the button and whether it went down. Repeats and codes that are not controller buttons give None.
pub fn button_change(code: u16, value: i32, layout: FaceLayout) -> Option<(PadButton, bool)> {
    let button = button_for_code(code, layout)?;
    match value {
        BUTTON_PRESSED => Some((button, true)),
        BUTTON_RELEASED => Some((button, false)),
        _ => None,
    }
}

/// The D-pad as a hat axis: below 0 is left (or up), above 0 right (or down), 0 is neither. Both of the axis's buttons
/// are told, so that rocking from left to right releases left.
pub fn hat_changes(axis: u16, value: i32) -> Vec<(PadButton, bool)> {
    let (low, high) = match axis {
        ABS_HAT0X => (PadButton::Left, PadButton::Right),
        ABS_HAT0Y => (PadButton::Up, PadButton::Down),
        _ => return Vec::new(),
    };
    vec![(low, value < 0), (high, value > 0)]
}

/// A trigger counts as pressed from half way and as released below 0.4 of the way, so a trigger resting near half way
/// doesn't flicker: the same as on Windows (TRIGGER_PRESSED and TRIGGER_RELEASED in xinput_bits.rs, 128 and 102 of 255).
const TRIGGER_PRESSED_PERCENT: u64 = 50;
const TRIGGER_RELEASED_PERCENT: u64 = 40;

/// Which axes of a controller are its triggers, and their buttons. `ABS_Z`/`ABS_RZ` are the triggers only when the right
/// stick is on `ABS_RX`/`ABS_RY` (the Xbox and Sony drivers): many simple controllers put the right stick on Z and RZ,
/// and a stick resting in the middle would then read as a trigger held half way. `ABS_BRAKE`/`ABS_GAS` are triggers
/// wherever they appear.
pub fn trigger_axes(has_axis: impl Fn(u16) -> bool) -> Vec<(u16, PadButton)> {
    let right_stick_on_rx = has_axis(ABS_RX) && has_axis(ABS_RY);
    let candidates = [
        (ABS_Z, PadButton::LeftTrigger, right_stick_on_rx),
        (ABS_RZ, PadButton::RightTrigger, right_stick_on_rx),
        (ABS_BRAKE, PadButton::LeftTrigger, true),
        (ABS_GAS, PadButton::RightTrigger, true),
    ];
    let mut axes = Vec::new();
    for (axis, button, allowed) in candidates {
        if allowed && has_axis(axis) {
            axes.push((axis, button));
        }
    }
    axes
}

/// One analog trigger and whether it is pressed, from the axis's range as the driver gives it.
#[derive(Debug)]
pub struct Trigger {
    pub axis: u16,
    pub button: PadButton,
    pressed_at: i32,
    released_below: i32,
    down: bool,
}

impl Trigger {
    pub fn new(axis: u16, button: PadButton, minimum: i32, maximum: i32) -> Trigger {
        Trigger {
            axis,
            button,
            pressed_at: level(minimum, maximum, TRIGGER_PRESSED_PERCENT),
            released_below: level(minimum, maximum, TRIGGER_RELEASED_PERCENT),
            down: false,
        }
    }

    /// A new value of the axis: Some(down) when the trigger was pressed or let go, None when nothing changed.
    pub fn update(&mut self, value: i32) -> Option<bool> {
        let threshold = if self.down {
            self.released_below
        } else {
            self.pressed_at
        };
        let down = value >= threshold;
        if down == self.down {
            return None;
        }
        self.down = down;
        Some(down)
    }
}

/// `percent` of the way from minimum to maximum, rounded up (so 0..255 gives 128 and 102, as on Windows).
fn level(minimum: i32, maximum: i32, percent: u64) -> i32 {
    let range = (i64::from(maximum) - i64::from(minimum)).max(0) as u64; // a driver's empty range counts as 0
    let offset = (range * percent).div_ceil(100) as i64;
    (i64::from(minimum) + offset) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_face_buttons_follow_the_maker() {
        let xbox = face_layout(0x045e);
        assert_eq!(
            button_for_code(BTN_0X133, xbox),
            Some(PadButton::West),
            "X on an Xbox pad"
        );
        assert_eq!(
            button_for_code(BTN_0X134, xbox),
            Some(PadButton::North),
            "Y on an Xbox pad"
        );
        let sony = face_layout(SONY);
        assert_eq!(button_for_code(BTN_0X133, sony), Some(PadButton::North), "Triangle");
        assert_eq!(button_for_code(BTN_0X134, sony), Some(PadButton::West), "Square");
        for layout in [xbox, sony] {
            assert_eq!(button_for_code(BTN_SOUTH, layout), Some(PadButton::South));
            assert_eq!(button_for_code(BTN_EAST, layout), Some(PadButton::East));
        }
    }

    #[test]
    fn every_button_has_a_code_and_other_keys_have_none() {
        let mut buttons: Vec<PadButton> = (0..=0x2ff)
            .filter_map(|code| button_for_code(code, FaceLayout::Letters))
            .collect();
        buttons.dedup();
        assert_eq!(buttons.len(), 17, "every button of names.rs, once");
        assert_eq!(button_for_code(0x110, FaceLayout::Letters), None, "a mouse button");
        assert_eq!(
            button_for_code(0x1e, FaceLayout::Letters),
            None,
            "the A key of a keyboard"
        );
    }

    #[test]
    fn a_press_and_release_are_seen_and_a_repeat_is_not() {
        let layout = FaceLayout::Letters;
        assert_eq!(button_change(BTN_TL, 1, layout), Some((PadButton::LeftBumper, true)));
        assert_eq!(button_change(BTN_TL, 0, layout), Some((PadButton::LeftBumper, false)));
        assert_eq!(button_change(BTN_TL, 2, layout), None);
    }

    #[test]
    fn rocking_the_hat_releases_the_other_side() {
        assert_eq!(
            hat_changes(ABS_HAT0X, -1),
            vec![(PadButton::Left, true), (PadButton::Right, false)]
        );
        assert_eq!(
            hat_changes(ABS_HAT0X, 1),
            vec![(PadButton::Left, false), (PadButton::Right, true)]
        );
        assert_eq!(
            hat_changes(ABS_HAT0Y, 0),
            vec![(PadButton::Up, false), (PadButton::Down, false)]
        );
        assert!(hat_changes(ABS_X, 1).is_empty(), "a stick is not the hat");
    }

    #[test]
    fn z_and_rz_are_triggers_only_beside_a_right_stick_on_rx_and_ry() {
        let xbox = [ABS_X, ABS_Z, ABS_RX, ABS_RY, ABS_RZ, ABS_HAT0X];
        assert_eq!(
            trigger_axes(|axis| xbox.contains(&axis)),
            vec![(ABS_Z, PadButton::LeftTrigger), (ABS_RZ, PadButton::RightTrigger)]
        );
        let simple = [ABS_X, ABS_Z, ABS_RZ, ABS_HAT0X];
        assert!(
            trigger_axes(|axis| simple.contains(&axis)).is_empty(),
            "Z and RZ are its right stick"
        );
        let pedals = [ABS_X, ABS_Z, ABS_RZ, ABS_GAS, ABS_BRAKE];
        assert_eq!(
            trigger_axes(|axis| pedals.contains(&axis)),
            vec![(ABS_BRAKE, PadButton::LeftTrigger), (ABS_GAS, PadButton::RightTrigger)]
        );
    }

    #[test]
    fn a_trigger_presses_at_half_way_and_lets_go_below_four_tenths() {
        let mut trigger = Trigger::new(ABS_Z, PadButton::LeftTrigger, 0, 255);
        assert_eq!(trigger.update(127), None, "just under half way is not pressed");
        assert_eq!(trigger.update(128), Some(true));
        assert_eq!(trigger.update(110), None, "resting between the two stays pressed");
        assert_eq!(trigger.update(102), None);
        assert_eq!(trigger.update(101), Some(false));
    }

    #[test]
    fn a_capability_bitmap_from_sys_is_read_highest_word_first() {
        // An Xbox 360 controller's key bitmap: bits 0x130-0x13e set, in the fifth word from the right.
        let xbox_keys = "7cdb000000000000 0 0 0 0";
        assert!(bitmap_has(xbox_keys, BTN_SOUTH));
        assert!(bitmap_has(xbox_keys, BTN_MODE));
        assert!(!bitmap_has(xbox_keys, 0x110), "no mouse button");
        assert!(!bitmap_has(xbox_keys, 0x2ff), "past the last word");
        let xbox_axes = "3003f";
        assert!(bitmap_has(xbox_axes, ABS_X));
        assert!(bitmap_has(xbox_axes, ABS_HAT0Y));
        assert!(!bitmap_has(xbox_axes, ABS_GAS));
        assert!(!bitmap_has("", ABS_X), "an empty file");
    }

    #[test]
    fn the_levels_follow_the_drivers_range() {
        assert_eq!(level(0, 255, TRIGGER_PRESSED_PERCENT), 128, "as on Windows");
        assert_eq!(level(0, 255, TRIGGER_RELEASED_PERCENT), 102, "as on Windows");
        assert_eq!(
            level(0, 1023, TRIGGER_PRESSED_PERCENT),
            512,
            "the Xbox One driver's range"
        );
        assert_eq!(
            level(-32768, 32767, TRIGGER_PRESSED_PERCENT),
            0,
            "a range centered on 0"
        );
    }
}
