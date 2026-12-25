# Proposal: controller input

Status: **Approved, being built** (2026-12-19): our own code on each system, no library
([decisions/0018](../decisions/0018-controllers-use-our-own-code.md)). **Buttons are built on Windows and Linux** (steps 1
to 5), sticks and triggers as moving values (step 6), and **macOS through Apple's GameController** (step 7, chosen
2026-12-20) **with an IOHIDManager fallback** for controllers GameController doesn't list (step 8, asked for 2026-12-21
after a GameSir G7 Pro wasn't listed); neither has shown a real controller on a Mac yet. On Windows it is
checked with a real controller; on Linux only with CI's virtual one. Common gamepads first, drawn as a controller ([drawn-devices.md](drawn-devices.md)).

This plan says how game controllers reach the overlay: buttons as keys first, then sticks and triggers as moving values.
It follows [design/future-inputs.md](../design/future-inputs.md) for the names, the protocol, the settings and the
privacy rules.

## Goal

- With **General → Controller → Show my controller** on, pressing a button on a controller lights the key with that
  name (`PadA`, `PadLB`, …) in any layout, and the drawn Controller block.
- Off by default. While off, nothing about controllers runs: no thread, no registration, no open device.
- About 0% CPU while the setting is on and nobody touches the controller, as for the keyboard: no timer, no polling.
- Windows first, then Linux and macOS through the same `start(tx) -> Handle` shape, with a "not available on this system
  yet" fallback.

## Non-goals

- Rumble (force feedback), battery level, controller names on screen, gyro and touchpads. Nothing is ever sent to a controller.
- A second controller (`Pad2A`, …): future-inputs.md §2 adds it only when it's needed.
- Remapping buttons in the app. The names are fixed by position, as on an Xbox pad.
- Steering wheels, flight sticks and other joysticks.

## Why our own code

gilrs was tried first and measured; our own Windows reader beat it on every count (the numbers are in decision 0018). In
short: gilrs polls XInput 100 times a second forever, leaves a busy thread behind each time it is switched off, and never
saw the Home button; ours wakes under once a second while idle, leaves nothing behind, and sees Home. gilrs also opens Linux
controllers for writing and can't be stopped on macOS.

## Each system

