//! macOS: controller buttons, sticks and triggers through Apple's GameController framework (docs/proposals/controllers.md,
//! chosen 2026-12-20). Started and stopped by the Bus (`keyboard::Bus::set_gamepad`) while `inputs.gamepad.enabled` is on.
//!
//! Why GameController: it calls the app when a controller changes, so nothing polls, and it names the buttons by place
//! for Xbox, PlayStation and other controllers alike. What the buttons and values mean is plain logic in gc_bits.rs;
//! this file only talks to GameController.
//!
//! **The HID fallback.** GameController lists only the controllers Apple supports, so `start` also starts
//! macos_hid.rs for the others, and `Handle::stop` stops both. Both feed the same `Reader`, so one controller is shown
//! in all (`gc_bits::Controllers`). If the fallback can't start, GameController reads on alone.
//!
//! **How it runs.** GameController needs no thread of ours. Each controller's `handlerQueue` is set to a serial dispatch
//! queue of ours (`QUEUE_LABEL`), which macOS runs on a thread of its pool only while there is work, so at idle nothing
//! runs there.
//! GameController calls our value-changed handler on it; the handler reads the whole extended gamepad (buttons, D-pad,
//! sticks, triggers) and hands it to `gc_bits::Controllers`, kept in `Reader`. Handlers are added and removed where
//! Apple's own examples do it: by `start` and `stop` (on the main thread, where Tauri runs the switch's command) and by
//! the connect and disconnect notices (posted on the main thread). That bookkeeping (`Attachments`) has a lock of its
//! own, so a handler never waits for a lock held across a GameController call.
//!
//! **Stop** removes the two notice observers, removes every handler, gives each controller back the main queue and Home's
//! own setting, turns background monitoring back off if it was ours, and lets go of every button and stick; a value
//! already on its way then does nothing. Nothing of ours stays registered, and the queue goes away with its last block.
//!
//! **A game in front.** Since macOS 11.3 GameController gives an app nothing while another app is in front, unless the
//! app sets `GCController.shouldMonitorBackgroundEvents`. It is set when the first controller is attached, not before:
//! SDL found that setting it before any controller had connected crashed (macOS 12.3). On 11.0 to 11.2 the setting
//! doesn't exist and background events are on already, so it is skipped there. (macOS 15.4 ignored it by mistake; 15.5
//! fixed that.)
//!
//! **Home.** macOS uses the Home button itself (Launchpad or the Games app) and then doesn't pass it on. While the reader
//! runs, Home is set to "always receive": macOS still does its own thing, and the app sees the press too.
//!
//! **Privacy:** only buttons, sticks and triggers, in memory, down the app's own channels. Never a controller's name,
//! battery, motion, light or haptics (those parts of the crate aren't even built, Cargo.toml), and nothing is sent to a
//! controller (tools/check-privacy.mjs). No permission is asked for: Apple documents none for controllers.

use super::gc_bits::{Controllers, GamepadReading, GcButton, Source, BUTTONS};
use super::{macos_hid, Output};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{sel, ClassType};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol, NSString};
use objc2_game_controller::{
    GCController, GCControllerButtonInput, GCControllerDidConnectNotification, GCControllerDidDisconnectNotification,
    GCControllerDirectionPad, GCControllerElement, GCDevice, GCExtendedGamepad, GCSystemGestureState,
};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

/// The name of the reader's dispatch queue (shown in crash reports and Instruments).
const QUEUE_LABEL: &str = "com.keyoverlay.gamepad";

/// What the handlers of both readers use: the controllers and what is shown of them. It holds no GameController or HID
/// object.
pub(super) struct Reader {
    output: Output,
    controllers: Controllers,
    stopped: bool,
}

pub(super) type SharedReader = Arc<Mutex<Reader>>;

impl Reader {
    /// A new controller's number, or None once stopped.
    pub(super) fn connect(&mut self, source: Source) -> Option<usize> {
        if self.stopped {
            return None;
        }
        Some(self.controllers.connect(source, &self.output))
    }

