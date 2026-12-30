# The Linux version

Status: **shipped in v2.0 (early).** Keyboard capture works on **X11 desktops** (from v1.4) and, on v2.0, on
**Wayland desktops** by reading the keyboard devices (built, unit-tested, and passing in CI on a virtual Wayland desktop since 2026-10-18).
From v2.0, every release attaches an **AppImage and a .deb** ([RELEASING.md](RELEASING.md), Linux download); the AppImage updates
itself in the app, the .deb is a download. This page is what works, how, and what is still open, so anyone on Linux can pick up the next step. For working on the
code from Linux today, see [CROSS-PLATFORM.md](CROSS-PLATFORM.md).

## What already works on Linux

| Part | Status |
|---|---|
| Overlay page, settings window, layouts, themes, animations | works (same HTML/CSS/JS; the window uses WebKitGTK) |
| Local server and WebSocket | works (same code) |
| Settings, presets, migrations | works (data folder: `~/.local/share/com.keyoverlay.app`) |
| Tray icon | works where the desktop shows tray icons (GNOME needs the "AppIndicator" extension) |
| **Keyboard capture, X11** | **works**: the Standard method (`keyboard/x11.rs`) |
| Mouse buttons and wheel (off by default) | built: X11 reads XInput2 raw button events (`mouse/x11.rs`), Wayland reads the mice in `/dev/input` (`mouse/linux_devices.rs`, same `input` group); movement is never received (see below); tested in CI against Xvfb and a virtual mouse |
| Controller buttons (off by default) | built: X11 and Wayland read the controllers in `/dev/input` (`gamepad/linux_devices.rs`); sticks and triggers as values (see below); tested in CI against a virtual controller |
| Keyboard capture, Wayland | built on v2.0: the Standard method reads the keyboard devices (`keyboard/linux_devices.rs`), which needs the `input` group; the settings window explains it |
| Key labels that follow the keyboard layout, live | works on X11 (`keyboard/x11_labels.rs`, XKB): tested against Xvfb by changing the key map (also in CI); switching between two layout groups not yet seen, because Xvfb does not switch groups for typed keys. On Wayland the labels come from XWayland when it runs, otherwise the layout's own labels |
| Linux words in the settings window ("Start at login", Super) and Debug-tab memory | works (`ui/settings/system-words.js`, `platform::process_stats`) |
| Downloads, updates | an AppImage and a .deb on every release from v2.0 (`.github/workflows/linux-app.yml`); the AppImage updates in the app (signed by `linux-publish`), the .deb is download only |
| Memory given back after the settings window closes | works (`platform::trim_memory`, glibc's `malloc_trim`) |
| Idle wake-ups on X11 | about 20 a second, measured 2026-10: the `global-hotkey` crate behind `tauri-plugin-global-shortcut` (0.8.0, `platform_impl/x11/mod.rs`) runs a thread that sleeps 50 ms in a loop, started when the plugin loads. The app now loads it only once a shortcut is set (`hotkeys.rs`), so this applies only then |

## How keys are read

Linux has two kinds of desktop, and they treat global key listening very differently.

### X11 (done): XInput2 raw key events

- `keyboard/x11.rs` connects to the X server, asks for **XInput 2.1** and listens for **raw key press and release events on
  the root window from all master devices**. That gives one event per key press, whichever app has focus, including games.
  It never grabs keys, so other apps see every key exactly as before. No permission is needed.
- The stop signal is a message to a 1×1 invisible window the capture thread owns, which wakes it from waiting.
- Key names: X11 key codes are the kernel's **evdev codes + 8**. `keyboard/linux_keys.rs` maps evdev codes to the same
  names as Windows (`KeyW`, `Space`, …); a test checks every Linux name exists in the Windows table. `KeyFilter` drops key
  repeat and stray releases, like `KeyTracker` does on Windows.
- In settings, **Standard** means X11 on Linux. **Compatibility** is not offered on Linux (starting it returns "only the Standard method is available on Linux so
  far").
- On a **Wayland** desktop this method only sees keys typed into X11 (XWayland) apps, so it is not enough there.

### Wayland (built on v2.0): reading the keyboard devices (evdev)

Wayland deliberately stops apps from seeing other apps' keys, and there is no portal for "all keys" (the GlobalShortcuts
portal only covers shortcuts an app registers). The one way that works on every Wayland desktop is reading the keyboard
devices directly, which `keyboard/linux_devices.rs` does with the `evdev` crate:

- On a Wayland desktop (`WAYLAND_DISPLAY` set, or `XDG_SESSION_TYPE=wayland`) the Standard method is this one, shown as
  "Standard (keyboard devices)"; on X11 it stays XInput2.
- It opens the devices in `/dev/input/event*` that have letter keys and Space, **read-only** (the app opens the file
  itself: evdev's own `open` asks for writing too) and **never grabs** them, so every app still gets every key.
- One thread waits on all keyboards with `poll()`, so there is no CPU use at idle. Values: 1 = press, 0 = release, 2 =
  repeat (ignored). The codes are the same evdev codes, so `linux_keys.rs` (`code_name`, `KeyFilter`) is reused as is.
- **Permission:** the files belong to the `input` group. Until the person is in it, nothing opens, the error says so, and
  the notice under the header (`keyboard-access.js`, wording in `access-notice.js`) gives `sudo usermod -aG input $USER` with a Copy button,
  says to log out and back in, and warns that every program can then read the keyboards (PRIVACY.md). The Debug self-test
  and the bug report say whether the keyboards can be read.
- `npm run check:privacy` fails on a grab, a virtual device, sent input events, evdev's own `open`, or evdev used outside
  `linux_devices.rs`.
- Not done yet: keyboards plugged in after capture started are only found after switching the method or restarting.

### The mouse (buttons and wheel; off by default)

The same two methods, for the mouse buttons and the wheel only ([proposals/mouse-input.md](proposals/mouse-input.md)):

- **X11** (`mouse/x11.rs`): a second connection that selects XInput2 raw button press and release events, sharing the keyboard's
  connection code and its stop-by-wake-window (`keyboard/x11.rs`). Raw motion is never selected, so movement is not received at all.
  Button numbers 1 to 3 are left, middle and right, 4 to 7 the wheel (one press per notch), 8 and 9 back and forward.
- **Wayland** (`mouse/linux_devices.rs`): the devices with a left button (touchpads skipped), opened read-only and never grabbed,
  one `poll()` thread with the wake pipe. The kernel's per-reader event mask (`EVIOCSMASK`, Linux 4.4 and newer) is set to the
  buttons and the two wheel codes, so the pointer's axes are not queued for the app and `poll()` does not wake when the mouse moves.
  If a kernel refuses the mask, movement is read and dropped unread and the Debug event log says so once.
- What both readers share (the device folder, opening read-only, `poll()` and the wake pipe) is in `linux_poll.rs`.
- CI: the x11 job turns the input on in the installed app and clicks buttons 1 2 3 4 5 8 9 with `xdotool`, then moves the pointer and
  expects nothing; the wayland job runs the device tests on a uinput virtual mouse (every button and wheel direction, no wake while
  it moves 1,000 times, and the missing-permission error).

### The controller (off by default)

One method on X11 and Wayland ([proposals/controllers.md](proposals/controllers.md)): `gamepad/linux_devices.rs` opens the
devices with `BTN_SOUTH` and `ABS_X` read-only, never grabbed, in one `poll()` thread with the wake pipe. What the events mean
is in `gamepad/evdev_bits.rs`, tested on every system.

- **What is read:** the event mask is set to the keys, the D-pad hat, the trigger axes and the stick axes (`evdev_axes.rs`
  finds them), so other axes, such as a PlayStation controller's motion sensors, neither queue events for the app nor
  wake it. A stick wakes the reader only while it moves.
- **Plugged in later:** the thread also watches `/dev/input` with inotify (`linux_poll.rs`) and opens a controller when its
  file appears or becomes readable. Only the first controller opened is shown.
- **Permission:** most desktops give the person at the computer the controllers (systemd's `uaccess`), so the `input` group
  is often not needed. The "no permission" error is shown only when a controller exists and can't be opened; other locked
  devices are told apart through their capabilities in `/sys/class/input`, which everyone can read.
- **X and Y:** the kernel's codes 0x133 and 0x134 mean X and Y on Xbox drivers but the top and left buttons on Sony's
  and Nintendo's; `face_layout` picks by the maker number. Other makers are read as Xbox-style.
- CI: the wayland job runs the device tests on a uinput virtual Xbox 360 controller (buttons, D-pad, a trigger, a release on
  unplug, stick and trigger values, one plugged in after the start, no wake while an axis that is not a control moves 1,000
  times, and the missing-permission error).

### Linux packaging and release

**Downloads:** `.github/workflows/linux-app.yml` builds `Keystroke-Overlay_<version>_linux-x86_64.AppImage`
and `_linux-amd64.deb` on Ubuntu 22.04 with no secrets; `release.yml` attaches them after the Windows release
(`linux-publish`), and `ci.yml` builds them whenever the app's Rust code, packages or workflows change. The steps and what to know are in
[RELEASING.md](RELEASING.md), Linux download. Built locally: both bundles, and the AppImage starts.

**In-app updates on Linux (from v2.0, AppImage only):** `linux-app.yml` builds without the key; then `linux-publish` in
`release.yml` signs the finished AppImage and adds `linux-x86_64-appimage` and `linux-x86_64` entries to `latest.json` (and
`stable.json` for a Stable release). A copy installed from the .deb never checks (`updates_in_app` in
`commands/updates.rs`) and says to download new versions instead. Details: [RELEASING.md](RELEASING.md), Linux download.

### Automated Linux tests

`.github/workflows/linux-tests.yml`, called by `ci.yml` after the build, installs the .deb on two virtual desktops:
- **X11** (Xvfb, xdotool): keys reach the overlay's key stream; key labels follow a layout change (US to French);
  a two-group switch (`us,fr`, Alt+Shift) is tried as information only.
- **Wayland** (headless Weston, a uinput virtual keyboard): a test user outside the input group gets the input-group
  error; added to the group, every press and release is captured; then the installed app delivers them to the key stream.
- Both start the AppImage once.

It runs in CI on every pull request and every push to main and the work branches, and passed in full on 2026-10-18 (both jobs). What it can't cover: a real
GNOME or KDE tray, games (Steam through XWayland is untested), and OBS on Linux.

## Testing on Linux

```bash
npm test                                         # unit tests, including the Linux key table and filter
xvfb-run -a cargo test --manifest-path src-tauri/Cargo.toml -- --ignored x11    # X11 capture starts and stops
```

Manual end-to-end check on an X11 desktop (or under `xvfb-run`): run `npm run dev`, open the OBS URL in a browser, and
press keys in another window; or with `xdotool key w` while a WebSocket client is connected to `ws://127.0.0.1:7878/ws`,
which should receive `{"t":"d","k":"KeyW"}` then `{"t":"u","k":"KeyW"}`. `node tests/linux/overlay-check.mjs keys -- xdotool key w a s d`
does that check for you while the app runs. On Wayland, add yourself to the `input` group first, then type in any window.
