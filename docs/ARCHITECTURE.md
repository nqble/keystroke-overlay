# Architecture

A small Tauri v2 app: a Rust backend (keyboard hook + local web server + tray) and two web pages (the overlay OBS
loads, and the settings window). No bundler and no build step: the settings window uses Preact with htm (copied into
`ui/settings/vendor/`), and the overlay is plain JavaScript.

## Folder map

```
keystroke-overlay/
├── README.md  PRIVACY.md  LICENSE  SECURITY.md  CONTRIBUTING.md  CODE_OF_CONDUCT.md  CHANGELOG.md  app.config.json (the app's name, repository, identifiers)
├── .claude/            for Claude Code sessions: skills copied from other projects (skills/, each with its SOURCE.txt and
│                       LICENSE) and two Claude Code hooks turned on in settings.json (commit-message format, no push to main)
├── .github/            workflows: CI, one-click Release, E2E (Windows), Mac app build, Linux app build and Linux tests, key filter proofs, Devbuild (by hand), CodeQL, security scan; issue + PR templates, dependabot
├── docs/               you are here; README.md is the index. decisions/ explains why things are the way they are;
│                       design/ holds approved designs; proposals/ holds plans for things not built yet;
│                       schemas/ holds the JSON schemas for layout and preset files
├── assets/             logo/: the logo as SVG (app, devbuild, tray); the app's icons are made from it
├── tests/              e2e/ (the real app, driven), ui/ (JS unit tests), visual/ (screenshot tests), install/, bench/
│                       (speed and memory), lib/ (the shared lock), linux/ (the key-stream and key-label check the Linux CI runs); see tests/README.md. Rust unit tests live next to the code
├── tools/              linux/ (the AppImage's AppRun with its checksum, used by linux-app.yml instead of a download), release.mjs (build, installer, update signature + manifests, in stages for code signing), notices.mjs (third-party licenses for the installer), changelog-section.mjs (release notes + their format check),
│                       check-privacy.mjs (+ privacy-patterns.mjs), check-style.mjs, check-docs.mjs (where docs live, the indexes, links, spelling and names) with its word list in word-rules.mjs, check-systems.mjs (settings-window text must not name Windows-only things), check-config.mjs + app-config.mjs (the app's name, repository and identifiers agree everywhere; app.config.json is the list), vendor.mjs (copies Preact + htm), gen-layouts.mjs, preview.mjs (the overlay in a browser),
│                       ui-sandbox.mjs + sandbox/ (the settings window in a browser, docs/DEBUGGING.md), devbuild.mjs + devbuild-title.mjs (a test installer),
│                       dev-debug.mjs (npm run dev:debug)
├── src-tauri/          the Rust app
│   ├── tauri.conf.json   app + updater configuration
│   └── src/
│       ├── main.rs         entry point: starts everything
│       ├── keyboard/       key capture: two interchangeable methods feeding one pipeline
│       │   ├── mod.rs        controller (switch methods live), key bus, dispatcher thread
│       │   ├── hook.rs       Standard method: Windows low-level keyboard hook (WH_KEYBOARD_LL)
│       │   ├── rawinput.rs   Compatibility method: Windows Raw Input (hidden message-only window)
│       │   ├── windows_labels.rs Windows: what each typing key prints on the layout in front, and its watcher
│       │   ├── tracker.rs    repeat filtering, which keyboard holds each key, and stuck-key protection (a short timer while a key is held), shared by both methods
│       │   ├── keymap.rs     key-naming table (virtual key + scancode -> DOM "code"), shared
│       │   ├── x11.rs        Linux: X11 key capture with XInput2 raw events
│       │   ├── linux_devices.rs Linux: Wayland key capture, reading the keyboard devices (input group)
│       │   ├── linux_keys.rs Linux: X11 key numbers -> the same DOM "code" names, plus the repeat filter
│       │   ├── x11_labels.rs Linux: what each typing key prints (XKB), and a watcher for layout switches
│       │   ├── macos.rs      macOS: key capture with a listen-only event tap (needs Input Monitoring)
│       │   ├── macos_keys.rs macOS: key codes -> the same DOM "code" names, plus the repeat and stuck-key filter
│       │   ├── macos_labels.rs macOS: what each typing key prints on the user's keyboard (key labels for other languages)
│       │   └── proof_overlay.rs, */proofs.rs optional Kani proofs of the three key filters and the key names, never in the app (see tests/README.md, "Proofs of the key filters")
│       ├── linux_poll.rs   Linux: what the device readers (keyboard, mouse, controller) share: the device folder, opening read-only, poll() with a wake pipe, the plug-in watch, the event mask
│       ├── mouse/          mouse buttons and wheel (plan: docs/proposals/mouse-input.md); off by default (inputs.mouse.enabled); the Windows, Linux and macOS methods work
│       ├── gamepad/        one game controller's buttons (docs/proposals/controllers.md); off by default (inputs.gamepad.enabled); buttons, sticks and triggers; Windows: Raw Input wakes it, then it reads XInput; Linux: the controllers in /dev/input, read-only; macOS: Apple's GameController calls a handler on a dispatch queue of ours (macos.rs; what it gives means is gc_bits.rs, tested everywhere), and controllers it doesn't list are read through IOHIDManager on a run-loop thread of ours (macos_hid.rs; their values mean hid_bits.rs, their button orders are hid_maps.rs); analog.rs throttles stick and trigger values
│       │   ├── names.rs      every system's button and wheel codes -> our names (Windows, X11, evdev, macOS; tested everywhere)
│       │   ├── wheel.rs      wheel turns -> whole notches, and one press per direction per MIN_TAP_MS (tested everywhere)
│       │   ├── rawinput.rs   the Windows method: Raw Input (started by Bus::set_mouse, the command set_mouse_input)
│       │   ├── x11.rs        the Linux X11 method: XInput2 raw button events (shares the keyboard's X connection code)
│       │   ├── linux_devices.rs the Linux Wayland method: the mice in /dev/input, read-only, movement masked out (EVIOCSMASK)
│       │   └── macos.rs      the macOS method: a second listen-only event tap, buttons and wheel only (needs Input Monitoring, like the keyboard)
│       ├── server.rs       local web server (127.0.0.1) + WebSocket
│       ├── layout_order.rs which layouts show and in what order (layout.order, DEFAULT_ORDER); the tray uses it, ui/settings/layout-order.js mirrors it
│       ├── obs_scenes.rs   cleans the OBS scene rules (obs.scenes); the overlay follows them inside OBS (ui/overlay/obs-source.js)
│       ├── app_info.rs     the app's name, repository and identifiers (must match app.config.json; npm run check:config)
│       ├── grid.rs         the even-grid layout style: key positions, sent with every layout
│       ├── settings.rs     settings file: defaults, versioned migrations, loading and saving, backup (tests in settings/tests.rs)
│       ├── sanitize.rs     cleaning settings from outside: types, ranges and rules, one table line per setting
│       ├── downgrade.rs    going back a version and forward again without losing settings (settings.vN.json)
│       ├── state.rs        shared app state + small helpers
│       ├── window.rs       the settings window (created on demand, destroyed on close)
│       ├── tray.rs         tray icon/menu + quick actions (pause, layout, restart server)
│       ├── tray_words.rs   the tray menu's words in the window's language: sent by the window, saved, English until then
│       ├── debug.rs        the in-memory event log (important events always, details in Debug mode), health snapshot, test switches (docs/DEBUGGING.md)
│       ├── crash.rs        the crash note: where the last run crashed, read and deleted at the next start
│       ├── hotkeys.rs      the optional global pause shortcut (registers only the one the user set)
│       ├── device_keys.rs  a layout's drawn-device choices: the shape (deviceDrawings), extra buttons' keys (deviceKeys) and devices added to it (addedDevices), cleaned
│       ├── input_kinds.rs  showing or hiding a whole input per layout (hiddenInputs): cleaning, and the tray's Show menu
│       ├── key_labels.rs   key labels that follow the user's keyboard language and the system's own key names (style.keyLabels)
│       ├── key_angles.rs   turned keys: cleaning a layout key's `r` and a profile's `rotations` (key rotation, being built)
│       ├── platform.rs     the few OS-specific calls (porting starts here)
│       └── commands/       what the settings window can call
│           ├── mod.rs        lists the command files
│           ├── settings.rs   state, save, port, autostart, input method, secure link, reset, first run, copy, quit
│           ├── appearance.rs settings window themes: lists the theme files built into the app
│           ├── language.rs   the settings window's language: lists the language files built into the app, the saved choice
│           ├── assets.rs     fonts, presets, layouts (create, import, export), opening folders
│           ├── layout_import.rs  a layout from a keyboard file the user picks (KLE, NohBoard): the file picker, the Windows typing-key table and add_layout (keys cleaned by sanitize.rs)
│           ├── keyboard_access.rs  macOS: the Input Monitoring permission and Secure Input (the keyboard access notice)
│           ├── actions.rs    pause / layout / restart wrappers
│           └── updates.rs    update check + install, release notes, "What's new"
└── ui/
    ├── overlay/          what OBS loads (served from inside the exe)
    │   ├── layouts/*.json     one file per keyboard layout
    │   ├── animations/*.js    one file per animation
    │   ├── themes/*.js        one file per built-in theme
    │   └── registry.js, overlay.js, overlay.css, index.html, fit.js (fit in the OBS box), turn.js (turned keys: angle and covered box), structure.js (when the keys are rebuilt), input-kinds.js (which input a key belongs to, for hiding a whole input), devices.js and devices/*.svg (drawn mice and controllers), added-devices.js (devices the person added to a layout), analog.js (moves a drawn controller's sticks and fills its triggers), lit-elements.js (what lights for each key code: a key and any drawn part with that code), taps.js (a tap, such as a wheel notch or PrintScreen, shows for at least 100 ms), obs-source.js (OBS scene rules, inside OBS only), config-reads.js (settings sent during a slow read win over it), missing-layouts.js (reads the layout list again, once for each layout it doesn't know)
    ├── globals.d.ts      type hints for npm run check:types (window.__TAURI__ and friends)
    └── settings/         the settings window: plain ES modules, one job per file (settings.js is the entry point)
        ├── index.html     the window's page; logo.png
        ├── settings.css   the shared look: design tokens (its :root), the page, scrollbar, scroll fade; scripts only
        │                  hand it CSS variables, never inline styles (tools/check-style.mjs enforces both)
        ├── tabs.css, header.css, pause-button.css, popups.css, debug.css, keys.css, keyboard-access.css   one file per part of the window
        ├── start.js       the page's first script: picks the language file (words.js), then loads settings.js
        ├── settings.js    picks the tab, draws the window, starts everything
        ├── state.js       what the window remembers while open (settings, layouts, current tab, ...)
        ├── helpers.js     small tools: talk to the app, build page elements, toasts (imports only text.js)
        ├── html.js        Preact with htm for new screens (html.d.ts: its types); the libraries are copies in vendor/
        ├── vendor/        Preact and htm, copied by tools/vendor.mjs, pinned and fingerprint-checked (never edit)
        ├── controls.js    CONTROLS: the table that draws every slider, color picker and dropdown
        ├── preview.js     saving a change, the live preview, the OBS address bar
        ├── profiles.js    per-layout key edits: hidden keys, labels, moved and resized keys; the snap helpers
        ├── added-devices.js  a mouse added to any layout, as plain logic: the layout with it, where it goes (tested)
        ├── mouse-input.js turning the mouse input on or off (General → Mouse, and Add in the Keys tab)
        ├── popup.js       the shared popup: keyboard focus for every popup, and dialog()
        ├── dialogs.js     New layout (Start from: Blank, Built-in, From a KLE file, From a NohBoard file on Windows) and Reset all settings, built on popup.js
        ├── obs-scenes-popup.js  the Edit scenes popup (General → OBS scenes); its row rules in obs-scene-rules.js
        ├── first-run.js   the first run setup screen (new installs; General → First run setup opens it again)
        ├── other-layouts.js  New layout's Built-in choice: built-in layouts not on the Layout tab
        ├── layout-order.js  which layouts the Layout tab shows and in what order; moving and dropping (tested)
        ├── drag-press.js   one press on a Layout tab card: click or drag, which gap, which click to swallow (tested)
        ├── kle.js         the KLE reader: a keyboard-layout-editor.com file → keys with places, sizes and legends (a port of kle-serial, MIT; tested)
        ├── key-names.js   the keys the app can see (by code, checked against keymap.rs), their friendly names and groups, and the legend table (tested)
        ├── key-picker.js  what a key press means while an extra button of a drawn mouse listens for its key (tested)
        ├── kle-layout.js  KLE keys → a layout: places (turned keys keep their angle, r), each key's code from its legends, Unlinked<n> placeholders (tested)
        ├── kle-import-popup.js  New layout's From a KLE / NohBoard file choices and the import review popup (picture, name, what was found)
        ├── nohboard-layout.js  a NohBoard keyboard.json → a layout: pixels to keys, virtual keys to codes, mouse names (tested)
        ├── json-lenient.js  JSON with a byte-order mark or trailing commas, as NohBoard's files have (tested)
        ├── menu.js        the small "⋯" and right-click menus; no browser right-click menu, no dragging except layout cards
        ├── blocks.js      the v2.0 building blocks as Preact components (blocks.css; choice-keys.js: their arrow keys)
        ├── notes.js       release notes: the small markdown reader, typing reveal, the notes popup
        ├── update-popup.js  the update button, its popup and the download progress
        ├── github-link.js the small GitHub button under the tabs (opens the project page through open_project_page)
        ├── icons.js       the small icons (pause, play, close, menu dots, zoom, arrows) drawn as centered shapes
        ├── theme-colors.js  settings window themes: every color worked out from six base colors (default stays in settings.css)
        ├── app-themes.js  settings window themes: loading the theme files, applying one (colors, logo); themes/*.json, one per theme
        ├── devbuild-look.js  a devbuild's switch (General → Advanced) between its purple logo and the theme-colored one
        ├── release-notes.js  the release notes' five sections, shared with the release check (tested)
        ├── messages.js    messages from the app (tray, updates, progress), re-reading its state
        ├── obs-status.js  the header's "Live in OBS / Paused / Not connected" status (plain logic, tested)
        ├── pause-button.js  the round pause button on the live preview (same switch as the tray)
        ├── eye-button.js, eye-button.css, input-choice.js  the eye button under it: show or hide the keyboard, mouse and controller (same choice as the tray's Show menu; tested)
        ├── scroll-fade.js   the soft fade at the edges of every scrolling area
        ├── header.js      the header's status, Copy OBS URL and Update ready, drawn with Preact (paintHeader)
        ├── windowbar.js   the window's own minimize / maximize / close buttons
        ├── keyboard-access.js  macOS: the notice that asks for keyboard access (logic in access-notice.js)
        ├── shortcut.js    the pause shortcut's text: a key press -> "Ctrl+Shift+KeyP" and back to a friendly name (tested)
        ├── themes.js      plain logic for the Style tab's theme cards (tested)
        ├── system-fonts.js  the font list for this system (Windows fonts or Mac fonts)
        ├── system-words.js  words that differ per system (systemWord(); the words are the systemWords group of locales/en.js), which inspector
        ├── text.js        texts shared by several screens (group "shared" of locales/en.js)
        ├── words.js       a file's texts in the chosen language, English for any missing (locales/<code>.js; npm run check:locales checks them)
        ├── locales/       one file per language, en.js the source (docs/proposals/interface-languages.md)
        ├── debug/         the optional Debug tab, one file per tool; index.js draws it (docs/DEBUGGING.md)
        ├── debug-report.js  the Debug tab's reports as plain logic: scrubbing, settings diff, the bug report text (tested)
        └── tabs/          one file per tab (layout, keys, style, animation, general; the Debug-only tab is debug/; layout-card.js, style-*.js and general-*.js are
                           parts of those); index.js lists them in order
            The Keys tab is several files: keys.js (the tab, its heading, hint line and shortcuts), keys-toolbar.js (the
            toolbar: history, Add (keys-add.js), Snap, Grid, Hidden keys, Close gaps, Reset; also nudging), keys-inspector.js (the panel on
            the right: show, label, size and place of the selected keys; keys-device.js adds a drawn mouse's Shape and extra buttons), keys-arrange.js (the movement maths, plain functions with unit tests)
            and keys-history.js (undo and redo). The keyboard itself is the editor in editor/ ([design/key-editor.md](design/key-editor.md)):
            editor.js builds the board once (loaded the first time the Keys tab opens) and keeps it alive, so zoom, pan and the
            key elements survive leaving the tab, and it sets only CSS variables. Its parts are one file each, sharing one
            `ctx` object (context.js): view.js (zoom and pan; the wheel, pinch, Space + drag and middle-button gestures are
            attached by view-gestures.js), drag.js (moving keys), resize.js (the handles), rotate.js (the turning handle), marquee.js (selecting with a box)
            arrange-bar.js (align and space evenly) and device-drawing.js (a mouse or controller block drawn from the same ui/overlay/devices/ file OBS shows, through the device_drawing command). places.js says where the keys are. The geometry is in keys-board.js
            (board size and limits), keys-view.js (zoom and pan), keys-guides.js (snapping guides), keys-turn.js (turning keys: angles, covered boxes, overlap) and keys-gestures.js (what a
            wheel, pinch or press over the board means, per system), plain functions with unit tests.
```

