//! The real keyboards, in the order we use them: find them all, wait until no
//! key is held, grab them so the desktop stops seeing their events, read
//! those events ourselves, and ungrab them at the end. The keys we type
//! instead go out through the virtual keyboard, see virtual_keyboard.rs.

use std::fs::{self, File};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::raw::c_int;
use std::sync::{Arc, mpsc};
use std::thread::sleep;
use std::time::Duration;

use crate::kernel::*;
use crate::keys::{SPACE, is_letter};
use crate::virtual_keyboard::VIRTUAL_NAME;

// Is bit `n` set in a kernel bitmap? Bitmaps are arrays of bytes, lowest
// bit first: key code 30 is bit 6 of byte 3.
fn has_bit(bits: &[u8], n: u16) -> bool {
    bits[n as usize / 8] >> (n % 8) & 1 == 1
}

// Find every keyboard: look at each /dev/input/eventN, ask the kernel which
// keys the device has (EVIOCGBIT), and keep it if it has all the letters
// and Space. Mice, power buttons, webcams etc. don't, so they are skipped.
// Our own virtual keyboard (from an earlier or parallel run) is skipped too.
pub fn find_keyboards() -> Result<Vec<File>, String> {
    let mut paths: Vec<_> = fs::read_dir("/dev/input")
        .map_err(|e| format!("cannot list /dev/input: {e}"))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("event")))
        .collect();
    paths.sort();

    let mut keyboards = Vec::new();
    let mut last_error = None;
    for path in paths {
        let file = match File::open(&path) {
            Ok(f) => f,
            Err(e) => {
                last_error = Some(format!("cannot open {}: {e}", path.display()));
                continue;
            }
        };
        let fd = file.as_raw_fd();
        let mut keys = [0u8; 96];
        let mut name = [0u8; 256];
        if unsafe { ioctl(fd, EVIOCGBIT_KEY_96, keys.as_mut_ptr()) } < 0
            || unsafe { ioctl(fd, EVIOCGNAME_256, name.as_mut_ptr()) } < 0
        {
            continue;
        }
        let name = String::from_utf8_lossy(name.split(|&b| b == 0).next().unwrap_or(&[]));
        let is_keyboard = (0..256).filter(|&c| is_letter(c)).all(|c| has_bit(&keys, c))
            && has_bit(&keys, SPACE);
        if is_keyboard && name != VIRTUAL_NAME {
            keyboards.push(file);
        }
    }

    if keyboards.is_empty() {
        return Err(last_error.unwrap_or_else(|| "no keyboard found in /dev/input".into()));
    }
    Ok(keyboards)
}

// Wait until no key on any keyboard is held. Grabbing or releasing one while
// a key is down confuses the desktop: it sees a press with no release (or
// the other way round), and a stuck Enter would repeat forever. So we wait
// for the Enter that started us to come up, and the stop key at the end.
pub fn wait_until_all_released(keyboards: &[Arc<File>]) -> Result<(), String> {
    let mut held = [0u8; 96];
    loop {
        let mut any_held = false;
        for kb in keyboards {
            check(unsafe { ioctl(kb.as_raw_fd(), EVIOCGKEY_96, held.as_mut_ptr()) }, "EVIOCGKEY")?;
            any_held |= held.iter().any(|&byte| byte != 0);
        }
        if !any_held {
            return Ok(());
        }
        sleep(Duration::from_millis(10));
    }
}

// Grab a keyboard: from now on only we receive its events.
pub fn grab(keyboard: &File) -> Result<(), String> {
    check(unsafe { ioctl(keyboard.as_raw_fd(), EVIOCGRAB, 1 as c_int) }, "EVIOCGRAB")
}

// Give a grabbed keyboard back to the desktop.
pub fn ungrab(keyboard: &File) -> Result<(), String> {
    check(unsafe { ioctl(keyboard.as_raw_fd(), EVIOCGRAB, 0 as c_int) }, "EVIOCGRAB release")
}

// One thread per keyboard: each waits for its device's events and passes
// the key events on through a channel, so the main loop sees the keys of
// all keyboards in the order they happen, one at a time.
pub fn read_keys(keyboard: Arc<File>, keys: mpsc::Sender<Event>) {
    let mut buf = [0u8; EVENT_SIZE * 64];
    // One read returns one or more whole events, never a partial one. It
    // fails when the keyboard is unplugged, which simply ends this thread.
    while let Ok(n) = (&*keyboard).read(&mut buf) {
        for chunk in buf[..n].chunks_exact(EVENT_SIZE) {
            let ev = parse_event(chunk);
            // Pass on key events only: we skip e.g. EV_MSC scan codes and the
            // keyboard's own EV_SYN, as send_key adds its own SYN_REPORT.
            if ev.kind == EV_KEY && keys.send(ev).is_err() {
                return;
            }
        }
    }
}
