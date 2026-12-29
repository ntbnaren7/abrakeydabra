//! Windows: capture with low-level hooks, inject with SendInput.

use super::MAGIC;
use abrakeydabra_core::apply::Injector;
use abrakeydabra_core::geometry::{Rect, clamp_to_screens};
use abrakeydabra_core::keys::*;
use abrakeydabra_core::protocol::Os;
use abrakeydabra_core::router::{LocalMachine, Router, Verdict};
use anyhow::{Result, bail};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const OS: Os = Os::Windows;

pub fn machine_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "windows-pc".into())
}

/// Windows asks for none.
pub fn missing_permission() -> Option<&'static str> {
    None
}

pub fn prepare() -> Result<()> {
    // Otherwise Windows reports made-up coordinates on scaled displays.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    Ok(())
}

/// Pixels per point. The wire uses points, so a movement covers the same
/// distance on a 100% and a 200% display.
fn scale() -> f64 {
    unsafe { GetDpiForSystem() as f64 / 96.0 }
}

fn cursor() -> POINT {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    p
}

// ---- the local pointer and keyboard ----

#[derive(Default)]
pub struct Local {
    pointer_before: Option<(i32, i32)>,
}

impl LocalMachine for Local {
    fn park_pointer(&mut self) {
        let p = cursor();
        self.pointer_before = Some((p.x, p.y));
        // Swallowed movement leaves the arrow where it is. Keep it away from
        // the screen edges, where movement could be cut short.
        unsafe { SetCursorPos(GetSystemMetrics(SM_CXSCREEN) / 2, GetSystemMetrics(SM_CYSCREEN) / 2) };
    }

    fn unpark_pointer(&mut self) {
        if let Some((x, y)) = self.pointer_before.take() {
            unsafe { SetCursorPos(x, y) };
        }
    }

    fn is_down(&self, key: Usage) -> bool {
        let Some(scan) = to_windows(key) else { return false };
        unsafe {
            let vk = match key {
                PAUSE => VK_PAUSE as u32,
                NUM_LOCK => VK_NUMLOCK as u32,
                _ => MapVirtualKeyW(scan as u32, MAPVK_VSC_TO_VK_EX),
            };
            GetAsyncKeyState(vk as i32) < 0 // the top bit means "down now"
        }
    }
}

// ---- capture ----

/// Hooks are plain C function pointers, so they cannot carry a closure's data.
static ROUTER: OnceLock<Arc<Mutex<Router>>> = OnceLock::new();

