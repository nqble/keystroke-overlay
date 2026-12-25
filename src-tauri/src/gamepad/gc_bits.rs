//! What a macOS controller's buttons, sticks and triggers mean, as Apple's GameController framework gives them: the plain
//! logic of the macOS method (gamepad/macos.rs), with no Apple call in it, so it is built and tested in every build.
//!
//! GameController reads a controller through its "extended gamepad" profile (GCExtendedGamepad.h), which names the
//! buttons by place, like an Xbox controller: its A is the bottom face button on a PlayStation controller too. Each button
//! is a value from 0 to 1 and each stick an x and a y from -1 to 1, with **up** positive. When anything changes, macos.rs
//! reads the whole profile into a `GamepadReading`, and `Controllers` here turns it into presses, releases and moving
//! values for the one controller shown (the first connected, as on Windows and Linux).
//!
//! Controllers GameController doesn't list are read through HID instead (macos_hid.rs), which builds the same
//! `GamepadReading` (hid_bits.rs) and hands it to the same `Controllers`, so the rule of which one is shown is here
//! for both.

use super::analog::{AnalogState, Control, Reading};
use super::held::HeldButtons;
use super::names::{PadButton, TRIGGER_PRESSED_PERCENT, TRIGGER_RELEASED_PERCENT};
use super::Output;

/// The buttons of GameController's extended gamepad, by their names there, in the order of `BUTTONS`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GcButton {
    A,
    B,
    X,
    Y,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    /// `buttonOptions`: View / Select / Share. Not on every controller.
    Options,
    /// `buttonMenu`: Menu / Start / Options.
    Menu,
    /// `buttonHome`: not on every controller, and macOS may keep it for itself (macos.rs).
    Home,
    /// A stick pressed in. Not on every controller.
    LeftThumbstickButton,
    RightThumbstickButton,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
}

/// How many buttons a reading has.
pub const BUTTON_COUNT: usize = 17;

/// Each GameController button and ours, in the order of `GcButton` (a test checks), of `GamepadReading::buttons` and of
/// `Pressed`'s bits.
pub const BUTTONS: [(GcButton, PadButton); BUTTON_COUNT] = [
    (GcButton::A, PadButton::South),
    (GcButton::B, PadButton::East),
    (GcButton::X, PadButton::West),
    (GcButton::Y, PadButton::North),
    (GcButton::LeftShoulder, PadButton::LeftBumper),
    (GcButton::RightShoulder, PadButton::RightBumper),
    (GcButton::LeftTrigger, PadButton::LeftTrigger),
    (GcButton::RightTrigger, PadButton::RightTrigger),
    (GcButton::Options, PadButton::Back),
    (GcButton::Menu, PadButton::Start),
    (GcButton::Home, PadButton::Home),
    (GcButton::LeftThumbstickButton, PadButton::LeftStick),
    (GcButton::RightThumbstickButton, PadButton::RightStick),
    (GcButton::DpadUp, PadButton::Up),
    (GcButton::DpadDown, PadButton::Down),
    (GcButton::DpadLeft, PadButton::Left),
    (GcButton::DpadRight, PadButton::Right),
];

/// One reading of a controller, as GameController gives it: how far each button of `BUTTONS` is pressed, from 0 to 1 (a
/// button the controller doesn't have reads 0), and each stick's x and y from -1 to 1 with up positive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GamepadReading {
    pub buttons: [f32; BUTTON_COUNT],
    pub left_stick: (f32, f32),
    pub right_stick: (f32, f32),
}

/// The buttons down at one reading: bit `i` is `BUTTONS[i]`.
pub type Pressed = u32;

/// From half way a button counts as pressed, and below 0.4 as released again (names.rs). GameController gives plain
/// buttons as 0 or 1, so only the triggers ever rest between the two.
const PRESSED_AT: f32 = TRIGGER_PRESSED_PERCENT as f32 / 100.0;
const RELEASED_BELOW: f32 = TRIGGER_RELEASED_PERCENT as f32 / 100.0;

/// The buttons down now, from a reading and what was down `before` (a trigger needs it to not flicker).
pub fn pressed(reading: &GamepadReading, before: Pressed) -> Pressed {
    let mut now = 0;
    for (index, value) in reading.buttons.iter().enumerate() {
        let bit: Pressed = 1 << index;
        let threshold = if before & bit != 0 { RELEASED_BELOW } else { PRESSED_AT };
        if *value >= threshold {
            now |= bit;
        }
    }
    now
}