    /// A new reading of a controller, from its handler.
    pub(super) fn changed(&mut self, number: usize, reading: &GamepadReading) {
        if self.stopped {
            return;
        }
        self.controllers.reading(number, reading, &self.output);
    }

    pub(super) fn disconnect(&mut self, number: usize) {
        self.controllers.disconnect(number, &self.output);
    }

    fn stop(&mut self) {
        self.stopped = true;
        self.controllers.stop(&self.output);
    }
}

/// One controller with our handler.
struct Attached {
    controller: Retained<GCController>,
    /// Its number in `Controllers`.
    number: usize,
    /// Home's system-gesture setting before the reader changed it, to put back; None without a Home button.
    home_before: Option<GCSystemGestureState>,
}

/// The controllers with our handler, and what the reader changed in GameController, so stop can put it back.
#[derive(Default)]
struct Attachments {
    list: Vec<Attached>,
    /// Background monitoring was off and the reader turned it on.
    turned_on_background: bool,
    stopped: bool,
}

// SAFETY: the GameController objects in it are used only while its lock is held, one thread at a time, and
// GameController's objects may be used from any thread (it hands them to handlers on any queue the app names).
// Retaining and releasing an Objective-C object is thread safe.
unsafe impl Send for Attachments {}

type SharedAttachments = Arc<Mutex<Attachments>>;

/// What a notice, a start or a stop needs: the queue for the handlers and the two locked parts.
#[derive(Clone)]
struct Parts {
    queue: DispatchRetained<DispatchQueue>,
    reader: SharedReader,
    attachments: SharedAttachments,
}

pub struct Handle {
    parts: Parts,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    /// The HID fallback, when it started.
    hid: Option<macos_hid::Handle>,
}

// SAFETY: the observer tokens are only handed back to NSNotificationCenter, which may be called from any thread (objc2
// marks it Send and Sync); the other parts are Send already.
unsafe impl Send for Handle {}

impl Handle {
    /// Stops at once: no notice or value reaches the reader any more, and everything it set is put back.
    pub fn stop(self) {
        let center = NSNotificationCenter::defaultCenter();
        for observer in &self.observers {
            let observer: &AnyObject = observer.as_ref();
            // SAFETY: the token is the one addObserverForName returned.
            unsafe { center.removeObserver(observer) };
        }
        if let Ok(mut attachments) = self.parts.attachments.lock() {
            attachments.stop();
        }
        if let Some(hid) = self.hid {
            hid.stop();
        }
        if let Ok(mut reader) = self.parts.reader.lock() {
            reader.stop();
        }
    }
}

/// Starts reading controllers: button presses and releases, and stick and trigger values, go to `output`.
pub fn start(output: Output) -> Result<Handle, String> {
    let reader = Reader {
        output,
        controllers: Controllers::default(),
        stopped: false,
    };
    let parts = Parts {
        queue: DispatchQueue::new(QUEUE_LABEL, None),
        reader: Arc::new(Mutex::new(reader)),
        attachments: SharedAttachments::default(),
    };
    // SAFETY: the notice names are constants of the GameController framework.
    let (connected, disconnected) = unsafe {
        (
            GCControllerDidConnectNotification,
            GCControllerDidDisconnectNotification,
        )
    };
    let observers = vec![
        observe(connected, Notice::Connected, &parts),
        observe(disconnected, Notice::Disconnected, &parts),
    ];
    // SAFETY: a plain class method; it lists the controllers connected now.
    let already_connected = unsafe { GCController::controllers() };
    if let Ok(mut attachments) = parts.attachments.lock() {
        for controller in already_connected {
            attachments.attach(controller, &parts);
        }
    }
    crate::debug::log("controller input: reading with GameController");
    let hid = macos_hid::start_quietly(&parts.reader);
    Ok(Handle { parts, observers, hid })
}

/// A notice from GameController.
#[derive(Clone, Copy)]
enum Notice {
    Connected,
    Disconnected,
}

