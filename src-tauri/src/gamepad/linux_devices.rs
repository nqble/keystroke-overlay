//! Linux: game controller buttons, sticks and triggers by reading the controllers in /dev/input (docs/proposals/controllers.md), on X11 and
//! Wayland alike.
//!
//! The method of the keyboards and mice on Wayland (`mouse/linux_devices.rs`) applied to controllers: the devices with
//! a bottom face button (`BTN_SOUTH`) and a stick (`ABS_X`) are opened **read-only and never grabbed**, so games still
//! get every press, and nothing is ever sent to a controller (no rumble, no lights). One thread waits on all of them, a
//! wake pipe and a plug-in watch with poll() (`linux_poll.rs`), so at idle it sleeps in the kernel. The files belong to
//! the `input` group, as for the keyboards on Wayland.
//!
//! **What is read.** The kernel's event mask (`EVIOCSMASK`) is set so that this reader gets the buttons, the D-pad, the
//! triggers and the two sticks only (not a PlayStation controller's motion sensors, which never stop). A stick wakes the
//! reader only while it moves: at rest the driver sends nothing. Stick and trigger values go out through
//! `analog::AnalogState` (dead zone, rounding) and are throttled by the Bus.
//!
//! **Plugged in later.** Controllers are often switched on after the app, so the reader also watches /dev/input and
//! opens a controller when it appears. Only the first controller opened is shown, as on Windows; when it goes away, the
//! next one is. What the events mean (buttons, the D-pad as a hat) is in `evdev_bits.rs`, the sticks and triggers in `evdev_axes.rs`.

