//! Which key is which. The kernel gives every key a number (its key code), and
//! this file answers the questions we have about them: is it a letter, does it
//! type the target key, may it be picked as the target, and what do we call it
//! in messages? The codes come from <linux/input-event-codes.h>.

pub const SPACE: u16 = 57;
pub const TAB: u16 = 15;
// Left Alt. Alt+Tab is the one combo we let through, so you can switch
// windows. When Alt goes down we can't know yet if Tab will follow, so we send
// nothing: a Tab press sends both, any other key stops the program, and so
// does releasing Alt without a Tab.
pub const ALT: u16 = 56;

// Key codes name physical positions, not characters: the kernel numbers the
// QWERTY rows left to right (Q=16.., A=30.., Z=44..). So on any layout these
// three ranges are "the letter keys".
pub fn is_letter(code: u16) -> bool {
    matches!(code, 16..=25 | 30..=38 | 44..=50)
}

// The "normal" keys, which all type the target key: letters, digits,
// punctuation and the arrows.
pub fn is_remapped(code: u16) -> bool {
    is_letter(code)
        || matches!(code,
            2..=13                                 // 1-9, 0, - and =
            | 26 | 27 | 39 | 40 | 41 | 43 | 51..=53 // [ ] ; ' ` # , . /
            | 86                                   // \ next to Z (UK keyboards)
            | 103 | 105 | 106 | 108)               // Up, Left, Right, Down (Arrows)
}

// Keys that may be picked as the target: the normal keys and Space (which
// still stops the program afterwards). Everything else (modifiers, Enter,
// Esc, F-keys...) is refused.
pub fn is_allowed(code: u16) -> bool {
    is_remapped(code) || code == SPACE
}

// Key names for the messages, indexed by key code (KEY_ESC is 1, KEY_1 is 2,
// ...). The kernel numbers keys in roughly physical order, row by row, so
// each line below is a stretch of the keyboard. Keys that type a character
// are named by it on a UK layout (US differs: 43 is \, 86 is missing or <).
// "" means a rare key without a name here.
#[rustfmt::skip]
pub const KEY_NAMES: [&str; 128] = [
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

pub fn key_name(code: u16) -> String {
    match KEY_NAMES.get(code as usize) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => format!("key code {code}"),
    }
}
