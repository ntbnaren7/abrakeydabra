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
| Permission | Accessibility | none |
| If you are slow | the tap is paused | the hook is skipped, then removed |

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
locally routed keys are checked. That includes Space itself: if it seemed held, the next
press would look like auto-repeat, and the hotkey would do nothing once. On a Mac that question
comes too late, because macOS already counts the new press. There, the mark that macOS puts on
repeats tells them apart.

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
joined by queues are easier to follow and keep the program small.

**A known enemy: AWDL.** AirDrop makes a Mac's Wi-Fi briefly leave your
network's channel, which can cause stutter. If you see it, try turning AirDrop
off, or connect one laptop by cable.

## 5. Keeping it private (`core/secure.rs`)

You will type passwords through this, and the receiver obeys whatever arrives.
So two things matter: nobody can read it, and nobody else can send it.

We use **Noise**, the framework behind WireGuard, through the `snow` crate. The
rule in cryptography is never to invent your own; we only choose a handshake.

- **Pairing** (`XX`): the machines exchange public keys. Someone in the middle
  could swap in their own, so both screens then show a number made from this one
  conversation. In the middle there would be two conversations, so two numbers.
- **Later connections** (`KK`): each side already knows the other's key, and
  anyone else fails before being able to send a key press.

*Six digits are easy to guess. Why is that enough?* The attacker would try keys on
their own computer until both numbers happen to match, and a million tries take
seconds. So each side also adds a random value, and the dialing side must first
send a fingerprint of its value (a "commitment") before it sees the other one.
Now nobody can try anything out in advance: there is one attempt, at one in a
million, in front of a person. Bluetooth's "do these numbers match?" works the
same way. *The first version used a 16-character code to type.* It was as safe, but
a chore.

**Why must both people confirm?** Say only the asked computer had to. It would be sure
of the other one, but not the reverse: someone posing as it on your network could
answer "allowed" first, and then control the computer that asked. So the number is
confirmed on both, in any order, and neither saves anything before both have agreed.

**Where the trust is kept** (`app/vault.rs`). Whoever can change "the computer I trust"
controls this one. An early version kept it in the settings file, which any program
can write. That was a real hole on a Mac: a program *without* permission to control
the computer could add itself there and borrow ours.

- *macOS:* the login keychain. macOS marks each entry with the program that made it.
  Others cannot read ours, and an entry planted by another program is ignored, even one
  that claims to be ours. There is a test that tries. Two details matter: we open that
  one keychain by its path, because the normal search also looks in keychains that
  another program added, and we never let macOS ask "allow access?" about a foreign
  entry, because nobody can judge that question. What an attacker can still do is
  delete the entry, which only unpairs.
- *Windows:* a file encrypted for your user account (DPAPI). That protects copies and
  backups, and keeps other users out. It does not stop a program running as you.
  Windows has no such border between programs: that one could already read and
  send keys without us.

**Switches for testing** (`ABRA_DIR` and others) are left out of release builds.
Otherwise a program could start the real app, permission included, with settings of
its own. The terminal version keeps its own pairing for a similar reason: a script can
type "y".

*Why not TLS?* It is built around certificates and authorities that vouch for
names. Two laptops that trust exactly one key do not need any of that.

## 6. Finding each other (`app/discovery.rs`, `app/pairing.rs`)

Every two seconds, a PC that is not connected calls out to the whole network (a
UDP broadcast) and Macs answer. While it only misses the Mac it knows, every five. If you click *Connect* on the Mac, its answer says
"please call me", and the PC does. Once connected, the calling stops, and strangers
can no longer see the computers or ask anything.

Nothing in these messages is trusted, because anyone can send them. They only say
where to look. The handshake decides who is really there. That also makes changing
addresses harmless: the PC recognizes its Mac by key, wherever it is now.

*Why not Bonjour (mDNS), the usual way?* Windows would have to listen for others,
which raises its firewall question, and it needs a large library for one small
message. *The cost:* macOS asks for permission to use the local network.

**Forgetting works on both.** *Forget* tells the other computer over the encrypted
connection, and it removes the pairing as well. If it was not connected at that moment,
or the app was installed again, it is refused at its next call. It then says so and calls
less and less often, up to every 30 seconds.

**Being asked is safe to ignore.** A request opens the panel without taking the
keyboard, and *Allow* does not react for the first moment, so typing or clicking
something else cannot accept it. After *Don't allow* there is silence for 20 seconds.

**Why does Windows dial the Mac?** Opening a port on Windows raises a firewall
prompt; connecting outwards does not. It has nothing to do with who controls whom.

## 7. Injecting input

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

## 8. The menu bar and tray app (`app/engine.rs`, `app/bin/abrakeydabra`)

**One engine, two front ends.** `engine.rs` does the work and reports a status.
The panel and the terminal command both sit on top of it. Neither contains any
connection logic, so they cannot drift apart.

**Two programs instead of one.** Windows decides *when a program is built*
whether it gets a terminal window. One that does would show an empty black window
behind the tray icon; one that does not cannot print. So there is `abrakeydabra`
for the tray and `abra` for the terminal.

