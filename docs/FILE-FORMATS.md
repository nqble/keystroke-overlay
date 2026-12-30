# File formats

The files the app reads and writes. All are plain JSON or tiny JavaScript, and everything the app loads from the outside
is validated and cleaned first. Schemas for the two shareable formats are in [`docs/schemas/`](schemas).

Where user files live: `%APPDATA%\com.keyoverlay.app\` on Windows, `~/Library/Application Support/com.keyoverlay.app` on a
Mac, `~/.local/share/com.keyoverlay.app` on Linux (General → Advanced → Open data folder).

## Settings (`settings.json`)
Versioned (`"version": 8` for the controller input, which only adds `inputs.gamepad`; 7 for a mouse added to any layout, which only adds `addedDevices`; 6 for a drawn device's shape and extra-button keys, which only adds `deviceDrawings` and `deviceKeys`; 5 for turned keys, which only adds `rotations`; 4 from v2.0, which only adds settings; 3 from v1.3.0; 2 in v1.2.x) and migrated on load; see [decision 0007](decisions/0007-versioned-settings-with-migrations.md).
The defaults live in `defaults()` in `src-tauri/src/settings.rs`, which is the single source of truth. Shape:

```jsonc
{
  "version": 8,
  "general": { "port": 7878, "autostart": false, "minimizeToTray": true, "openOnLaunch": true,
               "autoCheckUpdates": true, "inputMethod": "hook",            // "hook" | "rawinput"
               "secureLink": false, "linkKey": "", "updateChannel": "stable", // "stable" | "latest"
               "debugMode": false, "lastSeenVersion": "",
               "language": "",                 // "" = same as this computer, or a code with a file in ui/settings/locales/
               "trayWords": {},                // the tray menu's words in that language, sent by the window; {} = English
               "keyboardProvenVersion": "" },  // the version that last captured a key (a Mac renews its permission after an update)
  "layout": { "id": "tkl",
              "profiles": { "<layoutId>": { "disabledKeys": ["KeyW"], "labels": { "Space": "Jump" } } },   // see "Key edits" below
              "editor": { "snap": 0.25, "grid": false, "showHidden": true },   // the Keys tab's choices, see below
              "order": ["full", "tkl", "gameplay", "wasd"] },   // the built-in layouts the Layout tab shows, in order (your own always show)
  "style": { "keyFill": "#1e222bd9", "keyFillPressed": "#4f8cffff", "borderColor": "#ffffff40", "borderColorPressed": "#ffffffff",
             "borderWidth": 2, "radius": 8, "fontFamily": "Segoe UI", "fontSize": 18, "fontWeight": 600,
             "textColor": "#e6e9f0ff", "textColorPressed": "#ffffffff", "glowColor": "#4f8cffff", "glowSize": 18,
             "keySize": 52, "gap": 6, "scale": 1.0, "opacity": 1.0,
             "keyLabels": "keyboard" },   // "keyboard": letters follow the user's keyboard language and Win/Alt/Ctrl follow the system (⌘ ⌥ ⌃ on a Mac); "layout": the files' labels
  "hotkeys": { "enabled": false, "pause": "", "openSettings": "" },   // the pause shortcut, e.g. "Ctrl+Shift+KeyP", registered only when on and set; the open settings shortcut, registered when set
  "obs": { "scenes": { "enabled": false, "rules": [] } },   // per OBS scene: { "scene": "Chat", "show": false, "layout": "" }; at most 20 rules, names up to 100 characters, each scene once (case ignored); layout "" = the chosen layout
  "inputs": { "mouse": { "enabled": false }, "gamepad": { "enabled": false } },   // inputs besides the keyboard, off by default: the mouse's buttons and wheel (never the pointer's position) and one game controller; while one is off, the overlay leaves out its keys and drawing
  "animation": { "type": "none", "speed": 120, "easing": "default", "intensity": 1.0 },
  "appearance": { "theme": "default", "custom": [] } // the settings window's theme: a built-in id or a custom one's; custom = up to 20 { id, name, colors }
}
```

**Key edits (since v1.3.0).** Besides `disabledKeys` and `labels`, a profile can remember where the user moved
keys to and how wide they made them. These belong to a *layout style*: `"shape"` (keys as the layout file draws them, the
default) or `"grid"` (every key one key wide in neat columns). A profile picks its style with `"layoutStyle": "grid"` (written only
when chosen), and keeps each style's edits under `styles`:

```jsonc
"<layoutId>": {
  "disabledKeys": ["KeyW"], "labels": { "Space": "Jump" },        // shared by both styles
  "layoutStyle": "grid",                                           // omitted for the default "shape"
  "hiddenInputs": ["keyboard"],                                    // whole inputs hidden on the overlay (the eye button); omitted when none
  "deviceDrawings": { "Mouse": "mouse-gaming" },                   // the drawing a device block shows instead of the layout file's; omitted when none
  "deviceKeys": { "side3": "F13" },                                // the key each extra button (a drawing's data-slot) lights up with; omitted when none
  "addedDevices": { "Mouse": { "x": 19, "y": 1.75, "w": 1.88, "h": 3 } }, // devices put on the layout with Add in the Keys tab: place and size in keys; omitted when none
  "styles": {
    "shape": { "positions": { "KeyW": { "x": 1.25, "y": 0 } },     // where keys were dragged to, in key units
               "sizes":     { "Space": { "w": 4.5 }, "KeyW": { "h": 2 } },   // how wide and tall keys were made (w, h or both), in key sizes
               "rotations": { "KeyW": 15 } },                      // how far keys were turned, in degrees clockwise (shape style only)
    "grid":  { "positions": { }, "sizes": { } }
  }
}
```

Only keys the user moved or resized are listed; every other key stays where, and as wide as, the layout style puts it. On load,
entries that are not finite numbers are dropped, positions are limited to −100 to 100 (a key may sit left of or above the layout's own origin, so the Keys tab can center the layout on its board) and widths and heights to 0.25–100, values are rounded to
2 decimals, at most 300 keys are kept per list, an unknown `layoutStyle` means `"shape"`, and parts with nothing in them are not
written (so older settings files stay small). Files saved by version 2 kept `positions` directly on the profile; version 3 moves
them into `styles.shape.positions`. The Keys tab limits keys more tightly than these hard caps (they stay inside its board).
`rotations` (settings version 5) keep angles from −180 to 180, rounded to 1 decimal, and only the `shape` style has
them. A key is listed only when its angle differs from the layout file's own (`r`), so 0 appears only for a key the
layout file turns and the user straightened. Key rotation is built ([proposals/key-rotation.md](proposals/key-rotation.md)): the overlay draws turned
keys, and the Keys tab turns one with its round handle or its **Angle** field.

**`layout.editor` (since v1.3.0; `showHidden` since v1.4.0).** The Keys tab remembers three choices between sessions: `snap`, how far a
dragged or nudged key jumps in key widths (only `0` for off, `0.25`, `0.5` or `1` are accepted), and `grid`, whether the faint
grid dots are shown (`true` or `false`), and `showHidden`, whether keys you turned off are still shown dimmed on the board (`true` or `false`). Anything else, or a settings file saved before these existed, gets the defaults
(`0.25`, `false` and `true`). The overlay ignores them.

The port must be a whole number from 1024 to 65535, or it goes back to 7878. Other numbers are clamped to these ranges on
load: borderWidth 0–20, radius 0–100, fontSize 0–120,
fontWeight 100–900, glowSize 0–100, keySize 16–200, gap 0–60, scale 0.2–4, opacity 0–1, animation speed 0–2000,
intensity 0–4. Colors are `#rrggbb` or `#rrggbbaa`. Text with a fixed set of choices (input method, update channel, key labels, the
pause shortcut, ...) goes back to its default when it isn't one of them; unknown keys are removed. Wrong types fall back to
the default.

