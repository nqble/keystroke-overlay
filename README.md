<p align="center">
  <img src="assets/logo/logo.svg" alt="" width="96" height="96">
</p>

<h1 align="center">Keystroke Overlay</h1>

<p align="center">
  <b>Show your keyboard live on stream.</b> A lightweight, private keystroke overlay for OBS.
</p>

<p align="center">
  <a href="https://github.com/nqble/keystroke-overlay/releases/latest"><img src="https://img.shields.io/github/v/release/nqble/keystroke-overlay?style=flat-square" alt="Latest release"></a>
  <a href="https://github.com/nqble/keystroke-overlay/releases/latest"><img src="https://img.shields.io/github/downloads/nqble/keystroke-overlay/latest/total?style=flat-square" alt="Downloads of the latest release"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-blue?style=flat-square" alt="Windows, macOS and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/nqble/keystroke-overlay?style=flat-square" alt="MIT license"></a>
</p>

<p align="center">
  <a href="https://github.com/nqble/keystroke-overlay/releases/latest"><b>Download</b></a> ·
  <a href="docs/USER-GUIDE.md">User guide</a> ·
  <a href="PRIVACY.md">Privacy</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

<p align="center">
  <img src="docs/media/demo.webp" alt="The overlay over a game in OBS: the keys light up as A, D and Ctrl are pressed in a shooter's practice range" width="720">
</p>

## Why Keystroke Overlay

- 🪶 **Light.** About 3 MB of memory on Windows and ~0% CPU when idle. The installer is about 2.3 MB.
- 🎮 **Works in games.** It sees your keys while a game has focus, and has a Compatibility mode for games that block
  the usual method. [Games tested so far](docs/GAMES.md).
- 🖱️ **Shows your mouse too.** Turn on **Show my mouse** and the overlay lights up your clicks and wheel (off by default;
  never where the pointer is or how it moves). Add a mouse to any layout with **Keys → Add**.
- 🕹️ **Shows your controller too (Windows, Linux and macOS).** Turn on **Show my controller** and the overlay draws a
  controller: its buttons light up, its sticks move and its triggers fill (off by default). Try the **Controller** layout.
- 🎨 **Yours to design.** Pick a keyboard or build your own, then choose a theme, fine-tune every color and add an
  animation.
- 🔒 **Private by design.** Keystrokes stay on your PC: never saved, never sent over the internet. A check in every
  build guards against code that would.

## Features

### Layouts

Full size, TKL, 60% to 96%, ISO, gameplay clusters and numpads, or a layout of your own. Drag the cards into the order
you like; the tray menu follows it.

![The Layout tab: a layout card is dragged to the front and back, then New layout opens its Built-in list](docs/media/layouts.webp)

### Key editor

Hide keys, give them your own labels (`⎵`, `Jump`), and drag them anywhere on a zoomable board. Align, space evenly,
undo and redo. Edits are saved per layout.

![The Keys tab: a key is moved to an empty spot and relabeled, then both are put back](docs/media/keys.webp)

### Themes and style

Start from one of 11 themes (among them High contrast, Outline, Pastel, Graphite, Sunset and Ocean), then adjust colors, shape, text and size, or use your own fonts. Save a look as a preset and share
it as a file.

![The Style tab: clicking through the themes while the live preview changes](docs/media/style.webp)

### Animations

Press down, bounce, glow, fade, scale, pop, tilt, squash, jelly and pulse. Hover a card to see it, then set its speed, strength and easing. Animations use
only the graphics card's cheapest effects, so streams stay smooth.

![The Animation tab: pointing at each animation card shows it on a key](docs/media/animation.webp)

## Get started

