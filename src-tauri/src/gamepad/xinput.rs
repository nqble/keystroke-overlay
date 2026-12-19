//! Windows: controller buttons, sticks and triggers with no library (docs/proposals/controllers.md). Started and stopped by the Bus
//! (`keyboard::Bus::set_gamepad`) while `inputs.gamepad.enabled` is on.
//!
//! Why: XInput can only be polled; a library that polls it every 10 ms wakes the app about 100 times a second
//! (measured with gilrs, docs/decisions/0018-controllers-use-our-own-code.md). Here nothing polls. A message-only window asks Windows for a copy of controller input through Raw Input (usages 1/5
//! gamepad and 1/4 joystick, `RIDEV_INPUTSINK` so it works while a game has focus, `RIDEV_DEVNOTIFY` for plug-in and
//! unplug), the same way as `keyboard/rawinput.rs`. The Raw Input record itself is never read: it only wakes the thread,
//! which then reads XInput once for each of its four slots. While nobody touches a controller, the thread sleeps in
//! `GetMessageW`.
//!
//! The Home button: the documented XInputGetState never reports it. Windows's xinput1_4.dll also has XInputGetStateEx
//! (undocumented, ordinal 100), which does; it is used when present, and the event log says which one is used.
//! Only Xbox-style controllers that also have a Raw Input (HID) side wake the reader (the decision's Consequences).
//!
//! A stick moving makes Raw Input reports too, so it wakes the reader while it moves (and only then); its values go out
//! through `analog::AnalogState` (dead zone, rounding) and are throttled by the Bus.
//!
//! Privacy: only button names and stick and trigger values, in memory, down the app's own channels. The event log says when a slot connects or
//! disconnects and which reader is used, never a button or a controller's name.

use super::analog::AnalogState;
use super::held::HeldButtons;
use super::xinput_bits::{self, Pressed, EMPTY_SLOT_CHECK, MAX_PADS};
use super::Output;
use std::cell::RefCell;
use std::mem::size_of;
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;
use std::time::Instant;
use windows::core::{s, w, PCSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::{
    RegisterRawInputDevices, RAWINPUTDEVICE, RAWINPUTDEVICE_FLAGS, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDEV_REMOVE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Raw Input's "generic desktop" page and its gamepad and joystick usages (the HID usage tables).
const GENERIC_DESKTOP: u16 = 1;
const GAMEPAD_USAGE: u16 = 5;
const JOYSTICK_USAGE: u16 = 4;

/// XInputGetState's answer for a connected controller (ERROR_SUCCESS).
const READ_OK: u32 = 0;

/// XInputGetStateEx has no name in xinput1_4.dll, only this number.
const GET_STATE_EX_ORDINAL: usize = 100;

/// XINPUT_STATE from XInput.h, plus the four bytes XInputGetStateEx writes after it (so one buffer fits both readers).
#[repr(C)]
#[derive(Default)]
struct PadReading {
    packet: u32,
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    /// The sticks: left x and y, right x and y, from -32768 to 32767 (up is positive here).
    sticks: [i16; 4],
    reserved: u32,
}

type GetState = unsafe extern "system" fn(u32, *mut PadReading) -> u32;

/// Everything the window procedure needs, kept on the capture thread.
struct State {
    output: Output,
    held: HeldButtons,
    /// The sticks and triggers of the shown controller, as last sent.
    analog: AnalogState,
    /// For each XInput slot: None if nothing is connected there, else the buttons down at its last reading.
    pads: [Option<Pressed>; MAX_PADS],
    get_state: GetState,
    /// When the empty slots were last read (see EMPTY_SLOT_CHECK).
    empty_checked: Instant,
}

thread_local! {
    // Only touched from the controller thread.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub struct Handle {
    thread_id: u32,
    join: JoinHandle<()>,
}

impl Handle {
    /// Ends the thread at once (no wait to run out): its held buttons are released and the registration removed.
    pub fn stop(self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        let _ = self.join.join();
    }
}

/// Starts reading controllers: button presses and releases, and stick and trigger values, go to `output`.
pub fn start(output: Output) -> Result<Handle, String> {
    let get_state = load_reader()?;
    let (ready_tx, ready_rx) = sync_channel::<Result<u32, String>>(1);
    let join = std::thread::Builder::new()
        .name("gamepad-xinput".into())
        .spawn(move || run_thread(output, get_state, &ready_tx))
        .map_err(|error| error.to_string())?;
    match ready_rx.recv() {
        Ok(Ok(thread_id)) => Ok(Handle { thread_id, join }),
        Ok(Err(error)) => {
            let _ = join.join();
            Err(error)
        }
        Err(_) => Err("the controller thread stopped unexpectedly".into()),
    }
}

/// XInputGetStateEx if Windows has it (it reports Home), else XInputGetState.
fn load_reader() -> Result<GetState, String> {
    unsafe {
        let library = LoadLibraryW(w!("xinput1_4.dll")).map_err(|error| format!("XInput is missing ({error})"))?;
        if let Some(found) = GetProcAddress(library, PCSTR(GET_STATE_EX_ORDINAL as *const u8)) {
            crate::debug::log("controller input: reading with XInputGetStateEx (Home can be seen)");
            return Ok(std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(
                found,
            ));
        }
        let Some(found) = GetProcAddress(library, s!("XInputGetState")) else {
            return Err("XInput has no XInputGetState".into());
        };
        crate::debug::log("controller input: reading with XInputGetState (no Home)");
        Ok(std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(
            found,
        ))
    }
}

/// The controller thread: a message-only window registered for controller input, then the message loop until WM_QUIT.
fn run_thread(output: Output, get_state: GetState, ready_tx: &std::sync::mpsc::SyncSender<Result<u32, String>>) {
    let state = State {
        output,
        held: HeldButtons::default(),
        analog: AnalogState::default(),
        pads: [None; MAX_PADS],
        get_state,
        empty_checked: Instant::now(),
    };
    STATE.with(|slot| *slot.borrow_mut() = Some(state));
    let hwnd = match unsafe { create_window() } {
        Ok(window) => window,
        Err(error) => {
            let _ = ready_tx.send(Err(error));
            return;
        }
    };
    read_pads(true); // a controller already plugged in, before any input arrives
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE); // make sure there is a message queue
        let _ = ready_tx.send(Ok(GetCurrentThreadId()));
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    clean_up(hwnd);
}

/// The invisible window and its Raw Input registration for gamepads and joysticks.
unsafe fn create_window() -> Result<HWND, String> {
    let hinst = GetModuleHandleW(None).ok().map(|module| module.into());
    let class = w!("KeystrokeOverlayControllerInput");
    let class_info = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinst.unwrap_or_default(),
        lpszClassName: class,
        ..Default::default()
    };
    RegisterClassW(&class_info); // fine if it already exists from an earlier start
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class,
        w!("Keystroke Overlay controller input"),
        WINDOW_STYLE(0),
        0,
        0,
        0,
        0,
        Some(HWND_MESSAGE),
        None,
        hinst,
        None,
    )
    .map_err(|error| format!("could not create the controller input window ({error})"))?;
    let devices = registrations(RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, hwnd);
    if let Err(error) = RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32) {
        let _ = DestroyWindow(hwnd);
        return Err(format!("Windows refused the controller registration ({error})"));
    }
    Ok(hwnd)
}

