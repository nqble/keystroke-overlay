//! macOS: the HID fallback, for controllers Apple's GameController doesn't list (docs/MAC-PORT.md, "Game controllers").
//! macos.rs starts and stops it together with the GameController reader, so the rest of the app sees one reader.
//!
//! Why: GameController lists only the controllers Apple supports, and a GameSir G7 Pro wasn't one of them, though macOS's
//! HID layer showed it as a Game Pad. What its values mean (button maps, sticks, triggers, the D-pad) is plain logic in
//! hid_bits.rs; this file only talks to IOKit.
//!
//! **How it runs.** One thread of ours with a run loop, as for the keyboard and the mouse (keyboard/macos.rs). An
//! IOHIDManager scheduled on that run loop calls us when a Game Pad or Joystick appears (or was there at the start),
//! goes away, or when one of its values changes; between those the thread sleeps in the run loop, so nothing polls.
//! (Since macOS 10.15 IOHIDManager can use a dispatch queue instead, but then it has to be cancelled and released later,
//! from a cancel handler; with a run loop everything is let go of before `stop` returns.)
//!
//! **Stop** stops the run loop. The thread then takes our callbacks off the manager, unschedules, closes and releases
//! it, so no callback can come any more, and only then drops what the callbacks use (`Context`). The thread ends;
//! `stop` waits for it.
//!
//! **Which devices.** Only Game Pads and Joysticks are matched (hid_bits.rs `MATCHED_USAGES`), and they are opened
//! shared, never seized, so games and other apps still get them. A controller whose maker GameController reads is
//! skipped (`read_through_hid`); its value callback is never even registered.
//!
//! **Permission.** macOS asks for Input Monitoring before an app may open keyboards and mice; Apple doesn't say whether
//! a Game Pad needs it (to confirm on a Mac). If macOS refuses (`kIOReturnNotPermitted`), the fallback stops quietly,
//! the event log says so, and GameController keeps working.
//!
//! **Privacy:** only the values of buttons, sticks, triggers and the D-pad, in memory, down the app's own channels, plus
//! each controller's maker and product number (VendorID and ProductID), used only to pick its button map. Never its
//! name, serial number or battery, and nothing is sent to it (tools/check-privacy.mjs).

use super::gc_bits::Source;
use super::hid_bits::{HidPad, HidValue, Layout, MATCHED_USAGES, PAGE_GENERIC_DESKTOP};
use super::hid_maps::read_through_hid;
use super::macos::SharedReader;
use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{kCFAllocatorDefault, CFAllocatorRef, CFIndex, CFRelease, CFType, CFTypeRef, TCFType};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop, CFRunLoopRef};
use core_foundation::string::{CFString, CFStringRef};
use std::ffi::c_void;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::Duration;

const TEXT_NO_MANAGER: &str = "macOS couldn't make a HID manager for controllers";
const TEXT_NOT_PERMITTED: &str = "macOS didn't allow reading controllers through HID";
const TEXT_THREAD_STOPPED: &str = "the controller HID thread stopped unexpectedly";
const THREAD_NAME: &str = "gamepad-hid";

/// IOKit's HID objects (IOHIDBase.h, IOHIDManager.h). Each is a Core Foundation object.
type IOHIDManagerRef = *mut c_void;
type IOHIDDeviceRef = *mut c_void;
type IOHIDElementRef = *mut c_void;
type IOHIDValueRef = *mut c_void;
type IOReturn = i32;
type IOOptionBits = u32;

/// The callbacks' C types (IOHIDBase.h: IOHIDDeviceCallback and IOHIDValueCallback).
type DeviceCallback =
    unsafe extern "C" fn(context: *mut c_void, result: IOReturn, sender: *mut c_void, device: IOHIDDeviceRef);
type ValueCallback =
    unsafe extern "C" fn(context: *mut c_void, result: IOReturn, sender: *mut c_void, value: IOHIDValueRef);

