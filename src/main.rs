//! key-manip: press one key, and all the normal keys type that key instead,
//! until you press Space or a special key.
//!
//! How it works: we "grab" every keyboard (/dev/input/eventN) so the
//! desktop stops receiving their events, read them ourselves, and type the
//! replacement through a virtual keyboard we create with /dev/uinput.
//!
//! This file is the outline: set up, run the main loop, clean up. Start here,
//! then read remap.rs for what happens to each key.

mod alt_tab;
mod kernel;
mod keyboards;
mod keys;
mod remap;
mod virtual_keyboard;

use std::fs::File;
use std::process::exit;
use std::sync::{Arc, mpsc};
use std::thread;

use keyboards::{find_keyboards, grab, read_keys, ungrab, wait_until_all_released};
use keys::key_name;
use remap::{Outcome, remap};
use virtual_keyboard::{create_virtual_keyboard, destroy_virtual_keyboard};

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
        grab(kb)?;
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
        ungrab(kb)?;
    }
    destroy_virtual_keyboard(&out)?;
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
