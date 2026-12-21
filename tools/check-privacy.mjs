// Enforces the promises in PRIVACY.md. Fails (exit 1) if the code ever:
//   * uses the network anywhere except src-tauri/src/commands/updates.rs
//   * listens on anything but 127.0.0.1, or listens outside server.rs
//   * writes files from the keyboard hook, the mouse or controller capture, or the overlay server
//   * asks where the mouse pointer is or how it moves (the mouse input reads buttons and the wheel only)
//   * sends anything to a game controller (rumble, lights, haptics, HID reports), or reads more of one than its buttons,
//     sticks and triggers (its name, serial, battery or motion), or builds those parts of the macOS controller crate at
//     all, or opens a HID device on macOS any other way than shared (never seized)
//   * does more than listen on macOS: a key-event tap that is not listen-only, or injected key events
//   * does more than read the input devices on Linux: grabbing one, virtual devices, sent events, or evdev outside the linux_devices.rs files
//   * logs/prints anything (a log line is how keystrokes usually leak)
//   * makes the UI call an external address, or open a WebSocket to anything but its own server
//   * registers global shortcuts anywhere but hotkeys.rs (which registers only the one the user chose)
// Run:  node tools/check-privacy.mjs      (also runs in CI)
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import {
  CONTROLLER_DETAILS,
  CONTROLLER_SEND,
  HID_SEIZE,
  LINUX_ACTIVE,
  LINUX_DEVICES,
  LOG,
  MAC_ACTIVE,
  MOUSE_MOVEMENT_CODES,
  NET,
  POINTER_POSITION,
  UI_SOCKET,
  WRITE,
  joinSplitPaths,
  withoutTestModules,
} from './privacy-patterns.mjs';

const walk = (dir, exts, out = []) => {
  for (const f of readdirSync(dir)) {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) walk(p, exts, out);
    else if (exts.some((e) => f.endsWith(e))) out.push(p);
  }
  return out;
};
const rel = (p) => relative('.', p).split(sep).join('/');
const strip = (s) => s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, ''); // ignore comments (they may mention these words)
const problems = [];
const bad = (file, line, msg) => problems.push(`${file}:${line}  ${msg}`);
const scan = (file, text, re, test) =>
  text.split('\n').forEach((l, i) => {
    if (re.test(l)) test(i + 1, l);
  });

