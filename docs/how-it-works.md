# How Abrakeydabra works, and why it is built this way

Read this next to the code. Each section names the file it explains.

```text
 Mac                                                    Windows
 ┌───────────────────────────┐                    ┌───────────────────────────┐
 │ event tap  (platform/mac) │                    │ SendInput (platform/windows)
 │    │ "A was pressed"      │                    │    ▲                      │
 │ Router: here or there?    │                    │ Applier: held keys ->     │
 │    │                      │                    │    ▲      press / release │
 │ writer thread ── encrypt ─┼──── TCP, Wi-Fi ────┼─ decrypt ── reader thread │
 └───────────────────────────┘                    └───────────────────────────┘
        and the same thing in the other direction, at the same time
```

Both machines run the same program. Neither is "the server".

## 1. Capturing input

**What an OS does with a key press.** The keyboard reports to a driver, the
driver tells the window system, and the window system tells the focused app. Both
systems let a program stand in that path, see each event, and drop it.

| | macOS | Windows |
|---|---|---|
| Mechanism | `CGEventTap` | `SetWindowsHookEx` with `WH_KEYBOARD_LL` and `WH_MOUSE_LL` |
| To drop an event | return "drop" | return non-zero |
| Permission | Accessibility, Input Monitoring | none |
| If you are slow | the tap is switched off | the hook is skipped, then removed |

**The hook must be fast.** The whole computer's input waits for our answer. So
the hook only decides and queues; it never touches the network.

**Stopping the arrow.** Dropping a "mouse moved" event on a Mac does not stop
the arrow, because macOS moves it before telling anyone.
`CGAssociateMouseAndMouseCursorPosition(false)` disconnects hand from arrow. On
Windows the hook runs *before* the move, so dropping it is enough. That also
means Windows reports where the arrow would go, and we subtract where it is.

**Not capturing ourselves.** Injected input passes through the hooks too. Every
event we create carries a mark (`MAGIC`), and the hooks ignore marked events.
Otherwise one key press could bounce between the laptops forever.

*Rejected:* a kernel or DriverKit driver. It would see even password fields,
but needs special approval from Apple and an installer. *Also rejected:* a
focused window that simply receives keys. It avoids a permission when a Mac only
*sends*, but a Mac that also *receives* needs that permission anyway.

## 2. Deciding where input goes (`core/router.rs`)

Each keyboard has its own switch, and by default each stays on its own machine.
Two rules cover the hard cases:

**A release goes where its press went.** Hold Ctrl+Alt, tap Space, and we have
switched, but Ctrl and Alt are still physically down. If their releases went to
the other machine, this one would believe Ctrl is held forever. So the router
remembers a destination for each held key.

**The latest switch wins.** If the Mac is controlling Windows and you press the
hotkey on the Windows keyboard, the Mac lets go first. Otherwise each keyboard
would type on the opposite laptop.

A lost connection always returns input to its owner. If the program crashes, the
OS removes the hooks and does the same.

*A trap found while designing this:* releases can be missed. Press Win+L and the
lock screen hides them from us. The obvious fix is asking the OS what is really
held, but Windows does not record keys a hook swallowed, so it would report the
hotkey's own Ctrl+Alt as "up" and you could never switch back. Hence only
locally routed keys are checked.

## 3. What is sent (`core/protocol.rs`, `core/keys.rs`)

**Positions, not characters.** The key labelled A is `0x00` on a Mac and `0x1E`
on Windows. We send a neutral number: its USB HID code, which names a position.
The receiver applies its own layout. Tools that send characters must translate
them back into keys, which is where many layout bugs come from.

**All held keys, not single presses.** Each message says "these keys are down
now". The receiver compares that with the previous one. If the two ever
disagree, the next message repairs it, so a key cannot stay stuck. USB keyboards
do the same.

**Auto-repeat stays off the wire.** The receiver repeats a held key itself, at
its own configured speed, so an uneven network does not make typing uneven.

**Ctrl and Cmd trade places**, so the copy shortcut you know works on either
machine. A cost: Cmd+Tab becomes Ctrl+Tab. Use Option+Tab for Alt+Tab. You can
turn the swap off in the settings.

## 4. Getting there quickly (`core/session.rs`)

**TCP, not UDP.** This is the most debatable decision.

- *For TCP:* nothing is lost or reordered. Losing "key released" is far worse
  than being a few milliseconds late.
- *Against:* if one packet is lost, everything behind it waits.
- *Why it is fine for now:* Wi-Fi already resends lost packets itself, below TCP.
  When something does stall, waiting movements are added together, so the pointer
  catches up in one step.
- *How we will know:* the log prints typical and worst round-trip time every
  minute. If the worst is bad on real networks, the next step is QUIC, with
  movement sent unreliably and keys reliably.

**`TCP_NODELAY`.** TCP normally holds small writes back to batch them (Nagle's
algorithm). Every key press is a small write, so this must be off.

