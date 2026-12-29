//! Runs the real tray app on Windows and pairs it the way a person would, with
//! a real click on "Allow".
#![cfg(windows)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::null;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

/// Ends the program even when an assertion fails.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if let Some(found) = check() {
            return found;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("timed out waiting for {what}");
}

fn start(exe: &str, dir: &Path, role: &str, args: &[&str]) -> Running {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("config.toml"), "port = 47913").unwrap();
    let mut command = Command::new(exe);
    command.args(args).env("ABRA_DIR", dir).env("ABRA_ROLE", role).stdin(Stdio::piped()).stdout(Stdio::piped());
    Running(command.spawn().unwrap())
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap_or_default()
}

/// The panel, when it is on screen.
fn panel() -> Option<(HWND, RECT)> {
    unsafe {
        let window = FindWindowW(null(), w!("Abrakeydabra"));
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        (!window.is_null() && IsWindowVisible(window) != 0 && GetWindowRect(window, &mut r) != 0).then_some((window, r))
    }
}

fn click(x: i32, y: i32) {
    unsafe {
        SetCursorPos(x, y);
        for flags in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
            let mi = MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 };
            SendInput(1, &INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }, size_of::<INPUT>() as i32);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[test]
#[ignore = "opens windows and clicks; needs a desktop"]
fn a_click_on_allow_connects() {
    let dir: PathBuf = std::env::temp_dir().join(format!("abra-test-{}", std::process::id()));
    let (pc, mac) = (dir.join("pc"), dir.join("mac"));

    // First launch opens the panel by itself, and it must stay open.
    let app = start(env!("CARGO_BIN_EXE_abrakeydabra"), &pc, "dial", &[]);
    wait_for("the panel", panel);
    std::thread::sleep(Duration::from_secs(2));
    assert!(panel().is_some(), "the panel closed by itself:\n{}", read(&pc, "abra.log"));

    // A click anywhere else closes it.
    click(200, 200);
    wait_for("the panel to close", || panel().is_none().then_some(()));

    // A click on the icon opens it, and must not count as a click elsewhere. The
    // icon may be behind the "^", so Windows' message about the click is sent
    // from here, right after a real click.
    std::thread::sleep(Duration::from_secs(1));
    click(200, 200);
    const FROM_ICON: u32 = 6002; // in `tray-icon`
    unsafe { PostMessageW(FindWindowW(w!("tray_icon_app"), null()), FROM_ICON, 0, WM_LBUTTONUP as isize) };
    wait_for("the panel to open by the icon", panel);
    std::thread::sleep(Duration::from_secs(1));
    assert!(panel().is_some(), "the click that opened the panel closed it again");

    // A while after it closed the page is unloaded, and the request below has
    // to bring it back.
    click(200, 200);
    wait_for("the panel to close again", || panel().is_none().then_some(()));
    std::thread::sleep(Duration::from_secs(23));

    // The "Mac": the terminal version, asking to connect.
    let mut other = start(env!("CARGO_BIN_EXE_abra"), &mac, "listen", &["pair"]);
    let mut out = other.0.stdout.take().unwrap();
    let mut screen = String::new();
    while !screen.contains("  1. ") {
        let mut buf = [0; 256];
        let n = out.read(&mut buf).unwrap();
        assert!(n > 0, "it ended early:\n{screen}");
        screen.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    writeln!(other.0.stdin.as_mut().unwrap(), "1").unwrap();
    wait_for("the request", || read(&pc, "abra.log").contains("pairing with").then_some(()));
    wait_for("the panel to open for the request", panel);
    writeln!(other.0.stdin.as_mut().unwrap(), "y").unwrap(); // the numbers match
    std::thread::sleep(Duration::from_millis(1500)); // "Allow" ignores clicks at first

    let (_, r) = panel().expect("the panel is not open for the request");
    let scale = (r.right - r.left) as f64 / 320.0;
    click(r.right - (43.0 * scale) as i32, r.bottom - (30.0 * scale) as i32); // "Allow" is in this corner

    // Both saved each other, and a real connection followed.
    for (who, file) in [(&pc, "App.trust"), (&mac, "Terminal.trust")] {
        wait_for("a saved peer", || read(who, file).contains("\"peer\":{").then_some(()));
    }
    let log = wait_for("a connection", || Some(read(&pc, "abra.log")).filter(|l| l.contains("connected to")));
    assert!(log.contains("input capture is on"), "{log}");
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
}
