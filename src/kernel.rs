//! Talking to the Linux kernel. Keyboards are files under /dev/input: reading
//! one gives you key events, and ioctl() asks it questions or gives it
//! commands. This file has the raw pieces for that, copied from the kernel's C
//! headers: the ioctl numbers and the layout of an event. Nothing in here
//! knows what key-manip does with them.

use std::io;
use std::os::raw::{c_int, c_ulong};

// ioctl() is how programs send device-specific commands to the kernel. It
// lives in the C library that Rust's std already links, so declaring it is
// enough: no crate needed. It is variadic: the third argument's type
// depends on the request (an int for some, a pointer to a buffer for others).
unsafe extern "C" {
    pub fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

// ioctl request numbers, from <linux/input.h> and <linux/uinput.h>. Each one
// packs four things: direction (read/write), argument size in bytes, a type
// letter ('E' = evdev, 'U' = uinput) and a command number. In C they are
// macros like _IOW('E', 0x90, int); here they are precomputed for Linux.
pub const EVIOCGRAB: c_ulong = 0x4004_4590; // 1 = only we get this device's events, 0 = give back
pub const EVIOCGKEY_96: c_ulong = 0x8060_4518; // fill a 96-byte bitmap: one bit per held key
pub const EVIOCGBIT_KEY_96: c_ulong = 0x8060_4521; // fill a 96-byte bitmap: one bit per key it HAS
pub const EVIOCGNAME_256: c_ulong = 0x8100_4506; // copy the device name (up to 256 bytes)
pub const UI_SET_EVBIT: c_ulong = 0x4004_5564; // virtual device: allow one event type
pub const UI_SET_KEYBIT: c_ulong = 0x4004_5565; // virtual device: allow one key code
pub const UI_DEV_SETUP: c_ulong = 0x405c_5503; // virtual device: set name and ids
pub const UI_DEV_CREATE: c_ulong = 0x5501; // virtual device: make it appear
pub const UI_DEV_DESTROY: c_ulong = 0x5502; // virtual device: remove it

// Event types and key states, from <linux/input-event-codes.h>.
pub const EV_SYN: u16 = 0; // "end of a batch of events"
pub const EV_KEY: u16 = 1; // a key went down or up
pub const SYN_REPORT: u16 = 0;
pub const RELEASED: i32 = 0;
pub const PRESSED: i32 = 1; // (2 means auto-repeat: we ignore it, the desktop repeats keys itself)

// Every event the kernel sends or accepts is a 24-byte `struct input_event`:
//   bytes  0..16  timestamp (seconds + microseconds, 8 bytes each)
//   bytes 16..18  type   (EV_KEY, EV_SYN, ...)
//   bytes 18..20  code   (which key: KEY_A is 30, KEY_SPACE is 57, ...)
//   bytes 20..24  value  (for keys: 0 released, 1 pressed, 2 repeat)
pub const EVENT_SIZE: usize = 24;

pub struct Event {
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

pub fn parse_event(b: &[u8]) -> Event {
    Event {
        kind: u16::from_ne_bytes([b[16], b[17]]),
        code: u16::from_ne_bytes([b[18], b[19]]),
        value: i32::from_ne_bytes([b[20], b[21], b[22], b[23]]),
    }
}

// ioctl() returns -1 on failure and leaves the reason in errno, which
// io::Error::last_os_error() reads for us.
pub fn check(ret: c_int, what: &str) -> Result<(), String> {
    if ret < 0 {
        Err(format!("{what} failed: {}", io::Error::last_os_error()))
    } else {
        Ok(())
    }
}