## Layout (`layouts/<id>.json`)
Schema: [`schemas/layout.schema.json`](schemas/layout.schema.json).

```json
{
  "id": "mine",
  "name": "My layout",
  "keys": [
    { "code": "KeyW", "label": "W", "x": 1, "y": 0 },
    { "code": "KeyA", "label": "A", "x": 0, "y": 1 },
    { "code": "Space", "label": "", "x": 0, "y": 2, "w": 3 }
  ]
}
```

`x`, `y` are the key's position and `w`, `h` its size, in key units (1 = one normal key). A key may also have `r`, its
angle in degrees, clockwise around its own center (−180 to 180, 1 decimal; 0 is the same as leaving it out). Importing
keeps `r`, and the overlay and the Keys tab draw the key turned
([proposals/key-rotation.md](proposals/key-rotation.md)). `code` is a key name from the
[protocol](PROTOCOL.md). The app keeps at most **20** layouts you made.

A layout made **From a KLE file** or **From a NohBoard file** (New layout) is an ordinary layout file. A key the import couldn't link to a key of the keyboard
gets a placeholder `code`, `Unlinked` and a number (`Unlinked1`, `Unlinked2`, ..., unique in the layout): it is drawn
like any key and never lights up, because no capture method produces such a name. The names are reserved
([design/future-inputs.md](design/future-inputs.md)); the format itself doesn't change. A NohBoard keyboard's mouse
buttons and wheel get the mouse names from that design (`MouseLeft`, `MouseRight`, `MouseMiddle`, `MouseBack`,
`MouseForward`, `WheelUp`, `WheelDown`, `WheelLeft`, `WheelRight`): drawn like any key, and lit once mouse support exists.

