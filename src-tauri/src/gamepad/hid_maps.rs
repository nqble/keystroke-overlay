//! Which HID button number is which button, per controller, and which controllers the macOS HID fallback reads: the
//! data of hid_bits.rs, kept apart so a controller is easy to add. Plain logic, built and tested in every build.
//!
//! **Which button is which.** HID numbers a controller's buttons but doesn't say where they are, and makers differ. The
//! default map is the order Linux gives gamepads (hid-input's `BTN_GAMEPAD` + n), which controllers made for Android
//! follow. It is also the most common order among the macOS controllers in SDL's GameControllerDB, the GameSir G7 Pro's
//! own macOS entries (maker 0x3537, product 0x1022) among them. Controllers known to differ are in
//! `BUTTON_MAP_OVERRIDES`; a button number in no map is ignored.
//!
//! **Which controllers.** Makers whose controllers GameController reads are skipped (`read_through_hid`), and
//! `gc_bits::Controllers` puts a controller GameController lists before any read through HID, so no controller is read
//! twice.

use super::names::PadButton;

/// USB makers whose controllers GameController reads (Xbox, PlayStation, Switch).
const MICROSOFT: u16 = 0x045e;
const SONY: u16 = 0x054c;
const NINTENDO: u16 = 0x057e;
const GAME_CONTROLLER_MAKERS: [u16; 3] = [MICROSOFT, SONY, NINTENDO];

/// Whether a controller by this maker is read through HID. Not when GameController reads that maker's controllers: their
/// buttons aren't in the default order, and GameController names them by place already. Any other controller that
/// GameController also lists (an MFi controller, say) is read both ways, but `Controllers` never shows its HID copy.
pub fn read_through_hid(vendor: u16) -> bool {
    !GAME_CONTROLLER_MAKERS.contains(&vendor)
}

/// HID button numbers and the buttons they are, in one maker's order. Numbers not listed are ignored.
pub type ButtonMap = &'static [(u32, PadButton)];

/// The default: Linux's order for gamepads (see the header). Buttons 3 and 6 (Linux's C and Z) are on few controllers
/// and aren't mapped, nor is any past 15. In GameControllerDB, `b0` is Button 1.
const LINUX_ORDER: ButtonMap = &[
    (1, PadButton::South),
    (2, PadButton::East),
    (4, PadButton::West),
    (5, PadButton::North),
    (7, PadButton::LeftBumper),
    (8, PadButton::RightBumper),
    (9, PadButton::LeftTrigger),
    (10, PadButton::RightTrigger),
    (11, PadButton::Back),
    (12, PadButton::Start),
    (13, PadButton::Home),
    (14, PadButton::LeftStick),
    (15, PadButton::RightStick),
];

/// One after the other, like Xbox: the Google Stadia controller (its macOS entry in GameControllerDB).
const STADIA_ORDER: ButtonMap = &[
    (1, PadButton::South),
    (2, PadButton::East),
    (3, PadButton::West),
    (4, PadButton::North),
    (5, PadButton::LeftBumper),
    (6, PadButton::RightBumper),
    (7, PadButton::Back),
    (8, PadButton::Start),
    (9, PadButton::Home),
    (10, PadButton::LeftStick),
    (11, PadButton::RightStick),
];

/// Logitech's DirectInput order, X first: the F710 with its switch on D (its macOS entry in GameControllerDB).
const LOGITECH_DIRECTINPUT_ORDER: ButtonMap = &[
    (1, PadButton::West),
    (2, PadButton::South),
    (3, PadButton::East),
    (4, PadButton::North),
    (5, PadButton::LeftBumper),
    (6, PadButton::RightBumper),
    (7, PadButton::LeftTrigger),
    (8, PadButton::RightTrigger),
    (9, PadButton::Back),
    (10, PadButton::Start),
    (11, PadButton::LeftStick),
    (12, PadButton::RightStick),
];

const GOOGLE: u16 = 0x18d1;
const STADIA_CONTROLLER: u16 = 0x9400;
const LOGITECH: u16 = 0x046d;
const F710_DIRECTINPUT: u16 = 0xc219;

/// Controllers whose buttons are in another order than the default, by USB maker and product number.
///
/// To add one: find its two numbers (on a Mac: System Information, under USB or Bluetooth; in a GameControllerDB GUID
/// they are hex digits 9–12 and 17–20, each with its two bytes swapped), learn which number each button has
/// (docs/MAC-PORT.md, "Game controllers"), write that order as a `ButtonMap` above unless one fits, and add a line here.
/// The tests check that every map names each button at most once.
const BUTTON_MAP_OVERRIDES: &[(u16, u16, ButtonMap)] = &[
    (GOOGLE, STADIA_CONTROLLER, STADIA_ORDER),
    (LOGITECH, F710_DIRECTINPUT, LOGITECH_DIRECTINPUT_ORDER),
];

/// The button map for a controller.
pub fn button_map(vendor: u16, product: u16) -> ButtonMap {
    let known = BUTTON_MAP_OVERRIDES
        .iter()
        .find(|(maker, model, _)| *maker == vendor && *model == product);
    known.map_or(LINUX_ORDER, |(_, _, map)| *map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::names::button_name;

    #[test]
    fn makers_game_controller_reads_are_skipped() {
        for maker in [MICROSOFT, SONY, NINTENDO] {
            assert!(!read_through_hid(maker), "{maker:#06x}");
        }
        assert!(read_through_hid(0x3537), "GameSir");
    }

    #[test]
    fn every_map_names_each_button_once_at_most() {
        let maps = BUTTON_MAP_OVERRIDES.iter().map(|(_, _, map)| *map);
        for map in maps.chain([LINUX_ORDER]) {
            let mut numbers: Vec<u32> = map.iter().map(|(number, _)| *number).collect();
            let mut names: Vec<&str> = map.iter().map(|(_, each)| button_name(*each)).collect();
            numbers.sort_unstable();
            numbers.dedup();
            names.sort_unstable();
            names.dedup();
            assert_eq!(numbers.len(), map.len(), "a button number twice");
            assert_eq!(names.len(), map.len(), "a button twice");
            assert!(numbers.iter().all(|number| *number >= 1), "HID buttons count from 1");
        }
    }

    #[test]
    fn a_known_controller_gets_its_own_map_and_others_the_default() {
        assert_eq!(button_map(GOOGLE, STADIA_CONTROLLER), STADIA_ORDER);
        assert_eq!(button_map(LOGITECH, F710_DIRECTINPUT), LOGITECH_DIRECTINPUT_ORDER);
        assert_eq!(button_map(0x3537, 0x1022), LINUX_ORDER, "the GameSir G7 Pro");
    }
}
