# Tests

The layers, from quick to thorough:

| Command | What it checks | Time | Disk |
|---|---|---|---|
| `npm run check:privacy` | The privacy promises in [PRIVACY.md](../PRIVACY.md): network code only in one file, server on 127.0.0.1, no file writes in keyboard/server code, no logging, no external UI requests | 1 s | none |
| `npm run check:style` | Code style basics: no tabs or trailing spaces, a final newline, and no raw colors in `settings.css` outside its `:root` design tokens | 1 s | none |
| `npm run test:ui` | JS unit tests in `tests/ui/` for the settings window's plain logic (every file in `tests/ui/`: the key editor's maths, gestures, the bug report, release notes, system words, themes, layout order, and more) | 1 s | none |
| `npm test` | Rust unit tests + `test:ui` + the privacy and every-system checks. The Rust tests cover (settings migration/validation, key naming, key tracking, Raw Input decoding, update URLs, release notes, **hostile-input tests** that feed thousands of corrupted settings and layout files to the cleaning code, secure-link key checks) + `npm run test:ui` + the privacy check | ~1 min | ~1 GB build cache in `src-tauri/target` |
| `npm run test:e2e` | **End to end:** builds a throwaway copy of the app, drives its real settings window, injects real key presses, runs a real signed update download | ~5–8 min | ~4 GB **temporary, deleted when it finishes** |

## Proofs of the key filters (optional)

