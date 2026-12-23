# 0018: Controllers are read with our own code, not a library
Status: Accepted
Date: 2026-12-19

## Context
Showing game controller buttons needs a controller reader on every system. The library `gilrs` does this for all three
systems, so it was tried first, behind an off-by-default cargo feature, and measured on Windows with a real controller.
Then our own Windows reader was tried and measured the same way ([proposals/controllers.md](../proposals/controllers.md)).

## Decision
- **No controller library.** Each system gets its own reader in `src-tauri/src/gamepad/`, using APIs and crates the app
  already has: Windows reads XInput only when Raw Input says a controller sent something; Linux reads the controllers in
  `/dev/input` read-only with the `evdev` crate, like the keyboard on Wayland. macOS was decided
  separately (2026-12-20 and 21): Apple's GameController framework, through one small crate of bindings
  (`objc2-game-controller`), and IOHIDManager for controllers it doesn't list.
- **Off by default** (`inputs.gamepad.enabled`): while off there is no thread, registration or open device.

## Why
Measured on Windows 11 with a GameSir controller made for Xbox, connected and untouched:

| | gilrs (XInput) | Our own code (Raw Input + XInput) |
|---|---|---|
| Wake-ups while idle | about 100 a second | under 1 a second |
| CPU while idle | 31 to 156 ms per 30 s | 0 ms |
| After 20 on/off switches | about 20 busy threads left behind | nothing left behind |
| Home button | never seen | seen (XInputGetStateEx) |

gilrs polls XInput every 10 ms forever, can't be stopped on Windows or macOS, opens Linux controllers for writing, and
would add 3 to 6 crates next to the keyboard hook. What we give up: gilrs's controller mappings and one shared code path.
On Windows only Xbox-style (XInput) controllers are seen, as with gilrs's XInput backend.

## Consequences
- A new system's reader goes in `gamepad/` with the `start(tx) -> Handle` and `Handle::stop()` shape of `mouse/`, and
  sends the names in `gamepad/names.rs` into the keyboard's channel.
- A controller must have a Raw Input (HID) side on Windows to wake the reader; one that doesn't is not seen. If that
  turns out to be common, a slow poll while such a controller is plugged in is the fallback to consider.
