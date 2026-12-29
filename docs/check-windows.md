# Check it on a Windows PC

GitHub checks every change on a Windows computer of its own. That one has no Mac next to it,
no Wi-Fi, no touchpad and nobody looking at it. This page is for the rest.

1. [Prepare](#1-prepare), once
2. [Run the script](#2-run-the-script): code, memory, processor, delay
3. [Go through the list](#3-go-through-the-list) with a Mac next to it
4. [Watch it for a while](#4-watch-it-for-a-while)
5. [Report](#5-report)

## 1. Prepare

Install [Git](https://git-scm.com/download/win) and [Rust](https://rustup.rs). Say yes when
the Rust installer offers the Microsoft C++ Build Tools. Then, in PowerShell, in the folder of
the project:

```powershell
git switch main
git pull
rustup update stable
```

**Quit the app if it is running:** right-click its icon next to the clock and choose *Quit*.

**Start fresh** if an older version was used on this PC. This looks at what it left behind
and then removes the settings and the pairing:

```powershell
explorer $env:APPDATA\abrakeydabra
Remove-Item $env:APPDATA\abrakeydabra -Recurse
```

Also delete the old program itself, and choose *Forget* on the Mac. The Mac needs the same
version as the PC.

## 2. Run the script

In a normal PowerShell window, **not** as administrator:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\check-windows.ps1
```

The first time it builds everything, which can take a quarter of an hour. It then says when to
keep your hands off the keyboard and mouse, and when to click something. Afterwards the app
stays open for the next part.

| It checks | Expected |
| --- | --- |
| Format, lint, all tests, release build | passed |
| Real keys and mouse, a real click on *Allow*, the note on the screen | passed |
| Memory with the window open | under 200 MB |
| Memory with the window closed | under 20 MB |
| Processor at rest | under 0.5 % of one core |
| Delay added to every key press and mouse movement | under 2 ms |
| Size, start, wakeups, handles, folder, crashes | see the report |

*Allow* is clicked by the test itself. If Windows asks about the firewall for `abra.exe` during
that test, click *Cancel*: only the test needs that program. If the question got in the way and
the test failed, run the script again.

To repeat only a part, add `-Only code` or `-Only cost`. Each writes a report of its own.

## 3. Go through the list

Use `target\release\abrakeydabra.exe`, from the script, and a Mac on the same network.
Tick what works. Write down the number of what does not.

**Start**

- [ ] 1. The icon is next to the clock, maybe behind the `^`, and sharp
- [ ] 2. The window is at the icon, on the screen as a whole, with nothing cut off
- [ ] 3. No firewall question from Windows for `abrakeydabra.exe`
- [ ] 4. A click elsewhere closes the window. A click on the icon opens it again, also after a
  minute. It takes less than a second
- [ ] 5. Starting it a second time says that it is already running, and the first one goes on

**Connect**

- [ ] 6. Both computers find each other within a few seconds
- [ ] 7. *Connect* on the PC: both show the same number, and it works after both agree
- [ ] 8. *Forget* on the PC: the Mac says so too
- [ ] 9. The same again, with *Connect* on the Mac and *Forget* on the Mac
- [ ] 10. *Don't Allow*: the other one says so, and nothing is connected
- [ ] 11. *Enter an Address* on the PC, with the address the Mac shows

**From the PC to the Mac**

- [ ] 12. Ctrl+Alt+Space switches at once, and the note says *Controlling ...*
- [ ] 13. The PC's pointer stays still. The Mac's moves smoothly, without jumps
- [ ] 14. Typing, quickly: every letter arrives, once, in order
- [ ] 15. Holding a letter repeats it, and it stops when you let go
- [ ] 16. Ctrl+C and Ctrl+V copy and paste on the Mac
- [ ] 17. Right click, double click, dragging, scrolling with a wheel and with a touchpad
- [ ] 18. The Windows key, Alt+Tab, Esc, F1 to F12 and the arrows act on the Mac only
- [ ] 19. Ctrl+Alt+Space comes back. No key is stuck: type something, click something

**From the Mac to the PC**

- [ ] 20. Control+Option+Space switches, and the PC's window shows *Controlled by ...*
- [ ] 21. Pointer, typing, clicks, dragging and scrolling, as above
- [ ] 22. Command+C and Command+V copy and paste on the PC
- [ ] 23. The PC's own keyboard and mouse still work
- [ ] 24. Every corner of the screen can be reached, on each screen if there are several
- [ ] 25. The special characters of your keyboard layout, such as `@`, `\` and `{`

**When something goes wrong**

- [ ] 26. While the PC controls the Mac, turn the Mac's Wi-Fi off: the PC gets its keyboard
  back within a few seconds. Turn it on: they connect by themselves
- [ ] 27. The same, with the PC's Wi-Fi
- [ ] 28. While the PC controls the Mac, end the app in the Task Manager: the PC's keyboard
  works at once, and no key is stuck on the Mac
- [ ] 29. Let the PC sleep and wake it: they connect again by themselves
- [ ] 30. The same, with the Mac
- [ ] 31. Lock the PC with Win+L and unlock it: it still works
- [ ] 32. Quit the app, write `prot = 1` in `%APPDATA%\abrakeydabra\config.toml` and start it:
  it explains the mistake. Remove the line again

**Settings**

- [ ] 33. Pointer Speed and Scroll Speed change it while you move the slider
- [ ] 34. Swap Ctrl and Command, off and on
- [ ] 35. *Start with Windows*, sign out and in: it runs, and no window is in the way. Turn it
  off, sign out and in: it does not run
- [ ] 36. *Settings File*, *Log* and *Privacy* open
- [ ] 37. The log contains nothing that you typed

**How it looks**

- [ ] 38. Light and dark, in *Settings > Personalization > Colors*
- [ ] 39. 100 %, 125 %, 150 % and 200 %, in *Settings > System > Display*: sharp, nothing cut off
- [ ] 40. The icon and the note can be read in light and in dark
- [ ] 41. The taskbar hidden automatically, or on another side if your Windows allows it

**Known limits.** These are not mistakes, but nothing worse than this may happen: windows that
run as administrator, the question before they start, and the lock screen do not take keys or
clicks from the Mac. [The list is in the README](../README.md#not-there-yet).

- [ ] 42. Put the Task Manager in front while the Mac controls the PC, then come back with the
  shortcut: both keyboards work

**On a slow PC**, or on this one with the battery saver on and a video playing:

- [ ] 43. The pointer still moves smoothly in both directions, and typing does not lag
- [ ] 44. The video plays as before

**Only for a download from the releases page**

- [ ] 45. *More info > Run anyway* starts it
- [ ] 46. The checksum is the one in `SHA256SUMS.txt`. This shows it: `Get-FileHash` and the file

## 4. Watch it for a while

With the app running and connected, start this and use both computers as usual. Every minute it
writes down memory, processor and handles:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\check-windows.ps1 -Watch 60
```

- The memory goes up while the window is open and comes back down after it closes. In the last
  minutes it should be about what it was in the first ones.
- The handles should not climb all the time.
- The processor is near 0 while you use only one computer, and a few percent of one core while
  you move the pointer on the other.

## 5. Report

The results are in `target\windows-check`: `report.md` from the script and `watch.md` from
watching. Add what did not work from the list:

| Number | What happened | How often |
| --- | --- | --- |
| | | |

The report contains your version of Windows and your processor, but not your name or what you
typed. The log, `%APPDATA%\abrakeydabra\abra.log`, helps with connection problems. It contains
the names of your computers.