use super::analog::{AnalogState, Control, Reading};
use super::evdev_axes::{stick_axes, trigger_axes, Along, StickAxis, Trigger};
use super::evdev_bits::{
    bitmap_has, button_change, face_layout, hat_changes, FaceLayout, ABS_HAT0X, ABS_HAT0Y, ABS_X, BTN_SOUTH, BTN_TL2,
    BTN_TR2,
};
use super::held::HeldButtons;
use super::names::PadButton;
use super::Output;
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
    sticks: Vec<StickAxis>,
    /// Where each stick is now (left, right), as x and y from -1 to 1: an event moves one axis only.
    stick_places: [(f32, f32); 2],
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

    /// The new value of a stick or trigger an event moved, or None for any other event.
    fn analog(&mut self, event_type: EventType, code: u16, value: i32) -> Option<Reading> {
        if event_type != EventType::ABSOLUTE {
            return None;
        }
        if let Some(trigger) = self.triggers.iter().find(|trigger| trigger.axis == code) {
            let control = if trigger.button == PadButton::LeftTrigger {
                Control::LeftTrigger
            } else {
                Control::RightTrigger
            };
            return Some(Reading::Trigger(control, trigger.fraction(value)));
        }
        let stick = self.sticks.iter().find(|stick| stick.axis == code)?;
        let place = &mut self.stick_places[usize::from(stick.control == Control::RightStick)];
        match stick.along {
            Along::X => place.0 = stick.scaled(value),
            Along::Y => place.1 = stick.scaled(value),
        }
        Some(Reading::Stick(stick.control, place.0, place.1))
    }

    /// The axes this reader asks the kernel for: the D-pad, the triggers and the sticks.
    fn wanted_axes(&self) -> Vec<u16> {
        let mut axes = vec![ABS_HAT0X, ABS_HAT0Y];
        axes.extend(self.triggers.iter().map(|trigger| trigger.axis));
        axes.extend(self.sticks.iter().map(|stick| stick.axis));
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

/// The face-button layout, and the triggers and sticks with the ranges the driver gives them.
fn meaning_of(device: &RawDevice) -> PadMeaning {
    let trigger_list = trigger_axes(|axis| has_axis(device, axis));
    let stick_list = stick_axes(|axis| has_axis(device, axis));
    let mut meaning = PadMeaning {
        layout: face_layout(device.input_id().vendor()),
        triggers: Vec::new(),
        sticks: Vec::new(),
        stick_places: [(0.0, 0.0); 2],
    };
    let Ok(ranges) = device.get_absinfo() else {
        return meaning;
    };
    for (code, info) in ranges {
        let (minimum, maximum) = (info.minimum(), info.maximum());
        if let Some((axis, button)) = trigger_list.iter().find(|(axis, _)| *axis == code.0) {
            meaning.triggers.push(Trigger::new(*axis, *button, minimum, maximum));
        } else if let Some((axis, control, along)) = stick_list.iter().find(|(axis, _, _)| *axis == code.0) {
            meaning
                .sticks
                .push(StickAxis::new(*axis, *control, *along, minimum, maximum));
        }
    }
    meaning
}

/// Tells the kernel this reader wants the buttons, the D-pad, the triggers and the sticks, nothing else.
fn mask_to_controls(pad: &Pad) -> std::io::Result<()> {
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
        // A refusal is not fatal: the other events are then read and dropped.
        if let Err(error) = mask_to_controls(&pad) {
            crate::debug::log(format!(
                "controller: this kernel refused the event mask ({error}), other events are read and dropped unread"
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

pub fn start(output: Output) -> Result<Handle, String> {
    let mut pads = Pads::default();
    let denied = pads.open_new();
    let watch = watch_device_folder().ok();
    if let Some(problem) = cannot_start(pads.list.is_empty(), denied, watch.is_some()) {
        return Err(problem.to_string());
    }
    let (wake_reader, wake) = std::io::pipe().map_err(|e| e.to_string())?;
    let join = std::thread::Builder::new()
        .name("gamepad-devices".into())
        .spawn(move || capture(pads, watch, &wake_reader, &output))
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

/// What the overlay shows of the controller on screen: its held buttons and its sticks and triggers.
#[derive(Default)]
struct Shown {
    held: HeldButtons,
    analog: AnalogState,
}

impl Shown {
    /// The shown controller went away or stopped being read: nothing of it stays lit or pushed.
    fn let_go(&mut self, slot: usize, output: &Output) {
        output.send_keys(self.held.disconnected(slot));
        output.send_analog(self.analog.center_all());
    }
}

/// How many times poll() woke the capture, to show that an unwanted event does not (tests only).
#[cfg(test)]
static WAKES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The capture loop: wait until a controller has events, one is plugged in, or the wake pipe is closed.
fn capture(mut pads: Pads, mut watch: Option<File>, wake: &PipeReader, output: &Output) {
    let mut shown = Shown::default();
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
        read_ready(&mut pads.list, &ready, &mut shown, output);
        if plugged_in {
            if let Some(file) = watch.as_mut() {
                clear_device_notices(file);
            }
            pads.open_new();
        }
    }
    output.send_keys(shown.held.release_all());
    output.send_analog(shown.analog.center_all());
}

/// Reads the controllers that have events. One that fails to read (unplugged) is dropped and lets go of everything.
fn read_ready(list: &mut Vec<Pad>, ready: &[bool], shown: &mut Shown, output: &Output) {
    let mut still_there = Vec::with_capacity(list.len());
    for (mut pad, has_events) in list.drain(..).zip(ready.iter().copied()) {
        let is_shown = still_there.is_empty(); // the first controller still there is the one shown
        if has_events && !read_pad(&mut pad, is_shown, shown, output) {
            if is_shown {
                shown.let_go(pad.slot, output);
            }
            continue;
        }
        still_there.push(pad);
    }
    *list = still_there;
}

/// Reads the waiting events of one controller, and passes on what changed when it is the one shown. False when it can
/// no longer be read.
fn read_pad(pad: &mut Pad, is_shown: bool, shown: &mut Shown, output: &Output) -> bool {
    let Ok(events) = pad.device.fetch_events() else {
        return false;
    };
    for event in events {
        if event.event_type() == EventType::SYNCHRONIZATION && event.code() == SYN_DROPPED {
            // a release may have been among the dropped events: let go of the buttons rather than leave one lit
            output.send_keys(shown.held.disconnected(pad.slot));
            continue;
        }
        let (event_type, code, value) = (event.event_type(), event.code(), event.value());
        let changes = pad.meaning.changes(event_type, code, value);
        let reading = pad.meaning.analog(event_type, code, value);
        if !is_shown {
            continue; // read so the triggers and sticks stay right, but not shown
        }
        for (button, down) in changes {
            let events = if down {
                shown.held.press(pad.slot, button)
            } else {
                shown.held.release(pad.slot, button)
            };
            output.send_keys(events);
        }
        output.send_analog(reading.and_then(|reading| shown.analog.apply(reading)));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::analog::AnalogEvent;
    use crate::gamepad::evdev_bits::{ABS_RX, ABS_RY, ABS_RZ, ABS_Y, ABS_Z};
    use crate::keyboard::KeyEvent;
    use evdev::{AbsInfo, AttributeSet, BusType, InputEvent, InputId, UinputAbsSetup};
    use std::sync::mpsc::Receiver;
    use std::time::Duration;

    const STICK_MIN: i32 = -32768;
    const STICK_MAX: i32 = 32767;

    fn xbox_meaning() -> PadMeaning {
        let stick = |axis, control, along| StickAxis::new(axis, control, along, STICK_MIN, STICK_MAX);
        PadMeaning {
            layout: FaceLayout::Letters,
            triggers: vec![
                Trigger::new(ABS_Z, PadButton::LeftTrigger, 0, 255),
                Trigger::new(ABS_RZ, PadButton::RightTrigger, 0, 255),
            ],
            sticks: vec![
                stick(ABS_X, Control::LeftStick, Along::X),
                stick(ABS_Y, Control::LeftStick, Along::Y),
                stick(ABS_RX, Control::RightStick, Along::X),
                stick(ABS_RY, Control::RightStick, Along::Y),
            ],
            stick_places: [(0.0, 0.0); 2],
        }
    }

    /// An output for tests, and the two streams it sends into.
    fn test_output() -> (Output, Receiver<KeyEvent>, Receiver<AnalogEvent>) {
        let (keys, key_stream) = std::sync::mpsc::channel();
        let (analog, analog_stream) = std::sync::mpsc::channel();
        (Output { keys, analog }, key_stream, analog_stream)
    }

    /// A recorded stream: A, the left stick moving, the D-pad rocked left to right, the left trigger squeezed with its
    /// click, and the sync events between. Only the buttons, the D-pad and the trigger crossing its points are named.
    #[test]
    fn a_recorded_stream_becomes_buttons() {
        let recorded = [
            (EventType::KEY, BTN_SOUTH, 1),
            (EventType::SYNCHRONIZATION, 0, 0),
            (EventType::ABSOLUTE, ABS_X, 12000), // the stick: a value, never a button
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
    fn sticks_and_triggers_become_values() {
        let mut meaning = xbox_meaning();
        let mut read = |code, value| meaning.analog(EventType::ABSOLUTE, code, value);
        assert_eq!(
            read(ABS_X, STICK_MAX),
            Some(Reading::Stick(Control::LeftStick, 1.0, 0.0))
        );
        assert_eq!(
            read(ABS_Y, STICK_MIN),
            Some(Reading::Stick(Control::LeftStick, 1.0, -1.0)),
            "the other axis keeps x"
        );
        assert_eq!(read(ABS_RZ, 255), Some(Reading::Trigger(Control::RightTrigger, 1.0)));
        assert_eq!(read(ABS_HAT0X, 1), None, "the D-pad is buttons only");
        assert_eq!(meaning.analog(EventType::KEY, BTN_SOUTH, 1), None);
    }

    #[test]
    fn digital_triggers_are_buttons() {
        let mut meaning = PadMeaning {
            layout: FaceLayout::Letters,
            triggers: Vec::new(),
            sticks: Vec::new(),
            stick_places: [(0.0, 0.0); 2],
        };
        assert_eq!(
            meaning.changes(EventType::KEY, BTN_TR2, 1),
            vec![(PadButton::RightTrigger, true)]
        );
    }

    #[test]
    fn the_mask_asks_for_the_controls_only() {
        let wanted = xbox_meaning().wanted_axes();
        assert_eq!(
            wanted,
            vec![ABS_HAT0X, ABS_HAT0Y, ABS_Z, ABS_RZ, ABS_X, ABS_Y, ABS_RX, ABS_RY]
        );
        assert!(!wanted.contains(&ABS_THROTTLE), "an axis that is not a control");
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
        let (output, _keys, _analog) = test_output();
        let join = std::thread::spawn(move || capture(Pads::default(), None, &wake_reader, &output));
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
    /// An axis the app never asks for, standing in for a PlayStation controller's motion sensors.
    const ABS_THROTTLE: u16 = 0x06;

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
            axis(ABS_X, STICK_MIN, STICK_MAX),
            axis(ABS_Y, STICK_MIN, STICK_MAX),
            axis(ABS_RX, STICK_MIN, STICK_MAX),
            axis(ABS_RY, STICK_MIN, STICK_MAX),
            axis(ABS_THROTTLE, 0, 255),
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

    fn expect(rx: &Receiver<KeyEvent>, wanted: &[(bool, &str)]) {
        for (down, code) in wanted {
            let event = rx.recv_timeout(WAIT).expect("every change should arrive");
            assert_eq!((event.down, event.code), (*down, *code));
        }
    }

    #[test]
    #[ignore = "needs /dev/uinput (the Linux tests workflow)"]
    fn captures_a_virtual_controller() {
        let mut device = virtual_controller();
        let (output, rx, _analog) = test_output();
        let handle = start(output).expect("capture should start when the controllers can be read");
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
        let (output, rx, _analog) = test_output();
        let handle = start(output).expect("capture should start and wait for a controller");
        let mut device = virtual_controller();
        emit(&mut device, EventType::KEY, BTN_SOUTH, 1);
        emit(&mut device, EventType::KEY, BTN_SOUTH, 0);
        expect(&rx, &[(true, "PadA"), (false, "PadA")]);
        handle.stop();
    }

    /// A stick pushed right and let go arrives as values, the last one centered; letting go of the controller (unplugging
    /// it) leaves nothing pushed.
    #[test]
    #[ignore = "needs /dev/uinput (the Linux tests workflow)"]
    fn sticks_and_triggers_arrive_as_values() {
        let mut device = virtual_controller();
        let (output, _keys, analog) = test_output();
        let handle = start(output).expect("capture should start when the controllers can be read");
        emit(&mut device, EventType::ABSOLUTE, ABS_RX, STICK_MAX);
        emit(&mut device, EventType::ABSOLUTE, ABS_RX, 0);
        emit(&mut device, EventType::ABSOLUTE, ABS_Z, 128);
        let seen: Vec<AnalogEvent> = (0..3).map(|_| analog.recv_timeout(WAIT).expect("a value")).collect();
        let values: Vec<(&str, i8, i8)> = seen
            .iter()
            .map(|event| (event.control.name(), event.x, event.y))
            .collect();
        assert_eq!(
            values,
            vec![("PadStickR", 100, 0), ("PadStickR", 0, 0), ("PadLT", 50, 0)]
        );
        drop(device);
        let released = analog.recv_timeout(WAIT).expect("unplugging lets go of the trigger");
        assert_eq!((released.control.name(), released.x), ("PadLT", 0));
        handle.stop();
    }

    /// The point of the mask: an axis that is not a control, moved 1,000 times, neither sends anything nor wakes the
    /// capture.
    #[test]
    #[ignore = "needs /dev/uinput (the Linux tests workflow)"]
    fn other_axes_never_wake_the_capture() {
        use std::sync::atomic::Ordering;
        let mut device = virtual_controller();
        let (output, keys, analog) = test_output();
        let handle = start(output).expect("capture should start when the controllers can be read");
        std::thread::sleep(Duration::from_millis(300));
        let before = WAKES.load(Ordering::SeqCst);
        for step in 0..1000 {
            emit(&mut device, EventType::ABSOLUTE, ABS_THROTTLE, step % 256);
            emit(&mut device, EventType::SYNCHRONIZATION, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(
            WAKES.load(Ordering::SeqCst),
            before,
            "an axis that is not a control must not wake the capture thread"
        );
        assert!(
            keys.try_recv().is_err() && analog.try_recv().is_err(),
            "and must send nothing"
        );
        handle.stop();
    }

    /// Run as a user who is not in the input group, while a controller exists: the error must point to the fix.
    #[test]
    #[ignore = "needs a device and a user outside the input group (the Linux tests workflow)"]
    fn without_the_input_group_the_error_says_so() {
        let (output, _keys, _analog) = test_output();
        let error = start(output)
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
