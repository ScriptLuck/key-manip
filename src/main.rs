//! key-manip: press one key, and from then on every letter key types that
//! key instead, until you press any non-letter key.
//!
//! How it works: we "grab" every keyboard (/dev/input/eventN) so the
//! desktop stops receiving their events, read them ourselves, and type the
//! replacement through a virtual keyboard we create with /dev/uinput.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::raw::{c_int, c_ulong};
use std::process::exit;
use std::sync::{Arc, mpsc};
use std::thread::{self, sleep};
use std::time::Duration;

// The name our virtual keyboard gets, so we never mistake it for a real one.
const VIRTUAL_NAME: &str = "key-manip virtual keyboard";

// ioctl() is how programs send device-specific commands to the kernel. It
// lives in the C library that Rust's std already links, so declaring it is
// enough: no crate needed. It is variadic: the third argument's type
// depends on the request (an int for some, a pointer to a buffer for others).
unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

// ioctl request numbers, from <linux/input.h> and <linux/uinput.h>. Each one
// packs four things: direction (read/write), argument size in bytes, a type
// letter ('E' = evdev, 'U' = uinput) and a command number. In C they are
// macros like _IOW('E', 0x90, int); here they are precomputed for Linux.
const EVIOCGRAB: c_ulong = 0x4004_4590; // 1 = only we get this device's events, 0 = give back
const EVIOCGKEY_96: c_ulong = 0x8060_4518; // fill a 96-byte bitmap: one bit per held key
const EVIOCGBIT_KEY_96: c_ulong = 0x8060_4521; // fill a 96-byte bitmap: one bit per key it HAS
const EVIOCGNAME_256: c_ulong = 0x8100_4506; // copy the device name (up to 256 bytes)
const UI_SET_EVBIT: c_ulong = 0x4004_5564; // virtual device: allow one event type
const UI_SET_KEYBIT: c_ulong = 0x4004_5565; // virtual device: allow one key code
const UI_DEV_SETUP: c_ulong = 0x405c_5503; // virtual device: set name and ids
const UI_DEV_CREATE: c_ulong = 0x5501; // virtual device: make it appear
const UI_DEV_DESTROY: c_ulong = 0x5502; // virtual device: remove it

// Event types and key states, from <linux/input-event-codes.h>.
const EV_SYN: u16 = 0; // "end of a batch of events"
const EV_KEY: u16 = 1; // a key went down or up
const SYN_REPORT: u16 = 0;
const RELEASED: i32 = 0;
const PRESSED: i32 = 1; // (2 means auto-repeat: we ignore it, the desktop repeats keys itself)

// Every event the kernel sends or accepts is a 24-byte `struct input_event`:
//   bytes  0..16  timestamp (seconds + microseconds, 8 bytes each)
//   bytes 16..18  type   (EV_KEY, EV_SYN, ...)
//   bytes 18..20  code   (which key: KEY_A is 30, KEY_SPACE is 57, ...)
//   bytes 20..24  value  (for keys: 0 released, 1 pressed, 2 repeat)
const EVENT_SIZE: usize = 24;

struct Event {
    kind: u16,
    code: u16,
    value: i32,
}

fn parse_event(b: &[u8]) -> Event {
    Event {
        kind: u16::from_ne_bytes([b[16], b[17]]),
        code: u16::from_ne_bytes([b[18], b[19]]),
        value: i32::from_ne_bytes([b[20], b[21], b[22], b[23]]),
    }
}

// Key codes name physical positions, not characters: the kernel numbers the
// QWERTY rows left to right (Q=16.., A=30.., Z=44..). So on any layout these
// three ranges are "the letter keys".
fn is_letter(code: u16) -> bool {
    matches!(code, 16..=25 | 30..=38 | 44..=50)
}

// Keys that may be picked as the replacement: letters, digits, punctuation,
// Space and the arrows. Everything else (modifiers, Enter, Esc, F-keys...)
// is refused.
fn is_allowed(code: u16) -> bool {
    is_letter(code)
        || matches!(code,
            2..=13                                 // 1-9, 0, - and =
            | 26 | 27 | 39 | 40 | 41 | 43 | 51..=53 // [ ] ; ' ` # , . /
            | 86                                   // \ next to Z (UK keyboards)
            | 57                                   // Space
            | 103 | 105 | 106 | 108)               // Up, Left, Right, Down (Arrows)
}

