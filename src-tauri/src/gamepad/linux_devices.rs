//! Linux: game controller buttons by reading the controllers in /dev/input (docs/proposals/controllers.md), on X11 and
//! Wayland alike.
//!
//! The method of the keyboards and mice on Wayland (`mouse/linux_devices.rs`) applied to controllers: the devices with
//! a bottom face button (`BTN_SOUTH`) and a stick (`ABS_X`) are opened **read-only and never grabbed**, so games still
//! get every press, and nothing is ever sent to a controller (no rumble, no lights). One thread waits on all of them, a
//! wake pipe and a plug-in watch with poll() (`linux_poll.rs`), so at idle it sleeps in the kernel. The files belong to
//! the `input` group, as for the keyboards on Wayland.
//!
//! **The sticks never wake the app.** A controller reports its sticks hundreds of times a second while they move. The
//! kernel's event mask (`EVIOCSMASK`) is set so that this reader gets the buttons, the D-pad and the triggers only; if a
//! kernel refuses it, the stick events are read and dropped unread, and the Debug event log says so.
//!
//! **Plugged in later.** Controllers are often switched on after the app, so the reader also watches /dev/input and
//! opens a controller when it appears. Only the first controller opened is shown, as on Windows; when it goes away, the
//! next one is. What the events mean (buttons, the D-pad as a hat, triggers as axes) is in `evdev_bits.rs`.