/// The buttons that changed, each with whether it is now down.
pub fn changes(before: Pressed, now: Pressed) -> Vec<(PadButton, bool)> {
    let changed = before ^ now;
    let mut list = Vec::new();
    for (index, (_, button)) in BUTTONS.iter().enumerate() {
        let bit: Pressed = 1 << index;
        if changed & bit != 0 {
            list.push((*button, now & bit != 0));
        }
    }
    list
}

/// A reading's sticks and triggers for the overlay: sticks with down positive (GameController counts up as positive, so
/// y is turned over, as for XInput), triggers from 0 to 1 as they are.
pub fn readings(reading: &GamepadReading) -> [Reading; 4] {
    let (left_x, left_y) = reading.left_stick;
    let (right_x, right_y) = reading.right_stick;
    [
        Reading::Stick(Control::LeftStick, left_x, -left_y),
        Reading::Stick(Control::RightStick, right_x, -right_y),
        Reading::Trigger(Control::LeftTrigger, reading.buttons[GcButton::LeftTrigger as usize]),
        Reading::Trigger(Control::RightTrigger, reading.buttons[GcButton::RightTrigger as usize]),
    ]
}

/// Where a controller is read from: GameController, or the HID fallback (macos_hid.rs).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    GameController,
    Hid,
}

/// One connected controller, with its buttons down at its last reading.
struct Connected {
    number: usize,
    source: Source,
    pressed: Pressed,
}

/// The connected controllers and what the overlay shows of one of them. macos.rs and macos_hid.rs give each controller
/// a number from `connect` and pass on its readings; this decides what is sent.
#[derive(Default)]
pub struct Controllers {
    /// In the order they connected.
    connected: Vec<Connected>,
    /// The number the next controller gets: never reused while the capture runs.
    next_number: usize,
    held: HeldButtons,
    analog: AnalogState,
}

impl Controllers {
    /// A controller connected: its number. If it is shown instead of the one shown so far (`shown`), that one lets go.
    pub fn connect(&mut self, source: Source, output: &Output) -> usize {
        let shown_before = self.shown();
        let number = self.next_number;
        self.next_number += 1;
        self.connected.push(Connected {
            number,
            source,
            pressed: 0,
        });
        if shown_before.is_some() && self.shown() != shown_before {
            self.let_go(output);
        }
        number
    }

    /// A new reading of a controller. Only the shown one's presses and values are sent; a release on any is passed to
    /// `HeldButtons`, which lets go only of a button it holds.
    pub fn reading(&mut self, number: usize, reading: &GamepadReading, output: &Output) {
        let shown = self.shown() == Some(number);
        let Some(entry) = self.connected.iter_mut().find(|each| each.number == number) else {
            return;
        };
        let before = entry.pressed;
        let now = pressed(reading, before);
        entry.pressed = now;
        let mut events = Vec::new();
        for (button, down) in changes(before, now) {
            if !down {
                events.extend(self.held.release(number, button));
            } else if shown {
                events.extend(self.held.press(number, button));
            }
        }
        output.send_keys(events);
        if shown {
            let values = readings(reading);
            output.send_analog(values.into_iter().filter_map(|value| self.analog.apply(value)));
        }
    }

    /// A controller went away: if it was the one shown, nothing of it stays lit or pushed, and the next one is shown.
    pub fn disconnect(&mut self, number: usize, output: &Output) {
        let was_shown = self.shown() == Some(number);
        self.connected.retain(|each| each.number != number);
        output.send_keys(self.held.disconnected(number));
        if was_shown {
            output.send_analog(self.analog.center_all());
        }
    }

    /// The capture stops: let go of every button and stick.
    pub fn stop(&mut self, output: &Output) {
        self.connected.clear();
        self.let_go(output);
    }

    fn let_go(&mut self, output: &Output) {
        output.send_keys(self.held.release_all());
        output.send_analog(self.analog.center_all());
    }

