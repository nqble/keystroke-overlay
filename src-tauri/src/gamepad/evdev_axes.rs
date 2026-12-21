//! A Linux controller's sticks and triggers: which axes they are on, and their values scaled by the range each driver
//! gives (`absinfo`). The plain logic of the Linux method (gamepad/linux_devices.rs), built and tested in every build;
//! the event codes are in `evdev_bits.rs`.

use super::analog::Control;
use super::evdev_bits::{ABS_BRAKE, ABS_GAS, ABS_RX, ABS_RY, ABS_RZ, ABS_X, ABS_Y, ABS_Z};
use super::names::{PadButton, TRIGGER_PRESSED_PERCENT, TRIGGER_RELEASED_PERCENT};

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

/// Which way a stick axis goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Along {
    X,
    Y,
}

/// The axes of the two sticks. The right stick is on `ABS_RX`/`ABS_RY` (the Xbox and Sony drivers), or on `ABS_Z`/
/// `ABS_RZ` on many simple controllers (the same test as `trigger_axes`, the other way round).
pub fn stick_axes(has_axis: impl Fn(u16) -> bool) -> Vec<(u16, Control, Along)> {
    let right = if has_axis(ABS_RX) && has_axis(ABS_RY) {
        [ABS_RX, ABS_RY]
    } else {
        [ABS_Z, ABS_RZ]
    };
    let candidates = [
        (ABS_X, Control::LeftStick, Along::X),
        (ABS_Y, Control::LeftStick, Along::Y),
        (right[0], Control::RightStick, Along::X),
        (right[1], Control::RightStick, Along::Y),
    ];
    candidates.into_iter().filter(|(axis, _, _)| has_axis(*axis)).collect()
}

/// One stick axis and its range as the driver gives it.
#[derive(Debug)]
pub struct StickAxis {
    pub axis: u16,
    pub control: Control,
    pub along: Along,
    minimum: i32,
    maximum: i32,
}

impl StickAxis {
    pub fn new(axis: u16, control: Control, along: Along, minimum: i32, maximum: i32) -> StickAxis {
        StickAxis {
            axis,
            control,
            along,
            minimum,
            maximum,
        }
    }

    /// A value of the axis from -1 (left or up) to 1 (right or down).
    pub fn scaled(&self, value: i32) -> f32 {
        fraction_of_range(value, self.minimum, self.maximum) * 2.0 - 1.0
    }
}

/// One analog trigger and whether it is pressed, from the axis's range as the driver gives it.
#[derive(Debug)]
pub struct Trigger {
    pub axis: u16,
    pub button: PadButton,
    minimum: i32,
    maximum: i32,
    pressed_at: i32,
    released_below: i32,
    down: bool,
}

impl Trigger {
    pub fn new(axis: u16, button: PadButton, minimum: i32, maximum: i32) -> Trigger {
        Trigger {
            axis,
            button,
            minimum,
            maximum,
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

    /// How far the trigger is pressed, from 0 to 1.
    pub fn fraction(&self, value: i32) -> f32 {
        fraction_of_range(value, self.minimum, self.maximum)
    }
}

/// How far `value` is from `minimum` to `maximum`: 0 at the minimum, 1 at the maximum. A driver's empty range counts as
/// one step, so it never divides by zero.
pub fn fraction_of_range(value: i32, minimum: i32, maximum: i32) -> f32 {
    let range = (i64::from(maximum) - i64::from(minimum)).max(1) as f32;
    let from_minimum = (i64::from(value) - i64::from(minimum)) as f32;
    from_minimum / range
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
    use crate::gamepad::evdev_bits::ABS_HAT0X;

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
    fn the_right_stick_is_found_where_the_driver_puts_it() {
        let xbox = [ABS_X, ABS_Y, ABS_Z, ABS_RX, ABS_RY, ABS_RZ];
        let right: Vec<u16> = stick_axes(|axis| xbox.contains(&axis))
            .into_iter()
            .filter(|(_, control, _)| *control == Control::RightStick)
            .map(|(axis, _, _)| axis)
            .collect();
        assert_eq!(right, vec![ABS_RX, ABS_RY]);
        let simple = [ABS_X, ABS_Y, ABS_Z, ABS_RZ];
        assert_eq!(
            stick_axes(|axis| simple.contains(&axis)),
            vec![
                (ABS_X, Control::LeftStick, Along::X),
                (ABS_Y, Control::LeftStick, Along::Y),
                (ABS_Z, Control::RightStick, Along::X),
                (ABS_RZ, Control::RightStick, Along::Y),
            ]
        );
    }

    #[test]
    fn sticks_and_triggers_are_scaled_by_the_drivers_range() {
        let stick = StickAxis::new(ABS_X, Control::LeftStick, Along::X, -32768, 32767);
        assert_eq!(stick.scaled(-32768), -1.0);
        assert_eq!(stick.scaled(32767), 1.0);
        assert!(stick.scaled(0).abs() < 0.001, "the middle");
        let byte_stick = StickAxis::new(ABS_X, Control::LeftStick, Along::X, 0, 255);
        assert!(
            byte_stick.scaled(128).abs() < 0.01,
            "a stick from 0 to 255 has its middle at 128"
        );
        let trigger = Trigger::new(ABS_Z, PadButton::LeftTrigger, 0, 1023);
        assert_eq!(trigger.fraction(0), 0.0);
        assert_eq!(trigger.fraction(1023), 1.0);
    }

    #[test]
    fn a_range_as_wide_as_an_i32_does_not_overflow() {
        assert_eq!(fraction_of_range(i32::MIN, i32::MIN, i32::MAX), 0.0);
        assert_eq!(fraction_of_range(i32::MAX, i32::MIN, i32::MAX), 1.0);
        assert_eq!(fraction_of_range(5, 5, 5), 0.0, "an empty range");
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
