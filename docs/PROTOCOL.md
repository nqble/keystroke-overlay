# The local overlay protocol

What the app's built-in web server speaks. This is the contract between the app and the overlay page, and the thing any
other tool (or a future port) can rely on. Documented as of app v2.0 (only additive changes since v1.3.0, such as the layouts' `grid` field). There is **no version field on the wire yet**; treat this page as protocol "1". Additive
changes (a new message type or field) keep it; anything that would break an existing client needs a decision record first.

> Read-only by design: clients receive key state and settings. Nothing a client sends changes the app.

## Where it listens
- `http://127.0.0.1:<port>/` (default port **7878**; also reachable as `http://localhost:<port>/`).
- Local only: the server never accepts connections from other computers ([decision 0002](decisions/0002-local-only-server-and-optional-secure-link.md)).
- Every request must have `Host: localhost:<port>` or `127.0.0.1:<port>`, and an `Origin` header (if present) of
  `http://localhost:<port>` or `http://127.0.0.1:<port>`. Anything else gets HTTP 403 (a request with two Host headers gets 400). If the request line carries its own address,
that address must also be this server. Every response that passes these checks (and the secure-link check below) is
sent with `Cache-Control: no-store`.

## Secure link (optional)
When the user turns it on, the link carries a private key: `http://localhost:7878/?key=<32 hex characters>`.
With it on, these paths answer HTTP 401 when the `key` query parameter is missing or wrong (for `/ws` this means the WebSocket does not open):

`/api/*`, `/ws`, `/fonts/*`, `/user/*`

The overlay page and its code (`/`, `/overlay/*`) stay open because they contain nothing private. The key is never included
in anything the server sends.

## HTTP endpoints
| Path | Returns |
|---|---|
| `GET /` | The overlay page (`ui/overlay/index.html`) |
| `GET /overlay/*` | The overlay's own files (scripts, styles, built-in layouts, themes and animations) |
| `GET /api/config` | `{ "settings": <public settings>, "port": <number>, "paused": <bool> }` |
| `GET /api/layouts` | Array of layouts (see [FILE-FORMATS.md](FILE-FORMATS.md)); layouts made by the user have `"user": true`. Every layout also carries a computed `"grid"`: `{ "KeyW": { "x": 0, "y": 1 }, ... }`, where each key sits in the even-grid layout style (worked out once in the app, `src-tauri/src/grid.rs`) |
| `GET /api/modules` | `{ "animations": [urls], "themes": [urls] }`, the module files the overlay should load |
| `GET /api/fonts` | Array of font file names the user added |
| `GET /fonts/<file>` | A user-added font file |
| `GET /user/<kind>/<file>` | A user-added file: `kind` is `layouts`, `themes` or `animations` |

"Public settings" is the settings object **without** the secure-link key.

## The key stream: `ws://127.0.0.1:<port>/ws`
Every message is one JSON object in a text frame with a type field `t`.

| Message | Meaning |
|---|---|
| `{"t":"snap","down":["KeyW","ShiftLeft"],"analog":[]}` | Full state: exactly the keys held down right now, and in `analog` the controller sticks and triggers not at rest (each an `a` message as below; a missing or empty list means all at rest). Sent on connect, right after a `cfg`, and again to resynchronize after a client falls behind. Replace your state with it. |
| `{"t":"d","k":"KeyW"}` | Key **down**. |
| `{"t":"u","k":"KeyW"}` | Key **up**. |
| `{"t":"a","k":"PadStickL","x":0.42,"y":-1}` | A controller stick moved: `x` and `y` from -1 to 1, right and down positive. `PadStickL` or `PadStickR`. |
| `{"t":"a","k":"PadRT","v":0.8}` | A controller trigger moved: `v` from 0 (at rest) to 1. `PadLT` or `PadRT`. Past half way the trigger is also held, as a `d` for its name. |
| `{"t":"cfg","s":<public settings>,"paused":false}` | The settings and the pause state: sent first on connect, and again each time one of them changes. Redraw. |
| `{"t":"assets"}` | Fonts, layouts or modules changed. Re-fetch `/api/layouts`, `/api/modules`, `/api/fonts`. |

Key names follow the browser's `KeyboardEvent.code` (for example `KeyW`, `Digit1`, `ShiftLeft`, `ControlRight`, `Space`,
`ArrowUp`, `Numpad5`, `NumpadEnter`, `PrintScreen`, `Pause`). The list is in
`src-tauri/src/keyboard/keymap.rs`, shared by both Windows capture methods so they all name keys the same way; `keyboard/linux_keys.rs` (Linux) and
`keyboard/macos_keys.rs` (macOS) give the same names.

Mouse and controller buttons use the same `d` / `u` / `snap` messages, with names like `MouseLeft` and `PadA`
([design/future-inputs.md](design/future-inputs.md)). Stick and trigger values (`a`) come only while the controller
input is on and the stick or trigger moves: rounded to 2 decimals, at most about 60 a second for each, and always ending
on the last value (a stick back in the middle sends `x` and `y` 0). Clients must ignore message types and fields they
don't know.

### Behavior you can rely on
- **Repeats are filtered.** Holding a key sends one `d`, not a stream of them.
- **No stuck keys.** If a release is missed, the app corrects itself; a `snap` is the ground truth.
- **While paused,** key, stick and trigger events are not sent and a `snap` has empty `down` and `analog` lists. The
  `cfg` message that ends a pause is followed by a `snap` with the controller buttons held and the sticks and
  triggers not at rest; keys and mouse buttons held across the pause are not in it.
- **Nothing is stored.** The server keeps only which keys are down right now ([decision 0005](decisions/0005-keystrokes-live-in-memory-only.md)).
- A client should ignore message types and fields it does not know, so additive changes never break it.

## Changing the protocol
1. Prefer additive changes (a new `t`, or a new field).
2. Update this page and the overlay page in the same change.
3. A breaking change needs a decision record (and, at that point, a version field).
4. The `smoke` and `secure-link` end-to-end suites exercise this contract; extend them with the change.
