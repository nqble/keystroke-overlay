//! Game controllers (docs/design/future-inputs.md; the plan: docs/proposals/controllers.md). Read with our own code, no
//! library (docs/decisions/0018-controllers-use-our-own-code.md).
//!
//! - `analog`: sticks and triggers as moving values (dead zone, rounding, at most ~60 a second). Plain logic.
//! - `names`: our button list (`PadButton`) and the names the overlay gets (`PadA`, `PadLB`, …). Plain logic.
//! - `held`: which buttons are held, so none stays lit when its controller goes away. Plain logic.
//! - `xinput_bits`: XInput's button word and triggers -> pressed and released buttons. Plain logic.
//! - `xinput`: the Windows method (Raw Input wakes it, then it reads XInput; nothing polls).
//! - `evdev_bits`: what a Linux controller's events mean (buttons, the D-pad as a hat). Plain logic.
//! - `evdev_axes`: a Linux controller's sticks and triggers, scaled by the driver's range. Plain logic.
//! - `linux_devices`: the Linux method (the controllers in /dev/input, read-only; poll() wakes it).
//! - `gc_bits`: what Apple's GameController gives for a controller (buttons, sticks, triggers), and which is shown. Plain
//!   logic.
//! - `macos`: the macOS method (GameController calls a handler on a dispatch queue of ours; nothing polls).
//! - `hid_bits`: what a macOS controller's HID values mean (buttons, sticks, triggers, the D-pad as a hat), for the
//!   controllers GameController doesn't list. Plain logic.
//! - `hid_maps`: which HID button number is which button, per controller, and which controllers are read through HID.
//!   Plain data.
//! - `macos_hid`: macOS's HID fallback (an IOHIDManager on a run-loop thread of ours; nothing polls), started and
//!   stopped by `macos`.
//!
//! `start` picks the method for this system and sends the names into the keyboard's event stream, so the dispatcher, the
//! held keys and Pause work the same. Stick and trigger values go into a stream of their own (`Output::analog`), which
//! `keyboard::Bus` throttles (`analog::dispatch`) and the server sends as `a` messages. Off by default (`inputs.gamepad.enabled`): the Bus starts and stops it
//! (`keyboard::Bus::set_gamepad`) and the command `set_gamepad_input` (commands/settings.rs) turns it on and off. Other
//! systems have no method yet and say so.

use crate::keyboard::KeyEvent;
use std::sync::mpsc::Sender;

pub use analog::AnalogEvent;

/// Whether a key name is a controller button (`PadA`, `PadLB`, … in docs/design/future-inputs.md §2). They arrive on the
/// keyboard's channel but prove nothing about keyboard capture, so `Bus::has_seen_keys` ignores them: otherwise a
/// controller press would hide the "keyboard access needed" notice on a Mac that was refused Input Monitoring.
pub fn is_controller_name(code: &str) -> bool {
    code.starts_with(CONTROLLER_PREFIX)
}

/// Every controller name starts with this (names.rs)
const CONTROLLER_PREFIX: &str = "Pad";

// Plain logic, built in every build so their tests always run; each is used by the method of one or more systems.
pub mod analog;
// The macOS HID fallback uses only part of these two (hid_bits.rs), so the rest is unused there.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod evdev_axes;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod evdev_bits;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod gc_bits;
#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
mod held;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod hid_bits;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod hid_maps;
#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
mod names;
#[cfg_attr(not(windows), allow(dead_code))]
mod xinput_bits;

#[cfg(target_os = "linux")]
mod linux_devices;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_hid;
#[cfg(windows)]
mod xinput;

/// A running capture. `stop` ends it and lets go of everything it registered.
#[cfg(target_os = "linux")]
pub use linux_devices::Handle;
#[cfg(target_os = "macos")]
pub use macos::Handle;
#[cfg(windows)]
pub use xinput::Handle;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub struct Handle;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
impl Handle {
    pub fn stop(self) {}
}

/// Where a reader sends what it reads: button names into the keyboard's stream, stick and trigger values into theirs.
#[derive(Clone)]
pub struct Output {
    pub keys: Sender<KeyEvent>,
    pub analog: Sender<AnalogEvent>,
}

#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
impl Output {
    fn send_keys(&self, events: Vec<KeyEvent>) {
        for event in events {
            let _ = self.keys.send(event);
        }
    }

    fn send_analog(&self, events: impl IntoIterator<Item = AnalogEvent>) {
        for event in events {
            let _ = self.analog.send(event);
        }
    }
}

/// Starts the controller capture for this system, sending to `output`. A system without a method yet says
/// so, so the settings window can show it and the setting stays off.
#[cfg(windows)]
pub fn start(output: Output) -> Result<Handle, String> {
    xinput::start(output)
}
#[cfg(target_os = "linux")]
pub fn start(output: Output) -> Result<Handle, String> {
    linux_devices::start(output)
}
#[cfg(target_os = "macos")]
pub fn start(output: Output) -> Result<Handle, String> {
    macos::start(output)
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn start(_output: Output) -> Result<Handle, String> {
    Err("Controllers aren't available on this system yet.".into())
}

#[cfg(test)]
mod name_tests {
    use super::is_controller_name;

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    #[test]
    fn a_system_without_a_method_says_so() {
        let output = super::Output {
            keys: std::sync::mpsc::channel().0,
            analog: std::sync::mpsc::channel().0,
        };
        assert!(super::start(output).is_err());
    }

    #[test]
    fn controller_buttons_are_told_apart_from_keys() {
        assert!(is_controller_name("PadA"));
        assert!(is_controller_name("PadLB"));
        assert!(!is_controller_name("KeyP"));
        assert!(!is_controller_name("PageUp"));
    }
}