    /// The number of the controller shown: the first GameController lists, else the first read through HID. A
    /// controller GameController supports can show up in HID too (an MFi controller, say), and its HID copy would be
    /// read with a guessed button map; putting GameController's first means that copy is never the one shown, whatever
    /// order the two arrive in. (hid_maps.rs also skips the makers GameController reads.)
    fn shown(&self) -> Option<usize> {
        let listed = self.connected.iter().find(|each| each.source == Source::GameController);
        listed.or(self.connected.first()).map(|each| each.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::analog::AnalogEvent;
    use crate::gamepad::names::button_name;
    use crate::keyboard::KeyEvent;
    use std::sync::mpsc::Receiver;

    /// An output for tests, and the two streams it sends into.
    fn test_output() -> (Output, Receiver<KeyEvent>, Receiver<AnalogEvent>) {
        let (keys, key_stream) = std::sync::mpsc::channel();
        let (analog, analog_stream) = std::sync::mpsc::channel();
        (Output { keys, analog }, key_stream, analog_stream)
    }

    fn keys_sent(stream: &Receiver<KeyEvent>) -> Vec<(bool, &'static str)> {
        stream.try_iter().map(|event| (event.down, event.code)).collect()
    }

    /// A reading with these buttons fully pressed and the sticks at rest.
    fn with_buttons(buttons: &[GcButton]) -> GamepadReading {
        let mut reading = GamepadReading::default();
        for button in buttons {
            reading.buttons[*button as usize] = 1.0;
        }
        reading
    }

    #[test]
    fn the_table_follows_the_order_of_gc_button() {
        for (index, (button, _)) in BUTTONS.iter().enumerate() {
            assert_eq!(*button as usize, index, "{button:?}");
        }
    }

    #[test]
    fn every_button_has_its_name_once() {
        let mut names: Vec<&str> = BUTTONS.iter().map(|(_, button)| button_name(*button)).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), BUTTON_COUNT, "the 17 names of names.rs, each once");
    }

    #[test]
    fn buttons_are_named_by_place_like_an_xbox_controller() {
        let name = |wanted: GcButton| {
            let (_, button) = BUTTONS.iter().find(|(each, _)| *each == wanted).unwrap();
            button_name(*button)
        };
        assert_eq!(
            name(GcButton::A),
            "PadA",
            "the bottom face button, Cross on PlayStation"
        );
        assert_eq!(name(GcButton::Y), "PadY");
        assert_eq!(name(GcButton::Options), "PadBack");
        assert_eq!(name(GcButton::Menu), "PadStart");
        assert_eq!(name(GcButton::Home), "PadHome");
        assert_eq!(name(GcButton::DpadLeft), "PadLeft");
    }

    #[test]
    fn a_press_and_a_release_are_seen() {
        let down = pressed(&with_buttons(&[GcButton::A]), 0);
        assert_eq!(changes(0, down), vec![(PadButton::South, true)]);
        let up = pressed(&GamepadReading::default(), down);
        assert_eq!(changes(down, up), vec![(PadButton::South, false)]);
        assert!(changes(up, pressed(&GamepadReading::default(), up)).is_empty());
    }

    #[test]
    fn a_trigger_presses_at_half_way_and_lets_go_below_four_tenths() {
        let mut reading = GamepadReading::default();
        let trigger = GcButton::LeftTrigger as usize;
        reading.buttons[trigger] = 0.49;
        assert_eq!(pressed(&reading, 0), 0, "just under half way is not pressed");
        reading.buttons[trigger] = 0.5;
        let down = pressed(&reading, 0);
        assert_eq!(changes(0, down), vec![(PadButton::LeftTrigger, true)]);
        reading.buttons[trigger] = 0.45;
        assert_eq!(pressed(&reading, down), down, "resting between the two stays pressed");
        reading.buttons[trigger] = 0.4;
        assert_eq!(pressed(&reading, down), down);
        reading.buttons[trigger] = 0.39;
        assert_eq!(
            changes(down, pressed(&reading, down)),
            vec![(PadButton::LeftTrigger, false)]
        );
    }

    #[test]
    fn sticks_turn_over_y_and_triggers_stay_as_they_are() {
        let mut reading = with_buttons(&[GcButton::RightTrigger]);
        reading.left_stick = (1.0, 1.0);
        reading.right_stick = (-0.5, -1.0);
        reading.buttons[GcButton::LeftTrigger as usize] = 0.25;
        let [left, right, left_trigger, right_trigger] = readings(&reading);
        assert_eq!(left, Reading::Stick(Control::LeftStick, 1.0, -1.0), "up and right");
        assert_eq!(
            right,
            Reading::Stick(Control::RightStick, -0.5, 1.0),
            "down and a little left"
        );
        assert_eq!(left_trigger, Reading::Trigger(Control::LeftTrigger, 0.25));
        assert_eq!(right_trigger, Reading::Trigger(Control::RightTrigger, 1.0));
    }

