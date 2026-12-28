//! Runs the real tray app on Windows and pairs it the way a person would.
#![cfg(windows)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::ptr::null;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Ends the program even when an assertion fails.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end {
        if let Some(found) = check() {
            return found;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("timed out waiting for {what}");
}

fn window(title: &str) -> HWND {
    let name = wide(title);
    wait_for(title, || Some(unsafe { FindWindowW(null(), name.as_ptr()) }).filter(|w| !w.is_null()))
}

#[test]
#[ignore = "opens windows; needs a desktop"]
fn pairs_through_the_dialog() {
    let dir = std::env::temp_dir().join(format!("abra-test-{}", std::process::id()));
    let start = |exe: &str, who: &str, args: &[&str]| {
        let child = Command::new(exe).args(args).env("ABRA_DIR", dir.join(who)).stdout(Stdio::piped()).spawn().unwrap();
        Running(child)
    };

    // The "Mac": the terminal version, showing a code.
    let mut mac = start(env!("CARGO_BIN_EXE_abra"), "mac", &["pair"]);
    let mut lines = BufReader::new(mac.0.stdout.take().unwrap()).lines();
    let code = lines
        .find_map(|l| l.unwrap().strip_prefix("and enter this code:").map(|c| c.trim().to_owned()))
        .expect("no code was shown");

    // First launch opens the pairing dialog by itself.
    let app = start(env!("CARGO_BIN_EXE_abrakeydabra"), "pc", &[]);
    let dialog = window("Pair with a Mac");
    unsafe {
        for (field, text) in [(101, "127.0.0.1"), (102, code.as_str())] {
            let edit = GetDlgItem(dialog, field);
            assert!(!edit.is_null(), "the dialog has no field {field}");
            SendMessageW(edit, WM_SETTEXT, 0, wide(text).as_ptr() as isize);
        }
        PostMessageW(dialog, WM_COMMAND, IDOK as usize, 0);
    }

    // It says so when done, and both sides saved each other.
    let name = std::env::var("COMPUTERNAME").unwrap();
    let done = window(&format!("Paired with {name}"));
    unsafe { PostMessageW(done, WM_CLOSE, 0, 0) };
    for who in ["mac", "pc"] {
        let file = dir.join(who).join("config.toml");
        wait_for(who, || std::fs::read_to_string(&file).ok().filter(|t| t.contains(&name)));
    }

    // Now a real connection between two running copies.
    drop(mac);
    let _mac = start(env!("CARGO_BIN_EXE_abra"), "mac", &["run"]);
    let log = dir.join("pc").join("abra.log");
    let text = wait_for("a connection", || {
        std::fs::read_to_string(&log).ok().filter(|t| t.contains(&format!("connected to {name} (Windows)")))
    });
    assert!(text.contains("input capture is on"), "{text}");
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
}