**Libraries here, not in the input code.** Hooks are what this app is about, so
those are written directly against the OS. A window and an icon are ordinary plumbing, so `tao`
(event loop, window), `tray-icon` and `wry` (web view) handle them.

**Who owns which thread.** Both systems require windows to live on the main thread.
Input capture has its own, so an open panel can never delay your typing. Threads
talk to the panel only by posting events to its loop.

**Network threads.** One looks for other computers. One keeps the connection: the PC
keeps dialing, the Mac keeps its port open. Pairing gets a thread of its own while it
lasts. *Before*, one thread did either pairing or connecting, but now a request may
come in at any time. The first message tells the two kinds of visitor apart by its
length, so one port is enough.

**A lock file** stops a second copy from starting. Two copies would both grab
the keyboard. The OS releases the lock even after a crash.

**The logo** is a mouse pointer that is also the letter A. Its left half is the
Mac, soft and whole; its right half is Windows, crisp and cut like a window. The gap
between them leans like the seam of the panel. The app icon puts it on the two halves of
the panel, black on silver and white on blue, like the pointers of the two systems.
It is drawn by code (`icon.rs`), so it is sharp at every size. On a Mac the menu bar
version is a "template": pure black, which macOS recolors for light and dark menu
bars. Windows does not recolor, so there it uses colors that show up on both. While
you control the other computer it becomes a tile in that computer's color.

**When the permission is taken away** while the app runs, macOS still asks it about every
key and movement but no longer accepts the answers, so nothing arrives anywhere. An early
version switched its event tap on again each time macOS paused it, and that froze a whole
Mac. Now the app ends at once and starts again without the tap. macOS announces such
changes to all programs, so this takes a moment and not a timeout.

**One permission, and one that can spoil it.** Accessibility lets the app watch and hold
back all input, keys included. But if the app is also in the list of Input Monitoring and
switched off there, macOS still gives it an event tap, reports no error, and leaves out the
key presses. Everything seems to work until you press the hotkey. Just asking for Input
Monitoring makes such an entry, so the app does not ask. It looks at which events its tap
really gets, names the switch that is off, and until then does not let you switch away,
because the hotkey could not bring you back.

**A key has only its own marks.** macOS marks arrows and F keys with "fn". An event made by
a program starts out with the flags the key before it left behind, so an F after an arrow
became fn+F, which means full screen. The marks now come from a table, and a test compares
that with what macOS says about each key.

**Permissions and signatures.** macOS ties the Accessibility permission to an
app's signature. The downloads are signed with a certificate the project made itself. It
does not remove the warning on the first start, but a new version is seen as the same app
and keeps the permission. A build without it counts as a new app each time.

**A helper that never changes** (`mac/key/`, `app/vault/helper.rs`). The keychain is
stricter than the permission: without a paid Developer ID it ties an entry to the exact build
that made it. In 0.1.0 the two computers had to be connected again after every update. Now a
small program inside the app makes the entry. Every version contains the same finished copy, so
for the keychain nothing changes. It starts when the app needs the key and quits 15 seconds later.

Any program can start a copy of the helper, so it must know who is asking. macOS compares the
signature of the sender with the app's certificate, for every message. The app checks the helper
in the same way. Without that, someone could copy the app, swap the helper in it, and have
it name a computer to trust. *A file would have been simpler*, but any program could write to it.
The helper is only in the downloads. In a build of your own, the app makes the entry itself.

**Updates** (`app/update.rs`). macOS stops every app that a browser downloaded until you allow it
in System Settings, unless its maker pays Apple. For each update again. A file that the app fetches
itself does not get that mark. So the Mac app can update itself, but then its own check is the only
one. It must be good: the new app needs our certificate and exactly the version that GitHub named,
which must be newer, because an old version has our certificate too, and its old mistakes. The
check looks at the copy that will be used, and then the two apps are swapped in one step, so there
is no moment without a working one.

The app looks for updates only when you press the button. A daily check would be easy, but the
promise "this sends nothing anywhere" is worth more. On Windows the button opens the download
page: nothing there tells a real update from a false one yet.

**The guide in the download** (`mac/window/`). The warning on the first start gives no hint what to
do. The window with the app in it is still open at that moment, so it shows the three steps.

**The panel is a web page** (`ui/`). `panel.js` and `panel.css` draw it from a state
object and report clicks. They know nothing about keyboards or networks. In a
browser, `preview.js` plays the engine for two pretend computers. In the app, the
real engine supplies the same state, so what you try is what ships.

*Why not native controls?* The design would have to be written twice, in AppKit and
Win32, and every small change would need a build on each. The price is memory for a
web view and a slightly larger program. `wry` (from the makers of `tao`) uses the
web view each system already has. Electron would bundle a whole browser.

*So it is only there when needed.* The web view runs in several processes and takes more
memory than everything else together. The panel loads it when it opens, in about 0.2
seconds on a Mac, and lets go of it 20 seconds after it closed.