/// Listens for one notice. The block runs where GameController posts it (the main thread).
fn observe(name: &NSString, notice: Notice, parts: &Parts) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let parts = parts.clone();
    let block = RcBlock::new(move |posted: NonNull<NSNotification>| {
        // SAFETY: NSNotificationCenter passes a valid notice for the length of the call.
        let Some(object) = (unsafe { posted.as_ref() }).object() else {
            return;
        };
        let Ok(controller) = object.downcast::<GCController>() else {
            return;
        };
        let Ok(mut attachments) = parts.attachments.lock() else {
            return;
        };
        match notice {
            Notice::Connected => attachments.attach(controller, &parts),
            Notice::Disconnected => attachments.detach_gone(&controller, &parts.reader),
        }
    });
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: no object filter and no operation queue; the block holds only values that may be sent between threads.
    unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) }
}

impl Attachments {
    /// Puts our handler on a controller that has the extended gamepad profile (others, such as a remote, are skipped)
    /// and reads it once, so a button already held shows.
    fn attach(&mut self, controller: Retained<GCController>, parts: &Parts) {
        if self.stopped || self.list.iter().any(|each| is_same(&each.controller, &controller)) {
            return;
        }
        // SAFETY: a plain getter.
        let Some(gamepad) = (unsafe { controller.extendedGamepad() }) else {
            return;
        };
        let connected = parts
            .reader
            .lock()
            .ok()
            .and_then(|mut reader| reader.connect(Source::GameController));
        let Some(number) = connected else {
            return;
        };
        self.monitor_in_background();
        let handler = value_handler(parts.reader.clone(), number);
        // SAFETY: GameController retains the queue; the handler is copied by the setter and holds only the reader.
        unsafe {
            controller.setHandlerQueue(&parts.queue);
            gamepad.setValueChangedHandler(RcBlock::as_ptr(&handler));
        }
        let home_before = let_home_through(&gamepad);
        self.list.push(Attached {
            controller,
            number,
            home_before,
        });
        crate::debug::log("controller input: a controller connected");
        let first_reading = read(&gamepad);
        if let Ok(mut reader) = parts.reader.lock() {
            reader.changed(number, &first_reading);
        }
    }

    /// A controller went away: forget it and let go of what it held.
    fn detach_gone(&mut self, controller: &GCController, reader: &SharedReader) {
        let Some(index) = self.list.iter().position(|each| is_same(&each.controller, controller)) else {
            return;
        };
        let gone = self.list.remove(index);
        detach(&gone);
        crate::debug::log("controller input: a controller disconnected");
        if let Ok(mut reader) = reader.lock() {
            reader.disconnect(gone.number);
        }
    }

    fn stop(&mut self) {
        self.stopped = true;
        for attached in self.list.drain(..) {
            detach(&attached);
        }
        if self.turned_on_background {
            // SAFETY: a class setter that `background_setting_exists` found on this macOS.
            unsafe { GCController::setShouldMonitorBackgroundEvents(false) };
            self.turned_on_background = false;
        }
    }

    /// Turns on input while another app is in front (see the header), once, where macOS has the setting.
    fn monitor_in_background(&mut self) {
        if self.turned_on_background || !background_setting_exists() {
            return;
        }
        // SAFETY: class getter and setter that `background_setting_exists` found on this macOS.
        unsafe {
            if GCController::shouldMonitorBackgroundEvents() {
                return; // already on (an older macOS's default)
            }
            GCController::setShouldMonitorBackgroundEvents(true);
        }
        self.turned_on_background = true;
    }
}

/// `shouldMonitorBackgroundEvents` came with macOS 11.3; calling it on 11.0 to 11.2 would stop the app.
fn background_setting_exists() -> bool {
    let class_methods = GCController::class().metaclass();
    class_methods.responds_to(sel!(setShouldMonitorBackgroundEvents:))
}

/// Whether two references are the same controller object.
fn is_same(one: &GCController, other: &GCController) -> bool {
    std::ptr::eq(one, other)
}