    #[test]
    fn only_the_first_controller_is_shown() {
        let (output, keys, analog) = test_output();
        let mut controllers = Controllers::default();
        let first = controllers.connect(Source::GameController, &output);
        let second = controllers.connect(Source::GameController, &output);
        let mut pushed = with_buttons(&[GcButton::B]);
        pushed.left_stick = (1.0, 0.0);
        controllers.reading(second, &pushed, &output);
        assert!(keys_sent(&keys).is_empty(), "the second controller is not shown");
        assert!(analog.try_recv().is_err());
        controllers.reading(first, &with_buttons(&[GcButton::A]), &output);
        assert_eq!(keys_sent(&keys), [(true, "PadA")]);
    }

    #[test]
    fn unplugging_the_shown_controller_lets_go_and_shows_the_next() {
        let (output, keys, analog) = test_output();
        let mut controllers = Controllers::default();
        let first = controllers.connect(Source::GameController, &output);
        let second = controllers.connect(Source::GameController, &output);
        let mut pushed = with_buttons(&[GcButton::LeftShoulder]);
        pushed.right_stick = (0.0, 1.0);
        controllers.reading(first, &pushed, &output);
        assert_eq!(keys_sent(&keys), [(true, "PadLB")]);
        let moved = analog.try_recv().unwrap();
        assert_eq!((moved.control, moved.y), (Control::RightStick, -100), "pushed up");
        controllers.disconnect(first, &output);
        assert_eq!(keys_sent(&keys), [(false, "PadLB")]);
        let centered = analog.try_recv().unwrap();
        assert_eq!((centered.control, centered.x, centered.y), (Control::RightStick, 0, 0));
        controllers.reading(second, &with_buttons(&[GcButton::X]), &output);
        assert_eq!(keys_sent(&keys), [(true, "PadX")], "the next controller is shown now");
    }

    #[test]
    fn a_controller_game_controller_lists_comes_before_one_read_through_hid() {
        let (output, keys, _analog) = test_output();
        let mut controllers = Controllers::default();
        let through_hid = controllers.connect(Source::Hid, &output);
        controllers.reading(through_hid, &with_buttons(&[GcButton::A]), &output);
        assert_eq!(
            keys_sent(&keys),
            [(true, "PadA")],
            "shown while GameController lists none"
        );
        let listed = controllers.connect(Source::GameController, &output);
        assert_eq!(keys_sent(&keys), [(false, "PadA")], "the one shown before lets go");
        controllers.reading(through_hid, &with_buttons(&[GcButton::X]), &output);
        controllers.reading(listed, &with_buttons(&[GcButton::B]), &output);
        assert_eq!(keys_sent(&keys), [(true, "PadB")], "only GameController's is shown");
        controllers.disconnect(listed, &output);
        assert_eq!(keys_sent(&keys), [(false, "PadB")]);
        controllers.reading(through_hid, &with_buttons(&[GcButton::Y]), &output);
        assert_eq!(keys_sent(&keys), [(true, "PadY")], "the HID one is shown again");
    }

    #[test]
    fn stopping_lets_go_of_everything() {
        let (output, keys, analog) = test_output();
        let mut controllers = Controllers::default();
        let only = controllers.connect(Source::GameController, &output);
        let mut pushed = with_buttons(&[GcButton::Home, GcButton::DpadUp]);
        pushed.buttons[GcButton::RightTrigger as usize] = 0.7;
        controllers.reading(only, &pushed, &output);
        assert_eq!(keys_sent(&keys), [(true, "PadRT"), (true, "PadHome"), (true, "PadUp")]);
        assert_eq!(analog.try_iter().count(), 1, "the trigger's value");
        controllers.stop(&output);
        assert_eq!(
            keys_sent(&keys),
            [(false, "PadRT"), (false, "PadHome"), (false, "PadUp")]
        );
        let released = analog.try_recv().unwrap();
        assert_eq!((released.control, released.x), (Control::RightTrigger, 0));
        controllers.reading(only, &pushed, &output);
        assert!(keys_sent(&keys).is_empty(), "a reading after the stop is ignored");
    }
}