/// Watches all input until the process ends. Windows delivers hook calls to
/// the thread that installed them, but only while it is pumping messages.
pub fn capture(router: Arc<Mutex<Router>>, ready: impl FnOnce()) -> Result<()> {
    let _ = ROUTER.set(router); // already set when this is a retry
    unsafe {
        let module = GetModuleHandleW(null());
        for (kind, hook) in
            [(WH_KEYBOARD_LL, keyboard_hook as unsafe extern "system" fn(_, _, _) -> _), (WH_MOUSE_LL, mouse_hook)]
        {
            if SetWindowsHookExW(kind, Some(hook), module, 0).is_null() {
                bail!("could not install input hook: {}", std::io::Error::last_os_error());
            }
        }
        ready();
        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
    }
    Ok(())
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if event.dwExtraInfo != MAGIC as usize
            && let Some(router) = ROUTER.get()
            && handle_key(&mut router.lock().unwrap(), event) == Verdict::Swallow
        {
            return 1; // non-zero: the event never happened
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

fn handle_key(router: &mut Router, event: &KBDLLHOOKSTRUCT) -> Verdict {
    match usage(event) {
        Some(key) => router.on_key(key, event.flags & LLKHF_UP == 0),
        None if router.is_controlling() => Verdict::Swallow,
        None => Verdict::Pass,
    }
}

fn usage(event: &KBDLLHOOKSTRUCT) -> Option<Usage> {
    // These share or change scancodes depending on what else is held.
    match event.vkCode as u16 {
        VK_PAUSE => return Some(PAUSE),
        VK_NUMLOCK => return Some(NUM_LOCK),
        VK_SNAPSHOT => return Some(0x46),
        _ => {}
    }
    let scan = match event.scanCode {
        // Some media keys arrive without a scancode.
        0 => unsafe { MapVirtualKeyW(event.vkCode, MAPVK_VK_TO_VSC_EX) as u16 },
        // Windows invents a Ctrl press with AltGr (0x21D) and Shift presses
        // around keypad keys (0x22A). Nobody touched those keys.
        n if n > 0xFF => return None,
        n if event.flags & LLKHF_EXTENDED != 0 => EXTENDED | n as u16,
        n => n as u16,
    };
    // Right Shift is flagged as extended although its scancode is not.
    from_windows(scan).or_else(|| from_windows(scan & 0xFF))
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        if event.dwExtraInfo != MAGIC as usize
            && let Some(router) = ROUTER.get()
            && handle_mouse(&mut router.lock().unwrap(), wparam as u32, event) == Verdict::Swallow
        {
            return 1;
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

fn handle_mouse(router: &mut Router, kind: u32, event: &MSLLHOOKSTRUCT) -> Verdict {
    let high = (event.mouseData >> 16) as u16;
    let side_button = if high == XBUTTON1 { 3 } else { 4 };
    match kind {
        WM_MOUSEMOVE => {
            // The hook runs before the move happens and reports where the arrow
            // *would* go. The difference from where it is now is the movement.
            let (now, scale) = (cursor(), scale());
            let delta = |to: i32, from: i32| ((to - from) as f64 / scale) as f32;
            router.on_motion(delta(event.pt.x, now.x), delta(event.pt.y, now.y))
        }
        WM_LBUTTONDOWN => router.on_button(0, true),
        WM_LBUTTONUP => router.on_button(0, false),
        WM_RBUTTONDOWN => router.on_button(1, true),
        WM_RBUTTONUP => router.on_button(1, false),
        WM_MBUTTONDOWN => router.on_button(2, true),
        WM_MBUTTONUP => router.on_button(2, false),
        WM_XBUTTONDOWN => router.on_button(side_button, true),
        WM_XBUTTONUP => router.on_button(side_button, false),
        WM_MOUSEWHEEL => router.on_scroll(0.0, high as i16 as f32),
        WM_MOUSEHWHEEL => router.on_scroll(high as i16 as f32, 0.0),
        _ => Verdict::Pass,
    }
}

// ---- injection ----

pub struct Input {
    /// See the macOS version: the reported position lags behind injection.
    pointer: Option<((f64, f64), Instant)>,
    scroll_rest: (f64, f64),
}

impl Input {
    pub fn new() -> Result<Self> {
        Ok(Input { pointer: None, scroll_rest: (0.0, 0.0) })
    }

    fn mouse(&self, dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) {
        send(INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: MAGIC as usize },
            },
        });
    }
}

fn send(input: INPUT) {
    if unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } != 1 {
        log::debug!("Windows blocked an input event: {}", std::io::Error::last_os_error());
    }
}