// ------------------------------------------------------------------ Rust
// The patterns (NET, WRITE, LOG) are in tools/privacy-patterns.mjs, with tests. This is a tripwire, not a proof.
for (const f of walk('src-tauri/src', ['.rs'])) {
  // test modules may use the disk
  const file = rel(f),
    text = joinSplitPaths(strip(withoutTestModules(readFileSync(f, 'utf8'))));
  scan(file, text, NET, (n) => {
    if (file !== 'src-tauri/src/commands/updates.rs') bad(file, n, 'network code outside commands/updates.rs');
  });
  scan(file, text, /\b(bind|listen)\(|TcpListener/, (n, l) => {
    if (file !== 'src-tauri/src/server.rs') bad(file, n, 'listening socket outside server.rs');
    else if (/bind\(/.test(l) && !/127\.0\.0\.1/.test(l)) bad(file, n, 'server must bind 127.0.0.1 only');
  });
  scan(file, text, WRITE, (n) => {
    if (/\/keyboard\/|\/mouse\/|\/gamepad\/|\/server\.rs$/.test(file))
      bad(file, n, 'keyboard/mouse/controller/server code must never write files');
  });
  scan(file, text, /global_shortcut|GlobalShortcutExt/, (n) => {
    const allowed = ['src-tauri/src/hotkeys.rs']; // it also loads the plugin, only once a shortcut is set
    if (!allowed.includes(file)) bad(file, n, 'global shortcuts outside hotkeys.rs');
  });
  scan(file, text, MAC_ACTIVE, (n) =>
    bad(file, n, 'macOS key capture must be a listen-only tap made with CGEventTap::new(..ListenOnly..)'),
  );
  scan(file, text, LINUX_ACTIVE, (n) =>
    bad(file, n, 'Linux key capture must only read the keyboards: no grab, virtual device or sent events'),
  );
  scan(file, text, CONTROLLER_SEND, (n) => bad(file, n, 'nothing may be sent to a game controller (rumble)'));
  scan(file, text, CONTROLLER_DETAILS, (n) =>
    bad(file, n, "a game controller's name, battery or motion must never be read: buttons, sticks and triggers only"),
  );
  scan(file, text, HID_SEIZE, (n) =>
    bad(file, n, 'a HID device must be opened shared (OPEN_SHARED, which is 0), never seized from other apps'),
  );
  scan(file, text, POINTER_POSITION, (n) =>
    bad(
      file,
      n,
      "the pointer's position or movement must never be asked for: the mouse input reads buttons and the wheel only",
    ),
  );
  scan(file, text, MOUSE_MOVEMENT_CODES, (n, l) => {
    if (/\/mouse\//.test(file) && !/EVIOCSMASK/.test(l))
      bad(file, n, 'a movement code in mouse/ outside the line that masks it out (EVIOCSMASK)');
  });
  scan(file, text, LINUX_DEVICES, (n) => {
    const allowed = [
      'src-tauri/src/keyboard/linux_devices.rs',
      'src-tauri/src/mouse/linux_devices.rs',
      'src-tauri/src/gamepad/linux_devices.rs',
    ];
    if (!allowed.includes(file)) bad(file, n, 'input devices read outside the linux_devices.rs files');
  });
  scan(file, text, LOG, (n) => bad(file, n, 'logging/printing is not allowed (keystrokes could leak)'));
}

// ------------------------------------------------------------------ the macOS controller crate
// objc2-game-controller builds only the parts its features name. The ones that read a controller's battery or motion or
// drive its lights and haptics stay off, so that code isn't even in the app (and default features would bring them in).
const CARGO_TOML = 'src-tauri/Cargo.toml';
const CONTROLLER_PARTS_NEVER_BUILT = ['GCDeviceBattery', 'GCDeviceHaptics', 'GCDeviceLight', 'GCMotion', 'GCColor'];
const cargoText = readFileSync(CARGO_TOML, 'utf8');
const gameControllerEntry = cargoText.match(/^objc2-game-controller\s*=\s*\{[^}]*\}/m);
if (gameControllerEntry) {
  const entryLine = cargoText.slice(0, gameControllerEntry.index).split('\n').length;
  if (!/default-features\s*=\s*false/.test(gameControllerEntry[0]))
    bad(CARGO_TOML, entryLine, 'objc2-game-controller needs default-features = false');
  for (const part of CONTROLLER_PARTS_NEVER_BUILT) {
    if (gameControllerEntry[0].includes(`"${part}"`))
      bad(
        CARGO_TOML,
        entryLine,
        `objc2-game-controller must not build ${part} (a controller's battery, motion, light or haptics)`,
      );
  }
}

// ------------------------------------------------------------------ front end
for (const f of walk('ui', ['.js', '.html'])) {
  const file = rel(f),
    text = readFileSync(f, 'utf8');
  scan(file, text, /https?:\/\/(?!localhost|127\.0\.0\.1|www\.w3\.org)/, (n, l) => {
    if (!/^\s*(\/\/|\*|<!--)/.test(l)) bad(file, n, 'external address in the UI: ' + l.trim().slice(0, 80));
  });
  scan(file, text, /\b(sendBeacon|XMLHttpRequest|navigator\.sendBeacon|gtag|analytics)\b/i, (n) =>
    bad(file, n, 'tracking/XHR API in the UI'),
  );
  scan(file, text, /\bfetch\(\s*['"`]https?:/, (n) => bad(file, n, 'fetch() to an absolute address'));
  scan(file, text, UI_SOCKET, (n, l) => {
    if (!/^\s*(\/\/|\*|<!--)/.test(l))
      bad(file, n, "WebSocket to another address than the page's own server: " + l.trim().slice(0, 80));
  });
}

// ------------------------------------------------------------------ the copied libraries (Preact, htm)
// ui/settings/vendor/ holds third-party code copied by tools/vendor.mjs. It is scanned like the rest of the UI above, and
// must also be byte for byte what was copied: a file changed or added by hand fails here (the same check as
// tests/ui/vendor.test.mjs, repeated so this gate alone is enough).
const vendorDir = 'ui/settings/vendor';
const vendorRecord = JSON.parse(readFileSync(`${vendorDir}/VENDOR.json`, 'utf8'));
const vendorListed = new Set(['VENDOR.json', 'LICENSES.md', ...vendorRecord.map((entry) => entry.file)]);
for (const entry of vendorRecord) {
  const hash = createHash('sha256')
    .update(readFileSync(`${vendorDir}/${entry.file}`, 'utf8'))
    .digest('hex');
  if (hash !== entry.sha256)
    bad(`${vendorDir}/${entry.file}`, 1, 'copied library changed by hand (use tools/vendor.mjs)');
}
for (const file of readdirSync(vendorDir)) {
  if (!vendorListed.has(file)) bad(`${vendorDir}/${file}`, 1, 'file in vendor/ that tools/vendor.mjs did not copy');
}

// ------------------------------------------------------------------ the local dev tools (npm run preview, npm run ui-sandbox)
// tools/ is not scanned like the app, so these files get their own narrow rules: they may only listen, and only on
// 127.0.0.1, and they may only use Node's own modules (no network client, no downloads, no packages).
const LOCAL_TOOLS = ['tools/preview.mjs', 'tools/ui-sandbox.mjs'];
const PREVIEW_NETWORK_CLIENT =
  /\b(fetch|XMLHttpRequest|node:https|node:net|node:dgram)\b|https?\.(get|request)\(|new WebSocket\(/;
const PREVIEW_OUTSIDE_IMPORT = /^\s*import\b.*\bfrom\s+['"](?!node:)/;
for (const toolFile of LOCAL_TOOLS) {
  const toolText = strip(readFileSync(toolFile, 'utf8'));
  scan(toolFile, toolText, PREVIEW_NETWORK_CLIENT, (n) =>
    bad(toolFile, n, 'a local dev tool must not make network requests'),
  );
  scan(toolFile, toolText, PREVIEW_OUTSIDE_IMPORT, (n) =>
    bad(toolFile, n, 'a local dev tool may only import Node built-in modules (node:...)'),
  );
  scan(toolFile, toolText, /\.listen\(/, (n, l) => {
    if (!/HOST/.test(l)) bad(toolFile, n, 'a local dev tool must listen on HOST, which must be 127.0.0.1');
  });
  if (!/const HOST = '127\.0\.0\.1';/.test(toolText)) bad(toolFile, 1, "HOST must be exactly '127.0.0.1'");
}
// The translation tool (npm run translate, docs/TRANSLATIONS.md) is run by hand on the maintainer's computer and is never
// part of the app. It sends only the window's English texts, and only to the three translation services: no other
// address, and only translate-engines.mjs makes requests.
const TRANSLATE_TOOLS = ['tools/translate.mjs', 'tools/translate-engines.mjs', 'tools/translate-text.mjs'];
const TRANSLATE_HOSTS = [
  'api-free.deepl.com',
  'api.deepl.com',
  'api.cognitive.microsofttranslator.com',
  'index-translate.bilibili.com',
];
for (const toolFile of TRANSLATE_TOOLS) {
  const toolText = strip(readFileSync(toolFile, 'utf8'));
  scan(toolFile, toolText, /\bhttps?:\/\//, (n, l) => {
    for (const [, host] of l.matchAll(/\bhttps?:\/\/([^/'"`\s]+)/g))
      if (!TRANSLATE_HOSTS.includes(host))
        bad(toolFile, n, `the translation tool may only talk to the translation services, not ${host}`);
  });
  if (toolFile === 'tools/translate-engines.mjs') continue;
  scan(toolFile, toolText, PREVIEW_NETWORK_CLIENT, (n) =>
    bad(toolFile, n, 'only tools/translate-engines.mjs may make requests for the translation tool'),
  );
}
// The sandbox's fake app runs in the browser: it may only ask its own sandbox server (relative addresses).
const fakeAppFile = 'tools/sandbox/fake-app.js';
scan(fakeAppFile, strip(readFileSync(fakeAppFile, 'utf8')), /\bfetch\(\s*['"`](?!\/__sandbox__\/)/, (n) =>
  bad(fakeAppFile, n, 'the sandbox may only fetch its own /__sandbox__/ files'),
);

if (problems.length) {
  console.error(
    'PRIVACY CHECK FAILED\n' +
      problems.map((p) => '  ' + p).join('\n') +
      '\n\nSee PRIVACY.md. If a change is intentional, update PRIVACY.md and this script together.',
  );
  process.exit(1);
}
console.log(
  'privacy check passed: network only in commands/updates.rs, server bound to 127.0.0.1, no file writes in keyboard/mouse/controller/server code, no pointer position or movement, nothing sent to a controller and nothing read of one but its controls, HID devices opened shared, macOS capture listen-only, Linux capture read-only, no logging, no external UI requests, global shortcuts only in hotkeys.rs, copied libraries unchanged, and local dev tools (preview, UI sandbox) that only listen on 127.0.0.1, and a translation tool that only talks to the translation services',
);
