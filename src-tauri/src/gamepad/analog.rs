//! Sticks and triggers as moving values (docs/design/future-inputs.md §3, the `a` message): plain logic shared by every
//! system's reader, built and tested in every build.
//!
//! - `Reading` is what a reader measured, already scaled: a stick from -1 to 1 (right and down positive), a trigger from
//!   0 to 1.
//! - `AnalogState` keeps the last value sent for each control and turns a reading into an `AnalogEvent` only when the
//!   rounded value changed. A stick resting near the middle counts as centered (`STICK_DEADZONE`), so a controller
//!   lying on the desk sends nothing.
//! - `Throttle` and `dispatch` sit between the readers and the overlays (`keyboard::Bus` runs them): each control is
//!   sent at most once every `MIN_GAP`, and its last value is always sent, a moment later.
//!
//! Values are kept in hundredths (`i8`), the 2 decimals the protocol sends, so "changed" is an exact comparison.
//! On a system with no controller reader yet (any but Windows, Linux and macOS) nothing makes readings, so the
//! reader-side parts are marked `allow(dead_code)` there, as in `gamepad/mod.rs`.

use serde_json::{json, Value};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// The four moving controls, with the names the overlay gets.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control {
    LeftStick,
    RightStick,
    LeftTrigger,
    RightTrigger,
}

const CONTROLS: [Control; 4] = [
    Control::LeftStick,
    Control::RightStick,
    Control::LeftTrigger,
    Control::RightTrigger,
];

impl Control {
    pub fn name(self) -> &'static str {
        match self {
            Control::LeftStick => "PadStickL",
            Control::RightStick => "PadStickR",
            Control::LeftTrigger => "PadLT",
            Control::RightTrigger => "PadRT",
        }
    }

    fn is_stick(self) -> bool {
        matches!(self, Control::LeftStick | Control::RightStick)
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// What a reader measured, scaled: a stick's x and y from -1 to 1 (right and down positive), a trigger from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reading {
    Stick(Control, f32, f32),
    Trigger(Control, f32),
}

/// One control's new value, in hundredths. A trigger's value is `x`; its `y` is always 0.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AnalogEvent {
    pub control: Control,
    pub x: i8,
    pub y: i8,
}

impl AnalogEvent {
    #[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
    fn centered(control: Control) -> AnalogEvent {
        AnalogEvent { control, x: 0, y: 0 }
    }

    fn is_centered(&self) -> bool {
        self.x == 0 && self.y == 0
    }

    /// The `a` message of docs/PROTOCOL.md: `{"t":"a","k":"PadStickL","x":0.42,"y":-1}` or `{"t":"a","k":"PadRT","v":0.8}`.
    pub fn to_json(self) -> Value {
        let name = self.control.name();
        if self.control.is_stick() {
            json!({ "t": "a", "k": name, "x": decimal(self.x), "y": decimal(self.y) })
        } else {
            json!({ "t": "a", "k": name, "v": decimal(self.x) })
        }
    }
}

fn decimal(hundredths: i8) -> f64 {
    f64::from(hundredths) / HUNDRED
}

const HUNDRED: f64 = 100.0;

/// How far a stick must leave the middle before it counts as moved: most sticks rest a little off center, and XInput's
/// own suggestion is about 0.24 of the way. Inside it the stick is sent as centered.
#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
const STICK_DEADZONE: f32 = 0.2;

/// A value from -1 to 1 (or 0 to 1) as hundredths, clamped so a driver's out-of-range value can't overflow.
#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
fn hundredths(value: f32) -> i8 {
    (value.clamp(-1.0, 1.0) * 100.0).round() as i8
}

/// The last value sent for each control of the shown controller.
#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
#[derive(Default)]
pub struct AnalogState {
    sent: [(i8, i8); 4],
}

#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
impl AnalogState {
    /// The event for a reading, or None when its rounded value is the one already sent.
    pub fn apply(&mut self, reading: Reading) -> Option<AnalogEvent> {
        let event = match reading {
            Reading::Stick(control, x, y) if x.hypot(y) < STICK_DEADZONE => AnalogEvent::centered(control),
            Reading::Stick(control, x, y) => AnalogEvent {
                control,
                x: hundredths(x),
                y: hundredths(y),
            },
            Reading::Trigger(control, value) => AnalogEvent {
                control,
                x: hundredths(value.max(0.0)),
                y: 0,
            },
        };
        let sent = &mut self.sent[event.control.index()];
        if *sent == (event.x, event.y) {
            return None;
        }
        *sent = (event.x, event.y);
        Some(event)
    }

