//! Key naming: maps (virtual key, scancode, extended flag) to DOM `KeyboardEvent.code` names (used by layouts).
//! Shared by every capture method, so they all name keys identically.

/// Windows' virtual key for F13; F14-F24 follow it in order.
const VK_F13: u32 = 0x7C;
const HIGH_FUNCTION_KEYS: [&str; 12] = [
    "F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
];

/// F13-F24, which mouse software sends for extra buttons, often with the scancode left at 0. The key tracker gives such
/// keys their own slots (tracker.rs) and Raw Input lets them through (rawinput.rs), so every capture method sees them.
pub fn is_high_function_key(vk: u32) -> bool {
    vk.checked_sub(VK_F13)
        .is_some_and(|index| (index as usize) < HIGH_FUNCTION_KEYS.len())
}

/// Map a key event (virtual key, scancode, extended flag) to a DOM `KeyboardEvent.code`-style name (used by layouts).
pub fn code_name(vk: u32, sc: u32, ext: bool) -> Option<&'static str> {
    if vk == 0x13 {
        return Some("Pause");
    }
    if vk == 0x90 {
        return Some("NumLock");
    }
    // F13-F24 by virtual key: mouse software that sends them for extra buttons often leaves the scancode at 0
    if let Some(name) = vk
        .checked_sub(VK_F13)
        .and_then(|index| HIGH_FUNCTION_KEYS.get(index as usize))
    {
        return Some(name);
    }
    let sc = sc as u8;
    // A letter or F13-F24 scancode with the extended (E0) flag is another key: the media keys (E0 30 is Volume Up, not
    // B) and the browser and launch keys (E0 6A is Browser Back, not F19). Those arms match `false` only.
    Some(match (sc, ext) {
        (0x01, _) => "Escape",
        (0x02, _) => "Digit1",
        (0x03, _) => "Digit2",
        (0x04, _) => "Digit3",
        (0x05, _) => "Digit4",
        (0x06, _) => "Digit5",
        (0x07, _) => "Digit6",
        (0x08, _) => "Digit7",
        (0x09, _) => "Digit8",
        (0x0A, _) => "Digit9",
        (0x0B, _) => "Digit0",
        (0x0C, _) => "Minus",
        (0x0D, _) => "Equal",
        (0x0E, _) => "Backspace",
        (0x0F, _) => "Tab",
        (0x10, false) => "KeyQ",
        (0x11, false) => "KeyW",
        (0x12, false) => "KeyE",
        (0x13, false) => "KeyR",
        (0x14, false) => "KeyT",
        (0x15, false) => "KeyY",
        (0x16, false) => "KeyU",
        (0x17, false) => "KeyI",
        (0x18, false) => "KeyO",
        (0x19, false) => "KeyP",
        (0x1A, _) => "BracketLeft",
        (0x1B, _) => "BracketRight",
        (0x1C, false) => "Enter",
        (0x1C, true) => "NumpadEnter",
        (0x1D, false) => "ControlLeft",
        (0x1D, true) => "ControlRight",
        (0x1E, false) => "KeyA",
        (0x1F, false) => "KeyS",
        (0x20, false) => "KeyD",
        (0x21, false) => "KeyF",
        (0x22, false) => "KeyG",
        (0x23, false) => "KeyH",
        (0x24, false) => "KeyJ",
        (0x25, false) => "KeyK",
        (0x26, false) => "KeyL",
        (0x27, _) => "Semicolon",
        (0x28, _) => "Quote",
        (0x29, _) => "Backquote",
        (0x2A, _) => "ShiftLeft",
        (0x2B, _) => "Backslash",
        (0x2C, false) => "KeyZ",
        (0x2D, false) => "KeyX",
        (0x2E, false) => "KeyC",
        (0x2F, false) => "KeyV",
        (0x30, false) => "KeyB",
        (0x31, false) => "KeyN",
        (0x32, false) => "KeyM",
        (0x33, _) => "Comma",
        (0x34, _) => "Period",
        (0x35, false) => "Slash",
        (0x35, true) => "NumpadDivide",
        (0x36, _) => "ShiftRight",
        (0x37, false) => "NumpadMultiply",
        (0x37, true) => "PrintScreen",
        (0x38, false) => "AltLeft",
        (0x38, true) => "AltRight",
        (0x39, _) => "Space",
        (0x3A, _) => "CapsLock",
        (0x3B, _) => "F1",
        (0x3C, _) => "F2",
        (0x3D, _) => "F3",
        (0x3E, _) => "F4",
        (0x3F, _) => "F5",
        (0x40, _) => "F6",
        (0x41, _) => "F7",
        (0x42, _) => "F8",
        (0x43, _) => "F9",
        (0x44, _) => "F10",
        (0x46, _) => "ScrollLock",
        (0x47, false) => "Numpad7",
        (0x47, true) => "Home",
        (0x48, false) => "Numpad8",
        (0x48, true) => "ArrowUp",
        (0x49, false) => "Numpad9",
        (0x49, true) => "PageUp",
        (0x4A, _) => "NumpadSubtract",
        (0x4B, false) => "Numpad4",
        (0x4B, true) => "ArrowLeft",
        (0x4C, _) => "Numpad5",
        (0x4D, false) => "Numpad6",
        (0x4D, true) => "ArrowRight",
        (0x4E, _) => "NumpadAdd",
        (0x4F, false) => "Numpad1",
        (0x4F, true) => "End",
        (0x50, false) => "Numpad2",
        (0x50, true) => "ArrowDown",
        (0x51, false) => "Numpad3",
        (0x51, true) => "PageDown",
        (0x52, false) => "Numpad0",
        (0x52, true) => "Insert",
        (0x53, false) => "NumpadDecimal",
        (0x53, true) => "Delete",
        (0x56, _) => "IntlBackslash", // the extra key next to left Shift on ISO keyboards (UK, German, ...)
        (0x57, _) => "F11",
        (0x58, _) => "F12",
        // F13-F24: few keyboards have them, but mouse software can send them for extra mouse buttons
        (0x64, false) => "F13",
        (0x65, false) => "F14",
        (0x66, false) => "F15",
        (0x67, false) => "F16",
        (0x68, false) => "F17",
        (0x69, false) => "F18",
        (0x6A, false) => "F19",
        (0x6B, false) => "F20",
        (0x6C, false) => "F21",
        (0x6D, false) => "F22",
        (0x6E, false) => "F23",
        (0x76, false) => "F24",
        (0x5B, _) => "MetaLeft",
        (0x5C, _) => "MetaRight",
        (0x5D, _) => "ContextMenu",
        _ => return None,
    })
}

