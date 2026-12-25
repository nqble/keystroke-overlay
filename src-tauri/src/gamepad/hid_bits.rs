//! What a macOS controller's HID values mean: the plain logic of the HID fallback (gamepad/macos_hid.rs), with no Apple
//! call in it, so it is built and tested in every build.
//!
//! **Why a fallback.** Apple's GameController lists only the controllers Apple supports. A GameSir G7 Pro (checked
//! 2026-12-21 on macOS 26.6, wired and over Bluetooth) wasn't listed at all, while macOS's HID layer showed it as a Game
//! Pad. So controllers GameController doesn't list are read through IOHIDManager (macos_hid.rs), and this file says what
//! their values mean.
//!
//! **What HID gives.** Each change is one element's new value, named by a usage page and a usage (the USB HID Usage
//! Tables): buttons are the Button page's Button 1, 2, …; sticks and triggers are Generic Desktop X, Y, Z, Rx, Ry, Rz or
//! Simulation Brake and Accelerator; the D-pad is a Hat Switch (or Generic Desktop's four D-pad usages). `HidPad` keeps a
//! `GamepadReading` (gc_bits.rs) up to date from those values, so `Controllers` shows a HID controller exactly as one
//! from GameController. Which axes are the sticks and which the triggers follows the Linux rule (evdev_axes.rs): Linux's
//! hid-input turns these same HID axes into its `ABS_` codes one to one.
//!
//! **Which button is which, and which controllers:** hid_maps.rs. Only Game Pad and Joystick devices are asked for
//! (`MATCHED_USAGES`), never keyboards or mice.

use super::analog::Control;
use super::evdev_axes::{fraction_of_range, stick_axes, trigger_axes, Along};
use super::evdev_bits::{ABS_BRAKE, ABS_GAS, ABS_RX, ABS_RY, ABS_RZ, ABS_X, ABS_Y, ABS_Z};
use super::gc_bits::{GamepadReading, BUTTONS};
use super::hid_maps::button_map;
use super::names::PadButton;

/// Usage pages and usages of the USB HID Usage Tables (Apple's IOHIDUsageTables.h has the same numbers).
pub const PAGE_GENERIC_DESKTOP: u32 = 0x01;
const PAGE_SIMULATION: u32 = 0x02;
const PAGE_BUTTON: u32 = 0x09;
const PAGE_CONSUMER: u32 = 0x0c;
const USAGE_JOYSTICK: u32 = 0x04;
const USAGE_GAME_PAD: u32 = 0x05;
const USAGE_X: u32 = 0x30;
const USAGE_Y: u32 = 0x31;
const USAGE_Z: u32 = 0x32;
const USAGE_RX: u32 = 0x33;
const USAGE_RY: u32 = 0x34;
const USAGE_RZ: u32 = 0x35;
const USAGE_HAT_SWITCH: u32 = 0x39;
const USAGE_DPAD_UP: u32 = 0x90;
const USAGE_DPAD_DOWN: u32 = 0x91;
const USAGE_DPAD_RIGHT: u32 = 0x92;
const USAGE_DPAD_LEFT: u32 = 0x93;
const USAGE_ACCELERATOR: u32 = 0xc4;
const USAGE_BRAKE: u32 = 0xc5;
/// "AC Home" and "AC Back": where controllers made for Android often put Home and Back.
const USAGE_AC_HOME: u32 = 0x223;
const USAGE_AC_BACK: u32 = 0x224;

/// The kinds of device the fallback asks macOS for, on the Generic Desktop page. Never a keyboard (0x06) or a mouse
/// (0x02): macOS guards those with Input Monitoring, and they aren't controllers.
pub const MATCHED_USAGES: [u32; 2] = [USAGE_GAME_PAD, USAGE_JOYSTICK];

