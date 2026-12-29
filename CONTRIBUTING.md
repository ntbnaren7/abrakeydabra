# Contributing to Abrakeydabra

Thank you for helping. Reports, ideas, testing and code are all welcome, and you do not
need to know Rust for most of them.

- [Report a bug](#report-a-bug)
- [Suggest a change](#suggest-a-change)
- [Set up the project](#set-up-the-project)
- [Where things are](#where-things-are)
- [Try the design in a browser](#try-the-design-in-a-browser)
- [Run it](#run-it)
- [Test it](#test-it)
- [Send a pull request](#send-a-pull-request)
- [What a change should respect](#what-a-change-should-respect)

**Security problems** do not belong in public issues. See [SECURITY.md](SECURITY.md).

Please be kind and patient with each other. Criticize code, not people.

## Report a bug

Look through the [open issues](https://github.com/ntbnaren7/abrakeydabra/issues) first.
If it is new, open one and include:

- the version of the app, and of macOS and Windows
- which computer's keyboard you were using, and which one you were controlling
- what you did, what you expected and what happened instead
- the keyboard layout, if it is about a wrong key
- the end of the log: *Settings > Log* in the panel

The log contains the names of your computers. It never contains what you type. Read it
before you post it, and remove what you do not want to share.

## Suggest a change

For a small fix, just send a pull request. For a new feature, a new dependency or a
change to the design or the network protocol, open an issue first. That way nobody
spends a weekend on something that will not fit.

Good places to start are the list under
[Not there yet](README.md#not-there-yet) in the README, and trying the app with
hardware nobody has tested.

## Set up the project

You need [Rust](https://rustup.rs) (the current stable version) and Git.

**Windows:** the Rust installer also offers the Microsoft C++ Build Tools. They are
required.

**Mac:** you need the Xcode command line tools: `xcode-select --install`.

```sh
git clone https://github.com/ntbnaren7/abrakeydabra.git
cd abrakeydabra
cargo test --workspace
```

## Where things are

| Folder | What is in it |
| --- | --- |
| `crates/core` | Everything the two computers must agree on: keys, messages, encryption, who is in control. No system calls, so it can be tested anywhere |
| `crates/app` | The engine, discovery, pairing, settings and the code for each system (`src/platform`) |
| `crates/app/src/bin/abrakeydabra` | The menu bar and tray app |
| `crates/app/src/bin/abra.rs` | The terminal version |
| `ui` | The panel, and a page to try it in a browser |
| `docs` | [How it works](docs/how-it-works.md), and why it was built that way |

Read the section of [how-it-works.md](docs/how-it-works.md) about the part you want to
change. Many odd-looking lines are there because a system behaves oddly.

## Try the design in a browser

Open `ui/index.html`. There is nothing to install or build. It shows the panel on a
pretend Mac and a pretend PC that react to each other, with every situation in the bar
on top. Change `ui/panel.css` or `ui/panel.js` and refresh. The app contains the same
files.

## Run it

**Windows**

```powershell
cargo run                      # the tray app
cargo build --release          # programs in target\release
```

**Mac**

```sh
scripts/bundle-mac.sh          # makes dist/Abrakeydabra.app
```

macOS ties permissions to the exact build. After a rebuild, allow the app under
*Accessibility* again and pair again.

**Two copies on one computer**, without giving either the keyboard. This way you can
work on pairing and the panel with a single computer. These switches do not exist in
release builds.

```sh
ABRA_CAPTURE=off ABRA_ROLE=listen ABRA_DIR=/tmp/a cargo run
ABRA_CAPTURE=off ABRA_ROLE=dial   ABRA_DIR=/tmp/b cargo run
```

**Windows programs from a Mac**

```sh
brew install mingw-w64 && rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

These need `WebView2Loader.dll` next to them. It is in
`target/x86_64-pc-windows-gnu/release/build/webview2-com-sys/*/out/x64`.

## Test it

Run these before you send something:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

If you changed how input is read or sent, also run the test that uses the real keyboard
and pointer. Keep your hands off both while it runs:

```sh
cargo test -p abrakeydabra --lib -- --ignored
```

On a Windows PC, [one script](docs/check-windows.md) runs all of this and measures memory,
processor and delay. The same page lists what to try by hand with a Mac next to it.

After a change to the logo, `cargo run --example icons` redraws the icon files.

GitHub runs the checks on Windows for every pull request, including real input and a
click through the tray app. It does not run them on a Mac, so say in the pull request
whether you tried it on one.

## Send a pull request

1. Fork the repository and make a branch from `main`.
2. Keep it to one subject. Two fixes are two pull requests.
3. Add a test if the behavior can be tested without real hardware.
4. Update the README or `docs/how-it-works.md` if what they say is no longer true.
5. Write commit messages that say what changes for the user or the code, such as "Keep
   the panel in place when other icons move". Explain why in the body if it is not
   obvious.
6. In the pull request, say what you tested and on which systems. "Not tested on
   Windows" is a fine thing to write; leaving it out is not. For a change you can see,
   add a picture in light and dark.

Someone will review it. This is a spare-time project, so it can take a while. A friendly
reminder after two weeks is welcome.

## What a change should respect

- **Safe by default.** Typing and clicking on someone's computer takes trust. Nothing
  may connect without both sides confirming, and typed keys are never logged or stored.
- **Private.** No accounts, no servers, no statistics, nothing loaded from the internet.
- **Both systems.** A feature works on Mac and Windows, or the docs say why not.
- **Few dependencies.** Each one is code people must trust with their keyboard.
- **A quiet design.** One blue button per view at most, words before icons, short
  movements. No new icon if a word will do.
- **Plain words.** In the app, the docs and comments. A comment says why, not what.

## License

By contributing, you agree that your work is published under the [MIT license](LICENSE)
of this project. Only send code you wrote or that has a compatible license, and say
where it comes from.
