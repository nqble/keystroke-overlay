//! Keyboard capture. Two interchangeable methods feed the same pipeline:
//!
//!   * `hook`     – Windows low-level keyboard hook (WH_KEYBOARD_LL). The default; works with nearly every game.
//!   * `rawinput` – Windows Raw Input. Reads keys straight from the keyboard instead of hooking into key delivery;
//!     some games / anti-cheat tools block hooks but not this.
//!
//! Both feed `KeyTracker` (repeat filtering, stuck-key protection) → one channel → the dispatcher thread
//! (tracks held keys, drops everything while paused) → broadcast to WebSocket clients.
//! The method can be switched while the app runs (`Bus::set_method`).
//!
//! Both methods are Windows only. On Linux, the Standard method uses X11 instead (`x11`, docs/LINUX-PORT.md), or on a
//! Wayland desktop reads the keyboard devices (`linux_devices`, which needs the `input` group), and on
//! macOS it uses a listen-only event tap (`macos`, docs/MAC-PORT.md). On other systems the app builds and runs without
//! keyboard capture: starting a method fails with a clear message, shown in the settings window like any other
//! start-up problem (docs/CROSS-PLATFORM.md). A port adds its own method here (docs/MAC-PORT.md).
//!
//! Privacy: events live only in memory and are forwarded to localhost WebSocket clients. Nothing is written to disk.

#[cfg(windows)]
mod hook;
// keymap, tracker, linux_keys and macos_keys are plain logic used by the capture methods. They are built on every
// system so their unit tests run everywhere; on other systems nothing calls them.
#[cfg_attr(not(windows), allow(dead_code))]
pub mod keymap;
#[cfg(target_os = "linux")]
mod linux_devices;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux_keys;
#[cfg(target_os = "macos")]
mod macos;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod macos_keys;
#[cfg(target_os = "macos")]
pub mod macos_labels;
#[cfg(kani)]
mod proof_overlay;
#[cfg(windows)]
mod rawinput;
#[cfg_attr(not(windows), allow(dead_code))]
mod tracker;
#[cfg(windows)]
pub mod windows_labels;
#[cfg(target_os = "linux")]
pub(crate) mod x11;
#[cfg(target_os = "linux")]
pub mod x11_labels;

use crate::gamepad::AnalogEvent;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

#[derive(Clone, Copy)]
pub struct KeyEvent {
    pub down: bool,
    pub code: &'static str,
}

/// How keys are read. Stored in settings as `general.inputMethod`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Hook,
    RawInput,
}
impl Method {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "hook" => Some(Self::Hook),
            "rawinput" => Some(Self::RawInput),
            _ => None,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Hook => "hook",
            Self::RawInput => "rawinput",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Hook if cfg!(target_os = "linux") && wayland() => "Standard (keyboard devices)",
            Self::Hook if cfg!(target_os = "linux") => "Standard (X11)",
            Self::Hook if cfg!(target_os = "macos") => "Standard (event tap)",
            Self::Hook => "Standard (keyboard hook)",
            Self::RawInput => "Compatibility (Raw Input)",
        }
    }
}

/// Shown when the app runs on a system that has no keyboard capture method yet.
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
const UNSUPPORTED: &str = "keyboard capture isn't available on this system yet";

/// Shown when Compatibility is chosen on Linux, which only has the Standard method so far.
#[cfg(target_os = "linux")]
const LINUX_STANDARD_ONLY: &str = "only the Standard method is available on Linux so far";

/// Shown when Compatibility is chosen on macOS, which only has the Standard method so far.
#[cfg(target_os = "macos")]
const MACOS_STANDARD_ONLY: &str = "only the Standard method is available on macOS so far";

/// True on a Linux Wayland desktop, where the Standard method reads the keyboard devices instead of using X11.
#[cfg(target_os = "linux")]
pub(crate) fn wayland() -> bool {
    linux_devices::wayland_session()
}
#[cfg(not(target_os = "linux"))]
fn wayland() -> bool {
    false
}