| | Windows (built) | Linux (built) | macOS (built, to check on a Mac): GameController, with an IOHIDManager fallback |
|---|---|---|---|
| Reader | Raw Input (usages 1/5 and 1/4, `RIDEV_INPUTSINK`, `RIDEV_DEVNOTIFY`) wakes a message-only window; it then reads XInput's four slots once | The controllers in `/dev/input` (picked by `BTN_SOUTH` and `ABS_X`), opened **read-only** with the `evdev` crate we already have; `poll()` plus a wake pipe, like `mouse/linux_devices.rs`; inotify for plug-in; the sticks masked out (`EVIOCSMASK`) | Apple's GameController framework: the extended gamepad's value-changed handler, called on a serial dispatch queue of ours (the controller's `handlerQueue`); the connect and disconnect notices add and remove it; `shouldMonitorBackgroundEvents` on (macOS 11.3+) so a game can be in front. Fallback: an IOHIDManager matching Game Pads and Joysticks (usages 1/5 and 1/4), opened shared, on a run-loop thread of ours, for controllers GameController doesn't list |
| Waits | `GetMessageW`: sleeps until a controller sends something | `poll()` in the kernel | Nothing of ours runs: GameController queues the handler only when a controller changes; the fallback's thread sleeps in its run loop until a HID value changes |
| Controllers seen | Xbox-style (XInput) only, at most 4, and only those with a Raw Input (HID) side (the GameSir has one) | Any with a kernel gamepad driver (xpad, hid-playstation, hid-nintendo give standard codes); X and Y by the maker (`evdev_bits.rs`) | Those macOS supports with the extended gamepad profile (Xbox, PlayStation, MFi and others); buttons named by place by GameController itself. Any other HID Game Pad or Joystick through the fallback, its buttons by a map (`hid_maps.rs`: Linux's gamepad order by default, own maps for known controllers). Not seen by GameController: a GameSir G7 Pro (0x3537/0x1022), wired and Bluetooth, macOS 26.6 (HID lists it as a Game Pad) |
| Home | XInputGetStateEx (undocumented, in every xinput1_4.dll) | `BTN_MODE` | `buttonHome`, set to "always receive" so macOS's own Home action still runs and the app sees it too: to check on a Mac. Fallback: the button the map names Home (13 by default), or Consumer AC Home |
| Permission | none | most desktops give the person at the computer controllers through systemd's `uaccess`; else the `input` group, which the error names (only when a controller exists and is locked) | none documented by Apple for game controllers (Input Monitoring is for keyboards and mice); to confirm on a Mac with Input Monitoring off, for the fallback too (refused, it stops quietly and GameController reads on) |
| New crate | none | none | `objc2-game-controller`, with only the button, stick and trigger parts built (the maintainer's word, 2026-12-20); the fallback none (IOKit declared in the file) |

**Measured on Windows** (2026-12-19, Windows 11, a GameSir controller made for Xbox, connected and untouched, a debug
build of the trial): all 17 buttons with the right names, Home included; buttons still arrive with a full-screen game in
front; wake-ups under 1 a second, 0 ms CPU per 30 s; 20 on/off switches leave nothing behind. **Sticks and triggers**
(2026-12-20, the same controller): the full range arrives, values come 16 to 20 ms apart, about 2% of one core while a
stick moves and 0.03 wake-ups a second while nothing does; unplugging lets go of everything. To try it:
docs/DEBUGGING.md, "Trying controller input".

## How it works

- **Code:** `src-tauri/src/gamepad/`: `names.rs` (our buttons and their names), `held.rs` (which are held, so none stays
  lit when its controller goes away), `xinput_bits.rs` (XInput's button word and triggers → pressed and released),
  `evdev_bits.rs` (Linux's event codes, hat and trigger axes → buttons), `gc_bits.rs` (GameController's buttons, sticks
  and triggers → pressed, released and values, and which controller is shown: one GameController lists before one read
  through HID), `hid_bits.rs` and `hid_maps.rs` (macOS HID values → the same reading; button orders per controller), and
  one file per system's reader (`xinput.rs` on Windows, `linux_devices.rs` on Linux, `macos.rs` and its fallback
  `macos_hid.rs` on macOS). The plain-logic files are tested on every
  system.
- **Start and stop:** like the mouse. `keyboard::Bus::set_gamepad(on)` starts or stops the reader and releases any `Pad…`
  name still held; the command `set_gamepad_input(enabled)` calls it and saves `inputs.gamepad.enabled` only on success;
  `main.rs` starts it at launch when the setting is on.
- **Buttons** go into the keyboard's channel as key events, so the held keys, Pause and `snap` work unchanged. Only the
  first connected controller is shown.
- **Pause:** unlike keys and mouse buttons, controller buttons and values are remembered in memory while paused (nothing is
  sent), and the `snap` that follows the end of a pause brings back what is still held, so a trigger or stick held
  through a pause is drawn right at once.
- **Triggers** count as pressed from half way and as released below 0.4, so a trigger resting near half way doesn't flicker.
- **Sticks and triggers as moving values** (future-inputs.md §3, the `a` message: `{"t":"a","k":"PadStickL","x":0.42,"y":-1}`,
  built): each reader scales its values (`xinput_bits.rs`, `evdev_axes.rs`), `analog.rs` rounds them to 2 decimals,
  centers a stick within 0.2 of the middle and sends only changes; `keyboard::Bus` runs `analog::dispatch` (at most one
  value every 16 ms per control, the last always sent, a timer only while a value waits) into its own broadcast, and
  `server.rs` sends `a` messages and the values not at rest in `snap`. On Windows a moving stick wakes the reader
  through Raw Input; on Linux the stick axes are in the event mask; on macOS GameController calls the handler. The overlay's `analog.js` moves the drawn sticks and
  fills the triggers (transforms only).

## Settings

- `"inputs": { "gamepad": { "enabled": false } }` beside the mouse's (future-inputs.md §5): a default in `settings.rs` and
  a sanitizer line (a bool, anything else → `false`), with tests. Additive: no migration. `input_kinds.rs` already reads it.

## Settings window

- A **Controller** card in General after **Mouse**, built like `general-mouse.js`: switch **Show my controller**
  (`data-test="gamepad-switch"`), the error line (`data-test="gamepad-error"`), and a note (buttons of one controller,
  named as on an Xbox controller, in layouts with a controller). Words in `ui/settings/locales/en.js`.
- On a system without a reader the switch turns back off and the error says "Controllers aren't available on this system yet."

## Privacy

Controller presses are input like keystrokes: memory only, sent only to the local overlay, never logged or written
(future-inputs.md §7).

- Kept: the names of held buttons. Never a controller's name, serial, battery or a history.
- On Windows the Raw Input record is never read; it only wakes the reader. On Linux controllers are opened read-only.
  On macOS only the extended gamepad's buttons, D-pad, sticks and triggers are read; the HID fallback matches only Game
  Pads and Joysticks, opens them shared (never seized), and reads their control values plus VendorID and ProductID, only
  to pick a button map.
- `npm run check:privacy`: the file-write rule covers `gamepad/`, and `CONTROLLER_SEND` refuses XInput's rumble call,
  Linux's force-feedback upload, GameController's haptics, light, player number and motion sensors, and macOS HID's
  reports, values and properties written to a device anywhere; `CONTROLLER_DETAILS` refuses reading a controller's name,
  maker, serial, battery or motion (GameController's and HID's words); `HID_SEIZE` refuses opening a HID device any way
  but shared; and `objc2-game-controller` must not build its battery, motion, light or haptics parts (built). PRIVACY.md
  has the controller paragraph.

## Tests

- Unit (every system): names, held buttons, XInput bits, Linux codes, GameController's buttons and which controller is
  shown, macOS HID button maps, axes and hat, trigger thresholds, stick and trigger scaling,
  the dead zone, rounding and the throttle; pausing sends nothing and resuming brings back what is still held; the overlay's `analog.js`; the setting's
  default and sanitizing; `Bus::set_gamepad(false)` releases held `Pad…` names (built).
- Linux CI (built): a virtual Xbox 360 controller made with uinput in a `#[cfg(test)]` module, like the virtual mouse:
  buttons, D-pad and a trigger arrive, stick and trigger values arrive and unplugging centers them, unplugging lets go,
  one plugged in after the start is picked up, an axis that is not a control never wakes the reader, and without the
  input group the error says so.
- Windows: the e2e `inputs` suite checks the switch and that turning it off ends the thread. Pressing a button from a test
  needs a virtual controller driver (ViGEmBus) on the runner: open question 2. Until then a manual check with a real
  controller (buttons, a game in front, on/off ten times, idle CPU).
- macOS: the GameController and IOHIDManager calls can't run in CI; a manual check on a Mac (docs/MAC-PORT.md, "Game
  controllers"). The HID fallback's meaning of values (maps, scaling, the hat, triggers, which controller is shown) is
  unit-tested everywhere.

## Work order

Each step is one small commit with `npm test` and the checks between steps.

1. ~~Trial on Windows, measured~~ (done 2026-12-19).
2. ~~The setting `inputs.gamepad.enabled`; `Bus::set_gamepad`; the command; start at launch~~ (built). The Windows
   reader is in every Windows build; other systems answer "not available yet".
3. ~~The settings window card, hooks in `tests/README.md`; the built-in Controller layout; the e2e `inputs` checks~~
   (built, the General tab's visual baseline included). The drawing was redone on 2026-12-23: letters on the buttons, rings
   around the sticks, taller triggers.
4. ~~PRIVACY.md, USER-GUIDE.md, README.md, future-inputs.md status~~ (done); the privacy check refuses anything sent to a
   controller (`CONTROLLER_SEND`).
5. ~~Linux reader with the CI virtual-controller tests~~ (built). Still to do: a check with a real controller on a
   Linux PC.
6. ~~Sticks and triggers as moving values (`a` messages, `server.rs` with a second look, the drawn controller's sticks)~~
   (built; checked on Windows with a real controller). Still to do: a real controller on Linux, and seeing the drawing move
   with a full-screen game in front.
7. ~~macOS with Apple's GameController (chosen 2026-12-20 over IOHIDManager): `gamepad/macos.rs` and `gc_bits.rs`, one
   new crate~~ (built). Still to do: a check with a real controller on a Mac.
8. ~~macOS HID fallback for controllers GameController doesn't list (asked for 2026-12-21): `gamepad/macos_hid.rs`,
   `hid_bits.rs`, `hid_maps.rs`, no new crate~~ (built). Still to do: the GameSir G7 Pro on a Mac (docs/MAC-PORT.md, "Game
   controllers"), and its button map if the default is wrong.

## Open questions

1. A controller without a Raw Input (HID) side is not seen on Windows. If people report one, a slow poll only while such
   a controller is plugged in is the fallback to consider.
2. Windows e2e: install ViGEmBus on the CI runner to press virtual buttons, or keep it a manual check?