/// `kIOHIDOptionsTypeNone` when opening and closing: shared, never seized (the privacy check holds every open to it).
const OPEN_SHARED: IOOptionBits = 0;
/// `kIOHIDManagerOptionNone` and `kIOHIDOptionsTypeNone` where nothing is opened.
const NO_OPTIONS: IOOptionBits = 0;
const SUCCESS: IOReturn = 0;
/// `kIOReturnNotPermitted` (IOReturn.h: `iokit_common_err(0x2e2)`).
const NOT_PERMITTED: IOReturn = 0xe000_02e2_u32 as IOReturn;

/// Property keys (IOHIDKeys.h). The maker and product numbers are the only properties of a device ever read.
const VENDOR_ID_KEY: &str = "VendorID";
const PRODUCT_ID_KEY: &str = "ProductID";
const DEVICE_USAGE_PAGE_KEY: &str = "DeviceUsagePage";
const DEVICE_USAGE_KEY: &str = "DeviceUsage";

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOHIDManagerCreate(allocator: CFAllocatorRef, options: IOOptionBits) -> IOHIDManagerRef;
    fn IOHIDManagerSetDeviceMatchingMultiple(manager: IOHIDManagerRef, multiple: CFArrayRef);
    fn IOHIDManagerRegisterDeviceMatchingCallback(
        manager: IOHIDManagerRef,
        callback: Option<DeviceCallback>,
        context: *mut c_void,
    );
    fn IOHIDManagerRegisterDeviceRemovalCallback(
        manager: IOHIDManagerRef,
        callback: Option<DeviceCallback>,
        context: *mut c_void,
    );
    fn IOHIDManagerScheduleWithRunLoop(manager: IOHIDManagerRef, run_loop: CFRunLoopRef, mode: CFStringRef);
    fn IOHIDManagerUnscheduleFromRunLoop(manager: IOHIDManagerRef, run_loop: CFRunLoopRef, mode: CFStringRef);
    fn IOHIDManagerOpen(manager: IOHIDManagerRef, options: IOOptionBits) -> IOReturn;
    fn IOHIDManagerClose(manager: IOHIDManagerRef, options: IOOptionBits) -> IOReturn;
    fn IOHIDDeviceGetProperty(device: IOHIDDeviceRef, key: CFStringRef) -> CFTypeRef;
    fn IOHIDDeviceCopyMatchingElements(
        device: IOHIDDeviceRef,
        matching: CFDictionaryRef,
        options: IOOptionBits,
    ) -> CFArrayRef;
    fn IOHIDDeviceRegisterInputValueCallback(
        device: IOHIDDeviceRef,
        callback: Option<ValueCallback>,
        context: *mut c_void,
    );
    fn IOHIDValueGetElement(value: IOHIDValueRef) -> IOHIDElementRef;
    fn IOHIDValueGetIntegerValue(value: IOHIDValueRef) -> CFIndex;
    fn IOHIDElementGetDevice(element: IOHIDElementRef) -> IOHIDDeviceRef;
    fn IOHIDElementGetUsagePage(element: IOHIDElementRef) -> u32;
    fn IOHIDElementGetUsage(element: IOHIDElementRef) -> u32;
    fn IOHIDElementGetLogicalMin(element: IOHIDElementRef) -> CFIndex;
    fn IOHIDElementGetLogicalMax(element: IOHIDElementRef) -> CFIndex;
}

/// The thread's run loop, for `stop`.
struct StoppableRunLoop(CFRunLoop);
// SAFETY: it is only used to call CFRunLoopStop, which Apple documents as safe from any thread.
unsafe impl Send for StoppableRunLoop {}

pub struct Handle {
    run_loop: StoppableRunLoop,
    join: JoinHandle<()>,
}

impl Handle {
    /// Stops the fallback and waits until its manager is gone and its thread has ended.
    pub fn stop(self) {
        self.run_loop.0.stop();
        let _ = self.join.join();
    }
}

/// Starts the fallback, reading into `reader`. When it can't start, the event log says why and there is no fallback:
/// GameController reads on without it.
pub fn start_quietly(reader: &SharedReader) -> Option<Handle> {
    match start(reader.clone()) {
        Ok(handle) => {
            crate::debug::log("controller input: reading other controllers through HID");
            Some(handle)
        }
        Err(reason) => {
            crate::debug::log(format!("controller input: no HID fallback: {reason}"));
            None
        }
    }
}