## How a key press travels

```
key press → capture method on its own thread:
              Standard      WH_KEYBOARD_LL hook (tiny callback, never blocks input)
              Compatibility Raw Input (registers to receive a copy of keyboard input; nothing sits in the input path)
              (Windows; on Linux XInput2 or the keyboard devices, on a Mac a listen-only event tap: keyboard/)
          → KeyTracker (drops OS repeats, counts the keyboards holding each key, releases keys that are really up, also from a 250 ms timer while any key is held) → channel → dispatcher thread (tracks held keys; sends nothing while paused: keys and mouse buttons are dropped, controller buttons still followed in memory)
          → tokio broadcast → each WebSocket client (/ws on 127.0.0.1)
          → overlay page (OBS) toggles a CSS class on the key; CSS transitions do the animation
```

- The method is chosen in **General → Keyboard input** (`general.inputMethod`: `hook` default, `rawinput`) and can be switched
  live: `Bus::set_method` stops the old source, releases any held keys (mouse and controller buttons stay held), starts the
  new one, and falls back to the old one if the new one can't start. The framework's own Raw Input registration is disabled
  at startup (`device_event_filter(Always)`) because registrations are per process and would compete with ours.
- **Secure link (optional, off by default):** `general.secureLink` + a random 128-bit `general.linkKey`. When on, `server.rs` requires
  `?key=` (constant-time compare) on `/api/*`, `/ws`, `/fonts/*` and `/user/*`; the page and `/overlay/*` stay open (public code). `obs_url()`
  appends the key, the overlay repeats it on every request and the WebSocket, and `public_settings()` strips the key from everything the
  overlay receives. Toggling or regenerating restarts the server so old connections drop.
