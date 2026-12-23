# Privacy

Keystroke Overlay shows your key presses on stream, so it has to watch your keyboard. That is a sensitive
thing for software to do, so this page says **exactly** what the app does with that access, what it never does,
and how you can check every claim yourself instead of trusting it.

*Applies to v1.1 and later; parts marked with a version apply from that version. Last reviewed: 2026-10-19.*

## The short version

| | |
|---|---|
| Keystrokes are **never written to disk** | No file, log, history or cache ever contains what you typed. |
| Keystrokes are **never sent over the internet** | The only place they go is a local web page on **your own PC**, which OBS reads (over a connection that never leaves your PC). |
| **No telemetry, analytics, crash reports, accounts or ads** | The app has no code for any of them. |
| The overlay server listens on **127.0.0.1 only** | It cannot be reached from another computer or from the network. |
| The only internet contact is **GitHub, for updates and release notes** | Never keystrokes, never your settings, never anything that identifies you beyond the normal facts of an HTTPS request (see below). |

## What the app can see

While it is running, the app can see **every key you press or release on this computer, in any program** — including
games, password boxes and private chats. That is unavoidable: the way the app reads keys so the overlay works in games (the keyboard hook or Raw Input on
Windows, XInput2 on Linux X11, the read-only keyboard devices on Linux Wayland, a listen-only event tap on a Mac) sees all keys, exactly like any other keystroke-display tool.

What it records about each event is only *which physical key* and *down or up* (for example `KeyW`, down). It does not
build up the text you type, and it keeps no history: it remembers only which keys are held **right now** so a key can
never look stuck.

From v2.0, so key labels can follow your keyboard language, the app asks the system **which keyboard layout is in
use** (for example French AZERTY) and which character each letter key prints on it. It asks at start-up and again when
the layout may have changed: when you switch layout (macOS and Linux tell the app), when another window comes to the
front, or just after you let go of Shift, Alt, Ctrl or Win (on Windows, where a switch inside one window isn't
announced). For that last one it only notes that a modifier key was released, never which other keys you typed. The
layout is a fact about the keyboard, not about anything you type, and it stays in memory.

From v2.0 you can also set a **pause shortcut** (General → Pause shortcut, off by default). The app then asks the system (Windows,
macOS or Linux) to tell it about that one key combination only; it sees no other key that way, and registers nothing while the
shortcut is off. The shortcut plugin isn't even loaded until you set a shortcut (and once loaded it stays until the app
quits). The check in `tools/check-privacy.mjs` makes sure shortcuts and the plugin live only in `hotkeys.rs`.

With **OBS scenes** on (**General → OBS scenes**, off by default), the overlay page that OBS shows asks OBS which
scene is on air, inside OBS, to follow the rules you wrote (hide the keys, or show another layout). The scene's name stays
in that page: it is never saved, logged or sent anywhere, not even to the app. Only the rules you write are saved, with
your other settings.

The app can also show your **mouse** (off by default). With it on, the app also
sees **which mouse button is pressed or released and which way the wheel turns**, in any program, and nothing else about
the mouse: **never where the pointer is, never how it moves, never which window or program you click.** That matters
more than for keys: where you click can show what is on your screen. So the app is built not to ask: on Windows it
reads the mouse through Raw Input and looks only at the button and wheel flags of each record, never at its movement
fields (a record with neither is dropped at once), and it never asks for the cursor position. On Linux it listens for
button events only (X11: it never selects motion events) or, on Wayland, reads the mice in `/dev/input` read-only with the
kernel told to queue only buttons and the wheel for the app, so movement never reaches it and the thread does not wake when
the mouse moves; on macOS its event tap is asked only for button presses and releases and wheel events (never mouse-moved or dragged ones, so the app does not even wake while the pointer moves), and it needs the same Input Monitoring permission as the keys. Which buttons are held right now
stays in memory, like keys, and Pause drops them too. While the mouse is off, nothing runs and nothing is registered.
The check in `tools/check-privacy.mjs` fails the build if the code ever asks for the pointer's position or movement.