fn start(reader: SharedReader) -> Result<Handle, String> {
    let (ready_sender, ready) = sync_channel(1);
    let join = std::thread::Builder::new()
        .name(THREAD_NAME.into())
        .spawn(move || run(reader, ready_sender))
        .map_err(|error| error.to_string())?;
    let started = ready.recv().unwrap_or_else(|_| Err(TEXT_THREAD_STOPPED.to_string()));
    match started {
        Ok(run_loop) => Ok(Handle { run_loop, join }),
        Err(reason) => {
            let _ = join.join();
            Err(reason)
        }
    }
}

/// The fallback's thread: open the manager, say whether that worked, then wait in the run loop until `stop`.
fn run(reader: SharedReader, ready: SyncSender<Result<StoppableRunLoop, String>>) {
    // Boxed, so the address the callbacks get never changes.
    let context = Box::new(Context {
        reader,
        devices: Mutex::default(),
    });
    let run_loop = CFRunLoop::get_current();
    let manager = match Manager::open(&context, &run_loop) {
        Ok(manager) => manager,
        Err(reason) => {
            let _ = ready.send(Err(reason));
            return;
        }
    };
    let _ = ready.send(Ok(StoppableRunLoop(run_loop)));
    CFRunLoop::run_current();
    drop(manager); // no callback can come after this, so the context may go
    drop(context);
}

/// Our IOHIDManager, scheduled on the fallback's run loop. Dropping it unschedules, closes and releases it.
struct Manager {
    manager: IOHIDManagerRef,
    run_loop: CFRunLoop,
}

impl Manager {
    /// Makes the manager, matches Game Pads and Joysticks, and opens them shared. The callbacks get `context`.
    fn open(context: &Context, run_loop: &CFRunLoop) -> Result<Manager, String> {
        // SAFETY: plain create call; the result is checked for null and released by Drop.
        let manager = unsafe { IOHIDManagerCreate(kCFAllocatorDefault, NO_OPTIONS) };
        if manager.is_null() {
            return Err(TEXT_NO_MANAGER.to_string());
        }
        let manager = Manager {
            manager,
            run_loop: run_loop.clone(),
        };
        let matching = matching_dictionaries();
        let context = context as *const Context as *mut c_void;
        // SAFETY: the manager is live; the manager copies the matching array; `context` outlives the manager (`run`);
        // the callbacks match IOHIDDeviceCallback; the run loop is this thread's, and the mode a constant of macOS.
        let opened = unsafe {
            IOHIDManagerSetDeviceMatchingMultiple(manager.manager, matching.as_concrete_TypeRef());
            IOHIDManagerRegisterDeviceMatchingCallback(manager.manager, Some(device_matched), context);
            IOHIDManagerRegisterDeviceRemovalCallback(manager.manager, Some(device_removed), context);
            IOHIDManagerScheduleWithRunLoop(manager.manager, run_loop.as_concrete_TypeRef(), kCFRunLoopDefaultMode);
            IOHIDManagerOpen(manager.manager, OPEN_SHARED)
        };
        match opened {
            SUCCESS => Ok(manager),
            NOT_PERMITTED => Err(TEXT_NOT_PERMITTED.to_string()),
            other => {
                // A device didn't open (another app may have seized it); the others, and any plugged in later, still do.
                crate::debug::log(format!("controller input: HID open returned {other:#x}"));
                Ok(manager)
            }
        }
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        // SAFETY: the manager is live; a null callback removes ours.
        unsafe {
            IOHIDManagerRegisterDeviceMatchingCallback(self.manager, None, std::ptr::null_mut());
            IOHIDManagerRegisterDeviceRemovalCallback(self.manager, None, std::ptr::null_mut());
        }
        // One pass of the run loop for what is already queued. macOS's first listing of the devices keeps a reference to
        // the manager until it has run, so a manager stopped before that (at once, or when opening was refused) would
        // otherwise never be freed; with no callback of ours left, it only lets go of that reference.
        // SAFETY: a constant of macOS.
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, Duration::ZERO, false);
        // SAFETY: the manager is live and scheduled on this thread's run loop in this mode; closing an unopened
        // manager does nothing; this is our only reference.
        unsafe {
            IOHIDManagerUnscheduleFromRunLoop(self.manager, self.run_loop.as_concrete_TypeRef(), kCFRunLoopDefaultMode);
            IOHIDManagerClose(self.manager, OPEN_SHARED);
            CFRelease(self.manager as CFTypeRef);
        }
    }
}