*On Windows it draws without the graphics card* (`WEB_ARGS` in `windows.rs`). With it, the
graphics driver took about 90 MB, half of everything, to draw a window of 320 points. On one
laptop with two graphics chips, open and in MB of private memory:

| | Right after opening | After ten switches | Processor while switching |
| --- | --- | --- | --- |
| As WebView2 comes | 190 | 290 | 37 % of one core |
| `--disable-gpu` | 115 | 155 | 51 % |
| the same, and `--optimize-for-size` | 115 | 125 | 47 to 66 % |

The second switch is for the page's JavaScript engine. It cleans up earlier, so the leftovers of
an animation do not pile up. The window opens as fast as before and shows as many frames per second.
Side by side it looks the same, in light and dark and at 100 % and 150 %; many pixels differ, but
only by a trace. An animation takes more of the processor, but the graphics card can rest.

*What did not help:* choosing the slower graphics chip (it was already used), turning off only
the last step on the graphics card (its driver is loaded anyway), a limit for the JavaScript
memory, WebView2's own "low memory" level, and a page without shadows. An empty page takes 112 MB, so
there is little left to gain from the page itself. *What we did not want:* drawing inside the
browser process would save another 7 MB, but then a mistake there is no longer locked in a
process with fewer rights. For the same reason the page keeps its own locked-down process.

`check-windows.ps1` allows 130 MB, a little more than an open window takes after some use.

*Is a web page in the app safe?* It is built into the program, its rules forbid it to
load anything from anywhere, and it cannot navigate away. Names of other computers
are only ever inserted as text.

**A window that behaves like a menu.** It opens by the icon and closes when you turn
to something else. The app asks the system which window is in front rather than
listening for "focus lost": on Windows that message already comes when the page
*inside* the window gets the keyboard. On a Mac, closing it hands the keyboard back to
the app you were in.

**The short "Controlling ..." note** comes with every switch and has to be there at once,
so it does not use the web view. The program draws it (`icon::note`) and the system adds
the words. It never takes the keyboard, and clicks go through it.

**Nothing to do means doing nothing.** An app that runs all day should let the processor
sleep. The threads wait for the network or for each other and do not look again and again
for news. What is left is a sign of life every second while connected, the calls from
section 6 while not, and a look at the settings file every five seconds.

**The panel is the logo.** The logo joins two halves: a soft silver one for the Mac and
a blue one, cut like a window, for Windows. The top of the panel is the same picture,
made to work. Every part of it says something:

- The half with your keyboard is lit and large. Clicking the other one switches: the
  seam between them moves over and your pointer crosses it.
- Each pointer looks as it does on its own system, black on a Mac and white on Windows.
  When the other computer controls this one, its pointer comes over with a name on it.
- The halves touch when the computers are connected and stand apart when they are not.
- While pairing, the number is split over both. A half goes dark while you wait for it.

The Mac is on the left on *both* computers, so both screens show the same picture.
Below it are plain words and buttons.

*Earlier versions:* one with drawn laptops, glows and moving rings, where the
decoration hid the one important click, and one that copied the system's sound menu,
which was clear but could have been any app.

*How the seam moves* (`panel.css`): its place is one number, `--seam`. The halves, the
words and the pointers all calculate their place from it, so animating that number
moves everything together.

**Buttons and icons.** There are few of both. A view has one blue button at most, for the
step that matters; the rest is gray, plain text or a row in a group. A row says in words
what it does, so it needs no icon. What is left are six small signs (`ui/icons.js`),
drawn for this app on one grid, so they share a weight and nothing is loaded from the
internet. Quitting is in the settings: it is rare, and on the first view it was one wrong
click away. There are no Apple or Windows logos, because those are trademarks.

**Type.** The Mac uses its own font, San Francisco. Apple does not allow it elsewhere, so
Windows gets Inter, which is close in shape. It is built into the program
(`ui/inter.css`), cut down to Latin letters. Names in other scripts fall back to the
system's font.

**Movement** says where something went, and is over in about a quarter of a second. A
deeper view comes in from the right, and going back brings the last one in from the left.
Changed words fade. On a Mac the window fades in and out, and grows or shrinks together
with the page: the page tells the app its *final* height at once, and both then take the
same time (`--size` in `panel.css`, `RESIZE` in `mac.rs`). An open window keeps its place
even when other menu bar icons push ours aside. On Windows the window itself changes at
once, because a web view can lag behind a window that is resized step by step, and
nobody has tried yet how that looks there. If the system is set to reduce motion, nothing moves.

## 9. Limits set by the operating systems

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
crates/app    engine, discovery, pairing, vault, settings, icon, platform/ (hooks), bin/ (menu app
              and terminal command)
ui            the panel, and a page to try it in a browser
```

The split exists for testing. Everything subtle is in `core` and can be tested on
any machine, including two complete simulated laptops talking over a real socket
(`crates/core/tests/two_machines.rs`). `crates/app/tests/pairing.rs` starts the real
program twice and lets the two find each other and pair. The platform files stay thin because they
can only be checked on real hardware.