**Threads, not async.** Async Rust pays off with thousands of connections. We
have one, and the OS hooks need a dedicated thread regardless. Plain threads
joined by queues are easier to follow and keep the program under 1 MB.

**A known enemy: AWDL.** AirDrop makes a Mac's Wi-Fi briefly leave your
network's channel, which can cause stutter. If you see it, try turning AirDrop
off, or connect one laptop by cable.

## 5. Keeping it private (`core/secure.rs`)

You will type passwords through this, and the receiver obeys whatever arrives.
So two things matter: nobody can read it, and nobody else can send it.

We use **Noise**, the framework behind WireGuard, through the `snow` crate. The
rule in cryptography is never to invent your own; we only choose a handshake.

- **Pairing** (`XXpsk3`): the machines exchange public keys. Someone in the
  middle could swap in their own, so both sides must also prove they know the
  code you typed.
- **Later connections** (`KK`): each side already knows the other's key, and
  anyone else fails before being able to send a key press.

*Why is the code 16 characters and not 6 digits?* An attacker who records the
handshake can test codes on their own computer. A million is nothing; 80 random
bits is out of reach. A short code needs a different method (a PAKE), which may
be a good later improvement.

*Why not TLS?* It is built around certificates and authorities that vouch for
names. Two laptops that trust exactly one key do not need any of that.

**Why does Windows dial the Mac?** Opening a port on Windows raises a firewall
prompt; connecting outwards does not. It has nothing to do with who controls whom.

## 6. Injecting input

`CGEventPost` on macOS and `SendInput` on Windows. Details that matter:

- **Pointer acceleration.** The sending machine has already sped up fast
  movements. Windows would do it again to relative movement, so there we send an
  absolute position instead.
- **Double clicks.** Windows works them out itself. On macOS the event must say
  "this is click number 2", so we count.
- **Modifier flags.** On macOS every event must state which modifiers are held,
  or Cmd+C arrives as a plain C.
- **Display scaling.** Movement is sent in points, so it covers the same
  distance on a 100% and a 200% display.

## 7. The menu bar and tray app (`app/engine.rs`, `app/bin/abrakeydabra`)

**One engine, two front ends.** `engine.rs` does the work and reports a status.
The menu and the terminal command both sit on top of it. Neither contains any
connection logic, so they cannot drift apart.

**Two programs instead of one.** Windows decides *when a program is built*
whether it gets a terminal window. One that does would show an empty black window
behind the tray icon; one that does not cannot print. So there is `abrakeydabra`
for the tray and `abra` for the terminal.

**Libraries here, not in the input code.** Hooks are what this app is about, so
those are written directly against the OS. A menu is ordinary plumbing, so `tao`
(event loop) and `tray-icon` (icon and menu) handle it. *Rejected:* Tauri or
Electron, which bring a whole web view for what is a menu and three dialogs.

**Who owns which thread.** Both systems require menus to live on the main thread.
Input capture used to live there; now it has its own, so an open menu can never
delay your typing. Threads talk to the menu only by posting events to its loop.

**One network thread, one job at a time.** Pairing and staying connected both
need the port. Rather than locking it, a single thread does either one or the
other. A new job cancels the current one, by closing its socket if it is waiting.

**A lock file** stops a second copy from starting. Two copies would both grab
the keyboard. The OS releases the lock even after a crash.

**The icon is drawn by code** (`icon.rs`), so it is sharp at every size. On a Mac
it is a "template": pure black, which macOS recolors for light and dark menu bars.

**Asking for a code on Windows.** Windows has no ready-made text prompt, so the
dialog is described in memory in the same binary layout that .exe files use.

**Permissions and signatures.** macOS ties the Accessibility permission to an
app's signature. Without a paid Developer ID the signature is different for each
build, so a rebuilt app must be allowed again.

## 8. Limits set by the operating systems

- **Windows admin windows.** A normal program may not send input to a more
  privileged one (UIPI), and is not told that it failed. While an admin window
  is focused, our hooks may not see input either. Running as administrator helps.
  UAC and the lock screen use a separate "secure desktop", which needs a helper
  running as SYSTEM.
- **Mac password fields.** They turn on Secure Input, which hides keys from
  event taps. This is deliberate protection against keyloggers.
- **macOS 27.3.** Apple split the Accessibility permission. Tools like this one
  need the broad "System & App Protection Override", unless Apple grants an
  entitlement.

## Layout

```text
crates/core   no OS code: keys, router, protocol, encryption, sessions
crates/app    engine, settings, icon, platform/ (hooks), bin/ (menu app and terminal command)
```

The split exists for testing. Everything subtle is in `core` and can be tested on
any machine, including two complete simulated laptops talking over a real socket
(`crates/core/tests/two_machines.rs`). The platform files stay thin because they
can only be checked on real hardware.
