//! Game controllers (docs/design/future-inputs.md; the plan: docs/proposals/controllers.md). Read with our own code, no
//! library (docs/decisions/0018-controllers-use-our-own-code.md).
//!
//! - `names`: our button list (`PadButton`) and the names the overlay gets (`PadA`, `PadLB`, …). Plain logic.
//! - `held`: which buttons are held, so none stays lit when its controller goes away. Plain logic.
//! - `xinput_bits`: XInput's button word and triggers -> pressed and released buttons. Plain logic.
//! - `xinput`: the Windows method (Raw Input wakes it, then it reads XInput; nothing polls).
//! - `evdev_bits`: what a Linux controller's events mean (buttons, the D-pad as a hat, triggers). Plain logic.
//! - `linux_devices`: the Linux method (the controllers in /dev/input, read-only; poll() wakes it).
//!
//! `start` picks the method for this system and sends the names into the keyboard's event stream, so the dispatcher, the
//! held keys and Pause work the same. Off by default (`inputs.gamepad.enabled`): the Bus starts and stops it
//! (`keyboard::Bus::set_gamepad`) and the command `set_gamepad_input` (commands/settings.rs) turns it on and off. macOS
//! has no method yet and says so.

use crate::keyboard::KeyEvent;
use std::sync::mpsc::Sender;

/// Whether a key name is a controller button (`PadA`, `PadLB`, … in docs/design/future-inputs.md §2). They arrive on the
/// keyboard's channel but prove nothing about keyboard capture, so `Bus::has_seen_keys` ignores them: otherwise a
/// controller press would hide the "keyboard access needed" notice on a Mac that was refused Input Monitoring.
pub fn is_controller_name(code: &str) -> bool {
    code.starts_with(CONTROLLER_PREFIX)
}

/// Every controller name starts with this (names.rs)
const CONTROLLER_PREFIX: &str = "Pad";

// Plain logic, built in every build so their tests always run; each is used by the method of one or two systems.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod evdev_bits;
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
mod held;
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
mod names;
#[cfg_attr(not(windows), allow(dead_code))]
mod xinput_bits;

#[cfg(target_os = "linux")]
mod linux_devices;
#[cfg(windows)]
mod xinput;

/// A running capture. `stop` ends its thread and lets go of everything it registered.
#[cfg(target_os = "linux")]
pub use linux_devices::Handle;
#[cfg(windows)]
pub use xinput::Handle;
#[cfg(not(any(windows, target_os = "linux")))]
pub struct Handle;
#[cfg(not(any(windows, target_os = "linux")))]
impl Handle {
    pub fn stop(self) {}
}

/// Starts the controller capture for this system, sending button names into `tx`. A system without a method yet says
/// so, so the settings window can show it and the setting stays off.
#[cfg(windows)]
pub fn start(tx: Sender<KeyEvent>) -> Result<Handle, String> {
    xinput::start(tx)
}
#[cfg(target_os = "linux")]
pub fn start(tx: Sender<KeyEvent>) -> Result<Handle, String> {
    linux_devices::start(tx)
}
#[cfg(not(any(windows, target_os = "linux")))]
pub fn start(_tx: Sender<KeyEvent>) -> Result<Handle, String> {
    Err("Controllers aren't available on this system yet.".into())
}

#[cfg(test)]
mod name_tests {
    use super::is_controller_name;

    #[cfg(not(any(windows, target_os = "linux")))]
    #[test]
    fn a_system_without_a_method_says_so() {
        let (tx, _rx) = std::sync::mpsc::channel();
        assert!(super::start(tx).is_err());
    }

    #[test]
    fn controller_buttons_are_told_apart_from_keys() {
        assert!(is_controller_name("PadA"));
        assert!(is_controller_name("PadLB"));
        assert!(!is_controller_name("KeyP"));
        assert!(!is_controller_name("PageUp"));
    }
}
