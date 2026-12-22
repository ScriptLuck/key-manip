//! The virtual keyboard: a keyboard that exists only in software. The kernel
//! creates one for any program that asks through /dev/uinput, and the desktop
//! treats it like real hardware. While the real keyboards are grabbed (see
//! keyboards.rs), it is the only way for a key press to reach the desktop.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::raw::c_int;

use crate::kernel::*;

// The name our virtual keyboard gets, so we never mistake it for a real one.
pub const VIRTUAL_NAME: &str = "key-manip virtual keyboard";

// Create a virtual keyboard. Anything we write to /dev/uinput afterwards
// reaches the desktop as if typed on a real keyboard. We create it at start,
// before you pick a key, so the desktop has time to notice the new device.
pub fn create_virtual_keyboard() -> Result<File, String> {
    let dev = OpenOptions::new()
        .write(true)
        .open("/dev/uinput")
        .map_err(|e| format!("cannot open /dev/uinput: {e}"))?;
    let fd = dev.as_raw_fd();

    // Declare what it can send: key events, for codes 1-255 (every normal
    // keyboard key), so whichever key you pick is available.
    check(unsafe { ioctl(fd, UI_SET_EVBIT, EV_KEY as c_int) }, "UI_SET_EVBIT")?;
    for code in 1..=255 as c_int {
        check(unsafe { ioctl(fd, UI_SET_KEYBIT, code) }, "UI_SET_KEYBIT")?;
    }

    // struct uinput_setup (92 bytes): four 2-byte ids (bus, vendor, product,
    // version), an 80-byte name, and a 4-byte force-feedback count we leave 0.
    let mut setup = [0u8; 92];
    setup[0..2].copy_from_slice(&0x06u16.to_ne_bytes()); // bus 0x06 = BUS_VIRTUAL
    setup[8..8 + VIRTUAL_NAME.len()].copy_from_slice(VIRTUAL_NAME.as_bytes());
    check(unsafe { ioctl(fd, UI_DEV_SETUP, setup.as_ptr()) }, "UI_DEV_SETUP")?;
    check(unsafe { ioctl(fd, UI_DEV_CREATE) }, "UI_DEV_CREATE")?;
    Ok(dev)
}

// Type one key change on the virtual keyboard: the key event, then a
// SYN_REPORT, because the desktop applies events only once a batch is
// closed. Timestamps stay zero: the kernel fills them in.
pub fn send_key(out: &mut File, code: u16, value: i32) -> Result<(), String> {
    let mut buf = [0u8; EVENT_SIZE * 2];
    buf[16..18].copy_from_slice(&EV_KEY.to_ne_bytes());
    buf[18..20].copy_from_slice(&code.to_ne_bytes());
    buf[20..24].copy_from_slice(&value.to_ne_bytes());
    buf[40..42].copy_from_slice(&EV_SYN.to_ne_bytes());
    buf[42..44].copy_from_slice(&SYN_REPORT.to_ne_bytes());
    out.write_all(&buf).map_err(|e| format!("cannot write to /dev/uinput: {e}"))
}

// Remove the virtual keyboard: the desktop sees it being unplugged.
pub fn destroy_virtual_keyboard(dev: &File) -> Result<(), String> {
    check(unsafe { ioctl(dev.as_raw_fd(), UI_DEV_DESTROY) }, "UI_DEV_DESTROY")
}
