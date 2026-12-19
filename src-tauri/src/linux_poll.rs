//! The pieces the Linux device readers share (`linux_devices.rs` in keyboard/, mouse/ and gamepad/): where the kernel
//! lists input devices, opening a device file read-only, waiting on many devices and a wake pipe at once with poll(), and
//! being told when a device is plugged in, and the event mask that keeps unwanted events (a mouse's movement, a
//! controller's sticks) from even being queued for a reader. Nothing here knows about keys, mice or controllers, and
//! the input-device library (evdev) is not used here: each reader turns the file into a device itself
//! (tools/check-privacy.mjs allows evdev only in the `linux_devices.rs` files).

use std::ffi::CString;
use std::io::{ErrorKind, PipeReader, Read};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::path::{Path, PathBuf};

/// Where the kernel lists input devices.
const INPUT_FOLDER: &str = "/dev/input";

/// The kernel's sign that it dropped some of a device's events because they came too fast (`SYN_DROPPED`, linux/input.h).
pub const SYN_DROPPED: u16 = 3;

/// poll() from the C library, which std does not wrap. It only reads and fills the array it is given.
#[repr(C)]
struct PollFd {
    fd: RawFd,
    events: i16,
    revents: i16,
}
const POLLIN: i16 = 0x1;
const WAIT_FOREVER: i32 = -1;
extern "C" {
    fn poll(fds: *mut PollFd, count: std::os::raw::c_ulong, timeout_ms: i32) -> i32;
}

/// The device files the kernel lists (`/dev/input/event*`); empty when the folder can't be read.
pub fn event_files() -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(INPUT_FOLDER) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("event"))
        .map(|entry| entry.path())
        .collect()
}

/// Opens one device file for reading only. The app must never be able to send anything to a keyboard or a mouse
/// (PRIVACY.md), which is why this is `File::open` and not evdev's own `open` (that opens for writing too when it can).
pub fn open_read_only(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(path)
}

/// Is this error "no permission" (the `input` group is missing)?
pub fn is_denied(error: &std::io::Error) -> bool {
    error.kind() == ErrorKind::PermissionDenied
}

/// Blocks until one of `devices` has something to read, or the wake pipe was closed. Returns which devices are ready,
/// or None when the pipe was closed (asked to stop) or poll itself failed.
pub fn wait_for_events(devices: &[RawFd], wake: &PipeReader) -> Option<Vec<bool>> {
    let mut fds: Vec<PollFd> = devices
        .iter()
        .copied()
        .chain(std::iter::once(wake.as_raw_fd()))
        .map(|fd| PollFd {
            fd,
            events: POLLIN,
            revents: 0,
        })
        .collect();
    loop {
        // SAFETY: fds is a valid array of fds.len() entries for the whole call, and poll only writes their revents.
        let result = unsafe { poll(fds.as_mut_ptr(), fds.len() as std::os::raw::c_ulong, WAIT_FOREVER) };
        if result >= 0 {
            break;
        }
        if std::io::Error::last_os_error().kind() != ErrorKind::Interrupted {
            return None;
        }
    }
    let (wake_fd, device_fds) = fds.split_last()?;
    if wake_fd.revents != 0 {
        return None;
    }
    Some(device_fds.iter().map(|fd| fd.revents != 0).collect())
}

// ---- being told when a device is plugged in (inotify, which std does not wrap either)
/// inotify_init1's flags: close the file in child processes, and never block on reading it.
const IN_CLOEXEC: i32 = 0o2_000_000;
const IN_NONBLOCK: i32 = 0o4_000;
/// A file was made in the folder, or its permissions changed. A new device file is made first readable by root only;
/// the system then gives it to the `input` group, which is when it can be opened.
const IN_CREATE: u32 = 0x100;
const IN_ATTRIB: u32 = 0x4;
/// Room for a few dozen notices at once; more are simply read on the next wake.
const NOTICE_BUFFER: usize = 4096;
extern "C" {
    fn inotify_init1(flags: i32) -> i32;
    fn inotify_add_watch(fd: RawFd, path: *const std::os::raw::c_char, mask: u32) -> i32;
}