    /// The controller went away or capture stops: every control that isn't at rest goes back to rest.
    pub fn center_all(&mut self) -> Vec<AnalogEvent> {
        let mut events = Vec::new();
        for control in CONTROLS {
            let sent = &mut self.sent[control.index()];
            if *sent != (0, 0) {
                *sent = (0, 0);
                events.push(AnalogEvent::centered(control));
            }
        }
        events
    }
}

/// Each control is sent at most this often (about 60 times a second, future-inputs.md §3); OBS draws no faster.
pub const MIN_GAP: Duration = Duration::from_millis(16);

/// Holds back a control's value that comes sooner than `MIN_GAP` after the last one sent, and sends the newest held
/// value once the gap has passed, so the overlay always ends on the stick's real place.
#[derive(Default)]
pub struct Throttle {
    last_sent: [Option<Instant>; 4],
    held_back: [Option<AnalogEvent>; 4],
}

impl Throttle {
    /// A new value: Some when it may be sent now, None when it is held back.
    pub fn offer(&mut self, event: AnalogEvent, now: Instant) -> Option<AnalogEvent> {
        let index = event.control.index();
        let may_send = self.last_sent[index].is_none_or(|last| now.duration_since(last) >= MIN_GAP);
        if !may_send {
            self.held_back[index] = Some(event);
            return None;
        }
        self.last_sent[index] = Some(now);
        self.held_back[index] = None;
        Some(event)
    }

    /// When the first held-back value may be sent, or None when nothing is held back (then nothing needs a timer).
    pub fn next_due(&self) -> Option<Instant> {
        let mut due: Option<Instant> = None;
        for index in 0..CONTROLS.len() {
            if self.held_back[index].is_none() {
                continue;
            }
            let at = self.last_sent[index].map_or_else(Instant::now, |last| last + MIN_GAP);
            due = Some(due.map_or(at, |earlier| earlier.min(at)));
        }
        due
    }

    /// Every held-back value, gap or not.
    fn take_all(&mut self) -> Vec<AnalogEvent> {
        self.held_back.iter_mut().filter_map(Option::take).collect()
    }

    /// The held-back values whose gap has passed.
    pub fn take_due(&mut self, now: Instant) -> Vec<AnalogEvent> {
        let mut events = Vec::new();
        for index in 0..CONTROLS.len() {
            let due = self.last_sent[index].is_none_or(|last| now.duration_since(last) >= MIN_GAP);
            if !due {
                continue;
            }
            if let Some(event) = self.held_back[index].take() {
                self.last_sent[index] = Some(now);
                events.push(event);
            }
        }
        events
    }
}

/// Passes the readers' values to `forward`, throttled, until every sender is gone. It blocks with no timer while nothing
/// is held back, so it costs nothing at idle; a timer runs only for the moment a value waits for its gap.
pub fn dispatch(values: Receiver<AnalogEvent>, forward: impl Fn(AnalogEvent)) {
    let mut throttle = Throttle::default();
    loop {
        let received = match throttle.next_due() {
            None => values.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(due) => values.recv_timeout(due.saturating_duration_since(Instant::now())),
        };
        let event = match received {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                // the readers are gone: nothing newer can come, so the held-back values go now
                throttle.take_all().into_iter().for_each(&forward);
                break;
            }
        };
        if let Some(sendable) = event.and_then(|event| throttle.offer(event, Instant::now())) {
            forward(sendable);
        }
        for due in throttle.take_due(Instant::now()) {
            forward(due);
        }
    }
}

/// The values to send to an overlay that connects or falls behind (with `snap`): every control not at rest.
pub fn not_at_rest(last: &[AnalogEvent]) -> Vec<Value> {
    last.iter()
        .filter(|event| !event.is_centered())
        .map(|event| event.to_json())
        .collect()
}