/// What the manager matches: Game Pads and Joysticks only, one dictionary each.
fn matching_dictionaries() -> CFArray<CFDictionary<CFString, CFNumber>> {
    let page_key = CFString::from_static_string(DEVICE_USAGE_PAGE_KEY);
    let usage_key = CFString::from_static_string(DEVICE_USAGE_KEY);
    let page = CFNumber::from(PAGE_GENERIC_DESKTOP as i32);
    let mut dictionaries = Vec::new();
    for usage in MATCHED_USAGES {
        let pairs = [
            (page_key.clone(), page.clone()),
            (usage_key.clone(), CFNumber::from(usage as i32)),
        ];
        dictionaries.push(CFDictionary::from_CFType_pairs(&pairs));
    }
    CFArray::from_CFTypes(&dictionaries)
}

/// One controller read through HID.
struct Device {
    /// Its IOHIDDeviceRef's address, only to tell it apart (never turned back into a pointer).
    address: usize,
    /// Its number in `Controllers`.
    number: usize,
    pad: HidPad,
}

/// What the callbacks use. They all run on the fallback's thread; the lock is there because they get a shared pointer.
struct Context {
    reader: SharedReader,
    devices: Mutex<Vec<Device>>,
}

/// `opened` is the result of opening this device (IOHIDManager.c passes it to the matching callback).
unsafe extern "C" fn device_matched(context: *mut c_void, opened: IOReturn, _: *mut c_void, device: IOHIDDeviceRef) {
    // SAFETY: `context` is the boxed Context, which lives until the manager is gone (`run`).
    let context = unsafe { &*(context as *const Context) };
    context.add(device, opened);
}

unsafe extern "C" fn device_removed(context: *mut c_void, _: IOReturn, _: *mut c_void, device: IOHIDDeviceRef) {
    // SAFETY: as in `device_matched`.
    let context = unsafe { &*(context as *const Context) };
    context.remove(device);
}

unsafe extern "C" fn value_changed(context: *mut c_void, _: IOReturn, _: *mut c_void, value: IOHIDValueRef) {
    // SAFETY: as in `device_matched`.
    let context = unsafe { &*(context as *const Context) };
    context.changed(value);
}

impl Context {
    /// A Game Pad or Joystick appeared: read it, unless GameController reads its maker's controllers or macOS didn't
    /// let it be opened (the event log says so, for the permission check in docs/MAC-PORT.md).
    fn add(&self, device: IOHIDDeviceRef, opened: IOReturn) {
        let vendor = id_property(device, VENDOR_ID_KEY).unwrap_or_default();
        if !read_through_hid(vendor) {
            return;
        }
        if opened != SUCCESS {
            crate::debug::log(format!(
                "controller input: a controller couldn't be opened through HID ({opened:#x})"
            ));
            return;
        }
        let product = id_property(device, PRODUCT_ID_KEY).unwrap_or_default();
        let layout = Layout::new(vendor, product, &element_usages(device));
        let connected = self
            .reader
            .lock()
            .ok()
            .and_then(|mut reader| reader.connect(Source::Hid));
        let Some(number) = connected else {
            return;
        };
        let context = self as *const Context as *mut c_void;
        // SAFETY: the device is live during its matching callback and scheduled by the manager; the callback matches
        // IOHIDValueCallback; `context` outlives the manager, and with it every device it opened.
        unsafe { IOHIDDeviceRegisterInputValueCallback(device, Some(value_changed), context) };
        let pad = HidPad::new(layout);
        if let Ok(mut devices) = self.devices.lock() {
            devices.push(Device {
                address: device as usize,
                number,
                pad,
            });
        }
        crate::debug::log("controller input: a controller connected (HID)");
    }

