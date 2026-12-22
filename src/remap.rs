//! The heart of the program: decide what each key press does. Key events from
//! the real keyboards come in through a channel, and the keys we want typed go
//! out through the virtual keyboard. The first press picks the target key,
//! and from then on every normal key types it, until a stop key ends the loop.

use std::fs::File;
use std::sync::mpsc;

use crate::alt_tab::{AltTab, AltTabResult};
use crate::kernel::{Event, PRESSED, RELEASED};
use crate::keys::{ALT, is_allowed, is_remapped, key_name};
use crate::virtual_keyboard::send_key;

pub enum Outcome {
    Finished,
    NotAllowed(u16),
}

// The main loop: take key events from the grabbed keyboards, pick the target
// key from the first press, then turn every normal key into that key until
// Space or a special key is pressed. Nothing reaches the desktop except what we send.
pub fn remap(keys: mpsc::Receiver<Event>, out: &mut File) -> Result<Outcome, String> {
    let mut target: Option<u16> = None;
    // Normal keys currently held, so overlapping keystrokes (pressing the
    // next key before releasing the previous one, as in fast typing) work:
    // the target key goes up only when the last held key is released.
    let mut held = [false; 256];
    let mut target_down = false;
    let mut alt_tab = AltTab::default();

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

        // Alt lifts the target key, or the desktop would see both held together.
        if ev.code == ALT && ev.value == PRESSED && target_down {
            send_key(out, t, RELEASED)?;
            target_down = false;
        }

        // Step 2: Alt+Tab passes through, normal keys become the target key,
        // any other key press stops us.
        let stop = match alt_tab.handle(&ev, out)? {
            AltTabResult::Handled => continue,
            AltTabResult::Stop => true,
            AltTabResult::NotOurs => ev.value == PRESSED && !is_remapped(ev.code),
        };
        if stop {
            // The stop key is swallowed: we simply never forward it.
            if target_down {
                send_key(out, t, RELEASED)?;
            }
            alt_tab.release(out)?;
            return Ok(Outcome::Finished);
        }

        if is_remapped(ev.code) {
            let i = ev.code as usize;
            if ev.value == PRESSED {
                // Already down from a previous key: lift it first,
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
        }
    }
}