enum Source {
    #[cfg(windows)]
    Hook(hook::Handle),
    #[cfg(windows)]
    RawInput(rawinput::Handle),
    #[cfg(target_os = "linux")]
    X11(x11::Handle),
    #[cfg(target_os = "linux")]
    Devices(linux_devices::Handle),
    #[cfg(target_os = "macos")]
    Macos(macos::Handle),
}
impl Source {
    #[cfg(windows)]
    fn start(method: Method, tx: Sender<KeyEvent>) -> Result<Self, String> {
        match method {
            Method::Hook => hook::start(tx).map(Source::Hook),
            Method::RawInput => rawinput::start(tx).map(Source::RawInput),
        }
    }
    #[cfg(target_os = "linux")]
    fn start(method: Method, tx: Sender<KeyEvent>) -> Result<Self, String> {
        match method {
            Method::Hook if wayland() => linux_devices::start(tx).map(Source::Devices),
            Method::Hook => x11::start(tx).map(Source::X11),
            Method::RawInput => Err(LINUX_STANDARD_ONLY.to_string()),
        }
    }
    #[cfg(target_os = "macos")]
    fn start(method: Method, tx: Sender<KeyEvent>) -> Result<Self, String> {
        match method {
            Method::Hook => macos::start(tx).map(Source::Macos),
            Method::RawInput => Err(MACOS_STANDARD_ONLY.to_string()),
        }
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    fn start(_method: Method, _tx: Sender<KeyEvent>) -> Result<Self, String> {
        Err(UNSUPPORTED.to_string())
    }
    /// Only the Windows hook can be dropped by the system, so only it is watched.
    fn set_watch(&self, on: bool) {
        #[cfg(windows)]
        if let Source::Hook(handle) = self {
            handle.set_watch(on);
        }
        let _ = on;
    }
    fn stop(self) {
        match self {
            #[cfg(windows)]
            Source::Hook(handle) => handle.stop(),
            #[cfg(windows)]
            Source::RawInput(handle) => handle.stop(),
            #[cfg(target_os = "linux")]
            Source::X11(handle) => handle.stop(),
            #[cfg(target_os = "linux")]
            Source::Devices(handle) => handle.stop(),
            #[cfg(target_os = "macos")]
            Source::Macos(handle) => handle.stop(),
        }
    }
}

// ---- The hook watch (docs/DEBUGGING.md). Windows can remove a keyboard hook without telling the app, for example when
// the PC is overloaded. While at least one overlay page is connected, the hook thread checks every 30 s whether the PC
// is in use but the hook has heard nothing for over a minute, and then installs it again. With no overlay connected
// nothing runs (CLAUDE.md: no timers at idle).

/// How often the hook thread checks, while an overlay is connected.
#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows hook (hook.rs) and the tests
pub(crate) const WATCH_INTERVAL_MS: u32 = 30_000;
/// The hook counts as dropped when the PC had input this much later than the hook's last key.
#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows hook (hook.rs) and the tests
pub(crate) const SILENT_LIMIT_MS: u32 = 60_000;

/// Has Windows probably dropped the hook? All three are Windows tick counts in milliseconds (they wrap after 49 days,
/// hence wrapping_sub): `now`, the PC's last input from anyone (mouse included), and the hook's last key. Only when the
/// PC was used during the last check interval, yet long after the hook last heard a key. A wrong guess only costs a
/// harmless re-install (a quiet player moving only the mouse for a minute).
#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows hook (hook.rs) and the tests
pub(crate) fn hook_looks_dropped(now: u32, last_input: u32, last_key: u32) -> bool {
    let in_use = now.wrapping_sub(last_input) <= WATCH_INTERVAL_MS;
    let silent =
        last_input.wrapping_sub(last_key) > SILENT_LIMIT_MS && last_input.wrapping_sub(last_key) < u32::MAX / 2;
    in_use && silent
}

/// Held by each connected overlay page (server.rs); the first one turns the hook watch on, the last one off.
pub struct WatchGuard<'a> {
    bus: &'a Bus,
}
impl Drop for WatchGuard<'_> {
    fn drop(&mut self) {
        if self.bus.watchers.fetch_sub(1, Ordering::Relaxed) == 1 {
            self.bus.set_watch(false);
        }
    }
}

