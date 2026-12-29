<p align="center"><img src="ui/logo.svg" alt="" width="112"></p>
<h1 align="center">Abrakeydabra</h1>
<p align="center"><em>Say the magic word. Your keyboard's on the other laptop.</em></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/switch-dark.png">
    <img src="docs/pictures/switch-light.png" width="720" alt="The panel before and after a switch. First the silver Mac half is lit and holds the pointer. Then the blue PC half is lit and the same pointer is there.">
  </picture>
</p>

Use either laptop's keyboard and trackpad or mouse on the other. It works in both
directions between a Mac and a Windows PC. Press **Ctrl+Alt+Space**, or click the other
half, and your pointer crosses over.

- **Nothing to type in.** The computers find each other. Click *Connect*, check that both
  show the same number, done.
- **Private.** Everything goes straight from one to the other, encrypted. No account, no
  server.
- **Small.** One program in the menu bar or tray. Free and open source.

**Status: early.** It lives in the menu bar (Mac) and the tray (Windows). See
[what is missing](#not-there-yet).

## Use it

Open it on both computers, on the same network.

1. **Mac:** open `Abrakeydabra.app` from your Applications folder and allow it
   under *Accessibility* and *Input Monitoring*. macOS then asks about devices on
   your local network; allow that too.
2. **Windows:** start `Abrakeydabra.exe`. The icon may be hidden behind the `^`
   arrow next to the clock.
3. They find each other. Click **Connect** on either one. Both show a number. If it is
   the same, click **It Matches** there and **Allow** on the other. That is needed once.
   After that they connect by themselves.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/pair-dark.png">
    <img src="docs/pictures/pair-light.png" width="720" alt="Pairing: both computers show the number 862 273, and each asks to confirm it.">
  </picture>
</p>

If they do not find each other (some networks keep computers apart), choose *Show this
Mac's address* on the Mac and *Enter an address* on the PC.

Press **Ctrl+Alt+Space** (Ctrl+Option+Space on the Mac) to send *that* keyboard
and pointer to the other computer. Press it again on the same keyboard to come back.

The icon is faint when there is no connection, solid when there is, and becomes a
colored tile while you are controlling the other computer. Click it for everything
else, including speeds, the Ctrl and Command swap, and starting at login. The hotkey
is in the settings file.

If the Mac's own firewall is on, allow incoming connections for Abrakeydabra.

There is also a terminal version, `abra pair` and `abra run`, if you build it yourself.
It has its own pairing, separate from the app's.

### The warning on first start

The app is not signed, because certificates cost money. Both systems warn about that:

- **Mac:** after the warning, open *System Settings > Privacy & Security*, scroll down
  and click **Open Anyway**.
- **Windows:** click **More info**, then **Run anyway**.

Only do this for a download from this repository, or build it yourself. After an update,
the Mac must be allowed under *Accessibility* and paired again.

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
*Accessibility* again after every rebuild, and paired again.

To build the Windows programs on a Mac:

```sh
brew install mingw-w64 && rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

Programs built this way also need `WebView2Loader.dll` next to them. It is in
`target/x86_64-pc-windows-gnu/release/build/webview2-com-sys/*/out/x64`. Builds made
on Windows do not need it.

**The panel.** Open `ui/index.html` in a browser. It shows the panel on a pretend Mac
and a pretend PC that react to each other. Refresh to see a change to `ui/panel.css` or
`ui/panel.js`; there is nothing to build. The app contains the same files.

**Two copies on one computer**, without giving either the keyboard. These switches do
not exist in release builds:

```sh
ABRA_CAPTURE=off ABRA_ROLE=listen ABRA_DIR=/tmp/a cargo run
ABRA_CAPTURE=off ABRA_ROLE=dial   ABRA_DIR=/tmp/b cargo run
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
- Installers, more than two machines

How and why it works: [docs/how-it-works.md](docs/how-it-works.md)

Found a security problem? [Report it privately](SECURITY.md).

## License

[MIT](LICENSE). The icons in the panel are from [Phosphor](https://phosphoricons.com), also MIT.