- Only *state changes* are sent (OS key-repeat is filtered). Nothing is stored; see [PRIVACY.md](../PRIVACY.md).
- When settings change, the server pushes them **inside the WebSocket message** (`{"t":"cfg","s":{…}}`), so the overlay
  doesn't re-fetch anything. Fonts/layout changes send `{"t":"assets"}` instead.
- The overlay animates **only `transform` and `opacity`** (GPU friendly) and has no timers while connected.

## Threads and idle cost

Capture thread (hook or Raw Input on Windows, XInput2 or the keyboard devices on Linux, the event tap on a Mac), dispatcher thread, two async worker threads (tokio), plus Tauri's own. On Windows, with the settings window closed (a v2.0 release build, measured 2026-10-20): 12 threads,
about 3 MB working set (1.2 MB private), 0 ms of CPU over 2 minutes. The settings window is created on demand and fully
destroyed on close (its WebView2 processes exit within about 10 seconds), after which the app trims its working set. On a
Mac the system's web framework stays loaded, so the app holds much more at rest: see [MAC-PORT.md](MAC-PORT.md).

## Settings

`settings.json` is versioned (`version`). On load it is migrated one step at a time (`MIGRATIONS` in `settings.rs`),
merged over `defaults()`, then **sanitized** (wrong types → defaults, numbers clamped, ids/colors validated) so a hand-edited
file or imported preset can never break the overlay. The previous good file is kept as `settings.json.bak` and used if the
main file is corrupt. A file from a newer version is copied aside before it is cleaned, and put back when that version
returns (`downgrade.rs`). Per-layout key edits live in `layout.profiles[layoutId]`.