/// The modifier and lock keys. macOS still reports these to an app that was refused Input Monitoring (only the ordinary keys
/// are hidden), so they do not prove that capture works: `Bus::has_seen_keys` ignores them.
fn is_modifier_code(code: &str) -> bool {
    matches!(
        code,
        "ShiftLeft"
            | "ShiftRight"
            | "ControlLeft"
            | "ControlRight"
            | "AltLeft"
            | "AltRight"
            | "MetaLeft"
            | "MetaRight"
            | "CapsLock"
    )
}

/// What the operating system lets the app do with the keyboard. macOS asks the person first (Input Monitoring) and can
/// switch capture off while a password is typed (Secure Input); a Linux Wayland desktop needs the `input` group to read
/// the keyboards; everywhere else both are fine.
pub struct Access {
    /// Whether this system can need the person's permission at all (macOS, and Linux on Wayland).
    pub applies: bool,
    pub allowed: bool,
    pub secure_input: bool,
}

#[cfg(target_os = "macos")]
pub fn access() -> Access {
    Access {
        applies: true,
        allowed: macos::input_monitoring_allowed(),
        secure_input: macos::secure_input_on(),
    }
}
#[cfg(target_os = "linux")]
pub fn access() -> Access {
    Access {
        applies: wayland(),
        allowed: !wayland() || linux_devices::can_read_a_keyboard(),
        secure_input: false,
    }
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn access() -> Access {
    Access {
        applies: false,
        allowed: true,
        secure_input: false,
    }
}

/// Ask for keyboard access and open the page where it is granted (macOS only; nothing to do elsewhere).
pub fn request_access() {
    #[cfg(target_os = "macos")]
    macos::request_input_monitoring();
}

struct Capture {
    method: Method,
    source: Option<Source>,
    error: Option<String>,
}

/// Shared with the server: live broadcast + the set of currently held keys.
pub struct Bus {
    pub tx: broadcast::Sender<KeyEvent>,
    pub held: Mutex<HashSet<&'static str>>,
    /// When true, key events are dropped (tray "Pause overlay"). Capture keeps running.
    pub paused: AtomicBool,
    /// Has any key event ever arrived? Only a fact (never which key), so the window can tell "capture works" from "macOS
    /// let the tap start but sends it nothing", which is what a missing Input Monitoring permission can look like.
    keys_seen: AtomicBool,
    /// Was the app allowed to read the keyboard when it started? macOS only starts sending keys to an app that was already
    /// allowed at launch, so "allowed now but not then" means a restart is needed.
    allowed_at_start: bool,
    ev_tx: Sender<KeyEvent>,
    capture: Mutex<Capture>,
    /// How many overlay pages are connected (the hook watch runs while this is above 0).
    watchers: AtomicUsize,
    /// The mouse capture while it is on (mouse/mod.rs): independent of the keyboard method, sending into the same stream.
    mouse: Mutex<Option<crate::mouse::Handle>>,
    /// The controller capture while it is on (gamepad/mod.rs): likewise independent, into the same stream.
    gamepad: Mutex<Option<crate::gamepad::Handle>>,
    /// Stick and trigger values to the overlays (the `a` message), throttled by `gamepad::analog::dispatch`.
    pub analog_tx: broadcast::Sender<AnalogEvent>,
    /// The last value of each stick and trigger, for an overlay that connects or falls behind.
    pub analog_last: Mutex<Vec<AnalogEvent>>,
    analog_in: Sender<AnalogEvent>,
}

/// Is this a key, not a mouse or controller button?
fn is_keyboard_name(code: &str) -> bool {
    !crate::mouse::is_mouse_name(code) && !crate::gamepad::is_controller_name(code)
}

/// Held names still followed (not sent) while paused. Pause exists so typing stays off screen: keys and mouse buttons
/// are forgotten, but controller buttons say nothing typed, and the stick and trigger values are kept the same way.
fn kept_while_paused(code: &str) -> bool {
    crate::gamepad::is_controller_name(code)
}

impl Bus {
    /// Pass one key event on to the overlays, or drop it while paused. The pause check, the held-keys update and the
    /// send all happen under the `held` lock, and `set_paused` takes the same lock, so an event that arrives just as
    /// Pause is pressed can never slip through or leave a stuck key behind.
    fn forward(&self, event: KeyEvent) {
        // Mouse buttons and controller buttons prove nothing about keyboard capture (see `has_seen_keys`)
        if is_keyboard_name(event.code) && !is_modifier_code(event.code) {
            self.keys_seen.store(true, Ordering::Relaxed);
        }
        let mut held = self.held.lock().unwrap();
        let paused = self.paused.load(Ordering::Relaxed);
        if paused && !kept_while_paused(event.code) {
            return;
        }
        if event.down {
            held.insert(event.code);
        } else if !held.remove(event.code) {
            return; // pressed during a pause, or forgotten by one: the release would only name it
        }
        if !paused {
            let _ = self.tx.send(event); // Err = no listeners; fine.
        }
    }

    /// Pass one stick or trigger value on to the overlays (under the `held` lock, like `forward`). While paused it is
    /// only remembered, not sent: a reader sends a value only when it changes, so a stick held still across Resume
    /// would otherwise stay drawn at rest until it moved (the server sends a `snap` after the resume notice).
    fn forward_analog(&self, event: AnalogEvent) {
        let _held = self.held.lock().unwrap();
        crate::gamepad::analog::remember(&mut self.analog_last.lock().unwrap(), event);
        if self.paused.load(Ordering::Relaxed) {
            return;
        }
        let _ = self.analog_tx.send(event); // Err = no listeners; fine.
    }

    /// Was keyboard access already on when the app started? See `allowed_at_start`.
    pub fn was_allowed_at_start(&self) -> bool {
        self.allowed_at_start
    }

    /// Has an ordinary key (not a modifier) arrived since the app started? See `keys_seen`.
    pub fn has_seen_keys(&self) -> bool {
        self.keys_seen.load(Ordering::Relaxed)
    }

    /// Pause or resume (tray "Pause overlay" and the pause button). Pausing forgets every held key and mouse button,
    /// but keeps following the controller (`kept_while_paused`): the server sends it in a `snap` right after telling
    /// the overlays they resumed, so a trigger held across the pause comes back filled and lit.
    pub fn set_paused(&self, paused: bool) {
        let mut held = self.held.lock().unwrap();
        self.paused.store(paused, Ordering::Relaxed);
        if paused {
            held.retain(|code| kept_while_paused(code));
        }
    }

    /// An overlay page connected: keep the returned guard for as long as it stays connected.
    pub fn watch_guard(&self) -> WatchGuard<'_> {
        if self.watchers.fetch_add(1, Ordering::Relaxed) == 0 {
            self.set_watch(true);
        }
        WatchGuard { bus: self }
    }

    fn set_watch(&self, on: bool) {
        if let Some(source) = &self.capture.lock().unwrap().source {
            source.set_watch(on);
        }
    }

    pub fn method(&self) -> Method {
        self.capture.lock().unwrap().method
    }

    /// The last problem starting the selected capture method, if any (shown in the settings window).
    pub fn error(&self) -> Option<String> {
        self.capture.lock().unwrap().error.clone()
    }

    /// Starts a capture method, watched (the hook's health check) if an overlay is connected now. Both a new method and
    /// a restored old one start here, so neither can miss the watch.
    fn start_watched(&self, method: Method) -> Result<Source, String> {
        let source = Source::start(method, self.ev_tx.clone())?;
        source.set_watch(self.watchers.load(Ordering::Relaxed) > 0);
        Ok(source)
    }

    /// Turn the mouse capture on or off (mouse/mod.rs), independent of the keyboard method. On starts it with the same
    /// event stream as the keyboard, so the dispatcher, the held keys and Pause work unchanged; if it can't start the
    /// error is returned and nothing runs. Off stops it and lets go of any mouse button still shown as held.
    pub fn set_mouse(&self, on: bool) -> Result<(), String> {
        let mut mouse = self.mouse.lock().unwrap();
        if on {
            if mouse.is_none() {
                *mouse = Some(crate::mouse::start(self.ev_tx.clone())?);
            }
            return Ok(());
        }
        if let Some(handle) = mouse.take() {
            handle.stop();
        }
        self.release_held(crate::mouse::is_mouse_name);
        Ok(())
    }

    /// Start or stop the mouse and controller captures as the settings say (`inputs`, off by default; nothing runs while
    /// off): at start-up, and after a reset. One that can't start is named in the event log.
    pub fn follow_inputs(&self, settings: &serde_json::Value) {
        let wanted = |input: &str| settings["inputs"][input]["enabled"] == true;
        let changes = [
            ("mouse", wanted("mouse"), self.set_mouse(wanted("mouse"))),
            ("controller", wanted("gamepad"), self.set_gamepad(wanted("gamepad"))),
        ];
        for (name, on, result) in changes {
            match result {
                Ok(()) if on => crate::debug::log(format!("{name} input on")),
                Ok(()) => {}
                Err(problem) => crate::debug::log(format!("{name} input could not start: {problem}")),
            }
        }
    }

    fn gamepad_output(&self) -> crate::gamepad::Output {
        crate::gamepad::Output {
            keys: self.ev_tx.clone(),
            analog: self.analog_in.clone(),
        }
    }

    /// Turn the controller capture on or off (gamepad/mod.rs), the same way as `set_mouse`. Off lets go of any
    /// controller button still shown as held.
    pub fn set_gamepad(&self, on: bool) -> Result<(), String> {
        let mut gamepad = self.gamepad.lock().unwrap();
        if on {
            if gamepad.is_none() {
                *gamepad = Some(crate::gamepad::start(self.gamepad_output())?);
            }
            return Ok(());
        }
        if let Some(handle) = gamepad.take() {
            handle.stop();
        }
        self.release_held(crate::gamepad::is_controller_name);
        Ok(())
    }

    /// Is the mouse capture running?
    pub fn mouse_running(&self) -> bool {
        self.mouse.lock().unwrap().is_some()
    }

    /// Is the controller capture running?
    pub fn gamepad_running(&self) -> bool {
        self.gamepad.lock().unwrap().is_some()
    }

    /// Releases every held name of one input (a button down when its capture stopped would never get its release).
    fn release_held(&self, is_this_input: fn(&str) -> bool) {
        let held: Vec<&'static str> = self
            .held
            .lock()
            .unwrap()
            .iter()
            .copied()
            .filter(|code| is_this_input(code))
            .collect();
        for code in held {
            let _ = self.ev_tx.send(KeyEvent { down: false, code });
        }
    }

    /// Keys held when their capture stops would never get a release: release them. The mouse and the controller keep
    /// running, so their buttons stay held.
    fn release_keys(&self) {
        self.release_held(is_keyboard_name);
    }

    /// Switch capture method while running. If the new method can't start, the old one is restored and an error
    /// returned.
    pub fn set_method(&self, new: Method) -> Result<(), String> {
        let mut capture = self.capture.lock().unwrap();
        if capture.method == new && capture.source.is_some() {
            return Ok(());
        }
        let old_method = capture.method;
        if let Some(old_source) = capture.source.take() {
            old_source.stop();
        }
        self.release_keys();
        match self.start_watched(new) {
            Ok(source) => {
                capture.method = new;
                capture.source = Some(source);
                capture.error = None;
                Ok(())
            }
            Err(e) => {
                let msg = format!("{} couldn't start: {e}", new.label());
                capture.source = self.start_watched(old_method).ok(); // keep the overlay working
                capture.method = old_method;
                capture.error = if capture.source.is_none() {
                    Some(msg.clone())
                } else {
                    None
                };
                Err(msg)
            }
        }
    }
}