use super::evdev_bits::{
    bitmap_has, button_change, face_layout, hat_changes, trigger_axes, FaceLayout, Trigger, ABS_HAT0X, ABS_HAT0Y,
    ABS_X, BTN_SOUTH, BTN_TL2, BTN_TR2,
};
use super::held::HeldButtons;
use super::names::PadButton;
use crate::keyboard::KeyEvent;
use crate::linux_poll::{
    clear_device_notices, event_files, every_key_mask, is_denied, mask_with, open_read_only, set_event_mask,
    wait_for_events, watch_device_folder, EV_ABS, EV_KEY, SYN_DROPPED,
};
use evdev::raw_stream::RawDevice;
use evdev::{AbsoluteAxisCode, EventType, KeyCode};
use std::fs::File;
use std::io::{PipeReader, PipeWriter};
use std::os::fd::{AsRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

/// Shown in General when no controller could be opened for lack of permission. The notice about the input group is
/// shown only on Wayland, and a controller needs it on X11 too, so the fix is spelled out here.
pub const NO_PERMISSION: &str = "No permission to read controllers. Add yourself to the input group (sudo usermod -aG \
input $USER), then log out and back in. Every program you run can then read the keyboards too (see PRIVACY.md).";
const NO_WATCH: &str = "No controller found, and the app can't watch for one being plugged in.";

/// Where the kernel shows each input device's capabilities, readable by everyone (`<this>/event5/device/capabilities/`).
const SYS_INPUT_FOLDER: &str = "/sys/class/input";

/// The absolute axes go up to ABS_MAX (0x3f): the mask has one bit for each.
const ABS_BITS: usize = 0x40;

/// One open controller.
struct Pad {
    device: RawDevice,
    /// Its file, so a rescan after a plug-in does not open it twice.
    path: PathBuf,
    /// A number of its own for `HeldButtons`, never reused while the capture runs.
    slot: usize,
    meaning: PadMeaning,
}

/// What this controller's events mean: the parts that differ between drivers.
#[derive(Debug)]
struct PadMeaning {
    layout: FaceLayout,
    triggers: Vec<Trigger>,
}

impl PadMeaning {
    /// The buttons that changed with one event (most events change none).
    fn changes(&mut self, event_type: EventType, code: u16, value: i32) -> Vec<(PadButton, bool)> {
        match event_type {
            EventType::KEY => self.key_change(code, value).into_iter().collect(),
            EventType::ABSOLUTE if code == ABS_HAT0X || code == ABS_HAT0Y => hat_changes(code, value),
            EventType::ABSOLUTE => self.trigger_change(code, value).into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// Controllers with analog triggers also click BTN_TL2/BTN_TR2 at a point of their own; only the axis is used, so a
    /// trigger is pressed and let go at one place.
    fn key_change(&self, code: u16, value: i32) -> Option<(PadButton, bool)> {
        if !self.triggers.is_empty() && (code == BTN_TL2 || code == BTN_TR2) {
            return None;
        }
        button_change(code, value, self.layout)
    }

    fn trigger_change(&mut self, axis: u16, value: i32) -> Option<(PadButton, bool)> {
        let trigger = self.triggers.iter_mut().find(|trigger| trigger.axis == axis)?;
        let down = trigger.update(value)?;
        Some((trigger.button, down))
    }

    /// The axes this reader asks the kernel for: the D-pad and the triggers, never the sticks.
    fn wanted_axes(&self) -> Vec<u16> {
        let mut axes = vec![ABS_HAT0X, ABS_HAT0Y];
        axes.extend(self.triggers.iter().map(|trigger| trigger.axis));
        axes
    }
}

// ---- finding the controllers
/// A controller has a bottom face button and a stick. A PlayStation controller's touchpad and motion sensor are devices
/// of their own without the button, so they are skipped.
fn is_controller(device: &RawDevice) -> bool {
    let has_button = device
        .supported_keys()
        .is_some_and(|keys| keys.contains(KeyCode(BTN_SOUTH)));
    has_button && has_axis(device, ABS_X)
}

/// The same question for a device file that can't be opened, asked of /sys instead.
fn is_controller_file(path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let capabilities = Path::new(SYS_INPUT_FOLDER).join(name).join("device/capabilities");
    let read = |kind: &str| std::fs::read_to_string(capabilities.join(kind)).unwrap_or_default();
    bitmap_has(&read("key"), BTN_SOUTH) && bitmap_has(&read("abs"), ABS_X)
}

fn has_axis(device: &RawDevice, axis: u16) -> bool {
    device
        .supported_absolute_axes()
        .is_some_and(|axes| axes.contains(AbsoluteAxisCode(axis)))
}

/// The face-button layout and the triggers with the ranges the driver gives them.
fn meaning_of(device: &RawDevice) -> PadMeaning {
    let layout = face_layout(device.input_id().vendor());
    let axes = trigger_axes(|axis| has_axis(device, axis));
    let mut triggers = Vec::new();
    if let Ok(ranges) = device.get_absinfo() {
        for (code, info) in ranges {
            if let Some((axis, button)) = axes.iter().find(|(axis, _)| *axis == code.0) {
                triggers.push(Trigger::new(*axis, *button, info.minimum(), info.maximum()));
            }
        }
    }
    PadMeaning { layout, triggers }
}

/// Tells the kernel this reader wants the buttons, the D-pad and the triggers, not the sticks.
fn mask_out_sticks(pad: &Pad) -> std::io::Result<()> {
    let fd = pad.device.as_raw_fd();
    set_event_mask(fd, EV_KEY, &every_key_mask())?;
    set_event_mask(fd, EV_ABS, &mask_with(ABS_BITS, &pad.meaning.wanted_axes()))
}

/// The open controllers and the number the next one gets.
#[derive(Default)]
struct Pads {
    list: Vec<Pad>,
    next_slot: usize,
}

impl Pads {
    /// Opens the controllers in /dev/input not open yet. True when a controller could not be opened for lack of
    /// permission. Other devices don't count: most desktops let the person at the computer read controllers but not
    /// keyboards (systemd's `uaccess`), and then the input group is not needed.
    fn open_new(&mut self) -> bool {
        let mut denied = false;
        let mut paths = event_files();
        paths.sort(); // the same order on every start, so the same controller is shown
        for path in paths {
            if self.list.iter().any(|pad| pad.path == path) {
                continue;
            }
            match open_read_only(&path).and_then(|file| RawDevice::from_fd(file.into())) {
                Ok(device) if is_controller(&device) => self.add(device, path),
                Ok(_) => {}
                Err(error) if is_denied(&error) && is_controller_file(&path) => denied = true,
                Err(_) => {}
            }
        }
        denied
    }

    fn add(&mut self, device: RawDevice, path: PathBuf) {
        let meaning = meaning_of(&device);
        let pad = Pad {
            device,
            path,
            slot: self.next_slot,
            meaning,
        };
        self.next_slot += 1;
        // A refusal is not fatal: the stick events are then read and dropped.
        if let Err(error) = mask_out_sticks(&pad) {
            crate::debug::log(format!(
                "controller: this kernel refused the event mask ({error}), stick events are read and dropped unread"
            ));
        }
        self.list.push(pad);
    }
}

pub struct Handle {
    /// Dropping it closes the pipe, which wakes the capture thread.
    wake: PipeWriter,
    join: JoinHandle<()>,
}

impl Handle {
    pub fn stop(self) {
        drop(self.wake);
        let _ = self.join.join();
    }
}

pub fn start(tx: Sender<KeyEvent>) -> Result<Handle, String> {
    let mut pads = Pads::default();
    let denied = pads.open_new();
    let watch = watch_device_folder().ok();
    if let Some(problem) = cannot_start(pads.list.is_empty(), denied, watch.is_some()) {
        return Err(problem.to_string());
    }
    let (wake_reader, wake) = std::io::pipe().map_err(|e| e.to_string())?;
    let join = std::thread::Builder::new()
        .name("gamepad-devices".into())
        .spawn(move || capture(pads, watch, &wake_reader, &tx))
        .map_err(|e| e.to_string())?;
    Ok(Handle { wake, join })
}

/// Why the capture can't start, or None. Without a controller it still starts, to wait for one to be plugged in, unless
/// the device files can't be read (then none ever could) or there is no way to hear of a plug-in.
fn cannot_start(no_controller: bool, denied: bool, watching: bool) -> Option<&'static str> {
    if !no_controller {
        return None;
    }
    if denied {
        return Some(NO_PERMISSION);
    }
    if !watching {
        return Some(NO_WATCH);
    }
    None
}

/// How many times poll() woke the capture, to show that moving the sticks does not (tests only).
#[cfg(test)]
static WAKES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The capture loop: wait until a controller has events, one is plugged in, or the wake pipe is closed.
fn capture(mut pads: Pads, mut watch: Option<File>, wake: &PipeReader, tx: &Sender<KeyEvent>) {
    let mut held = HeldButtons::default();
    loop {
        // The watch, when there is one, is the first file waited on; the controllers follow in order.
        let watch_fd: Option<RawFd> = watch.as_ref().map(|file| file.as_raw_fd());
        let pad_fds = pads.list.iter().map(|pad| pad.device.as_raw_fd());
        let fds: Vec<RawFd> = watch_fd.into_iter().chain(pad_fds).collect();
        let Some(mut ready) = wait_for_events(&fds, wake) else {
            break; // asked to stop, or poll itself failed
        };
        #[cfg(test)]
        WAKES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let plugged_in = watch.is_some() && ready.remove(0);
        // Read the controllers before looking for new ones: an unplugged controller's file name can come back at once.
        read_ready(&mut pads.list, &ready, &mut held, tx);
        if plugged_in {
            if let Some(file) = watch.as_mut() {
                clear_device_notices(file);
            }
            pads.open_new();
        }
    }
    send_all(held.release_all(), tx);
}

/// Reads the controllers that have events. One that fails to read (unplugged) is dropped and lets go of its buttons.
fn read_ready(list: &mut Vec<Pad>, ready: &[bool], held: &mut HeldButtons, tx: &Sender<KeyEvent>) {
    let mut still_there = Vec::with_capacity(list.len());
    for (mut pad, has_events) in list.drain(..).zip(ready.iter().copied()) {
        let shown = still_there.is_empty(); // the first controller still there is the one shown
        if has_events && !read_pad(&mut pad, shown, held, tx) {
            send_all(held.disconnected(pad.slot), tx);
            continue;
        }
        still_there.push(pad);
    }
    *list = still_there;
}

/// Reads the waiting events of one controller, and passes on its button changes when it is the one shown. False when it
/// can no longer be read.
fn read_pad(pad: &mut Pad, shown: bool, held: &mut HeldButtons, tx: &Sender<KeyEvent>) -> bool {
    let Ok(events) = pad.device.fetch_events() else {
        return false;
    };
    for event in events {
        if event.event_type() == EventType::SYNCHRONIZATION && event.code() == SYN_DROPPED {
            // a release may have been among the dropped events: let go of the buttons rather than leave one lit
            send_all(held.disconnected(pad.slot), tx);
            continue;
        }
        let changes = pad.meaning.changes(event.event_type(), event.code(), event.value());
        if !shown {
            continue; // read so the triggers stay right, but not shown
        }
        for (button, down) in changes {
            let events = if down {
                held.press(pad.slot, button)
            } else {
                held.release(pad.slot, button)
            };
            send_all(events, tx);
        }
    }
    true
}

fn send_all(events: Vec<KeyEvent>, tx: &Sender<KeyEvent>) {
    for event in events {
        let _ = tx.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::evdev_bits::{ABS_RX, ABS_RY, ABS_RZ, ABS_Z};
    use evdev::{AbsInfo, AttributeSet, BusType, InputEvent, InputId, UinputAbsSetup};
    use std::time::Duration;

    /// The left stick's other axis (linux/input-event-codes.h), never read by the app.
    const ABS_Y: u16 = 0x01;

    fn xbox_meaning() -> PadMeaning {
        PadMeaning {
            layout: FaceLayout::Letters,
            triggers: vec![
                Trigger::new(ABS_Z, PadButton::LeftTrigger, 0, 255),
                Trigger::new(ABS_RZ, PadButton::RightTrigger, 0, 255),
            ],
        }
    }

    /// A recorded stream: A, the left stick moving, the D-pad rocked left to right, the left trigger squeezed with its
    /// click, and the sync events between. Only the buttons, the D-pad and the trigger crossing its points are named.
    #[test]
    fn a_recorded_stream_becomes_buttons_and_no_stick_movement() {
        let recorded = [
            (EventType::KEY, BTN_SOUTH, 1),
            (EventType::SYNCHRONIZATION, 0, 0),
            (EventType::ABSOLUTE, ABS_X, 12000), // the stick: never named
            (EventType::ABSOLUTE, ABS_Y, -9000),
            (EventType::KEY, BTN_SOUTH, 0),
            (EventType::ABSOLUTE, ABS_HAT0X, -1),
            (EventType::ABSOLUTE, ABS_HAT0X, 1),
            (EventType::ABSOLUTE, ABS_Z, 100),
            (EventType::KEY, BTN_TL2, 1), // the trigger's own click: the axis decides
            (EventType::ABSOLUTE, ABS_Z, 200),
            (EventType::ABSOLUTE, ABS_Z, 0),
        ];
        let mut meaning = xbox_meaning();
        let seen: Vec<(PadButton, bool)> = recorded
            .into_iter()
            .flat_map(|(event_type, code, value)| meaning.changes(event_type, code, value))
            .collect();
        assert_eq!(
            seen,
            vec![
                (PadButton::South, true),
                (PadButton::South, false),
                (PadButton::Left, true),
                (PadButton::Right, false),
                (PadButton::Left, false),
                (PadButton::Right, true),
                (PadButton::LeftTrigger, true),
                (PadButton::LeftTrigger, false),
            ]
        );
    }

    #[test]
    fn digital_triggers_are_buttons() {
        let mut meaning = PadMeaning {
            layout: FaceLayout::Letters,
            triggers: Vec::new(),
        };
        assert_eq!(
            meaning.changes(EventType::KEY, BTN_TR2, 1),
            vec![(PadButton::RightTrigger, true)]
        );
    }

    #[test]
    fn the_mask_asks_for_the_d_pad_and_triggers_only() {
        let wanted = xbox_meaning().wanted_axes();
        assert_eq!(wanted, vec![ABS_HAT0X, ABS_HAT0Y, ABS_Z, ABS_RZ]);
        for stick in [ABS_X, ABS_Y, ABS_RX, ABS_RY] {
            assert!(!wanted.contains(&stick));
        }
    }

    #[test]
    fn without_a_controller_it_waits_unless_it_never_could_see_one() {
        assert_eq!(cannot_start(false, true, false), None, "a controller is open");
        assert_eq!(cannot_start(true, false, true), None, "waits for one to be plugged in");
        assert_eq!(cannot_start(true, true, true), Some(NO_PERMISSION));
        assert_eq!(cannot_start(true, false, false), Some(NO_WATCH));
    }

    #[test]
    fn stops_promptly_while_waiting() {
        let (wake_reader, wake) = std::io::pipe().unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let join = std::thread::spawn(move || capture(Pads::default(), None, &wake_reader, &tx));
        drop(wake);
        join.join().unwrap();
    }

    // ---- Tests on a real virtual controller (uinput). They need /dev/uinput, so they are skipped by default and run in
    // the Linux tests workflow (.github/workflows/linux-tests.yml). Making a virtual device is only allowed here, in
    // tests: the app itself never does (tools/check-privacy.mjs).

    /// How long the kernel and the desktop take to list a new virtual device.
    const DEVICE_SETTLE: Duration = Duration::from_millis(500);
    const WAIT: Duration = Duration::from_secs(2);
    /// An Xbox 360 controller's USB numbers, so the virtual one is read as Xbox-style.
    const MICROSOFT: u16 = 0x045e;
    const XBOX_360: u16 = 0x028e;

    fn axis(code: u16, minimum: i32, maximum: i32) -> UinputAbsSetup {
        UinputAbsSetup::new(AbsoluteAxisCode(code), AbsInfo::new(0, minimum, maximum, 0, 0, 0))
    }

    /// A virtual controller shaped like the xpad driver's Xbox 360 controller.
    fn virtual_controller() -> evdev::uinput::VirtualDevice {
        let mut keys = AttributeSet::<KeyCode>::new();
        for code in 0x130..=0x13e {
            keys.insert(KeyCode(code));
        }
        let axes = [
            axis(ABS_X, -32768, 32767),
            axis(ABS_Y, -32768, 32767),
            axis(ABS_RX, -32768, 32767),
            axis(ABS_RY, -32768, 32767),
            axis(ABS_Z, 0, 255),
            axis(ABS_RZ, 0, 255),
            axis(ABS_HAT0X, -1, 1),
            axis(ABS_HAT0Y, -1, 1),
        ];
        let mut builder = evdev::uinput::VirtualDevice::builder()
            .expect("needs write access to /dev/uinput (run as root)")
            .name("Keystroke Overlay test controller")
            .input_id(InputId::new(BusType::BUS_USB, MICROSOFT, XBOX_360, 1))
            .with_keys(&keys)
            .unwrap();
        for setup in &axes {
            builder = builder.with_absolute_axis(setup).unwrap();
        }
        let device = builder.build().unwrap();
        std::thread::sleep(DEVICE_SETTLE);
        device
    }

    fn emit(device: &mut evdev::uinput::VirtualDevice, event_type: EventType, code: u16, value: i32) {
        device.emit(&[InputEvent::new(event_type.0, code, value)]).unwrap();
    }

    fn expect(rx: &std::sync::mpsc::Receiver<KeyEvent>, wanted: &[(bool, &str)]) {
        for (down, code) in wanted {
            let event = rx.recv_timeout(WAIT).expect("every change should arrive");
            assert_eq!((event.down, event.code), (*down, *code));
        }
    }

    #[test]
    #[ignore = "needs /dev/uinput (the Linux tests workflow)"]
    fn captures_a_virtual_controller() {
        let mut device = virtual_controller();
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = start(tx).expect("capture should start when the controllers can be read");
        emit(&mut device, EventType::KEY, BTN_SOUTH, 1);
        emit(&mut device, EventType::KEY, BTN_SOUTH, 0);
        emit(&mut device, EventType::KEY, 0x133, 1); // X on an Xbox controller
        emit(&mut device, EventType::ABSOLUTE, ABS_HAT0Y, -1);
        emit(&mut device, EventType::ABSOLUTE, ABS_HAT0Y, 0);
        emit(&mut device, EventType::ABSOLUTE, ABS_RZ, 255);
        emit(&mut device, EventType::ABSOLUTE, ABS_RZ, 0);
        expect(
            &rx,
            &[
                (true, "PadA"),
                (false, "PadA"),
                (true, "PadX"),
                (true, "PadUp"),
                (false, "PadUp"),
                (true, "PadRT"),
                (false, "PadRT"),
            ],
        );
        drop(device); // unplugged: X, still held, is let go
        expect(&rx, &[(false, "PadX")]);
        handle.stop();
    }

    #[test]
    #[ignore = "needs /dev/uinput (the Linux tests workflow)"]
    fn a_controller_plugged_in_later_is_picked_up() {
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = start(tx).expect("capture should start and wait for a controller");
        let mut device = virtual_controller();
        emit(&mut device, EventType::KEY, BTN_SOUTH, 1);
        emit(&mut device, EventType::KEY, BTN_SOUTH, 0);
        expect(&rx, &[(true, "PadA"), (false, "PadA")]);
        handle.stop();
    }

    /// The point of the mask: moving both sticks 1,000 times neither sends anything nor wakes the capture.
    #[test]
    #[ignore = "needs /dev/uinput (the Linux tests workflow)"]
    fn the_sticks_never_wake_the_capture() {
        use std::sync::atomic::Ordering;
        let mut device = virtual_controller();
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = start(tx).expect("capture should start when the controllers can be read");
        std::thread::sleep(Duration::from_millis(300));
        let before = WAKES.load(Ordering::SeqCst);
        for step in 0..1000 {
            for stick in [ABS_X, ABS_Y, ABS_RX, ABS_RY] {
                emit(&mut device, EventType::ABSOLUTE, stick, step * 30);
            }
            emit(&mut device, EventType::SYNCHRONIZATION, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(
            WAKES.load(Ordering::SeqCst),
            before,
            "moving the sticks must not wake the capture thread"
        );
        assert!(rx.try_recv().is_err(), "moving the sticks must send nothing");
        handle.stop();
    }

    /// Run as a user who is not in the input group, while a controller exists: the error must point to the fix.
    #[test]
    #[ignore = "needs a device and a user outside the input group (the Linux tests workflow)"]
    fn without_the_input_group_the_error_says_so() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let error = start(tx)
            .err()
            .expect("no controller should open without the input group");
        assert_eq!(error, NO_PERMISSION);
    }

    /// Not a check: keeps a virtual controller alive until the file named in KO_TYPE_WHEN exists.
    #[test]
    #[ignore = "a helper for the Linux tests workflow"]
    fn keep_a_virtual_controller_for_the_app_test() {
        let signal = std::env::var("KO_TYPE_WHEN").expect("KO_TYPE_WHEN names the file to wait for");
        let _device = virtual_controller();
        while !std::path::Path::new(&signal).exists() {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