## Extending it

- **Layout:** add `ui/overlay/layouts/mine.json` (`id`, `name`, `keys[]` with `code`, `label`, `x`, `y`, optional `w`, `h`).
  Users can also drop one into their data folder's `layouts/`. `code` is a DOM `KeyboardEvent.code` name (the table is
  `code_name()` in `keyboard/keymap.rs`).
- **Animation:** add `ui/overlay/animations/wobble.js`:
  ```js
  import { registerAnimation } from '/overlay/registry.js';
  registerAnimation({ id: 'wobble', name: 'Wobble',
    apply: ({ ms, intensity }) => ({ down: `rotate(${3 * intensity}deg)`,
      press: { ms: ms * 0.5, ease: 'ease-out' }, release: { ms: ms * 2, ease: 'cubic-bezier(.34,1.9,.64,1)' }, glow: 0 }) });
  ```
  Use only `transform`/`opacity`. It shows up as a card in the Animation tab automatically (optional `description`
  and `usesIntensity`: docs/EXTENDING.md). Themes work the same with `registerTheme`.
- **Setting:** (1) default in `settings.rs` (a range or rule line in `sanitize.rs` if needed), (2) a descriptor in `CONTROLS` in
  `ui/settings/controls.js`, (3) use it in `ui/overlay/overlay.js`. Renaming or restructuring needs a migration + test.