/// Start the dispatcher and the chosen capture method.
pub fn start(method: Method) -> Arc<Bus> {
    let (btx, _) = broadcast::channel(256);
    let (ev_tx, rx) = channel::<KeyEvent>();
    let (analog_in, analog_rx) = channel::<AnalogEvent>();
    let (source, error) = match Source::start(method, ev_tx.clone()) {
        Ok(s) => (Some(s), None),
        Err(e) => (None, Some(format!("{} couldn't start: {e}", method.label()))),
    };
    let bus = Arc::new(Bus {
        tx: btx,
        held: Mutex::new(HashSet::new()),
        paused: AtomicBool::new(false),
        keys_seen: AtomicBool::new(false),
        allowed_at_start: access().allowed,
        ev_tx,
        capture: Mutex::new(Capture { method, source, error }),
        watchers: AtomicUsize::new(0),
        mouse: Mutex::new(None),
        gamepad: Mutex::new(None),
        analog_tx: broadcast::channel(256).0,
        analog_last: Mutex::new(Vec::new()),
        analog_in,
    });

    let dispatch_bus = bus.clone();
    std::thread::Builder::new()
        .name("key-dispatch".into())
        .spawn(move || {
            while let Ok(event) = rx.recv() {
                dispatch_bus.forward(event);
            }
        })
        .unwrap();
    let analog_bus = bus.clone();
    std::thread::Builder::new()
        .name("analog-dispatch".into())
        .spawn(move || crate::gamepad::analog::dispatch(analog_rx, |event| analog_bus.forward_analog(event)))
        .unwrap();
    bus
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A Bus with no capture running (also used by the tests in server.rs).
    pub(crate) fn test_bus() -> Bus {
        test_bus_with_stream().0
    }

    /// A test Bus and the receiving end of the stream its capture methods send into.
    fn test_bus_with_stream() -> (Bus, std::sync::mpsc::Receiver<KeyEvent>) {
        let (ev_tx, stream) = channel::<KeyEvent>();
        let bus = Bus {
            tx: broadcast::channel(256).0,
            held: Mutex::new(HashSet::new()),
            paused: AtomicBool::new(false),
            keys_seen: AtomicBool::new(false),
            allowed_at_start: true,
            ev_tx,
            capture: Mutex::new(Capture {
                method: Method::Hook,
                source: None,
                error: None,
            }),
            watchers: AtomicUsize::new(0),
            mouse: Mutex::new(None),
            gamepad: Mutex::new(None),
            analog_tx: broadcast::channel(256).0,
            analog_last: Mutex::new(Vec::new()),
            analog_in: channel().0,
        };
        (bus, stream)
    }

    #[test]
    fn the_hook_counts_as_dropped_only_when_the_pc_is_in_use_and_the_hook_long_silent() {
        let minute = SILENT_LIMIT_MS;
        assert!(
            hook_looks_dropped(500_000, 499_000, 499_000 - minute - 1),
            "in use, silent over a minute"
        );
        assert!(
            !hook_looks_dropped(500_000, 499_000, 499_000 - minute + 1),
            "a key less than a minute before"
        );
        assert!(
            !hook_looks_dropped(500_000, 400_000, 100),
            "the PC itself is idle: nothing to compare"
        );
        assert!(
            !hook_looks_dropped(500_000, 499_000, 499_500),
            "a key after the last input"
        );
        // the tick counter wraps after 49 days
        assert!(hook_looks_dropped(5_000, 4_000, u32::MAX - minute), "across the wrap");
    }

    #[test]
    fn the_watch_follows_the_connected_pages() {
        let bus = test_bus();
        let first = bus.watch_guard();
        let second = bus.watch_guard();
        assert_eq!(bus.watchers.load(Ordering::Relaxed), 2);
        drop(first);
        drop(second);
        assert_eq!(
            bus.watchers.load(Ordering::Relaxed),
            0,
            "the last page leaving turns it off"
        );
    }

    #[test]
    fn a_modifier_alone_does_not_prove_capture_works() {
        let bus = test_bus();
        for code in ["ShiftLeft", "ControlRight", "AltLeft", "MetaLeft", "CapsLock"] {
            bus.forward(KeyEvent { down: true, code });
        }
        assert!(
            !bus.has_seen_keys(),
            "macOS reports modifiers even to an app that was refused Input Monitoring"
        );
        bus.forward(KeyEvent {
            down: true,
            code: "KeyA",
        });
        assert!(bus.has_seen_keys());
    }

    #[test]
    fn the_bus_remembers_that_a_key_arrived() {
        let bus = test_bus();
        assert!(!bus.has_seen_keys());
        bus.forward(KeyEvent {
            down: true,
            code: "KeyW",
        });
        assert!(bus.has_seen_keys());
    }

    #[test]
    fn nothing_gets_through_while_paused() {
        let bus = test_bus();
        let mut overlay = bus.tx.subscribe();
        bus.set_paused(true);
        bus.forward(KeyEvent {
            down: true,
            code: "KeyW",
        });
        assert!(overlay.try_recv().is_err());
        assert!(bus.held.lock().unwrap().is_empty());
    }

    #[test]
    fn letting_go_after_a_pause_does_not_name_a_key_pressed_during_it() {
        let bus = test_bus();
        let mut overlay = bus.tx.subscribe();
        let key = |down| KeyEvent { down, code: "KeyW" };
        bus.set_paused(true);
        bus.forward(key(true));
        bus.set_paused(false);
        bus.forward(key(false));
        assert!(overlay.try_recv().is_err(), "the release would name the key");
        bus.forward(key(true));
        bus.forward(key(false));
        assert!(overlay.try_recv().unwrap().down);
        assert!(
            !overlay.try_recv().unwrap().down,
            "a key pressed after the pause is let go"
        );
    }

    #[test]
    fn controller_buttons_held_across_a_pause_are_held_after_it() {
        let bus = test_bus();
        let mut overlay = bus.tx.subscribe();
        for code in ["PadRT", "PadA", "KeyW"] {
            bus.forward(KeyEvent { down: true, code });
        }
        while overlay.try_recv().is_ok() {}
        bus.set_paused(true);
        bus.forward(KeyEvent {
            down: false,
            code: "PadA",
        });
        bus.forward(KeyEvent {
            down: true,
            code: "PadB",
        });
        assert!(overlay.try_recv().is_err(), "nothing passes while paused");
        bus.set_paused(false);
        let mut held: Vec<&str> = bus.held.lock().unwrap().iter().copied().collect();
        held.sort_unstable();
        assert_eq!(
            held,
            ["PadB", "PadRT"],
            "the snap after Resume lights them; the key is forgotten"
        );
    }

    #[test]
    fn nothing_from_the_mouse_gets_through_while_paused() {
        let bus = test_bus();
        let mut overlay = bus.tx.subscribe();
        bus.set_paused(true);
        for code in ["MouseLeft", "WheelUp"] {
            bus.forward(KeyEvent { down: true, code });
        }
        assert!(overlay.try_recv().is_err());
        assert!(bus.held.lock().unwrap().is_empty());
    }

    #[test]
    fn the_mouse_does_not_count_as_proof_that_the_keyboard_works() {
        let bus = test_bus();
        bus.forward(KeyEvent {
            down: true,
            code: "MouseLeft",
        });
        bus.forward(KeyEvent {
            down: true,
            code: "WheelDown",
        });
        assert!(!bus.has_seen_keys());
        bus.forward(KeyEvent {
            down: true,
            code: "KeyW",
        });
        assert!(bus.has_seen_keys());
    }

    #[test]
    fn turning_the_mouse_off_lets_go_of_the_buttons_still_held_and_leaves_the_keys_alone() {
        let (bus, stream) = test_bus_with_stream();
        for code in ["MouseLeft", "MouseBack", "KeyW"] {
            bus.forward(KeyEvent { down: true, code });
        }
        assert!(bus.set_mouse(false).is_ok());
        let mut released: Vec<&str> = stream
            .try_iter()
            .filter(|event| !event.down)
            .map(|event| event.code)
            .collect();
        released.sort_unstable();
        assert_eq!(released, ["MouseBack", "MouseLeft"]);
    }

    #[test]
    fn switching_the_keyboard_method_lets_go_of_the_keys_and_leaves_the_other_buttons_alone() {
        let (bus, stream) = test_bus_with_stream();
        for code in ["MouseLeft", "PadA", "KeyW"] {
            bus.forward(KeyEvent { down: true, code });
        }
        bus.release_keys(); // the step set_method takes: calling that would start a real capture
        let released: Vec<&str> = stream.try_iter().map(|event| event.code).collect();
        assert_eq!(released, ["KeyW"]);
    }

    #[test]
    fn after_a_reset_the_mouse_and_controller_are_off_and_let_go_of_their_buttons() {
        let (bus, stream) = test_bus_with_stream();
        #[cfg(windows)] // the systems' captures need a desktop; this one only registers a hidden window
        bus.set_mouse(true).unwrap();
        for code in ["MouseLeft", "PadA", "KeyW"] {
            bus.forward(KeyEvent { down: true, code });
        }
        bus.follow_inputs(&crate::settings::defaults());
        assert!(!bus.mouse_running());
        assert!(!bus.gamepad_running());
        let released = stream.try_iter().filter(|event| !event.down).map(|event| event.code);
        let mut released: Vec<&str> = released.collect();
        released.sort_unstable();
        assert_eq!(released, ["MouseLeft", "PadA"]);
    }

    #[test]
    fn stick_values_reach_the_overlays_and_pausing_holds_them_back() {
        use crate::gamepad::analog::{not_at_rest, AnalogState, Control, Reading};
        let bus = test_bus();
        let mut overlay = bus.analog_tx.subscribe();
        let mut state = AnalogState::default();
        let pushed = state.apply(Reading::Stick(Control::LeftStick, 1.0, 0.0)).unwrap();
        bus.forward_analog(pushed);
        assert_eq!(overlay.try_recv().unwrap(), pushed);
        assert_eq!(
            bus.analog_last.lock().unwrap().len(),
            1,
            "kept for an overlay that connects later"
        );
        bus.set_paused(true);
        let moved = state.apply(Reading::Stick(Control::LeftStick, 0.0, -1.0)).unwrap();
        bus.forward_analog(moved);
        assert!(overlay.try_recv().is_err(), "nothing passes while paused");
        bus.set_paused(false);
        assert_eq!(
            not_at_rest(&bus.analog_last.lock().unwrap()),
            [moved.to_json()],
            "the snapshot after Resume shows where the stick is now, though it hasn't moved since"
        );
    }

    #[test]
    fn a_control_let_go_while_paused_is_at_rest_after_resume() {
        use crate::gamepad::analog::{not_at_rest, AnalogState, Control, Reading};
        let bus = test_bus();
        let mut state = AnalogState::default();
        bus.forward_analog(state.apply(Reading::Trigger(Control::RightTrigger, 1.0)).unwrap());
        bus.set_paused(true);
        bus.forward_analog(state.apply(Reading::Trigger(Control::RightTrigger, 0.0)).unwrap());
        bus.set_paused(false);
        assert!(not_at_rest(&bus.analog_last.lock().unwrap()).is_empty());
    }

    #[test]
    fn turning_the_controller_off_lets_go_of_its_buttons_and_leaves_the_rest_alone() {
        let (bus, stream) = test_bus_with_stream();
        for code in ["PadA", "PadLT", "MouseLeft", "KeyW"] {
            bus.forward(KeyEvent { down: true, code });
        }
        assert!(bus.set_gamepad(false).is_ok());
        let mut released: Vec<&str> = stream
            .try_iter()
            .filter(|event| !event.down)
            .map(|event| event.code)
            .collect();
        released.sort_unstable();
        assert_eq!(released, ["PadA", "PadLT"]);
    }

    #[test]
    fn the_controller_is_off_until_it_is_turned_on() {
        let bus = test_bus();
        assert!(!bus.gamepad_running());
        assert!(bus.set_gamepad(false).is_ok()); // already off: nothing happens
        assert!(!bus.gamepad_running());
    }

    #[test]
    fn a_controller_does_not_count_as_proof_that_the_keyboard_works() {
        let bus = test_bus();
        bus.forward(KeyEvent {
            down: true,
            code: "PadA",
        });
        assert!(!bus.has_seen_keys());
    }

    #[test]
    fn the_mouse_is_off_until_it_is_turned_on() {
        let bus = test_bus();
        assert!(!bus.mouse_running());
        assert!(bus.set_mouse(false).is_ok()); // already off: nothing happens
        assert!(!bus.mouse_running());
    }

    /// The outside review's race: a key event in flight while Pause is pressed used to be able to land in `held` after
    /// pausing cleared it, so the overlay showed a stuck key after resuming. Pause while another thread forwards keys,
    /// many times over; after the forwarding thread stops, nothing may be held.
    #[test]
    fn pausing_while_keys_arrive_never_leaves_a_stuck_key() {
        const ROUNDS: usize = 2000;
        let bus = Arc::new(test_bus());
        for _ in 0..ROUNDS {
            bus.set_paused(false);
            let typing = {
                let bus = bus.clone();
                std::thread::spawn(move || {
                    for _ in 0..50 {
                        bus.forward(KeyEvent {
                            down: true,
                            code: "KeyA",
                        });
                    }
                })
            };
            bus.set_paused(true);
            typing.join().unwrap();
            assert!(bus.held.lock().unwrap().is_empty(), "a key stayed held after pausing");
        }
    }
}