/// The HID axes that can be sticks or triggers, with the Linux code hid-input gives each (evdev_bits.rs).
const AXES: [(u32, u32, u16); 8] = [
    (PAGE_GENERIC_DESKTOP, USAGE_X, ABS_X),
    (PAGE_GENERIC_DESKTOP, USAGE_Y, ABS_Y),
    (PAGE_GENERIC_DESKTOP, USAGE_Z, ABS_Z),
    (PAGE_GENERIC_DESKTOP, USAGE_RX, ABS_RX),
    (PAGE_GENERIC_DESKTOP, USAGE_RY, ABS_RY),
    (PAGE_GENERIC_DESKTOP, USAGE_RZ, ABS_RZ),
    (PAGE_SIMULATION, USAGE_BRAKE, ABS_BRAKE),
    (PAGE_SIMULATION, USAGE_ACCELERATOR, ABS_GAS),
];

/// Usages that mean the same button on every controller.
const FIXED_BUTTONS: [(u32, u32, PadButton); 6] = [
    (PAGE_GENERIC_DESKTOP, USAGE_DPAD_UP, PadButton::Up),
    (PAGE_GENERIC_DESKTOP, USAGE_DPAD_DOWN, PadButton::Down),
    (PAGE_GENERIC_DESKTOP, USAGE_DPAD_RIGHT, PadButton::Right),
    (PAGE_GENERIC_DESKTOP, USAGE_DPAD_LEFT, PadButton::Left),
    (PAGE_CONSUMER, USAGE_AC_HOME, PadButton::Home),
    (PAGE_CONSUMER, USAGE_AC_BACK, PadButton::Back),
];

/// What one element of a controller is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    /// A button, or a trigger (as a value from 0 to 1, like GameController's).
    Button(PadButton),
    /// One axis of a stick. HID counts down as positive on Y, like Linux.
    Stick(Control, Along),
    /// The D-pad as a hat.
    Hat,
}

/// A controller's elements, by usage page and usage, and what each is: worked out once, when it connects.
#[derive(Debug)]
pub struct Layout {
    roles: Vec<(u32, u32, Role)>,
}

impl Layout {
    /// The layout of a controller with these maker and product numbers and these elements (usage page and usage each).
    /// A trigger is read from its axis when the controller has one, else from its button in the map.
    pub fn new(vendor: u16, product: u16, elements: &[(u32, u32)]) -> Layout {
        let has_axis = |code: u16| {
            AXES.iter()
                .any(|(page, usage, each)| *each == code && elements.contains(&(*page, *usage)))
        };
        let triggers = trigger_axes(has_axis);
        let mut roles = Vec::new();
        for (page, usage, code) in AXES {
            if let Some((_, button)) = triggers.iter().find(|(axis, _)| *axis == code) {
                roles.push((page, usage, Role::Button(*button)));
            }
        }
        for (code, control, along) in stick_axes(has_axis) {
            if let Some((page, usage, _)) = AXES.iter().find(|(_, _, each)| *each == code) {
                roles.push((*page, *usage, Role::Stick(control, along)));
            }
        }
        for (number, button) in button_map(vendor, product) {
            let trigger_on_an_axis = triggers.iter().any(|(_, each)| each == button);
            if !trigger_on_an_axis {
                roles.push((PAGE_BUTTON, *number, Role::Button(*button)));
            }
        }
        for (page, usage, button) in FIXED_BUTTONS {
            roles.push((page, usage, Role::Button(button)));
        }
        roles.push((PAGE_GENERIC_DESKTOP, USAGE_HAT_SWITCH, Role::Hat));
        Layout { roles }
    }

    fn role(&self, page: u32, usage: u32) -> Option<Role> {
        let found = self
            .roles
            .iter()
            .find(|(each_page, each_usage, _)| *each_page == page && *each_usage == usage);
        found.map(|(_, _, role)| *role)
    }
}

/// One new value from macOS: its element's usage page and usage, the element's range, and the value.
#[derive(Clone, Copy, Debug)]
pub struct HidValue {
    pub page: u32,
    pub usage: u32,
    pub value: i32,
    pub minimum: i32,
    pub maximum: i32,
}

/// One controller read through HID: its layout and its reading so far.
pub struct HidPad {
    layout: Layout,
    reading: GamepadReading,
}

impl HidPad {
    pub fn new(layout: Layout) -> HidPad {
        HidPad {
            layout,
            reading: GamepadReading::default(),
        }
    }