- **Command for the settings window:** a `#[tauri::command]` in the matching `commands/*.rs` (a feature with its own
  module keeps its command there: `set_pause_hotkey` in `hotkeys.rs`, the `debug_*` commands in `debug.rs`), registered in
  `main.rs` (`generate_handler!`).

## Updates

The only code that uses the network is `commands/updates.rs`. Channels (Stable/Latest), the signed manifests, the versioning
rule (`x.Y.0` = Stable, `x.y.Z` = Latest) and the one-click GitHub release workflow are in [RELEASING.md](RELEASING.md).

## Guard rails

`npm run check:privacy` (also in CI) fails the build if network code appears outside `commands/updates.rs`, a server binds
anything but `127.0.0.1`, the keyboard, mouse, controller or server code writes files, anything asks for the mouse pointer's position or movement, anything logs or prints, or the UI calls an external address.
Its patterns live in `tools/privacy-patterns.mjs` with their own tests; it is a line-by-line tripwire, not a proof.
`npm test` runs it together with the every-system check (tools/check-systems.mjs), the Rust unit tests and the JS unit tests in `tests/ui/` (settings migration/validation, key naming and tracking, Raw Input decoding,
update URLs, release notes). `npm run test:e2e` builds a throwaway copy of the app and drives it for real (settings window, injected
key presses through both input methods, a signed update download); it cleans up after itself — see [tests/README.md](../tests/README.md).

## Porting

OS-specific calls are isolated in `platform.rs`; the keyboard capture methods are in `keyboard/`. Everything else builds and runs on Linux and macOS too: see [CROSS-PLATFORM.md](CROSS-PLATFORM.md). Linux X11 capture is in `keyboard/x11.rs` (from v1.4.0, for developers; the first Linux download comes with v2.0) and Wayland capture in `keyboard/linux_devices.rs` (v2.0; [LINUX-PORT.md](LINUX-PORT.md)); macOS capture is in `keyboard/macos.rs` (from v2.0, the Apple Silicon download; [MAC-PORT.md](MAC-PORT.md)).
