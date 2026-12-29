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
  server. [What the app knows and keeps](PRIVACY.md).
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

If they do not find each other (some networks keep computers apart), choose *Show This
Mac's Address* on the Mac and *Enter an Address* on the PC.

Press **Ctrl+Alt+Space** (Ctrl+Option+Space on the Mac) to send *that* keyboard
and pointer to the other computer. Press it again on the same keyboard to come back.

The icon is faint when there is no connection, solid when there is, and becomes a
colored tile while you are controlling the other computer. Click it for the panel.
The gear there leads to the speeds, the Ctrl and Command swap, starting at login and
quitting. The hotkey is in the settings file.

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

## Build it yourself

You need [Rust](https://rustup.rs).

- **Windows:** `cargo build --release`, then start `target\release\abrakeydabra.exe`.
- **Mac:** `scripts/bundle-mac.sh` makes `dist/Abrakeydabra.app`. Such a build must be
  allowed under *Accessibility* and paired again after every rebuild.

More about building, testing and trying the design in a browser is in
[CONTRIBUTING.md](CONTRIBUTING.md).

## Not there yet

- Windows admin windows, UAC prompts and the lock screen
- Keys typed on the Mac while a Mac password field is active
- Brightness and media keys, three-finger gestures, pinch
- Installers, more than two machines

## Take part

Bug reports, ideas and pull requests are welcome. Trying it on more keyboards, mice and
Windows versions helps most right now. Start with [CONTRIBUTING.md](CONTRIBUTING.md);
[docs/how-it-works.md](docs/how-it-works.md) explains how it is built and why.

Found a security problem? [Report it privately](SECURITY.md).

## License

[MIT](LICENSE). The Windows app contains the [Inter](https://rsms.me/inter/) typeface,
under the [SIL Open Font License](https://openfontlicense.org).

Abrakeydabra is an independent project. Mac and macOS are trademarks of Apple Inc. Windows is
a trademark of Microsoft Corporation. Neither company made, approved or sponsored it.
