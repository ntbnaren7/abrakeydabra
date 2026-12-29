# Privacy

Abrakeydabra sends nothing to us. There is no account, no server of ours, and nothing that
counts what you do.

Updated December 29, 2026

## What the app works with

**What you type and click.** While you control the other computer, your key presses, clicks
and pointer movements go straight to it over your network, encrypted. Neither computer saves
or logs them.

**The name of your computer.** So that your computers can find each other, the app announces
the computer's name, its system and a public key on your local network. Anyone on that
network can see this. It stops once the two are connected, until you look for another
computer.

**Local network addresses.** The app needs the address of the other computer, such as
192.168.1.20, to reach it. It does not read the name or the password of your Wi-Fi.

**Updates.** The app never looks for them by itself. When you press *Check for Updates*, it
asks GitHub for the latest version, and on a Mac it can download it from there. As with any
download, GitHub then sees your internet address.

## What stays on your computer

Your settings, the last address of the other computer, and the pairing. The pairing is a
secret key, together with the other computer's name and public key. It is in your keychain on
a Mac, and in a file encrypted for your account on Windows.

The app also writes a log with messages such as "connected". It can contain the names of your
computers, never what you type. It keeps the latest messages, about half a megabyte at most.

**How to remove it.** Choose *Forget* in the settings to remove the pairing. For the rest,
delete the folder `abrakeydabra` in `~/Library/Application Support` on a Mac, or in
`%APPDATA%` on Windows.

## Other companies

**Microsoft.** On Windows, the panel is drawn by WebView2, a part of Windows. Depending on
your Windows settings, it may send diagnostic data to Microsoft. We don't receive it.

**GitHub.** Downloads, updates, source code and bug reports are on GitHub, under
[its privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).
Bug reports are public.

## Changes and questions

If anything here changes, so does the date at the top. Earlier versions stay in this file's
history. For questions about privacy, write to
[community.naren1308@gmail.com](mailto:community.naren1308@gmail.com).