    /// Takes in one value: the controller's reading now, or None when the value is none of its controls.
    pub fn apply(&mut self, input: &HidValue) -> Option<&GamepadReading> {
        let fraction = fraction_of_range(input.value, input.minimum, input.maximum).clamp(0.0, 1.0);
        match self.layout.role(input.page, input.usage)? {
            Role::Button(button) => self.set_button(button, fraction),
            Role::Stick(control, along) => self.set_stick(control, along, fraction * 2.0 - 1.0),
            Role::Hat => {
                let held = hat_directions(input.value, input.minimum, input.maximum);
                for (button, down) in DPAD.into_iter().zip(held) {
                    self.set_button(button, if down { 1.0 } else { 0.0 });
                }
            }
        }
        Some(&self.reading)
    }

    fn set_button(&mut self, button: PadButton, value: f32) {
        if let Some(slot) = BUTTONS.iter().position(|(_, each)| *each == button) {
            self.reading.buttons[slot] = value;
        }
    }

    /// `scaled` is from -1 to 1 with down positive, as HID gives it; a `GamepadReading` has up positive, like
    /// GameController, so Y is turned over here (and back again by `gc_bits::readings`).
    fn set_stick(&mut self, control: Control, along: Along, scaled: f32) {
        let stick = match control {
            Control::LeftStick => &mut self.reading.left_stick,
            Control::RightStick => &mut self.reading.right_stick,
            Control::LeftTrigger | Control::RightTrigger => return,
        };
        match along {
            Along::X => stick.0 = scaled,
            Along::Y => stick.1 = -scaled,
        }
    }
}

/// The D-pad's buttons, in the order of `HAT_POSITIONS`' columns.
const DPAD: [PadButton; 4] = [PadButton::Up, PadButton::Right, PadButton::Down, PadButton::Left];

/// Which of up, right, down and left each of a hat's eight positions holds, clockwise from up (HID Usage Tables, Hat
/// Switch).
const HAT_POSITIONS: [[bool; 4]; 8] = [
    [true, false, false, false],
    [true, true, false, false],
    [false, true, false, false],
    [false, true, true, false],
    [false, false, true, false],
    [false, false, true, true],
    [false, false, false, true],
    [true, false, false, true],
];

/// A hat with this many positions has no diagonals (each step is a quarter turn).
const FOUR_WAY_HAT: i64 = 4;