/// A file that becomes readable when a device file appears in /dev/input (or its permissions change). Put it among the
/// files `wait_for_events` waits on; when it is ready, call `clear_device_notices` and look for the new devices.
pub fn watch_device_folder() -> std::io::Result<std::fs::File> {
    // SAFETY: plain system calls; the returned number is checked before it is used as a file.
    let fd = unsafe { inotify_init1(IN_CLOEXEC | IN_NONBLOCK) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: fd is a new file that nothing else owns; the File closes it when dropped.
    let file = unsafe { std::fs::File::from_raw_fd(fd) };
    let folder = CString::new(INPUT_FOLDER).expect("the folder name has no NUL");
    // SAFETY: `folder` is a valid C string for the whole call.
    let watch = unsafe { inotify_add_watch(fd, folder.as_ptr(), IN_CREATE | IN_ATTRIB) };
    if watch < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(file)
}

/// Reads and drops the waiting notices (they only say that something changed: the caller looks at the folder itself).
pub fn clear_device_notices(watch: &mut std::fs::File) {
    let mut buffer = [0u8; NOTICE_BUFFER];
    while matches!(watch.read(&mut buffer), Ok(read) if read > 0) {}
}

// ---- the event mask (EVIOCSMASK, Linux 4.4 and newer): which events the kernel queues for one reader
/// `_IOW('E', 0x93, struct input_mask)` from linux/input.h (the struct is 16 bytes).
const EVIOCSMASK: std::os::raw::c_ulong = 0x4010_4593;
/// Event types (linux/input-event-codes.h).
pub const EV_KEY: u32 = 0x01;
pub const EV_REL: u32 = 0x02;
pub const EV_ABS: u32 = 0x03;
/// The key codes go up to KEY_MAX (0x2ff): the mask has one bit for each.
const KEY_BITS: usize = 0x300;

/// `struct input_mask` of linux/input.h: which codes of one event type a reader wants.
#[repr(C)]
struct InputMask {
    event_type: u32,
    codes_size: u32,
    codes_ptr: u64,
}
extern "C" {
    fn ioctl(fd: RawFd, request: std::os::raw::c_ulong, ...) -> i32;
}

/// A bit mask of `bits` bits with the given codes set (little-endian bytes, as the kernel reads them). The kernel wants
/// the size in whole machine words (8 bytes) and refuses anything else with EINVAL, so it is rounded up with zeros.
pub fn mask_with(bits: usize, codes: &[u16]) -> Vec<u8> {
    let mut mask = vec![0u8; bits.div_ceil(64) * 8];
    for &code in codes {
        mask[usize::from(code) / 8] |= 1 << (code % 8);
    }
    mask
}

/// Every key and button code.
pub fn every_key_mask() -> Vec<u8> {
    vec![0xff; KEY_BITS / 8]
}

/// Tells the kernel which codes of `event_type` this reader of `fd` wants; the others are not queued for it, and do not
/// wake its poll(). The error is the kernel's refusal (a kernel older than 4.4).
pub fn set_event_mask(fd: RawFd, event_type: u32, codes: &[u8]) -> std::io::Result<()> {
    let mask = InputMask {
        event_type,
        codes_size: codes.len() as u32,
        codes_ptr: codes.as_ptr() as u64,
    };
    // SAFETY: `mask` and the bytes it points to live for the whole call; the ioctl only reads them.
    let result = unsafe { ioctl(fd, EVIOCSMASK, &mask as *const InputMask) };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ioctl_number_is_the_kernels() {
        // _IOW('E', 0x93, 16 bytes): direction write (1) << 30, size << 16, type 'E' << 8, number 0x93
        assert_eq!(
            EVIOCSMASK,
            (1 << 30) | (16 << 16) | (std::os::raw::c_ulong::from(b'E') << 8) | 0x93
        );
        assert_eq!(std::mem::size_of::<InputMask>(), 16);
    }

    #[test]
    fn masks_are_whole_words_with_the_codes_set() {
        assert!(every_key_mask().iter().all(|byte| *byte == 0xff));
        assert_eq!(every_key_mask().len() * 8, KEY_BITS);
        assert_eq!(
            every_key_mask().len() % 8,
            0,
            "the kernel refuses a mask that is not whole words"
        );
        assert_eq!(mask_with(0x40, &[0x02, 0x10]), vec![0x04, 0, 0x01, 0, 0, 0, 0, 0]);
    }
}