// Key names for the messages, indexed by key code (KEY_ESC is 1, KEY_1 is 2,
// ...). The kernel numbers keys in roughly physical order, row by row, so
// each line below is a stretch of the keyboard. Keys that type a character
// are named by it on a UK layout (US differs: 43 is \, 86 is missing or <).
// "" means a rare key without a name here.
#[rustfmt::skip]
const KEY_NAMES: [&str; 128] = [
    "", "Esc", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "=", "Backspace", "Tab", // 0-15
    "Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]", "Enter", "Left Ctrl",          // 16-29
    "A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'", "`", "Left Shift", "#",             // 30-43
    "Z", "X", "C", "V", "B", "N", "M", ",", ".", "/", "Right Shift", "Numpad *",               // 44-55
    "Left Alt", "Space", "Caps Lock", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", // 56-68
    "Num Lock", "Scroll Lock", "Numpad 7", "Numpad 8", "Numpad 9", "Numpad -",                // 69-74
    "Numpad 4", "Numpad 5", "Numpad 6", "Numpad +", "Numpad 1", "Numpad 2", "Numpad 3",       // 75-81
    "Numpad 0", "Numpad .", "", "", "\\", "F11", "F12", "", "", "", "", "", "", "",           // 82-95
    "Numpad Enter", "Right Ctrl", "Numpad /", "Print Screen", "Right Alt", "",                // 96-101
    "Home", "Up Arrow", "Page Up", "Left Arrow", "Right Arrow", "End", "Down Arrow",         // 102-108
    "Page Down", "Insert", "Delete", "", "Mute", "Volume Down", "Volume Up", "Power",         // 109-116
    "Numpad =", "Numpad +/-", "Pause", "", "", "", "", "", "Left Win", "Right Win", "Menu",    // 117-127
];

fn key_name(code: u16) -> String {
    match KEY_NAMES.get(code as usize) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => format!("key code {code}"),
    }
}