On Windows, Linux and macOS the app can also show one **game controller** (off by default). With it on, the app also sees
**which controller button is pressed or released** and **where its two sticks and two triggers are** (to move them on
the drawn controller), in any program, and nothing else: never the controller's name, serial number, battery or motion
sensors, and nothing is ever sent to the controller (no rumble, no lights). On Windows, Raw Input only wakes the app
when a controller sends something; the app never reads that record itself, it then asks XInput for the buttons, sticks
and triggers. On Linux the app opens the controllers in `/dev/input` **read-only** and asks the kernel for the buttons,
the D-pad, the sticks and the triggers only. On macOS Apple's GameController framework calls the app when a
controller changes, and the app reads only its buttons, D-pad, sticks and triggers; the parts of the library that read a
controller's battery or motion or drive its lights and haptics aren't even built into the app. A controller
GameController doesn't list is read through macOS's HID layer instead: the app asks only for game pads and joysticks
(never keyboards or mice), opens them **shared** (never taking them from other apps), and reads their button, stick,
trigger and D-pad values plus two numbers, the maker's and the product's, only to know which button is which; never the
controller's name or serial number, and nothing is written to it. Which buttons are held and where the sticks are right
now stays in memory, like keys, and is sent only to the overlay. **Pause** stops the sending, but the app keeps following
the controller in memory (only what is held right now), so a button or stick you still hold is drawn right when you
resume. Keys and mouse buttons are not followed: Pause drops those.
While the controller is off, nothing runs, nothing is registered and no device is open. On macOS no permission is
asked for (Apple documents none for game controllers; whether macOS ever asks for one before the HID fallback opens a
game pad is still to be confirmed on a Mac); the Input Monitoring permission stays the keyboard's and the mouse's.

Use **Pause overlay** (tray menu) whenever you are about to type something private on stream. While paused, the app
forwards nothing at all.

## Where keystrokes go

```
keyboard (and mouse buttons and wheel, and controller buttons, sticks and triggers, if you turn them on)  ->  hook / Raw Input and XInput (Windows), XInput2 or the input devices (Linux), event tap, GameController and the HID layer (macOS)  ->  memory  ->  local web server (127.0.0.1)  ->  the overlay page in OBS
```

Every step happens on your PC, in memory. When the key is released the event is gone. There is no step that writes
to disk and no step that uses the network.

### The two input methods (**General → Keyboard input**)

- **Standard** reads keys through a Windows *keyboard hook*. **Compatibility** reads them through Windows *Raw Input*.
- They differ only in *how Windows hands the key events to the app*. Both see the same keys, record the same two facts
  (which key, down or up), keep nothing, and send nothing anywhere except the local overlay page. Choosing one over the other
  changes nothing about your privacy.
- **On Linux** (X11 desktops, from v1.4), Standard reads keys through X11's *XInput2 raw key events* instead. It
  works the same way: listen-only, the same two facts per key, kept only in memory, sent only to the local overlay page. Any
  program on an X11 desktop can listen this way; the app doesn't gain a power others don't already have
  ([docs/LINUX-PORT.md](docs/LINUX-PORT.md)).
- **On Linux Wayland desktops** (from v2.0), Wayland doesn't let one app see another's keys, so Standard reads the
  keyboard devices in `/dev/input` directly. It opens them **read-only and never grabs them**, so every other app still
  gets every key; it keeps the same two facts per key, only in memory, sent only to the local overlay page. Reading those
  devices needs the **`input` group**, which you add yourself (`sudo usermod -aG input $USER`, then log out and in). Be
  aware that the group is not just for this app: **every program you run can then read the keyboards**, so only do it if
  you trust the programs on your computer, and remove yourself again with `sudo gpasswd -d $USER input`. The settings window
  says this before you do it. `npm run check:privacy` fails if the code ever grabs a keyboard, makes a virtual input
  device or sends input events, or reads the devices anywhere but `keyboard/linux_devices.rs`.
- **On macOS** (from v2.0), Standard reads keys through a *listen-only event tap*. It gets a copy of each key event and
  can never change, block or send keys. It records the same two facts per key (which key, down or up), keeps them only in
  memory, and sends them only to the local overlay page. Because it is listen-only, macOS asks for **Input Monitoring**
  and nothing broader: the app is not given the Accessibility permission, which would allow controlling other apps.
  You switch it on yourself in System Settings > Privacy & Security > Input Monitoring, and can switch it off there at any
  time. `npm run check:privacy` fails if the code ever creates a tap that is not listen-only.