**A drawn device** is one entry in `keys` with a `device` field: `{ "code": "Mouse", "device": "mouse", "x": 16, "y": 1,
"w": 2.5, "h": 4 }`. Its `code` is `Mouse` or `Controller`; `device` names the drawing, `ui/overlay/devices/<device>.svg`
(lower-case letters, digits and `-`; a missing drawing falls back to the device's own). The overlay draws the picture at
the block's place and size and lights its parts like keys; the even grid leaves it at its own place and size. On any
other key `device` is dropped.

**NohBoard keyboard files** (`keyboards/<category>/<name>/keyboard.json`, read by `ui/settings/nohboard-layout.js`, never
shipped): JSON as .NET writes it (a byte-order mark and trailing commas are accepted), with `Version` and `Elements`, a
list. Each element has `__type` (`KeyboardKey`, `MouseKey`, `MouseScroll`, `MouseSpeedIndicator`), `Boundaries` (a
polygon in pixels, a list of `{ X, Y }`), `KeyCodes` and `Text`. A keyboard key's codes are Windows virtual keys (1025 is
the number pad's Enter); a mouse button's are 0 to 4 (left, right, middle, back, forward) and a wheel's 0 to 3 (up, down,
right, left). One key is the most common key width plus the most common gap (usually 43 + 1 pixels); a polygon that
isn't a rectangle keeps the part that runs its full height. The speed indicator and styles (`*.style`) are left out.

**Exported layout file** (**Layout → Export to file…**, and what **Import from file…** reads):

```json
{ "format": "keystroke-overlay-layouts", "version": 1,
  "layouts": [ { "id": "mine", "name": "My layout", "keys": [ ... ] } ],
  "profiles": { "mine": { "disabledKeys": ["KeyW"], "labels": { "Space": "Jump" } } } }
```

Import also accepts a single bare layout object. It cleans the data (at most 300 keys of 40-character codes, labels of 16
characters, names of 30), never overwrites an existing layout (a number is added to the id instead), and stops at the
20-layout limit. Each key's `x` and `y` are limited to −100 to 100 and its `w` and `h` to 0.25–100, all rounded to 2
decimals (the same limits as moved and resized keys above), and a key whose `code` an earlier key already has is left out:
a code appears only once in a layout (`clean_layout_keys` in `src-tauri/src/sanitize.rs`).

## Preset (exported style, `presets/<name>.json`)
Schema: [`schemas/preset.schema.json`](schemas/preset.schema.json). It is the `style` and `animation` parts of the
settings, nothing else:

```json
{ "style": { "radius": 14, "keyFill": "#ffffff1f" }, "animation": { "type": "scale", "speed": 140 } }
```

Any subset of fields is allowed; missing ones keep their current value.

## Settings window theme (`ui/settings/themes/<id>.json`, and Export…)
One theme for the settings window (General → Appearance; docs/design/ui-design-v2.md, section 14). A built-in theme is
one file in `ui/settings/themes/`; an exported theme is the same shape without `order`, `kind` and `credit`. The
person's own themes are kept in the settings, under `appearance.custom`.

```json
{ "id": "ocean", "name": "Ocean", "order": 8,
  "colors": { "background": "#0e1820", "panel": "#14222d", "text": "#e2edf3",
              "dim": "#86a1b2", "accent": "#2fb6d9", "error": "#ff6b6b" } }
```

All six colors are required, as `#rrggbb`. `kind` (`"keycaps"` or `"palette"`) and `credit` mark a borrowed palette.
Import… gives the theme a new id; a file missing any color is refused.

## Themes and animations (JavaScript modules)
Small files that register themselves. They are loaded only by the overlay page. How to write one is in
[EXTENDING.md](EXTENDING.md); the registry API is documented at the top of `ui/overlay/registry.js`.

## Compatibility
Files from older versions must keep working. Any change to these formats comes with a migration (settings) or a
backwards-compatible reader (layouts, presets) and a test.