// ioctl() returns -1 on failure and leaves the reason in errno, which
// io::Error::last_os_error() reads for us.
fn check(ret: c_int, what: &str) -> Result<(), String> {
    if ret < 0 {
        Err(format!("{what} failed: {}", io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

// Create a virtual keyboard. Anything we write to /dev/uinput afterwards
// reaches the desktop as if typed on a real keyboard. We create it at start,
// before you pick a key, so the desktop has time to notice the new device.
fn create_virtual_keyboard() -> Result<File, String> {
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
fn send_key(out: &mut File, code: u16, value: i32) -> Result<(), String> {
    let mut buf = [0u8; EVENT_SIZE * 2];
    buf[16..18].copy_from_slice(&EV_KEY.to_ne_bytes());
    buf[18..20].copy_from_slice(&code.to_ne_bytes());
    buf[20..24].copy_from_slice(&value.to_ne_bytes());
    buf[40..42].copy_from_slice(&EV_SYN.to_ne_bytes());
    buf[42..44].copy_from_slice(&SYN_REPORT.to_ne_bytes());
    out.write_all(&buf).map_err(|e| format!("cannot write to /dev/uinput: {e}"))
}

// Is bit `n` set in a kernel bitmap? Bitmaps are arrays of bytes, lowest
// bit first: key code 30 is bit 6 of byte 3.
fn has_bit(bits: &[u8], n: u16) -> bool {
    bits[n as usize / 8] >> (n % 8) & 1 == 1
}

// Find every keyboard: look at each /dev/input/eventN, ask the kernel which
// keys the device has (EVIOCGBIT), and keep it if it has all the letters
// and Space. Mice, power buttons, webcams etc. don't, so they are skipped.
// Our own virtual keyboard (from an earlier or parallel run) is skipped too.
fn find_keyboards() -> Result<Vec<File>, String> {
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
            && has_bit(&keys, 57);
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
fn wait_until_all_released(keyboards: &[Arc<File>]) -> Result<(), String> {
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

// One thread per keyboard: each waits for its device's events and passes
// the key events on through a channel, so the main loop sees the keys of
// all keyboards in the order they happen, one at a time.
fn read_keys(keyboard: Arc<File>, keys: mpsc::Sender<Event>) {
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

enum Outcome {
    Finished,
    NotAllowed(u16),
}

// The main loop: take key events from the grabbed keyboards, pick the target
// key from the first press, then turn every letter into that key until a
// non-letter key is pressed. Nothing reaches the desktop except what we send.
fn remap(keys: mpsc::Receiver<Event>, out: &mut File) -> Result<Outcome, String> {
    let mut target: Option<u16> = None;
    // Letters currently held, so overlapping keystrokes (pressing the next
    // letter before releasing the previous one, as in fast typing) work:
    // the target key goes up only when the last held letter is released.
    let mut held = [false; 256];
    let mut target_down = false;

    loop {
        let ev = keys.recv().map_err(|_| "all keyboards were disconnected".to_string())?;

        // Step 1: no target yet, so the first press picks it.
        let Some(t) = target else {
            if ev.value == PRESSED {
                if !is_allowed(ev.code) {
                    return Ok(Outcome::NotAllowed(ev.code));
                }
                target = Some(ev.code);
                println!("Key mapped: {}\nWaiting for termination...", key_name(ev.code));
            }
            continue;
        };

        // Step 2: letters become the target key; any other key press stops us.
        if is_letter(ev.code) {
            let i = ev.code as usize;
            if ev.value == PRESSED {
                // Already down from a previous letter: lift it first,
                // or the second press would not type a new character.
                if target_down {
                    send_key(out, t, RELEASED)?;
                }
                send_key(out, t, PRESSED)?;
                target_down = true;
                held[i] = true;
            } else if ev.value == RELEASED && held[i] {
                held[i] = false;
                if target_down && !held.contains(&true) {
                    send_key(out, t, RELEASED)?;
                    target_down = false;
                }
            }
        } else if ev.value == PRESSED {
            // The stop key is swallowed: we simply never forward it.
            if target_down {
                send_key(out, t, RELEASED)?;
            }
            return Ok(Outcome::Finished);
        }
    }
}

fn run() -> Result<Outcome, String> {
    println!("Type key to map...");

    // Opening keyboards needs more rights than a normal user has; script.sh
    // grants this binary exactly that, see the comment there. We look for
    // keyboards before creating our virtual one, so it can't be among them.
    let keyboards: Vec<Arc<File>> = find_keyboards()?.into_iter().map(Arc::new).collect();
    let mut out = create_virtual_keyboard()?;

    wait_until_all_released(&keyboards)?;
    let (sender, receiver) = mpsc::channel();
    for kb in &keyboards {
        check(unsafe { ioctl(kb.as_raw_fd(), EVIOCGRAB, 1 as c_int) }, "EVIOCGRAB")?;
        let (kb, sender) = (Arc::clone(kb), sender.clone());
        thread::spawn(move || read_keys(kb, sender));
    }
    drop(sender); // only the threads hold senders now, see the recv() error in remap

    let outcome = remap(receiver, &mut out);

    // Give the keyboards back once the last key (the stop key) is released.
    // If we crash or get killed instead, the kernel does all of this itself
    // when our files close: the grabs end and the virtual keyboard vanishes.
    wait_until_all_released(&keyboards)?;
    for kb in &keyboards {
        check(unsafe { ioctl(kb.as_raw_fd(), EVIOCGRAB, 0 as c_int) }, "EVIOCGRAB release")?;
    }
    check(unsafe { ioctl(out.as_raw_fd(), UI_DEV_DESTROY) }, "UI_DEV_DESTROY")?;
    outcome
}

fn main() {
    match run() {
        Ok(Outcome::Finished) => println!("Finished"),
        Ok(Outcome::NotAllowed(code)) => {
            println!("Key not allowed to map: {}", key_name(code));
            exit(1);
        }
        Err(e) => {
            eprintln!("key-manip: {e}");
            exit(1);
        }
    }
}