/// Remembers the last value of each control, for `not_at_rest`.
pub fn remember(last: &mut Vec<AnalogEvent>, event: AnalogEvent) {
    last.retain(|old| old.control != event.control);
    last.push(event);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_follow_the_protocol() {
        let stick = AnalogEvent {
            control: Control::LeftStick,
            x: 42,
            y: -100,
        };
        assert_eq!(
            stick.to_json().to_string(),
            r#"{"k":"PadStickL","t":"a","x":0.42,"y":-1.0}"#
        );
        let trigger = AnalogEvent {
            control: Control::RightTrigger,
            x: 80,
            y: 0,
        };
        assert_eq!(trigger.to_json().to_string(), r#"{"k":"PadRT","t":"a","v":0.8}"#);
    }

    #[test]
    fn only_a_changed_rounded_value_is_sent() {
        let mut state = AnalogState::default();
        let first = state.apply(Reading::Stick(Control::RightStick, 0.501, 0.3));
        assert_eq!((first.unwrap().x, first.unwrap().y), (50, 30));
        assert_eq!(
            state.apply(Reading::Stick(Control::RightStick, 0.499, 0.3)),
            None,
            "the same after rounding"
        );
        assert!(state.apply(Reading::Trigger(Control::LeftTrigger, 0.25)).is_some());
    }

    #[test]
    fn a_stick_resting_near_the_middle_sends_nothing() {
        let mut state = AnalogState::default();
        assert_eq!(state.apply(Reading::Stick(Control::LeftStick, 0.1, -0.12)), None);
        assert!(state.apply(Reading::Stick(Control::LeftStick, 0.9, 0.0)).is_some());
        let back = state.apply(Reading::Stick(Control::LeftStick, 0.05, 0.0)).unwrap();
        assert_eq!((back.x, back.y), (0, 0), "let go: back to the middle");
    }

    #[test]
    fn values_are_clamped() {
        let mut state = AnalogState::default();
        let event = state.apply(Reading::Stick(Control::LeftStick, -3.0, 2.0)).unwrap();
        assert_eq!((event.x, event.y), (-100, 100));
        let trigger = state.apply(Reading::Trigger(Control::RightTrigger, -0.5));
        assert_eq!(trigger, None, "a trigger below 0 is at rest, as already sent");
    }

    #[test]
    fn centering_sends_only_the_controls_not_at_rest() {
        let mut state = AnalogState::default();
        state.apply(Reading::Stick(Control::LeftStick, 1.0, 0.0));
        state.apply(Reading::Trigger(Control::RightTrigger, 0.7));
        let centered: Vec<Control> = state.center_all().iter().map(|event| event.control).collect();
        assert_eq!(centered, vec![Control::LeftStick, Control::RightTrigger]);
        assert!(state.center_all().is_empty());
    }

    fn event(control: Control, x: i8) -> AnalogEvent {
        AnalogEvent { control, x, y: 0 }
    }

    #[test]
    fn the_throttle_holds_back_a_fast_value_and_sends_the_newest_after_the_gap() {
        let mut throttle = Throttle::default();
        let start = Instant::now();
        assert!(throttle.offer(event(Control::LeftTrigger, 10), start).is_some());
        assert!(
            throttle.offer(event(Control::RightTrigger, 10), start).is_some(),
            "each control has its own gap"
        );
        assert!(throttle.offer(event(Control::LeftTrigger, 20), start).is_none());
        assert!(throttle.offer(event(Control::LeftTrigger, 30), start).is_none());
        assert_eq!(throttle.next_due(), Some(start + MIN_GAP));
        assert!(throttle.take_due(start + MIN_GAP / 2).is_empty(), "not yet");
        assert_eq!(
            throttle.take_due(start + MIN_GAP),
            vec![event(Control::LeftTrigger, 30)]
        );
        assert_eq!(throttle.next_due(), None, "nothing held back: no timer");
    }

    #[test]
    fn the_dispatcher_ends_on_the_last_value() {
        let (sender, values) = std::sync::mpsc::channel();
        for x in 1..=50 {
            sender.send(event(Control::LeftTrigger, x)).unwrap();
        }
        drop(sender);
        let sent = std::sync::Mutex::new(Vec::new());
        dispatch(values, |event| sent.lock().unwrap().push(event.x));
        let sent = sent.into_inner().unwrap();
        assert_eq!(sent.first(), Some(&1));
        assert_eq!(sent.last(), Some(&50), "the last value is never lost");
        assert!(sent.len() < 50, "fast values were held back");
    }

    #[test]
    fn a_new_overlay_gets_the_controls_not_at_rest() {
        let mut last = Vec::new();
        remember(&mut last, event(Control::LeftTrigger, 40));
        remember(&mut last, event(Control::LeftTrigger, 0));
        remember(&mut last, event(Control::RightTrigger, 70));
        assert_eq!(not_at_rest(&last), vec![event(Control::RightTrigger, 70).to_json()]);
    }
}