    /// A controller went away: forget it and let go of what it held.
    fn remove(&self, device: IOHIDDeviceRef) {
        let Ok(mut devices) = self.devices.lock() else {
            return;
        };
        let Some(index) = devices.iter().position(|each| each.address == device as usize) else {
            return; // a controller that wasn't read (its maker's are GameController's)
        };
        let gone = devices.remove(index);
        drop(devices);
        if let Ok(mut reader) = self.reader.lock() {
            reader.disconnect(gone.number);
        }
        crate::debug::log("controller input: a controller disconnected (HID)");
    }

    /// One value of a controller changed: update its reading and pass it on.
    fn changed(&self, value: IOHIDValueRef) {
        let (address, input) = read_value(value);
        let Ok(mut devices) = self.devices.lock() else {
            return;
        };
        let Some(device) = devices.iter_mut().find(|each| each.address == address) else {
            return;
        };
        let Some(reading) = device.pad.apply(&input) else {
            return; // not a button, stick, trigger or D-pad
        };
        if let Ok(mut reader) = self.reader.lock() {
            reader.changed(device.number, reading);
        }
    }
}

/// The address of the device a value came from, and the value with its element's usage and range.
fn read_value(value: IOHIDValueRef) -> (usize, HidValue) {
    // SAFETY: macOS passes a live value for the length of the callback; its element and that element's device live at
    // least as long. Plain getters.
    unsafe {
        let element = IOHIDValueGetElement(value);
        let input = HidValue {
            page: IOHIDElementGetUsagePage(element),
            usage: IOHIDElementGetUsage(element),
            value: saturating_i32(IOHIDValueGetIntegerValue(value)),
            minimum: saturating_i32(IOHIDElementGetLogicalMin(element)),
            maximum: saturating_i32(IOHIDElementGetLogicalMax(element)),
        };
        (IOHIDElementGetDevice(element) as usize, input)
    }
}

/// HID's values are 32-bit at most; a larger one (only from an element that isn't a control) is held to the i32 range.
fn saturating_i32(value: CFIndex) -> i32 {
    let clamped = (value as i64).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    clamped as i32
}

/// A device's maker or product number. Only these two properties are ever read (PRIVACY.md).
fn id_property(device: IOHIDDeviceRef, key: &'static str) -> Option<u16> {
    let key = CFString::from_static_string(key);
    // SAFETY: the device is live during its callback; the property follows the get rule, so it is retained by wrapping
    // it under that rule and released when the wrapper goes.
    let property = unsafe { IOHIDDeviceGetProperty(device, key.as_concrete_TypeRef()) };
    if property.is_null() {
        return None;
    }
    // SAFETY: not null, and a Core Foundation object (see above).
    let property = unsafe { CFType::wrap_under_get_rule(property) };
    let number = property.downcast::<CFNumber>()?;
    u16::try_from(number.to_i32()?).ok()
}

/// The usage page and usage of each of a device's elements, to tell which axes it has (hid_bits.rs `Layout`).
fn element_usages(device: IOHIDDeviceRef) -> Vec<(u32, u32)> {
    // SAFETY: the device is live during its callback; no dictionary asks for every element; the array follows the
    // create rule, so wrapping it under that rule releases it.
    let array = unsafe { IOHIDDeviceCopyMatchingElements(device, std::ptr::null(), NO_OPTIONS) };
    if array.is_null() {
        return Vec::new();
    }
    // SAFETY: not null, and ours to release (see above).
    let elements: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(array) };
    let mut usages = Vec::new();
    for element in elements.get_all_values() {
        let element = element as IOHIDElementRef;
        // SAFETY: each item of the array is a live IOHIDElementRef while the array is held. Plain getters.
        usages.push(unsafe { (IOHIDElementGetUsagePage(element), IOHIDElementGetUsage(element)) });
    }
    usages
}
