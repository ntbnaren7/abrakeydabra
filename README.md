<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/banner-dark.png">
    <img src="docs/pictures/banner-light.png" alt="Abrakeydabra. One keyboard. Both computers.">
  </picture>
</p>

<p align="center">
  <em>Say the magic word. Your keyboard’s on the other laptop.</em><br><br>
  <a href="https://github.com/ntbnaren7/abrakeydabra/releases"><b>Download</b></a> &nbsp;·&nbsp;
  <a href="#start">Start</a> &nbsp;·&nbsp;
  <a href="PRIVACY.md">Privacy</a> &nbsp;·&nbsp;
  <a href="docs/how-it-works.md">How it works</a> &nbsp;·&nbsp;
  <a href="CONTRIBUTING.md">Take part</a>
</p>

<br>

<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/card-connect-dark.png"><img src="docs/pictures/card-connect-light.png" width="240" alt="One click. They find each other. Compare a number, done."></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/card-switch-dark.png"><img src="docs/pictures/card-switch-light.png" width="240" alt="Both ways. Either keyboard works on the other computer."></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/card-private-dark.png"><img src="docs/pictures/card-private-light.png" width="240" alt="Private. Straight across your network. No account, no server."></picture>
</p>

<br>

## Start

**1. Open it on both computers**, on the same network.

| | First start | Then |
| --- | --- | --- |
| **Mac** | Move it to *Applications* and open it. Then *System Settings › Privacy & Security ›* **Open Anyway** | Allow *Accessibility* and your local network |
| **Windows** | **More info › Run anyway** | Find the icon next to the clock, maybe behind the `^` |

The Mac’s warning comes once, on the first start. To skip it, paste this into the Terminal instead of downloading. It checks the app’s certificate before it installs anything. Here is [the script](scripts/install-mac.sh).

```sh
curl -fsSL https://abrakeydabra.vercel.app/install | sh
```

**2. Click Connect** on either one, and compare the numbers. You do this once.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/pair-dark.png">
    <img src="docs/pictures/pair-light.png" width="680" alt="Pairing: both computers show the number 862 273, and each asks to confirm it.">
  </picture>
</p>

**3. Press Ctrl+Alt+Space** and you are on the other computer. The same keys bring you back.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/switch-dark.png">
    <img src="docs/pictures/switch-light.png" width="680" alt="The panel before and after a switch. First the silver Mac half is lit and holds the pointer. Then the blue PC half is lit and the same pointer is there.">
  </picture>
</p>

> [!NOTE]
> Both systems warn on the first start, because the app has no certificate from Apple or Microsoft: those cost money.
> Only open a download from this repository, or [build it yourself](#build).

## Good to know

<table>
  <tr><td><b>On a Mac keyboard</b></td><td>Alt is the Option key</td></tr>
  <tr><td><b>Shortcuts</b></td><td>Command and Ctrl trade places. You can turn that off</td></tr>
  <tr><td><b>The icon</b></td><td>Faint: not connected. Solid: connected. Colored: you are on the other computer</td></tr>
  <tr><td><b>The gear</b></td><td>Speeds, start at login, updates, quit</td></tr>
</table>

<details>
<summary><b>They do not find each other</b></summary>
<br>

- Some networks keep computers apart. Choose *Show This Mac’s Address* on the Mac and *Enter an Address* on the PC.
- If the Mac’s firewall is on, allow incoming connections for Abrakeydabra.

</details>

<details>
<summary><b>It stopped working after an update</b></summary>
<br>

After the step from 0.1.0 to a newer version, connect the two computers once more. From then on, the Mac keeps the connection when you update. Use *Check for Updates* behind the gear: on a Mac it installs the new version, on Windows it opens the download page.

If you build the app yourself, macOS takes each build for a new app, and you connect again each time. The old switch still looks on, but belongs to the old build. Quit Abrakeydabra, remove it with the minus button under *Accessibility*, and under *Input Monitoring* if it is there. Then open it and allow *Accessibility* again.

</details>

## Build

With [Rust](https://rustup.rs) installed:

```sh
scripts/bundle-mac.sh     # Mac: makes dist/Abrakeydabra.app
cargo build --release     # Windows: makes target\release\abrakeydabra.exe
```

There is also a terminal version, `abra pair` and `abra run`. [CONTRIBUTING.md](CONTRIBUTING.md) has the rest.

## Not there yet

- Windows admin windows, UAC prompts and the lock screen
- Typing from the Mac while one of its password fields is active
- Brightness and media keys, pinch, three-finger gestures
- Installers, and more than two computers

## Take part

This is an early version. Trying it on more keyboards, mice and Windows versions helps most.

[Report a bug](https://github.com/ntbnaren7/abrakeydabra/issues) &nbsp;·&nbsp; [Contribute](CONTRIBUTING.md) &nbsp;·&nbsp; [Report a security problem](SECURITY.md)

<br>

<p align="center">
  Made by <a href="https://naren7.me/">Naren A</a> &nbsp;·&nbsp; <a href="LICENSE">MIT License</a>
</p>
<p align="center"><sub>
  The Windows app contains the <a href="https://rsms.me/inter/">Inter</a> typeface, under the <a href="https://openfontlicense.org">SIL Open Font License</a>.<br>
  Independent project. Mac and macOS are trademarks of Apple Inc., Windows of Microsoft Corporation. Neither made, approved or sponsored it.
</sub></p>
