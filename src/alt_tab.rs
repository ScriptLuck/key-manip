//! Alt+Tab: the one key combo we let through, so you can switch windows while
//! the program runs. The main loop shows every key event to AltTab first, and
//! it answers with an AltTabResult: it handled the event, the program must
//! stop, or the event has nothing to do with Alt+Tab. It is a struct because
//! it has to remember, from one event to the next, which keys are down.

use std::fs::File;

use crate::kernel::{Event, PRESSED, RELEASED};
use crate::keys::{ALT, TAB};
use crate::virtual_keyboard::send_key;

// Alt+Tab state: is the real Alt held, and what is down on the virtual keyboard?
#[derive(Default)]
pub struct AltTab {
    held: bool,
    alt_sent: bool,
    tab_sent: bool,
}

pub enum AltTabResult {
    Handled,
    Stop,
    NotOurs,
}

impl AltTab {
    // Pass Alt+Tab on to the desktop, see ALT in keys.rs for the rules.
    pub fn handle(&mut self, ev: &Event, out: &mut File) -> Result<AltTabResult, String> {
        match (ev.code, ev.value) {
            (ALT, PRESSED) => self.held = true,
            (TAB, PRESSED) if self.held => {
                if !self.alt_sent {
                    send_key(out, ALT, PRESSED)?;
                    self.alt_sent = true;
                }
                send_key(out, TAB, PRESSED)?;
                self.tab_sent = true;
            }
            (TAB, RELEASED) if self.tab_sent => {
                send_key(out, TAB, RELEASED)?;
                self.tab_sent = false;
            }
            (ALT, RELEASED) if self.held => {
                if !self.alt_sent {
                    return Ok(AltTabResult::Stop); // Alt was pressed alone
                }
                self.release(out)?;
            }
            (_, PRESSED) if self.held => return Ok(AltTabResult::Stop), // Alt + another key
            _ => return Ok(AltTabResult::NotOurs),
        }
        Ok(AltTabResult::Handled)
    }

    // Lift whatever we sent and forget that Alt was held.
    pub fn release(&mut self, out: &mut File) -> Result<(), String> {
        if self.tab_sent {
            send_key(out, TAB, RELEASED)?;
        }
        if self.alt_sent {
            send_key(out, ALT, RELEASED)?;
        }
        *self = AltTab::default();
        Ok(())
    }
}