/// The keys that type a letter or a punctuation mark, with their scancodes: the ones whose label can follow the user's
/// keyboard language (platform::keyboard_labels, key_labels.rs). The digit row keeps its digits on purpose: on a French
/// keyboard, for example, the unshifted digit keys type "&", "é" and so on. Same scancodes as code_name above; a test
/// keeps the two in step.
pub const TYPING_KEYS: &[(&str, u32)] = &[
    ("KeyQ", 0x10),
    ("KeyW", 0x11),
    ("KeyE", 0x12),
    ("KeyR", 0x13),
    ("KeyT", 0x14),
    ("KeyY", 0x15),
    ("KeyU", 0x16),
    ("KeyI", 0x17),
    ("KeyO", 0x18),
    ("KeyP", 0x19),
    ("BracketLeft", 0x1A),
    ("BracketRight", 0x1B),
    ("KeyA", 0x1E),
    ("KeyS", 0x1F),
    ("KeyD", 0x20),
    ("KeyF", 0x21),
    ("KeyG", 0x22),
    ("KeyH", 0x23),
    ("KeyJ", 0x24),
    ("KeyK", 0x25),
    ("KeyL", 0x26),
    ("Semicolon", 0x27),
    ("Quote", 0x28),
    ("Backquote", 0x29),
    ("Backslash", 0x2B),
    ("KeyZ", 0x2C),
    ("KeyX", 0x2D),
    ("KeyC", 0x2E),
    ("KeyV", 0x2F),
    ("KeyB", 0x30),
    ("KeyN", 0x31),
    ("KeyM", 0x32),
    ("Comma", 0x33),
    ("Period", 0x34),
    ("Slash", 0x35),
    ("Minus", 0x0C),
    ("Equal", 0x0D),
    ("IntlBackslash", 0x56),
];

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests {
    use super::{code_name, TYPING_KEYS};
    #[test]
    fn f13_to_f24_have_names_for_extra_mouse_buttons() {
        assert_eq!(code_name(0x7C, 0x64, false), Some("F13"));
        assert_eq!(code_name(0x83, 0x6B, false), Some("F20"));
        assert_eq!(code_name(0x87, 0x76, false), Some("F24"));
        assert_eq!(
            code_name(0x7C, 0, false),
            Some("F13"),
            "sent by software, with no scancode"
        );
        assert_eq!(code_name(0x88, 0, false), None);
    }
    #[test]
    fn media_and_browser_keys_are_not_letters_or_function_keys() {
        assert_eq!(code_name(0xAF, 0x30, true), None, "Volume Up is E0 30, not B");
        assert_eq!(code_name(0xAD, 0x20, true), None, "Mute is E0 20, not D");
        assert_eq!(code_name(0xA6, 0x6A, true), None, "Browser Back is E0 6A, not F19");
        assert_eq!(code_name(0xB4, 0x6C, true), None, "Mail is E0 6C, not F21");
        assert_eq!(code_name(0x42, 0x30, false), Some("KeyB"));
        assert_eq!(code_name(0x82, 0x6A, false), Some("F19"));
    }
    #[test]
    fn only_f13_to_f24_count_as_high_function_keys() {
        assert!(super::is_high_function_key(0x7C));
        assert!(super::is_high_function_key(0x87));
        assert!(!super::is_high_function_key(0x7B), "F12");
        assert!(!super::is_high_function_key(0x88));
    }
    #[test]
    fn maps_plain_and_extended_keys() {
        assert_eq!(code_name(0x57, 0x11, false), Some("KeyW"));
        assert_eq!(code_name(0x0D, 0x1C, false), Some("Enter"));
        assert_eq!(code_name(0x0D, 0x1C, true), Some("NumpadEnter"));
        assert_eq!(code_name(0x27, 0x4D, true), Some("ArrowRight"));
        assert_eq!(code_name(0x66, 0x4D, false), Some("Numpad6"));
        assert_eq!(code_name(0xA3, 0x1D, true), Some("ControlRight"));
        assert_eq!(code_name(0x13, 0x45, false), Some("Pause"));
        assert_eq!(code_name(0x90, 0x45, true), Some("NumLock"));
    }
    #[test]
    fn the_iso_key_beside_left_shift_has_its_own_name() {
        assert_eq!(code_name(0xE2, 0x56, false), Some("IntlBackslash"));
        assert_eq!(code_name(0xDC, 0x2B, false), Some("Backslash")); // the other \ key stays itself
    }
    #[test]
    fn unknown_keys_are_ignored() {
        assert_eq!(code_name(0xFF, 0x7F, false), None);
    }

    #[test]
    fn every_typing_key_has_the_scancode_code_name_gives_it() {
        for &(code, scancode) in TYPING_KEYS {
            assert_eq!(code_name(0, scancode, false), Some(code), "{code}");
        }
    }
}