- **Passwords on macOS can't reach the overlay.** While a password field has focus, macOS turns on *Secure Event Input*,
  which stops every event tap, this app's included. The overlay simply shows nothing during that time. The app only asks
  macOS whether Secure Input is on, to explain why keys are missing; it never sees what is typed
  ([docs/MAC-PORT.md](docs/MAC-PORT.md)).

## What is stored on disk

Only things you chose, plus two recovery files (below), in the app's data folder: `%APPDATA%\com.keyoverlay.app\` on
Windows (and the web view's normal cache in `%LOCALAPPDATA%`), `~/Library/Application Support/com.keyoverlay.app` on a Mac,
`~/.local/share/com.keyoverlay.app` on Linux:

- `settings.json` (+ `settings.json.bak`, the previous copy): your style, layout choices, hidden keys, custom labels, port, preferences,
  and two things the app keeps for itself: the tray menu's words in your language, and the version number that last
  captured a key (so a Mac can offer to renew its keyboard permission after an update). Never which key
- from v1.4.0: `settings.vN.json`, a copy kept if the settings were written by a newer version of the app (you went back
  a version). When you go forward to that version again, its settings are put back and the copy is deleted. This works
  between versions from v1.4.0 on; going back to v1.3.0 or earlier still loses the newer settings
- `presets/`, `fonts/`, `layouts/` (plus empty `animations/` and `themes/` folders): files you created or added. A layout
  made **From a KLE file…** is saved there like any layout you made; the KLE file you picked is only read, never copied
  or sent
- from v1.4.0, only if the app crashes: `crash-note.txt`, one line saying which version crashed, where in the app's code
  and how long after starting (never the crash message, never a key). The next start reads it into the event log and
  deletes it
- the app's installed files

Nothing in there contains keystrokes. To remove everything: uninstall, then delete that folder.

**The event log.** The app keeps a short event log **in memory only**, so a bug report can say what happened: what the
app did (the server started, keyboard input failed, an update check ran), never which keys were pressed. At all times it
holds the last 100 important events; it is never written to disk, never sent anywhere, and gone when the app closes.

**Debug mode** (off by default; **General → Advanced**) adds a developer tab, and the event log then also records everyday steps
(the last 300 lines; turning Debug mode off forgets them). Nothing is written to disk (apart from the self-test's tiny test file, two bytes, created and deleted at once), and nothing is sent anywhere. Its optional Key monitor shows key presses in the settings window only, for at most 60 seconds, only after you press Start. See [docs/DEBUGGING.md](docs/DEBUGGING.md).

## When the app talks to the internet

Exactly three things, all with GitHub (`github.com`, `api.github.com`, and GitHub's download servers for release files), and all visible in the settings window:

1. **Update check** — fetches a small manifest file (`latest.json` or `stable.json`) from this project's GitHub releases.
   Runs when you click *Check now*, and — if you leave *Check automatically* on — 45 seconds after the app
   starts, then about once an hour while it runs (and when the settings window opens). The setting is on by default;
   turn it off and the app **never** checks by itself. A Linux copy installed from the .deb never checks at all (it can't
   update itself).
2. **Update download** — only after you click *Update now*. The download is verified against a signing key built into
   the app; a file that does not match is rejected and never run.
3. **Release notes** — the "What's new" window / *Release notes* fetches the notes for one version from
   `api.github.com`.

What GitHub can see in those requests is what any website can see: your **IP address**, the time, and a user-agent:
`KeystrokeOverlay/<version>` (for example `KeystrokeOverlay/2.1.0`), the same on update checks, update downloads and release notes. It names the app and its version, and nothing else. The app sends **no** user ID, device ID,
settings or keystrokes, and sets no cookies. GitHub's own privacy statement governs what GitHub does with its logs.

If you never use updates, you can block the app in your firewall and everything else keeps working.

## The one limit you should know about

The local server only accepts connections from this computer, and it refuses requests that come from websites
(it checks the `Host` and `Origin` headers, so a web page cannot open a connection to it). But it does **not
authenticate** other *programs* on the same computer. So:

- A program already running on your PC, as you, could connect to the overlay port and receive key events. (Such a
  program could also install its own keyboard hook, so this does not give it a power it did not already have.)
- On a PC where **other people are logged in at the same time** (fast user switching, shared or terminal
  servers, on any system), their programs could connect to your port too.

If that matters to you: use *Pause overlay*, use the app only on a PC you alone use, or turn on the optional **Secure link** (General → Connection → Secure my OBS URL). With it on, your OBS URL carries a private key and the
server refuses every data request and the key-press stream without it, so other programs and other users of the PC can't listen in.
It is off by default (the link stays simple); turning it on means pasting the new link into OBS once, and "Make a new key"
cuts off old links. The overlay's own public page and scripts stay open because they contain nothing private, and the key itself is
never sent to the overlay. The key is part of the link, so it is stored wherever the link is: in OBS's scene files, and
anywhere you paste it. Treat the link like a password, keep it off your stream, and use "Make a new key" if it got out.

## Things outside this app's control

- **The system's web view** draws the settings window: Microsoft Edge WebView2 on Windows (a Microsoft component;
  Microsoft's diagnostic-data settings in Windows apply to it), WKWebView on a Mac, WebKitGTK on Linux. The settings window only ever loads this app's own local pages.
- **OBS Studio** (or whatever browser source you use) renders the overlay. Its behavior is its own.
- **The operating system** itself, and any other software on your computer.
- **Custom animations and themes you add yourself** are small programs (JavaScript) that the overlay runs, so they
  see what the overlay sees, your key presses included. The built-in ones are part of this project and checked like
  the rest; only add others you wrote yourself or trust ([EXTENDING.md](docs/EXTENDING.md)). The overlay page's
  security policy lets it load and contact only this app's own server on your computer, so even a bad one can't send
  your keys anywhere else.

## How to check it yourself

You do not have to take our word for any of this. The automatic check in every build (`tools/check-privacy.mjs`)
guards against the obvious mistakes, such as network or logging code in the wrong file; it is a tripwire, not a proof,
which is why these ways to check matter.

1. **Read the code.** It is small. These searches in `src-tauri/src/` show everything:
   - network access: `grep -rnE "reqwest|updater_builder|TcpStream|UdpSocket|connect_async" src-tauri/src` → only `commands/updates.rs`
   - servers: `grep -rnE "bind\(|TcpListener" src-tauri/src` → only `server.rs`, bound to `127.0.0.1`
   - disk writes: `grep -rnE "fs::write|fs::copy|File::create|OpenOptions" src-tauri/src` → only settings, presets, fonts, layouts, files you export (to a place you pick), the crash note and the downgrade copy (`crash.rs`, `downgrade.rs`), and the Debug self-test's tiny
     `.write-test` file (two bytes), created and deleted at once (the unit tests in `settings/tests.rs` also match:
     they write to scratch folders), never the keyboard, mouse, controller or server code
   - logging: `grep -rnE "println!|eprintln!|dbg!|log::" src-tauri/src` → nothing
   - the pointer: `grep -rnE "GetCursorPos|MSLLHOOKSTRUCT|WH_MOUSE_LL|lLastX|lLastY|CGEventGetLocation|XI_RawMotion|root_x|event_x" src-tauri/src` → nothing (the mouse input reads buttons and the wheel only, `src-tauri/src/mouse/`)
2. **Watch its sockets.** With the app running, `netstat -ano | findstr <its process id>` on Windows (the process id is in
   Task Manager), `lsof -iTCP -a -p <pid>` on a Mac or `ss -tlnp` on Linux shows one listening socket on `127.0.0.1` and
   nothing else. The only outward connections are the update check and download
   above: with *Check automatically* on (the default), the first one comes about 45 seconds after start.
3. **Block it.** Add a firewall rule blocking the app's outbound traffic: the overlay keeps working, only updates stop.
4. **Watch the disk.** Process Monitor (Microsoft Sysinternals) filtered to the app shows writes only inside its data folder.
5. **Build it yourself.** See [CONTRIBUTING.md](CONTRIBUTING.md) — compile from source and compare behavior.

## Reporting a problem

Think you found a privacy or security problem? Please use GitHub's private vulnerability reporting on this repository
(Security tab → *Report a vulnerability*) rather than a public issue. See [SECURITY.md](SECURITY.md).
