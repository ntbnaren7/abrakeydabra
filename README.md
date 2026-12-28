# Abrakeydabra

*Say the magic word. Your keyboard's on the other laptop.*

Use either laptop's keyboard and trackpad or mouse on the other. Works in both
directions between a Mac and a Windows PC. One hotkey switches.

**Status: early.** Command line only. See [what is missing](#not-there-yet).

## Use it

Both machines must be on the same network.

1. **Mac:** `abra pair` shows an address and a code. The first `run` asks for
   the *Accessibility* and *Input Monitoring* permissions.
2. **Windows:** `abra pair <address>`, then type the code. Once only.
3. **Both:** `abra run`

Press **Ctrl+Alt+Space** (Ctrl+Option+Space on the Mac) to send *that* keyboard
and pointer to the other machine. Press it again on the same keyboard to come back.

Settings are in `config.toml`, whose location `pair` prints: hotkey, pointer and
scroll speed, and whether Ctrl and Cmd trade places. Restart after editing.

If the Mac's own firewall is on, allow incoming connections for `abra`.

## Build

```sh
cargo build --release                                  # for this machine
brew install mingw-w64                                 # once, to build the .exe on a Mac
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
cargo test --workspace
cargo test -p abrakeydabra -- --ignored                # also try real macOS input
```

## Not there yet

- Windows admin windows, UAC prompts and the lock screen
- Keys typed on the Mac while a Mac password field is active
- Brightness and media keys, three-finger gestures, pinch
- Menu bar and tray app, installers, automatic discovery, more than two machines

How and why it works: [docs/how-it-works.md](docs/how-it-works.md)