impl Injector for Input {
    fn key(&mut self, key: Usage, down: bool, _repeat: bool) {
        let Some(scan) = to_windows(key) else { return };
        // A scancode, not a character: Windows applies the user's own layout,
        // and games that read the keyboard directly see it too.
        let (vk, scan, mut flags) = match key {
            PAUSE => (VK_PAUSE, 0, 0),
            NUM_LOCK => (VK_NUMLOCK, 0, KEYEVENTF_EXTENDEDKEY),
            _ if scan & EXTENDED == EXTENDED => (0, scan & 0xFF, KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY),
            _ => (0, scan, KEYEVENTF_SCANCODE),
        };
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        send(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: MAGIC as usize },
            },
        });
    }

    fn button(&mut self, button: u8, down: bool) {
        let (flags, data) = match (button, down) {
            (0, true) => (MOUSEEVENTF_LEFTDOWN, 0),
            (0, false) => (MOUSEEVENTF_LEFTUP, 0),
            (1, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
            (1, false) => (MOUSEEVENTF_RIGHTUP, 0),
            (2, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            (2, false) => (MOUSEEVENTF_MIDDLEUP, 0),
            (3 | 4, true) => (MOUSEEVENTF_XDOWN, button as i32 - 2),
            (3 | 4, false) => (MOUSEEVENTF_XUP, button as i32 - 2),
            _ => return,
        };
        self.mouse(0, 0, data, flags);
    }

    fn motion(&mut self, dx: f64, dy: f64) {
        let from = match self.pointer {
            Some((p, at)) if at.elapsed() < Duration::from_millis(50) => p,
            _ => {
                let p = cursor();
                (p.x as f64, p.y as f64)
            }
        };
        let to = clamp_to_screens(&screens(), (from.0 + dx * scale(), from.1 + dy * scale()));
        self.pointer = Some((to, Instant::now()));
        // Send a position, not a movement. Windows accelerates relative
        // movement, and the sending machine already did that once.
        // The whole desktop is addressed as 0..65535 in each direction.
        let unit = |v: f64, origin, size| unsafe {
            let (origin, size) = (GetSystemMetrics(origin) as f64, GetSystemMetrics(size).max(1) as f64);
            ((v.floor() - origin + 0.5) * 65536.0 / size) as i32
        };
        self.mouse(
            unit(to.0, SM_XVIRTUALSCREEN, SM_CXVIRTUALSCREEN),
            unit(to.1, SM_YVIRTUALSCREEN, SM_CYVIRTUALSCREEN),
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        );
    }

    fn scroll(&mut self, dx: f64, dy: f64) {
        // Values below 120 are allowed and give smooth scrolling in most apps.
        let (x, y) = (self.scroll_rest.0 + dx, self.scroll_rest.1 + dy);
        self.scroll_rest = (x.fract(), y.fract());
        if y.trunc() != 0.0 {
            self.mouse(0, 0, y as i32, MOUSEEVENTF_WHEEL);
        }
        if x.trunc() != 0.0 {
            self.mouse(0, 0, x as i32, MOUSEEVENTF_HWHEEL);
        }
    }

    fn repeat_timing(&self) -> (Duration, Duration) {
        let read = |what, default: u32| {
            let mut value = default;
            unsafe { SystemParametersInfoW(what, 0, (&raw mut value).cast(), 0) };
            value
        };
        // Delay: 0..3 means 250..1000 ms. Speed: 0..31 means about 2.5..30 per second.
        let delay = 250 * (read(SPI_GETKEYBOARDDELAY, 1).min(3) + 1);
        let per_second = 2.5 + 27.5 * read(SPI_GETKEYBOARDSPEED, 31).min(31) as f64 / 31.0;
        (Duration::from_millis(delay as u64), Duration::from_secs_f64(1.0 / per_second))
    }
}

fn screens() -> Vec<Rect> {
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, rect: *mut RECT, list: LPARAM) -> i32 {
        let (r, list) = unsafe { (&*rect, &mut *(list as *mut Vec<Rect>)) };
        list.push(Rect { left: r.left as f64, top: r.top as f64, right: r.right as f64, bottom: r.bottom as f64 });
        1
    }
    let mut list: Vec<Rect> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), (&raw mut list) as LPARAM) };
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use abrakeydabra_core::protocol::Message;
    use std::sync::mpsc::channel;
    use std::thread;

    /// Uses the real Windows input system for about a second, so it is opt-in:
    /// `cargo test -p abrakeydabra -- --ignored`. Do not type while it runs.
    #[test]
    #[ignore = "injects real input; needs a desktop"]
    fn real_hooks_and_injection() {
        prepare().unwrap();
        let hotkey = Hotkey::parse("ctrl+alt+f19").unwrap();
        let router = Arc::new(Mutex::new(Router::new(Box::new(Local::default()), hotkey)));
        let (tx, rx) = channel();
        router.lock().unwrap().connected(tx);
        let r = router.clone();
        let (up, is_up) = channel();
        thread::spawn(move || capture(r, || up.send(()).unwrap()).unwrap());
        is_up.recv_timeout(Duration::from_secs(5)).expect("hooks were not installed");
        let settle = || thread::sleep(Duration::from_millis(200));
        settle();

        // Input without our mark looks like a physical keyboard to the hooks.
        let press = |key: Usage, down: bool| {
            let scan = to_windows(key).unwrap();
            let extended = if scan & EXTENDED == EXTENDED { KEYEVENTF_EXTENDEDKEY } else { 0 };
            let flags = KEYEVENTF_SCANCODE | extended | if down { 0 } else { KEYEVENTF_KEYUP };
            let ki = KEYBDINPUT { wVk: 0, wScan: scan & 0xFF, dwFlags: flags, time: 0, dwExtraInfo: 0 };
            send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
        };
        let mouse = |dx, dy, data: i32, flags| {
            let mi = MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: 0 };
            send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } });
        };
        let press_hotkey = || {
            for (key, down) in
                [(L_CTRL, true), (L_ALT, true), (0x6E, true), (0x6E, false), (L_ALT, false), (L_CTRL, false)]
            {
                press(key, down);
            }
            settle();
        };

        // Our own mark hides this release from the hooks, like the lock screen would.
        // The hotkey must work all the same.
        let mut input = Input::new().unwrap();
        press(0x6E, true);
        input.key(0x6E, false, false);
        settle();
        press_hotkey();
        assert!(router.lock().unwrap().is_controlling(), "hotkey was not seen");
        assert_eq!(rx.try_iter().next(), Some(Message::Enter));

        // Everything is captured, and the arrow stays put.
        let parked = cursor();
        press(0x6D, true); // F18
        press(0x6D, false);
        press(R_SHIFT, true); // Windows flags this one oddly
        press(R_SHIFT, false);
        mouse(12, 0, 0, MOUSEEVENTF_MOVE);
        mouse(0, 0, 120, MOUSEEVENTF_WHEEL);
        settle();
        let seen: Vec<_> = rx.try_iter().collect();
        for want in [Message::Keys(vec![0x6D]), Message::Keys(vec![R_SHIFT]), Message::Scroll { dx: 0.0, dy: 120.0 }] {
            assert!(seen.contains(&want), "{want:?} not captured: {seen:?}");
        }
        assert!(seen.iter().any(|m| matches!(m, Message::Motion { dx, .. } if *dx > 0.0)), "no movement: {seen:?}");
        let now = cursor();
        assert_eq!((now.x, now.y), (parked.x, parked.y), "the local pointer moved");

        // What we inject must not be captured again.
        input.key(0x6C, true, false); // F17
        assert!(Local::default().is_down(0x6C), "injected key did not reach Windows");
        input.key(0x6C, false, false);
        settle();
        assert!(!rx.try_iter().any(|m| matches!(m, Message::Keys(_))), "injected key was captured again");

        // The same keys must also bring us back.
        press_hotkey();
        assert!(!router.lock().unwrap().is_controlling(), "could not switch back");

        let before = cursor();
        input.motion(40.0, 25.0);
        settle();
        let after = cursor();
        let want = |d: f64| (d * scale()).round() as i32;
        let off = ((after.x - before.x - want(40.0)).abs(), (after.y - before.y - want(25.0)).abs());
        assert!(off.0 <= 1 && off.1 <= 1, "moved from {},{} to {},{}", before.x, before.y, after.x, after.y);
        println!("key repeat from Windows settings: {:?}", input.repeat_timing());
    }
}