/// The handler GameController calls on the reader's queue for every change of a controller's extended gamepad. It reads
/// before it takes the lock, so the lock is never held across a GameController call.
fn value_handler(
    reader: SharedReader,
    number: usize,
) -> RcBlock<dyn Fn(NonNull<GCExtendedGamepad>, NonNull<GCControllerElement>)> {
    RcBlock::new(
        move |gamepad: NonNull<GCExtendedGamepad>, _changed: NonNull<GCControllerElement>| {
            // SAFETY: GameController passes the gamepad that changed, valid for the length of the call.
            let reading = read(unsafe { gamepad.as_ref() });
            if let Ok(mut reader) = reader.lock() {
                reader.changed(number, &reading);
            }
        },
    )
}

/// Takes our handler off a controller and puts back what the reader changed on it.
fn detach(attached: &Attached) {
    // SAFETY: plain getters and setters; a null handler removes ours, and the main queue is GameController's default.
    unsafe {
        if let Some(gamepad) = attached.controller.extendedGamepad() {
            gamepad.setValueChangedHandler(std::ptr::null_mut());
            if let (Some(home), Some(before)) = (gamepad.buttonHome(), attached.home_before) {
                home.setPreferredSystemGestureState(before);
            }
        }
        attached.controller.setHandlerQueue(DispatchQueue::main());
    }
}

/// Asks macOS to pass Home on to the app as well (see the header). Returns the setting before, or None without Home.
fn let_home_through(gamepad: &GCExtendedGamepad) -> Option<GCSystemGestureState> {
    // SAFETY: plain getters and a setter of a local preference; nothing is sent to the controller.
    unsafe {
        let home = gamepad.buttonHome()?;
        let before = home.preferredSystemGestureState();
        home.setPreferredSystemGestureState(GCSystemGestureState::AlwaysReceive);
        Some(before)
    }
}

/// Reads every button, the D-pad and both sticks of a gamepad.
fn read(gamepad: &GCExtendedGamepad) -> GamepadReading {
    let mut reading = GamepadReading::default();
    for (index, (button, _)) in BUTTONS.iter().enumerate() {
        let input = button_input(gamepad, *button);
        // SAFETY: a plain getter.
        reading.buttons[index] = input.map_or(0.0, |input| unsafe { input.value() });
    }
    // SAFETY: plain getters.
    let (left, right) = unsafe { (gamepad.leftThumbstick(), gamepad.rightThumbstick()) };
    reading.left_stick = stick(&left);
    reading.right_stick = stick(&right);
    reading
}

/// A stick's x and y, from -1 to 1 with up positive.
fn stick(pad: &GCControllerDirectionPad) -> (f32, f32) {
    // SAFETY: plain getters.
    unsafe { (pad.xAxis().value(), pad.yAxis().value()) }
}

/// The element of one button, or None for a button this controller doesn't have.
fn button_input(gamepad: &GCExtendedGamepad, button: GcButton) -> Option<Retained<GCControllerButtonInput>> {
    // SAFETY: plain getters of the extended gamepad profile, all there since macOS 11, the app's oldest.
    unsafe {
        match button {
            GcButton::A => Some(gamepad.buttonA()),
            GcButton::B => Some(gamepad.buttonB()),
            GcButton::X => Some(gamepad.buttonX()),
            GcButton::Y => Some(gamepad.buttonY()),
            GcButton::LeftShoulder => Some(gamepad.leftShoulder()),
            GcButton::RightShoulder => Some(gamepad.rightShoulder()),
            GcButton::LeftTrigger => Some(gamepad.leftTrigger()),
            GcButton::RightTrigger => Some(gamepad.rightTrigger()),
            GcButton::Options => gamepad.buttonOptions(),
            GcButton::Menu => Some(gamepad.buttonMenu()),
            GcButton::Home => gamepad.buttonHome(),
            GcButton::LeftThumbstickButton => gamepad.leftThumbstickButton(),
            GcButton::RightThumbstickButton => gamepad.rightThumbstickButton(),
            GcButton::DpadUp => Some(gamepad.dpad().up()),
            GcButton::DpadDown => Some(gamepad.dpad().down()),
            GcButton::DpadLeft => Some(gamepad.dpad().left()),
            GcButton::DpadRight => Some(gamepad.dpad().right()),
        }
    }
}