The filters between the keyboard and the overlay (`KeyFilter` for Linux, `MacKeyFilter` for macOS, `KeyTracker` for Windows)
also have proofs, made with [Kani](https://github.com/model-checking/kani). A test tries the events someone thought of;
Kani tries every one within the limits below, or shows where a rule breaks. You don't need this to contribute: `npm test`
does not run the proofs. GitHub runs them (`.github/workflows/proofs.yml`) on a pull request that changes a filter or its
proofs, and again when that reaches `main`. To run them yourself:

```bash
cargo install --locked kani-verifier && cargo kani setup                  # once; about 2 GB, on Linux or macOS (not Windows)
cargo kani --manifest-path src-tauri/Cargo.toml -j 4 --output-format=terse      # all of them
cargo kani --manifest-path src-tauri/Cargo.toml --harness linux_keys::proofs    # one filter, or one proof
```

All of them take about 6 minutes with four at a time (`-j 4`), plus 2 for the first build, and about 9 GB of memory (up to
4 GB each). The filters of all three systems are checked on either one. The proofs need the same Linux packages as the app
([CROSS-PLATFORM.md](../docs/CROSS-PLATFORM.md)). They were written with Kani 0.69.0, the version
`proofs.yml` installs; it is a tool you install, not a dependency, and nothing in the app or its build uses it.

**Where they are:** `proofs.rs` in `src-tauri/src/keyboard/linux_keys/`, `macos_keys/`, `tracker/` (with `setup.rs`) and
`keymap/`, plus the pretend overlay they share, `keyboard/proof_overlay.rs`. All of it is behind `#[cfg(kani)]`, so it is
never in the app. The settings are at the end of `src-tauri/Cargo.toml`.

**What they prove**, for two keys and two keyboards (macOS doesn't say which keyboard a key is on):

- A keyboard never holds a key twice, and what is held is exactly what should be. On Windows, the table of slots and the
  list of held slots always agree.
- The overlay sees each key go down, up, down, up: never two presses or two releases in a row, never a release first. A key
  held on two keyboards goes down with the first and up with the last.
- Unplugging a keyboard (Linux, Windows) or letting go of everything (macOS) leaves nothing held there, and releases each
  key once, only if no other keyboard holds it.
- A key that macOS says is up doesn't stay held past the next event, whichever key that is of. On Windows, it doesn't stay
  held past the next event of a key the app has a name for, or the next tick of the stuck-key timer.
- Naming a key never crashes, whatever number the system sends.

**How they work.** Trying every series of events gets slow very quickly. So each proof starts from any state the filter can
be in, lets one thing happen (a press, a release, a keyboard unplugged…), and checks that the rules still hold. The filter
starts out following the rules, and no single event can break them, so no series of events can either, however long.
`kani::cover!` lines check that the interesting cases really come up: Kani reports them as *satisfied*, and one that is not
means that a proof may be proving nothing.

**What they don't prove:**

- Anything about more than two keys or two keyboards at once. The filters treat every key and keyboard alike, so two of
  each should show any mix-up, but that is an argument, not a proof.
- Anything with threads. That pausing while keys arrive never leaves a key stuck (`Bus::forward`) stays an ordinary test in
  `keyboard/mod.rs`.
- The code around the filters: reading the keyboard, the channel to the overlay (the Windows proofs replace its `send`), and
  the server.
- Windows keys with the same name in two places, such as F13 sent with and without a scancode. The tracker holds those apart,
  but the overlay only knows the name: with both held it gets two presses, and the first release shows the key as up.

## Linux tests (on GitHub)

`.github/workflows/linux-tests.yml` runs in CI after the Linux downloads are built: it installs the .deb on a virtual
X11 desktop (Xvfb, typing with xdotool) and a headless Wayland one (Weston, typing on a uinput virtual keyboard), checks
the key stream and the key labels with `tests/linux/overlay-check.mjs`, and runs the device tests that are skipped
elsewhere (`#[ignore]` in `keyboard/linux_devices.rs`). To run the X11 checks on your own Linux PC, start the app and run
`node tests/linux/overlay-check.mjs keys -- xdotool key w a s d`. Not covered: a real GNOME or KDE tray, games, and OBS on
Linux ([LINUX-PORT.md](../docs/LINUX-PORT.md)).

## End-to-end tests

```bash
npm run test:e2e                         # everything, then clean up
npm run test:e2e -- --suite smoke        # one suite: smoke | input-methods | inputs | secure-link | focus | layouts | layout-preview | keys-editor | keys-editor-snap | keys-editor-board | keys-editor-styles | key-rotation | accessibility | ui-sweep | csp | soak | whats-new | debug (and the optional visual, tab-speed and overlay-speed)
npm run test:e2e -- --keep               # keep the build for fast re-runs (uses ~4 GB until you delete it)
```

**Suites** (`tests/e2e/suites/`):

- `input-methods` — Standard (hook) and Compatibility (Raw Input) deliver identical key sequences (repeats dropped,
  extended keys, overlapping keys, PrintScreen), switching live never doubles/loses events or leaks threads, a key held
  during a switch is released, an 8000-event flood is delivered, idle CPU is ~0, and the General-tab help text is right.
- `inputs` — the mouse and controller inputs (Windows): off by default; the Mouse card's switch starts and stops it and saves the setting; clicks of all five buttons and the wheel arrive as presses and releases (`tests/bench/mouse-inject.ps1` sends them with `SendInput` into a small window of its own under the pointer, never into another app); moving the mouse sends nothing; Pause drops them; off sends nothing and leaves no thread behind (also after ten on/off cycles). The controller input (no controller needed): the Controller card's switch starts and stops it and saves the setting, and ten on/off cycles after the first leave no thread behind (the first may start Windows's own XInput threads once).
- `secure-link` — the optional secure link: off by default; when on, data endpoints and the key-press stream are refused
  without the private key (wrong/missing key → 401, right key → allowed), the key never reaches the overlay, the live preview
  keeps working, an old link shows a clear message, "Make a new key" cuts off old links, and the settings window can't weaken it.
- `focus` — keys still reach the overlay stream and light up the live preview while the settings window itself is in front and focused (the "keys vanish when I click the app" bug).
- `layouts` — the dashed **+** card and popup, creating a layout from the full-size keyboard, the 20-layout limit, right-click delete, the custom context menu, and that only text boxes are selectable.
- `layout-preview` — creating, editing and deleting a custom layout updates the live preview straight away (regression test for a stale layout list in the overlay); the eye button hides the whole keyboard and brings it back as it was.
- `keys-editor` — moving keys: dragging, arrow-key nudging, exact X / Y fields, the overlap outline, Close gaps (keeps the shape), the Reset ▾ menu, moving several keys, align and space evenly, Undo and Redo. The four `keys-editor*` suites share their test layout and helpers in `tests/e2e/lib/keys-editor-kit.mjs`.
- `keys-editor-snap` — the Snap and Grid switches, the drag readout and status line, keyboard use and screen-reader labels, the keyboard shortcuts, and that saved sizes and the Even grid style reach the preview and overlay size.
- `keys-editor-board` — the board: zoom, pan, view memory, board limits, the hidden preview, resize handles, smart guides, the held-key fade and the inspector.
- `keys-editor-styles` — the view staying put, the layout styles (Keyboard shape | Even grid) and the Reset menu, the centered board, the Hidden keys switch, key height, that junk positions are cleaned, and deleting a layout.
- `accessibility` — axe-core scans every tab, the Keys tab with a key selected and the new-layout popup. A control without a name a screen reader can say, or one the keyboard can't reach, fails the suite; everything else axe finds (contrast and more) is printed as advice. Accepted exceptions, with a reason, go in the suite's `ACCEPTED` list.
- `key-rotation` — turning keys: the round handle with and without Snap, the Angle field, Undo and Put back, none in the Even grid, and the live preview drawing a turned key.
- `ui-sweep` — walks every tab, layout, theme, animation and slider (at both ends) and fails on any JavaScript error.
- `csp` — the settings window's content-security policy: normal use (every tab, dialogs, the live preview) causes no policy violations,
  while injected scripts, scripts or frames from other websites, outside fetches and object embeds are blocked.
- `soak` — two minutes of steady typing plus tab switching, layout create/delete and setting changes: every key arrives, and threads,
  handles and memory stay flat.
- `whats-new` — the "What's new" popup shows once after an update and never again (whether or not OK was clicked).
- `debug` — Debug mode: off by default (no tab, nothing recorded), the switch adds and removes the Debug tab, every tool works (this-app facts, self-test, event log, key monitor, raw settings correction, fake update, bug report read from the real clipboard), and the privacy rules hold (no key presses in the log or the report, log forgotten when switched off).
- `smoke` — every command group, tray actions (pause / layout / restart server), settings broadcast over the WebSocket, the
  update button and dialog, path-traversal and link-blocking guards, a check that **every socket the app holds is
  loopback-only**, and a real signed update: download with progress → signature verified → installer launched.

**Running several tests at once.** All runs share ports 7879/7999/9222 and the keyboard, so they queue on a shared lock (`tests/lib/lock.mjs`);
`npm run test:lock` shows who is running. Runs started from different terminals or sessions simply wait their turn.

**Safety.** The test copy has its own identity (`com.keyoverlay.test`), its own data folder, port 7879 and a different
exe name (`kotest-e2e.exe`), so it can never touch an installed Keystroke Overlay. The "installer" it downloads is a
harmless copy of `whoami.exe`, signed with a throwaway key made for the run. Don't use your keyboard while it runs
(it presses keys for real — only the Right Ctrl, W, A, Space, Enter, Numpad Enter and PrintScreen keys).

**Disk space.** The test files are ~30 KB. The ~4 GB is the compiled test build, written to your TEMP folder
(or `E2E_WORK`) and **removed automatically** unless you pass `--keep`. Debug builds are also configured with
`debug = 0` in `Cargo.toml` to keep `src-tauri/target` small. To reclaim space any time: `cargo clean --manifest-path src-tauri/Cargo.toml`.

**On GitHub.** The **E2E (Windows)** workflow runs the end-to-end suites on GitHub's Windows machines for every pull
request that changes the app or the tests (not blocking yet: they have no real desktop session, so a run on your machine is still the reference). CI runs
the privacy, format, style, docs, config and type checks, syntax checks, clippy, the UI unit tests and the Rust tests
(a documentation-only change runs only the quick checks).

## Visual tests (`npm run test:visual`)

A picture of every settings screen (each tab, the Keys tab with one key and with several keys selected, and the New layout
popup), plus the overlay itself in each built-in theme (one picture per file in `ui/overlay/themes/`) with W and Space held,
compared with the picture saved last time, so a look that changes by accident is caught. The overlay pictures show what OBS
shows: the settings window's work must never change them, and changing them needs the maintainer's explicit OK, with before and after pictures.

- `npm run test:visual` builds the test copy of the app (like the end-to-end tests), takes the pictures and compares them with
  `tests/visual/baselines/`. It prints which screens changed. For each changed screen it writes pictures to `tests/visual/diff/`
  (not saved in git): `name.diff.png` marks the changed pixels and `name.new.png` is what the window looks like now.
- `npm run test:visual -- --update` replaces the baselines with the new pictures. Do this **only when the look was changed on
  purpose**, and show the before and after pictures in the pull request first (the old ones are in git, the new ones are in the working tree).
- The window is given a fixed size (1060 by 1100) and 100% scaling. Things that change between runs (the version, the overlay
  size text, animations, the blinking text cursor) are frozen or hidden. Two runs on the same PC give identical pictures, so
  only 20 differing pixels are allowed per screen.
- The baselines come from one Windows PC (the maintainer's) and are **local**: they are not part of CI, and another PC (different Windows text
  smoothing or display scaling) will give slightly different pictures, so re-take them there with `--update`.
- It is an optional suite: `npm run test:e2e` (all suites) does not run it, because its baselines belong to one machine.
- To add a screen, add a line to `SCREENS` in `tests/visual/visual.mjs` and run `--update` once.

## Test hooks (data-test)

The end-to-end tests find things in the settings window ONLY through `data-test="..."` attributes, never by position,
CSS class, id or visible text. That way a redesign can move or restyle things without breaking the tests.

Rules:

- The name describes the **purpose**, not the looks: `layout-add`, not `dashed-card`. Kebab-case (lower case, words joined by `-`).
- A hook is an attribute only. **No CSS (and no behavior) may use it.**
- Repeated things share one name and tell themselves apart with a `data-*` attribute that already exists or is added
  (`key-cell` + `data-code`, `layout-card` + `data-layout-id`, `tab` + `data-tab`).
- In the page code, `el('div', { test: 'name' })` and `button(text, onclick, className, 'name')` set the attribute; static
  elements in `ui/settings/index.html` have it written in directly.
- In the tests, `byTest('name', '[data-code="KeyW"]')` (from `tests/e2e/lib/cdp.mjs`) builds the selector.
- Reading a state class such as `.sel`, `.clash` or `.down` to check what an element looks like is still allowed; finding
  an element is not.

| Hook | What it is |
|---|---|
| `app-header`, `brand-logo`, `brand-logo-drawn`, `brand-title`, `dev-badge` | The top bar, its logo picture (shown in devbuilds), the drawn logo that follows the settings theme, its title and (devbuilds only) the DEV badge, added by `tools/devbuild-title.mjs` |
| `keyboard-access-banner`, `keyboard-access-text`, `keyboard-access-button`, `keyboard-access-command` | macOS and Linux Wayland: the notice under the header that asks for keyboard access, asks for a restart, explains Secure Input, or gives the input-group command (Linux) |
| `obs-status`, `obs-copy` | The header's OBS status (click: General) and its Copy OBS URL button (always shown) |
| `window-buttons`, `window-minimize`, `window-maximize`, `window-close` | The window's own buttons |
| `server-banner`, `pause-overlay` | The server-problem banner, and the round pause button on the live preview |
| `eye-button`, `eye-keyboard`, `eye-mouse`, `eye-controller` | The eye button under the pause button, and its Keyboard, Mouse and Controller toggles |
| `preview-frame` | The live preview frame |
| `tab-bar`, `tab` + `data-tab` (`layout`, `keys`, `style`, `animation`, `general`, `debug`) | The tab bar and its buttons |
| `github-link` | The GitHub button at the bottom of the tab bar |
| `pane` | The area that shows the current tab |
| `section-heading` | Each tab's heading |
| `toast` | The message at the bottom |
| `notes-popup`, `notes-title`, `notes-body`, `notes-ok` | The "What's new" / release-notes popup |
| `update-button` | The header's Update ready chip, shown when an update exists |
| `update-popup`, `update-title`, `update-body`, `update-progress`, `update-progress-text`, `update-later`, `update-go` | The update dialog |
| `dialog`, `dialog-title`, `dialog-body`, `dialog-footer` | The shared dialog |
| `dialog-ok`, `dialog-cancel`, `dialog-create`, `dialog-reset-confirm`, `dialog-layout-name` | Buttons and the name box inside dialogs |
| `context-menu`, `context-menu-item` | The right-click menu and its entries |
| `layout-card` + `data-layout-id` | One layout card |
| `custom-dot` | The dot on a layout card whose layout has key edits |
| `layout-add` | The dashed "+ New layout" card |
| `layout-cards`, `layout-count` | The Layout tab's card grid, and its "Your layouts: N / 20" counter |
| `layout-menu` | A layout card's "⋯" button |
| `new-layout-start`, `new-layout-blank`, `new-layout-built-in`, `new-layout-kle`, `new-layout-nohboard` | New layout popup: the Start from choice and its buttons (NohBoard on Windows only) |
| `other-layouts`, `other-layout-add` | New layout popup, Built-in: the list of built-in layouts, one card's Add |
| `dialog-from-kle`, `dialog-from-nohboard` | New layout popup, From a KLE / NohBoard file: the **Choose file…** button (opens the file picker) |
| `kle-site-link` | New layout popup, From a KLE file: the keyboard-layout-editor.com link (opens the site in the browser) |
| `kle-import-name`, `kle-import-summary`, `kle-import-back`, `kle-import-create` | The Import from KLE popup: its Name box, the summary line, Back (to New layout) and Create layout |
| `animation-cards`, `animation-card-<id>` | The Animation tab's card gallery, and one animation's card |
| `animation-fine-tune` | Its Fine-tune card (Speed, Strength, Easing) |
| `first-run`, `first-run-close`, `first-run-copy`, `first-run-size`, `first-run-pause`, `first-run-done`, `general-first-run` | First run setup: the screen, its ✕, Copy, the size, Pause shortcut…, the "all set" line, and General's button |
| `dialog-delete` | The Delete button of the "Delete …?" popup |
| `layout-import`, `layout-export`, `style-import`, `style-export` | The Import / Export buttons of the Layout and Style tabs |
| `keymap`, `keymap-canvas` | The editor box, and the board inside it (`data-board-w` and `data-board-h` say its size in keys; `--zoom`, `--pan-x` and `--pan-y` are its view) |
| `editor-zoom-out`, `editor-zoom-reset`, `editor-zoom-in` | The zoom buttons in the corner of the editor (the middle one shows the zoom) |
| `key-cell` + `data-code` | One key on the board |
| `key-handles`, `key-handle-left`, `key-handle-right`, `key-handle-top`, `key-handle-bottom`, `key-handle-turn` | The resize handles on a selected key, and its round turning handle |
| `key-guide-x`, `key-guide-y` | The orange guide lines shown while a dragged key sticks to another key's edge |
| `key-arrange-bar` | The bar that floats above two or more selected keys |
| `key-align-left`, `key-align-center`, `key-align-right`, `key-align-top`, `key-align-middle`, `key-align-bottom` | Align buttons (in the arrange bar) |
| `key-distribute-across`, `key-distribute-down` | Space evenly buttons (in the arrange bar) |
| `key-toolbar`, `key-tool-group` | The toolbar above the editor and each of its groups |
| `key-undo`, `key-redo` | History buttons |
| `key-snap`, `key-grid`, `key-show-hidden` | The Snap, Grid and Hidden keys switches (buttons with `aria-pressed`) |
| `key-status`, `key-readout` | The moved / hidden / overlap line at the right of the toolbar, the label shown while dragging or resizing |
| `keys-shortcut-hint` | The one-line hint and shortcut key caps under the editor |
| `keys-tidy` | The toolbar's Close gaps button |
| `keys-add-menu`, `keys-add-mouse` | The Add ▾ menu: its button, and Mouse |
| `keys-reset-menu`, `keys-put-selected-back`, `keys-reset-positions`, `keys-enable-all`, `keys-reset-labels`, `keys-revert`, `dialog-reset-layout-confirm` | The Reset ▾ menu: its button, its items in order, and the confirm button of "Reset this layout completely" |
| `layout-style`, `layout-style-shape`, `layout-style-grid` | The Layout style switch (Keyboard shape \| Even grid) |
| `key-inspector-empty` | The inspector while nothing is selected |
| `device-shape`, `shape-mouse`, `shape-mouse-gaming`; `device-extra-buttons`, `extra-button-<slot>` (`extra-button-side3`) | A drawn mouse's Shape choice and its extra buttons' keys, in the inspector |
| `key-editor`, `key-editor-title`, `key-show`, `key-label`, `key-label-reset`, `key-width`, `key-height`, `key-angle`, `key-x`, `key-y`, `key-position-reset`, `key-group-put-back`, `key-clear-selection` | The inspector to the right of the editor (one key or several) |
| `theme-card-<id>` (for example `theme-card-neon`), `style-themes` | Style's theme gallery: one card per theme file (`aria-pressed` on the one in use) |
| `style-presets`, `preset-new`, `preset-card`, `preset-menu`, `preset-name`, `preset-save` | My presets: the "+ Save current look" card, each preset (click loads it) and its ⋯ menu; the name box and Save in the save popup |
| `style-reset`, `style-colors`, `style-shape`, `style-text`, `style-size` | Style's Reset ▾ menu and its cards |
| `control-<path>` (for example `control-style-radius`, `control-style-key-fill`, `control-animation-easing`) | Every slider, color picker, dropdown and row of choices made from `CONTROLS`; the name is the settings path in kebab-case |
| `control-<path>-alpha`, `control-<path>-name` | A color's transparency slider; the typed font name box |
| `fonts-add`, `fonts-open-folder`, `font-item` + `data-font`, `font-use`, `font-remove` | Style → Text: your font files (there is no Fonts tab since v2.0) |
| `toggle-<path>` (for example `toggle-general-debug-mode`) | General's switches (`Switch` in `blocks.js`, `role="switch"`, `aria-checked`) |
| `obs-url`, `general-obs-copy`, `general-size-note` | General's OBS URL: the link box (the only one; a password field while the secure link is on), Copy, the size in OBS |
| `app-version` | The version number in **General → Updates** |
| `general-connection`, `general-input`, `general-mouse`, `general-gamepad`, `general-startup`, `general-updates`, `general-advanced`, `general-advanced-toggle`, `general-appearance`, `app-themes`, `app-theme-<id>`, `app-theme-add`, `app-theme-import`, `app-theme-menu`, `general-language` | General's cards, and the button that opens Advanced (collapsed at first; its controls stay in the page), the Appearance card, its gallery, each settings theme's card, + New theme, Import… and a custom theme's ⋯ menu, and the Language dropdown |
| `theme-edit-bar`, `theme-edit-name`, `theme-edit-<color>`, `theme-edit-readable`, `theme-edit-hard-to-read`, `theme-edit-export`, `theme-edit-cancel`, `theme-edit-save`, `dialog-delete-theme-confirm` | The docked theme edit bar: its name box, the six color pickers (`background`, `panel`, `text`, `dim`, `accent`, `error`), the readability note, its buttons; and the confirm button of Delete… |
| `server-port`, `server-port-apply` | Connection: the port; `server-restart` is in Advanced |
| `secure-link-toggle`, `secure-link-note`, `secure-link-copy`, `secure-link-new-key` | Connection: the secure-link switch (`aria-checked`), its note, and its buttons |
| `input-method-select`, `input-method-info`, `input-method-error` | Keyboard input: the segmented choice (a radiogroup; the chosen button has `aria-checked="true"`), its note, its error |
| `mouse-switch`, `mouse-error` | Mouse card: the Show my mouse switch (`aria-checked`) and the error line when the capture can't start |
| `gamepad-switch`, `gamepad-error` | Controller card: the Show my controller switch (`aria-checked`) and the error line when the capture can't start |
| `general-hotkey`, `toggle-hotkeys-enabled`, `hotkey-pause-record`, `hotkey-pause-clear` | Pause shortcut: its section, the switch, the button that records a shortcut, and Clear |
| `general-open-settings-hotkey`, `hotkey-open-settings-record`, `hotkey-open-settings-clear` | Open settings shortcut: its section, the button that records a shortcut, and Clear |
| `general-obs-scenes`, `toggle-obs-scenes-enabled`, `obs-scenes-count`, `obs-scenes-edit`; in its popup `obs-scene-rule` + `data-index`, `obs-scene-name`, `obs-scene-layout`, `obs-scene-remove`, `obs-scene-problem`, `obs-scene-add`, `obs-scenes-save` | OBS scenes: its section, the switch, the count and **Edit scenes…**; in the popup one rule row with its name box, "In this scene" menu, remove button and problem line, **+ Add a scene** and **Save** |
| `general-open-folder`, `general-reset` | Advanced's buttons |
| `general-quit` | **Quit app**, at the top of the General tab |
| `update-channel`, `update-check`, `update-install`, `update-status`, `update-release-notes`, `general-update-progress`, `general-update-progress-text` | Updates (the channel is a segmented choice) |
| `debug-card` + `data-card`, `debug-card-title` | One box of the Debug tab and its title |
| `debug-facts`, `debug-open-folder` | "This app" |
| `debug-self-test-run`, `debug-test` | Self-test button, one result row |
| `debug-log`, `debug-log-copy`, `debug-log-clear` | Event log |
| `debug-monitor-toggle`, `debug-monitor-status`, `debug-monitor-log` | Key monitor (the Start / Stop button is one button) |
| `debug-json`, `debug-raw-apply`, `debug-raw-reload`, `debug-raw-copy`, `debug-raw-result` | Raw settings |
| `debug-tray`, `debug-tray-icon`, `debug-tray-state` | Test helpers: the picture of the tray icon as it is now (`data-update-shown` on `debug-tray`) and its state line |
| `debug-fake-update`, `debug-clear-fake-update`, `debug-whats-new`, `debug-new-layout`, `debug-toast`, `debug-error-toast`, `debug-restart-server`, `debug-reload-window` | Test helpers |
| `debug-copy-command`, `debug-bug-report` | Developer tools and Bug report |

The live preview frame is a different page (the real overlay); the tests keep using its own selectors.

## Clean install and upgrade test

`node tests/install/run.mjs` builds an older release (v1.1.2 by default; `INSTALL_OLD=name:commit:version` picks another, e.g. `INSTALL_OLD=v2.0.1:3223d0e:2.0.1`; a release not yet in `OLD_TAB_COUNTS` at the top of `run.mjs` needs its tab count added there) and the current code as **real installers** under a throwaway identity
(`KOTest`, `com.keyoverlay.test`), so an installed Keystroke Overlay is never touched. It then installs v1.1.2 on a clean slate, checks the first launch,
creates user data, installs the current version over it (an upgrade) and checks that settings, layouts and key edits survived and the
What's new popup appeared, uses the new features, and finally uninstalls (program and uninstall entry gone, your data folder kept).
It needs ~4 GB temporarily in your TEMP folder and deletes everything when it finishes (`--keep` to keep it).

## Tab switch speed

`npm run test:e2e -- --suite tab-speed` (optional, not part of the normal run) opens every settings tab repeatedly and prints how long
the switch takes, built from scratch and reused, to the swap and to the painted page. Reused pages must appear in under 50 ms.

## Quiet in-app update test

`npm run test:quiet-update` (`tests/install/quiet-update.mjs`) checks the real "Update now" path with real installers: it builds the
current code as an installer and again as a copy numbered 9.9.9 signed with a throwaway key, installs the first under the
test identity (`KOTest`, `com.keyoverlay.test`), serves the second from a tiny fake update server, and makes the app update itself.
It checks that no installer window appears, that the app reopens by itself as a new process with the new program file in
place, and that the settings survive. The first run builds two installers (about 10 minutes); add `--keep` to keep them and a
re-run takes about two minutes. It opens and closes real windows, so do not use the PC while it runs. The app reports its
version from `Cargo.toml`, which these test builds do not change, so the test tells the versions apart by the program file's own
version number and by the new process id.

## Performance comparison

`node tests/bench/run.mjs` builds v1.2.1, v1.3.0 and the current code as throwaway test copies and measures them side by side:
startup time, background threads, idle memory, settings-window memory, CPU while 8,000 key presses flood in, and how long a
key press takes to reach the overlay (`tests/bench/latency.mjs`) (median of 5 runs). The results are printed, not saved: copy
the ones that matter into the release's Performance section in CHANGELOG.md.
It needs ~6 GB temporarily in your TEMP folder; delete `keyoverlay-bench` there when it finishes.

## One test run at a time

All the runners (end-to-end, install, benchmark) use the same ports and press real keys, so they take a shared lock
(`tests/lib/lock.mjs`). If another run is in progress, a new one waits its turn and prints who is ahead: what it is,
which step it is on, its process, folder, start time and roughly when it should finish. An abandoned lock (its process is
gone, or it is over 3 hours old) is taken over automatically.

```bash
npm run test:lock                  # who holds the lock right now?  (add "-- --clear" to remove an abandoned one)
KO_TEST_LOCK=fail npm run test:e2e # fail immediately instead of waiting
```

## Adding a test

Copy a suite in `tests/e2e/suites/`, use the helpers in `tests/e2e/lib/cdp.mjs` (`connect`, `invoke`, `inject`,
`listenKeys`, `check`, `finish`), and add its name to `SUITES` in `run.mjs`. Rust unit tests live next to the code
(`#[cfg(test)]` modules).