/// Which D-pad directions a hat's value holds, in the order of `DPAD`. A value outside the hat's range is its "null
/// state": nothing held.
fn hat_directions(value: i32, minimum: i32, maximum: i32) -> [bool; 4] {
    if value < minimum || value > maximum {
        return [false; 4];
    }
    let positions = i64::from(maximum) - i64::from(minimum) + 1;
    let step = (i64::from(value) - i64::from(minimum)) as usize;
    let position = if positions == FOUR_WAY_HAT { step * 2 } else { step };
    HAT_POSITIONS.get(position).copied().unwrap_or([false; 4])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::analog::Reading;
    use crate::gamepad::gc_bits::{changes, pressed, readings};

    /// The GameSir G7 Pro's maker and product numbers.
    const GAMESIR: u16 = 0x3537;
    const G7_PRO: u16 = 0x1022;

    /// The elements of a controller made for Android: the right stick on Z and Rz, the triggers on Brake and Accelerator.
    const ANDROID_STYLE: [(u32, u32); 7] = [
        (PAGE_GENERIC_DESKTOP, USAGE_X),
        (PAGE_GENERIC_DESKTOP, USAGE_Y),
        (PAGE_GENERIC_DESKTOP, USAGE_Z),
        (PAGE_GENERIC_DESKTOP, USAGE_RZ),
        (PAGE_SIMULATION, USAGE_BRAKE),
        (PAGE_SIMULATION, USAGE_ACCELERATOR),
        (PAGE_GENERIC_DESKTOP, USAGE_HAT_SWITCH),
    ];

    /// The elements of an Xbox-style HID controller: the right stick on Rx and Ry, the triggers on Z and Rz.
    const XBOX_STYLE: [(u32, u32); 6] = [
        (PAGE_GENERIC_DESKTOP, USAGE_X),
        (PAGE_GENERIC_DESKTOP, USAGE_Y),
        (PAGE_GENERIC_DESKTOP, USAGE_Z),
        (PAGE_GENERIC_DESKTOP, USAGE_RX),
        (PAGE_GENERIC_DESKTOP, USAGE_RY),
        (PAGE_GENERIC_DESKTOP, USAGE_RZ),
    ];

    fn value(page: u32, usage: u32, value: i32, minimum: i32, maximum: i32) -> HidValue {
        HidValue {
            page,
            usage,
            value,
            minimum,
            maximum,
        }
    }

    fn button(number: u32, down: bool) -> HidValue {
        value(PAGE_BUTTON, number, i32::from(down), 0, 1)
    }

    /// The names of the buttons held in a reading.
    fn held(reading: &GamepadReading) -> Vec<&'static str> {
        let down = pressed(reading, 0);
        changes(0, down)
            .into_iter()
            .map(|(button, _)| crate::gamepad::names::button_name(button))
            .collect()
    }

    fn g7_pro() -> HidPad {
        HidPad::new(Layout::new(GAMESIR, G7_PRO, &ANDROID_STYLE))
    }

    #[test]
    fn only_game_pads_and_joysticks_are_asked_for() {
        assert_eq!(MATCHED_USAGES, [0x05, 0x04]);
        for keyboard_mouse_or_keypad in [0x02, 0x06, 0x07] {
            assert!(!MATCHED_USAGES.contains(&keyboard_mouse_or_keypad));
        }
    }

    #[test]
    fn the_g7_pro_uses_the_default_map() {
        let mut pad = g7_pro();
        let pressed_alone = |pad: &mut HidPad, number| {
            pad.apply(&button(number, true));
            let names = held(&pad.reading);
            pad.apply(&button(number, false));
            names
        };
        assert_eq!(pressed_alone(&mut pad, 1), ["PadA"]);
        assert_eq!(pressed_alone(&mut pad, 2), ["PadB"]);
        assert_eq!(pressed_alone(&mut pad, 4), ["PadX"]);
        assert_eq!(pressed_alone(&mut pad, 5), ["PadY"]);
        assert_eq!(pressed_alone(&mut pad, 7), ["PadLB"]);
        assert_eq!(pressed_alone(&mut pad, 11), ["PadBack"]);
        assert_eq!(pressed_alone(&mut pad, 12), ["PadStart"]);
        assert_eq!(pressed_alone(&mut pad, 13), ["PadHome"]);
        assert_eq!(pressed_alone(&mut pad, 15), ["PadRS"]);
        assert!(pad.apply(&button(3, true)).is_none(), "button 3 is not mapped");
        assert!(pad.apply(&button(16, true)).is_none(), "nor is any past 15");
    }

    #[test]
    fn a_known_controller_gets_its_own_map() {
        let mut stadia = HidPad::new(Layout::new(0x18d1, 0x9400, &ANDROID_STYLE));
        stadia.apply(&button(3, true));
        assert_eq!(held(&stadia.reading), ["PadX"], "the Stadia controller's button 3");
    }

    #[test]
    fn triggers_on_brake_and_accelerator_replace_their_buttons() {
        let mut pad = g7_pro();
        assert!(
            pad.apply(&button(9, true)).is_none(),
            "the trigger is read from its axis"
        );
        let reading = *pad.apply(&value(PAGE_SIMULATION, USAGE_BRAKE, 128, 0, 255)).unwrap();
        assert_eq!(held(&reading), ["PadLT"]);
        let reading = *pad
            .apply(&value(PAGE_SIMULATION, USAGE_ACCELERATOR, 255, 0, 255))
            .unwrap();
        assert_eq!(held(&reading), ["PadLT", "PadRT"]);
    }

    #[test]
    fn a_trigger_presses_at_half_way_and_lets_go_below_four_tenths() {
        let mut pad = g7_pro();
        let mut trigger = |raw| *pad.apply(&value(PAGE_SIMULATION, USAGE_BRAKE, raw, 0, 255)).unwrap();
        let down = pressed(&trigger(128), 0);
        assert_eq!(changes(0, down), [(PadButton::LeftTrigger, true)]);
        assert_eq!(
            pressed(&trigger(110), down),
            down,
            "resting between the two stays pressed"
        );
        assert_eq!(
            changes(down, pressed(&trigger(101), down)),
            [(PadButton::LeftTrigger, false)]
        );
    }

    #[test]
    fn without_trigger_axes_the_trigger_buttons_count() {
        let sticks_only = [(PAGE_GENERIC_DESKTOP, USAGE_X), (PAGE_GENERIC_DESKTOP, USAGE_Y)];
        let mut pad = HidPad::new(Layout::new(GAMESIR, G7_PRO, &sticks_only));
        let reading = *pad.apply(&button(10, true)).unwrap();
        assert_eq!(held(&reading), ["PadRT"]);
    }

    #[test]
    fn up_is_up_and_right_is_right() {
        let mut pad = g7_pro();
        pad.apply(&value(PAGE_GENERIC_DESKTOP, USAGE_X, 255, 0, 255));
        pad.apply(&value(PAGE_GENERIC_DESKTOP, USAGE_Y, 0, 0, 255));
        pad.apply(&value(PAGE_GENERIC_DESKTOP, USAGE_Z, -32768, -32768, 32767));
        let reading = *pad
            .apply(&value(PAGE_GENERIC_DESKTOP, USAGE_RZ, 32767, -32768, 32767))
            .unwrap();
        let [left, right, _, _] = readings(&reading);
        assert_eq!(
            left,
            Reading::Stick(Control::LeftStick, 1.0, -1.0),
            "pushed up and right"
        );
        assert_eq!(
            right,
            Reading::Stick(Control::RightStick, -1.0, 1.0),
            "Z and Rz: left and down"
        );
    }

    #[test]
    fn an_xbox_style_controller_has_its_triggers_on_z_and_rz() {
        let mut pad = HidPad::new(Layout::new(GAMESIR, G7_PRO, &XBOX_STYLE));
        let reading = *pad
            .apply(&value(PAGE_GENERIC_DESKTOP, USAGE_RZ, 1023, 0, 1023))
            .unwrap();
        assert_eq!(held(&reading), ["PadRT"]);
        let reading = *pad.apply(&value(PAGE_GENERIC_DESKTOP, USAGE_RY, 0, 0, 65535)).unwrap();
        let [_, right, _, _] = readings(&reading);
        assert_eq!(
            right,
            Reading::Stick(Control::RightStick, 0.0, -1.0),
            "Ry is the right stick, pushed up"
        );
    }

    #[test]
    fn rocking_the_hat_releases_the_other_side() {
        let mut pad = g7_pro();
        let mut hat = |raw| {
            held(
                pad.apply(&value(PAGE_GENERIC_DESKTOP, USAGE_HAT_SWITCH, raw, 0, 7))
                    .unwrap(),
            )
        };
        assert_eq!(hat(6), ["PadLeft"]);
        assert_eq!(hat(1), ["PadUp", "PadRight"], "up and right");
        assert_eq!(hat(2), ["PadRight"]);
        assert!(hat(8).is_empty(), "outside the range: let go");
    }

    #[test]
    fn a_hat_counting_from_one_or_with_four_positions_is_read_too() {
        assert_eq!(hat_directions(0, 1, 8), [false; 4], "0 is its null state");
        assert_eq!(hat_directions(1, 1, 8), [true, false, false, false], "up");
        assert_eq!(
            hat_directions(3, 0, 3),
            [false, false, false, true],
            "a four-way hat's left"
        );
    }

    #[test]
    fn values_of_other_elements_are_not_controls() {
        let mut pad = g7_pro();
        assert!(
            pad.apply(&value(0xff00, 0x01, 5, 0, 255)).is_none(),
            "a maker's own page"
        );
        assert!(pad
            .apply(&value(PAGE_GENERIC_DESKTOP, USAGE_GAME_PAD, 1, 0, 1))
            .is_none());
    }
}
