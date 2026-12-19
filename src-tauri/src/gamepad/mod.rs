//! Game controllers (docs/design/future-inputs.md; the plan: docs/proposals/controllers.md). Read with our own code, no
//! library (docs/decisions/0018-controllers-use-our-own-code.md).
//!
//! - `names`: our button list (`PadButton`) and the names the overlay gets (`PadA`, `PadLB`, …). Plain logic.
//! - `held`: which buttons are held, so none stays lit when its controller goes away. Plain logic.
//! - `xinput_bits`: XInput's button word and triggers -> pressed and released buttons. Plain logic.
//! - `xinput`: the Windows method (Raw Input wakes it, then it reads XInput; nothing polls).
//!
//! The plain-logic files are built and tested on every system. For now the Windows method is a trial: it is built only
//! with the cargo feature `gamepad-xinput` and starts only with KEYOVERLAY_GAMEPAD=xinput (docs/DEBUGGING.md).

/// Whether a key name is a controller button (`PadA`, `PadLB`, … in docs/design/future-inputs.md §2). They arrive on the
/// keyboard's channel but prove nothing about keyboard capture, so `Bus::has_seen_keys` ignores them: otherwise a
/// controller press would hide the "keyboard access needed" notice on a Mac that was refused Input Monitoring.
pub fn is_controller_name(code: &str) -> bool {
    code.starts_with(CONTROLLER_PREFIX)
}

/// Every controller name starts with this (names.rs)
const CONTROLLER_PREFIX: &str = "Pad";

// Plain logic, built in every build so their tests always run; only the Windows trial uses them so far.
#[cfg_attr(not(all(windows, feature = "gamepad-xinput")), allow(dead_code))]
mod held;
#[cfg_attr(not(all(windows, feature = "gamepad-xinput")), allow(dead_code))]
mod names;
#[cfg_attr(not(all(windows, feature = "gamepad-xinput")), allow(dead_code))]
mod xinput_bits;

/// The Windows method, Raw Input + XInput (xinput.rs).
#[cfg(all(windows, feature = "gamepad-xinput"))]
pub mod xinput;

#[cfg(test)]
mod name_tests {
    use super::is_controller_name;

    #[test]
    fn controller_buttons_are_told_apart_from_keys() {
        assert!(is_controller_name("PadA"));
        assert!(is_controller_name("PadLB"));
        assert!(!is_controller_name("KeyP"));
        assert!(!is_controller_name("PageUp"));
    }
}