1. **Download** it from [Releases](https://github.com/nqble/keystroke-overlay/releases/latest) and run it: the installer on
   Windows, the Apple Silicon app on a Mac, the `.deb` or AppImage on Linux. Releases are not code-signed yet, so on Windows
   click **More info → Run anyway** if SmartScreen warns, and on a Mac allow the first launch in **System Settings → Privacy &
   Security → Open Anyway** ([details](docs/USER-GUIDE.md#on-a-mac)).
2. **Copy the OBS URL.** The app opens on four short setup steps the first time: three for OBS, one to set up and try Pause.
3. **In OBS:** Sources → **+** → **Browser**, paste the link and set the size the app shows. Done.

**Is it safe?** It's open source, and official downloads come only from the Releases page. It reads your keyboard to
show it, keeps only the keys held right now in memory, and sends them only to a page on your own PC that OBS reads
([how it works](PRIVACY.md)). Two kinds of warning can appear: Windows **SmartScreen** ("Windows protected your PC")
only means the download isn't signed yet, and **More info → Run anyway** is fine for a copy from Releases. An
**antivirus detection** is different: don't override it; [open an issue](https://github.com/nqble/keystroke-overlay/issues)
with the detection's name ([what to do](docs/USER-GUIDE.md#troubleshooting)).

More in the [user guide](docs/USER-GUIDE.md): the best OBS settings, two-PC setups, input methods, the secure link and
troubleshooting.

## Privacy

This app has to read your keyboard to work, so here is exactly what happens:

```
your keyboard → your system → Keystroke Overlay (in memory) → a page on YOUR PC (127.0.0.1) → OBS
```

- Keys are **never written to disk or logged, and never sent over the internet**: they go only to a page on your own
  PC, which OBS reads.
- The only internet contact is **GitHub, for updates and release notes**, and the automatic check can be turned off.
- No account, no analytics, no telemetry. Use **Pause overlay** before typing anything private on stream.

The full account, with ways to check every line yourself: [PRIVACY.md](PRIVACY.md).

## Building from source

### On Windows

You need Windows 10/11, [Rust](https://rustup.rs) (MSVC toolchain) with Visual Studio Build Tools, and
[Node.js](https://nodejs.org) 20+.

```bash
git clone https://github.com/nqble/keystroke-overlay.git
cd keystroke-overlay
npm install
npm run dev          # run it
npm run dev:debug    # run a separate development copy with Debug mode on (see docs/DEBUGGING.md)
npm test             # unit tests (including hostile-input tests) + privacy and every-system checks
npm run format       # format the code (Prettier + rustfmt); CI checks it
npm run check:style  # tabs, trailing spaces, final newline, no inline styles in the settings scripts
npm run check:docs   # where each document lives, the indexes, working links
npm run check:config # the app's name, repository and identifiers agree everywhere
npm run test:e2e     # end-to-end tests (builds a throwaway copy, cleans up after itself)
npm run test:install # clean install + upgrade + uninstall with real installers (throwaway identity)
npm run test:quiet-update # a real in-app update: no installer window, the app reopens by itself
npm run test:visual  # a picture of every settings screen and of the overlay in each theme, compared with the saved ones
npm run build        # installer in src-tauri/target/release/bundle/nsis/
```

### On a Mac

From v2.0 each release has an **Apple Silicon download**. It isn't notarized, so the first launch needs **Open Anyway**
in System Settings → Privacy & Security, and macOS asks for keyboard access again after every update: the steps are in
[the user guide](docs/USER-GUIDE.md#on-a-mac). Or build it yourself; you need the Xcode Command Line Tools,
[Rust](https://rustup.rs) and [Node.js](https://nodejs.org) 20+.

```bash
git clone https://github.com/nqble/keystroke-overlay.git
cd keystroke-overlay
npm ci
npx tauri build --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'   # the app: src-tauri/target/release/bundle/macos/
```

First launch, keyboard access and troubleshooting: [docs/USER-GUIDE.md](docs/USER-GUIDE.md#on-a-mac).

Built with [Tauri](https://tauri.app) (Rust + the system's own web view), plain JavaScript with [Preact](https://preactjs.com) in the
settings window, and the help of [Claude Code](https://claude.com/claude-code): [how it's built](docs/HOW-IT-WAS-BUILT.md).

## Contributing

Contributions are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). How the code is organized:
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Adding a layout, theme or animation is one file:
[docs/EXTENDING.md](docs/EXTENDING.md). Debugging tools: [docs/DEBUGGING.md](docs/DEBUGGING.md).

## Code signing

Releases are **not code-signed yet**, so Windows may show a SmartScreen warning the first time you install
(**More info → Run anyway**). Every update the app installs is signed with the project's own update key, and the app
installs nothing else. The project may apply for free code signing again once it is better known
([decision 0012](docs/decisions/0012-releases-stay-unsigned-for-now.md)).

## License

[MIT](LICENSE) © 2026 Jordan Phoutthavone. Third-party components keep their own licenses.

### Name and logo

The MIT license covers the **code**. It does not cover the **name "Keystroke Overlay"**, the **logo** or the **author's
name**, which identify the official app by Jordan Phoutthavone. You're welcome to fork, change and share the code, but if
you publish your own version:

- give it a **different name and logo**, so people can tell it apart from the official app;
- don't present it as the official app, or as made or endorsed by Jordan Phoutthavone;
- keep the copyright and license notice, as the MIT license requires. Saying "based on Keystroke Overlay by Jordan
  Phoutthavone" is welcome.

Official releases are only published at [github.com/nqble/keystroke-overlay](https://github.com/nqble/keystroke-overlay/releases)
and every update is signed with the project's update key, so the app's built-in updater only installs updates from
there.
