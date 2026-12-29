//! The window on Windows, dialogs, start-up entry and opening files.

use anyhow::{Result, bail};
use std::path::Path;
use std::ptr::{null, null_mut};
use tao::dpi::{PhysicalPosition, PhysicalSize};
use tao::event_loop::EventLoop;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder};
use tray_icon::{Icon, TrayIcon};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;
use wry::{WebViewBuilder, WebViewBuilderExtWindows};

/// These would let whoever starts the app open the web view to remote control,
/// or swap in a different one.
pub fn before_anything() {
    for name in ["ADDITIONAL_BROWSER_ARGUMENTS", "BROWSER_EXECUTABLE_FOLDER", "USER_DATA_FOLDER"] {
        // Safe because no other thread exists yet.
        unsafe { std::env::remove_var(format!("WEBVIEW2_{name}")) };
    }
}

pub fn setup<T>(_: &mut EventLoop<T>) {}

pub fn set_icon(tray: &TrayIcon, image: Icon, _template: bool) {
    let _ = tray.set_icon(Some(image));
}

pub fn style(window: WindowBuilder) -> WindowBuilder {
    window.with_skip_taskbar(true).with_undecorated_shadow(true).with_drag_and_drop(false)
}

pub fn style_web(web: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
    web.with_browser_accelerator_keys(false) // no F5, no Ctrl+P
}

fn native(window: &Window) -> HWND {
    window.hwnd() as HWND
}

/// Rounded corners, where Windows has them (11 and later).
pub fn finish(window: &Window) {
    let round = DWMWCP_ROUND;
    unsafe {
        DwmSetWindowAttribute(
            native(window),
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        )
    };
}

/// Without `focus` the window appears, but typing still goes where it went.
/// `tao` cannot show a window that way, so all showing and hiding is done here.
pub fn show(window: &Window, focus: bool) {
    unsafe {
        if focus {
            ShowWindow(native(window), SW_SHOW);
            SetForegroundWindow(native(window));
        } else {
            ShowWindow(native(window), SW_SHOWNOACTIVATE);
        }
    }
}

pub fn hide(window: &Window) {
    unsafe { ShowWindow(native(window), SW_HIDE) };
}

/// In real pixels. Always at once: the page would not keep up with a window
/// that changes a little at a time.
pub fn place(window: &Window, (x, y, w, h): (f64, f64, f64, f64), _gently: bool) {
    window.set_inner_size(PhysicalSize::new(w, h));
    window.set_outer_position(PhysicalPosition::new(x, y));
}

pub fn in_front(window: &Window) -> bool {
    unsafe { GetForegroundWindow() == native(window) }
}

/// Windows can only do this to see-through windows, which a web view does not
/// like to be in. The note is small and gone in a moment.
pub fn click_through(_: &Window, _: bool) {}

/// Windows text is UTF-16 with a zero at the end.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn message(title: &str, text: &str) {
    let (title, text) = (wide(title), wide(text));
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_SETFOREGROUND | MB_TOPMOST) };
}

/// Programs listed here start when this user signs in. No admin rights needed.
const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("Abrakeydabra");

pub fn starts_at_login() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == 0 }
}

pub fn set_start_at_login(on: bool) -> Result<()> {
    let error = if on {
        let command = wide(&format!("\"{}\"", std::env::current_exe()?.display()));
        let bytes = (command.len() * 2) as u32;
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ, command.as_ptr().cast(), bytes) }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }
    };
    if error != 0 {
        bail!("{}", std::io::Error::from_raw_os_error(error as i32));
    }
    Ok(())
}

/// Windows needs no permission for this.
pub fn open_permissions() {}

/// Opens a web page in the browser.
pub fn open_page(url: &str) -> Result<()> {
    let url = wide(url);
    let result = unsafe { ShellExecuteW(null_mut(), w!("open"), url.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    // Anything up to 32 is an error code.
    if result as isize <= 32 {
        bail!("Windows could not open the browser");
    }
    Ok(())
}

pub fn open_text(path: &Path) -> Result<()> {
    std::process::Command::new("notepad.exe").arg(path).spawn()?;
    Ok(())
}
