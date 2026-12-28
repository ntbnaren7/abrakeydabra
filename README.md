# Abrakeydabra

*Say the magic word. Your keyboard's on the other laptop.*

Use either laptop's keyboard and trackpad or mouse on the other. Works in both
directions between a Mac and a Windows PC. One hotkey switches.

**Status: early.** It lives in the menu bar (Mac) and the tray (Windows). See
[what is missing](#not-there-yet).

## Use it

Both computers must be on the same network. Do the Mac first.

1. **Mac:** open `Abrakeydabra.app` from your Applications folder and allow it
   under *Accessibility* and *Input Monitoring* when macOS asks. It then shows an
   address and a code.
2. **Windows:** start `Abrakeydabra.exe`, and enter that address and code. Once only.
   The icon may be hidden behind the `^` arrow next to the clock.

Press **Ctrl+Alt+Space** (Ctrl+Option+Space on the Mac) to send *that* keyboard
and pointer to the other computer. Press it again on the same keyboard to come back.

The wand is faint when there is no connection, solid when there is, and lights up
while you are controlling the other computer. Its menu has pairing, speeds, the
Ctrl and Command swap, and starting at login. The hotkey is in the settings file.

If the Mac's own firewall is on, allow incoming connections for Abrakeydabra.

There is also a terminal version: `abra pair`, `abra run`.

## Build

**On Windows.** You need [Rust](https://rustup.rs). Its installer also offers the
Microsoft C++ Build Tools, which are required. Then, in the cloned folder:

```powershell
cargo run --release            # builds and starts the tray app
```

The programs end up in `target\release`: `abrakeydabra.exe` (tray) and
`abra.exe` (terminal). Or skip building: every push to `main` is built by GitHub,
and the result is under *Actions > latest run > Abrakeydabra-windows*.

**On a Mac.**

```sh
scripts/bundle-mac.sh          # makes dist/Abrakeydabra.app
```

A Mac build without a Developer ID certificate must be allowed under
*Accessibility* again after every rebuild.

To build the Windows programs on a Mac:

```sh
brew install mingw-w64 && rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

**Tests.**

```sh
cargo test --workspace
cargo test -p abrakeydabra -- --ignored    # uses the real keyboard; hands off while it runs
cargo run --example icons                  # redraws the icons after a design change
```

## Not there yet

- Windows admin windows, UAC prompts and the lock screen
- Keys typed on the Mac while a Mac password field is active
- Brightness and media keys, three-finger gestures, pinch
- Installers, automatic discovery, more than two machines

How and why it works: [docs/how-it-works.md](docs/how-it-works.md)