fn registrations(flags: RAWINPUTDEVICE_FLAGS, hwnd: HWND) -> [RAWINPUTDEVICE; 2] {
    [GAMEPAD_USAGE, JOYSTICK_USAGE].map(|usage| RAWINPUTDEVICE {
        usUsagePage: GENERIC_DESKTOP,
        usUsage: usage,
        dwFlags: flags,
        hwndTarget: hwnd,
    })
}

/// Stopped: let go of any button still shown as down and any stick still pushed, then remove the registration and the window, so a later start
/// begins from a clean slate.
fn clean_up(hwnd: HWND) {
    STATE.with(|slot| {
        if let Some(mut state) = slot.borrow_mut().take() {
            state.output.send_keys(state.held.release_all());
            state.output.send_analog(state.analog.center_all());
        }
    });
    unsafe {
        let removals = registrations(RIDEV_REMOVE, HWND::default());
        let _ = RegisterRawInputDevices(&removals, size_of::<RAWINPUTDEVICE>() as u32);
        let _ = DestroyWindow(hwnd);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // A controller sent something, or one was plugged in or out: read XInput. The record itself is not read.
    if msg == WM_INPUT {
        read_pads(false);
    } else if msg == WM_INPUT_DEVICE_CHANGE {
        read_pads(true);
    }
    // Raw input requires the default handler to run for cleanup.
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Reads the connected XInput slots, and every slot when `plugged` (a plug-in or unplug) or EMPTY_SLOT_CHECK has passed.
fn read_pads(plugged: bool) {
    STATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(state) = slot.as_mut() else { return };
        let check_empty = plugged || state.empty_checked.elapsed() >= EMPTY_SLOT_CHECK;
        if check_empty {
            state.empty_checked = Instant::now();
        }
        for pad in xinput_bits::slots_to_read(&state.pads, check_empty) {
            state.read_one(pad);
        }
    });
}

impl State {
    /// Reads one XInput slot and sends what changed. Only the first connected slot's presses and values are shown.
    fn read_one(&mut self, pad: usize) {
        let mut reading = PadReading::default();
        let result = unsafe { (self.get_state)(pad as u32, &mut reading) };
        if result != READ_OK {
            self.pad_gone(pad);
            return;
        }
        let before = match self.pads[pad] {
            Some(pressed) => pressed,
            None => {
                crate::debug::log(format!("controller input: a controller connected in slot {pad}"));
                0
            }
        };
        let now = xinput_bits::pressed(reading.buttons, reading.left_trigger, reading.right_trigger, before);
        self.pads[pad] = Some(now);
        let shown = self.shown() == Some(pad);
        let mut events = Vec::new();
        for (button, down) in xinput_bits::changes(before, now) {
            if !down {
                events.extend(self.held.release(pad, button));
            } else if shown {
                events.extend(self.held.press(pad, button));
            }
        }
        self.output.send_keys(events);
        if shown {
            let readings = xinput_bits::readings(reading.sticks, reading.left_trigger, reading.right_trigger);
            let changed: Vec<_> = readings
                .into_iter()
                .filter_map(|value| self.analog.apply(value))
                .collect();
            self.output.send_analog(changed);
        }
    }

    /// The slot whose controller is shown: the first connected one.
    fn shown(&self) -> Option<usize> {
        self.pads.iter().position(Option::is_some)
    }

    fn pad_gone(&mut self, pad: usize) {
        let was_shown = self.shown() == Some(pad);
        if self.pads[pad].take().is_none() {
            return;
        }
        crate::debug::log(format!("controller input: the controller in slot {pad} disconnected"));
        self.output.send_keys(self.held.disconnected(pad));
        if was_shown {
            self.output.send_analog(self.analog.center_all());
        }
    }
}
