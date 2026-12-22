# key-manip

Press one key, and every letter key types that key instead, until you press any other key.

A tiny Linux CLI tool written in Rust (with no dependencies) which talks directly to the kernel's input system.

## Example

```
$ ./script.sh
Type key to map...
                         <- you press 5
Key mapped: 5...
Waiting for termination...
                         <- you type "hello" and get "55555"
                         <- you press Space
Finished
```

- **Target key:** a letter, digit, punctuation key, arrow or Space. Anything else (Ctrl, Shift, Alt, Super, Enter, Backspace, Esc, F-keys...) is refused with `Key not allowed to map: <key>`.
- **Remapped:** the 26 letter keys, by physical position, so it works the same on any layout.
- **Stop:** press any non-letter key, modifiers included. That key is swallowed, not typed.
- **Keyboards:** every connected keyboard is used, so you can mix them.
- **Key names** in the messages follow a UK layout. On a US layout two of them differ: the `\` key (above Enter) shows as `#`, and the key next to Left Shift shows as `\` (most US keyboards don't have it).

## Requirements

- Linux
- A Rust toolchain (`cargo`)
- `setcap` and `getcap` (package `libcap`, usually already installed)
- sudo rights, needed once per build (see below)

## Usage

```sh
[Clone the repo and `cd` there]
./script.sh
```

`script.sh` builds the release binary, gives it permission to read keyboards (sudo asks for your password only after a rebuild), and runs it.

If anything goes wrong, killing the process is always safe: the kernel releases the keyboards and removes the virtual one automatically.

## How it works

All of it is in [`src/main.rs`](src/main.rs).

1. **Find keyboards.** Each `/dev/input/eventN` is asked which keys it has (`EVIOCGBIT`). Devices with all the letters and Space count as keyboards. Mice, power buttons and webcams don't.
2. **Create a virtual keyboard** through `/dev/uinput`. Events written to it reach the desktop as if typed on real hardware.
3. **Wait until no key is held** (`EVIOCGKEY`). Otherwise the Enter that started the program would never be seen as released, and it would repeat forever.
4. **Grab the keyboards** (`EVIOCGRAB`). From now on only this program receives their events, and the desktop sees nothing from them.
5. **Read and rewrite.** One thread per keyboard reads raw 24-byte `input_event` structs and passes key events to the main loop. The first press picks the target. After that, every letter press or release becomes a target press or release on the virtual keyboard, followed by `SYN_REPORT`. Overlapping keystrokes from fast typing are handled.
6. **Give everything back.** On the stop key, it waits for all keys to be released, ungrabs the keyboards and destroys the virtual device.

There are no crates: `ioctl()` is declared by hand (`unsafe extern "C"`), and the ioctl numbers and struct layouts come from `<linux/input.h>` and `<linux/uinput.h>`.

### Why no sudo at runtime?

`/dev/input/event*` is normally readable only by root. Instead of running the whole program as root, `script.sh` gives this one binary the `cap_dac_override` capability ("ignore file permissions"):

```sh
sudo setcap cap_dac_override+ep target/release/key-manip
```

Rebuilding replaces the binary and drops the capability, which is why sudo asks again only after a rebuild. Writing to `/dev/uinput` is often already allowed for the logged-in user. If it isn't on your system, the same capability covers it.

> **Note:** a binary with this capability can read any file, including every keystroke. Only grant it to code you have read and built yourself.

## License

[MIT](LICENSE) © ScriptLuck
