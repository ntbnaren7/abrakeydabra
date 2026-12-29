//! The window on Windows, dialogs, start-up entry and opening files.

use abrakeydabra::icon;
use anyhow::{Result, bail};
use std::path::Path;
use std::ptr::{null, null_mut};
use tao::dpi::{PhysicalPosition, PhysicalSize};
use tao::event_loop::EventLoop;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder};
use tray_icon::{Icon, TrayIcon};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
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

/// Draw without the graphics card, whose driver took half of all the memory, and
/// clean up after an animation sooner. `docs/how-it-works.md` has the numbers.
/// These replace the arguments of `wry`, so the first one repeats its own.
const WEB_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
    --disable-gpu --js-flags=--optimize-for-size";

pub fn style_web(web: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
    web.with_browser_accelerator_keys(false) // no F5, no Ctrl+P
        .with_additional_browser_args(WEB_ARGS)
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
        // Forget the click on the icon. See `clicked_elsewhere`.
        GetAsyncKeyState(VK_LBUTTON as i32);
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

/// Was there a click since we last asked, outside this window? Opening it asks
/// too, or the click on the icon would close what it opened.
pub fn clicked_elsewhere(window: &Window) -> bool {
    let (mut at, mut r) = (POINT { x: 0, y: 0 }, RECT { left: 0, top: 0, right: 0, bottom: 0 });
    let clicked = unsafe {
        GetCursorPos(&mut at);
        GetWindowRect(native(window), &mut r);
        GetAsyncKeyState(VK_LBUTTON as i32) != 0 // the lowest bit means "since the last time"
    };
    let inside = (r.left..r.right).contains(&at.x) && (r.top..r.bottom).contains(&at.y);
    clicked && !inside
}

/// The small window that says who is in control. It is "layered": we hand over
/// a finished picture, and Windows neither asks us to draw nor sends clicks.
pub struct Note(HWND);

impl Note {
    pub fn new() -> Self {
        const CLASS: *const u16 = w!("AbrakeydabraNote");
        unsafe {
            let module = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: module,
                lpszClassName: CLASS,
                ..std::mem::zeroed()
            };
            RegisterClassW(&class);
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            Note(CreateWindowExW(
                style,
                CLASS,
                w!("Abrakeydabra note"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null(),
            ))
        }
    }

    /// `place` turns a size into a corner of the screen and its scale.
    pub fn show(&self, mac: bool, words: &str, place: impl Fn((f64, f64)) -> Option<((f64, f64), f64)>) {
        // Drawn this much larger and then made smaller. At its real size, this
        // way of drawing text puts every letter on whole pixels, which looks
        // uneven and coarse.
        const FINE: i32 = 4;
        let (before, after, height) = icon::NOTE;
        // The scale depends on the screen, and the width on the scale.
        let Some((_, scale)) = place((200.0, height)) else { return };
        let words = wide(words);
        let length = words.len() as i32 - 1;
        let pixels = |points: f64| (points * scale).round() as i32;
        unsafe {
            let canvas = CreateCompatibleDC(null_mut());
            let font = CreateFontW(
                -pixels(13.0 * FINE as f64),
                0,
                0,
                0,
                FW_SEMIBOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                (DEFAULT_PITCH | FF_DONTCARE) as u32,
                w!("Segoe UI"),
            );
            let font_before = SelectObject(canvas, font as HGDIOBJ);
            let mut text = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(canvas, words.as_ptr(), length, &mut text);

            let width = before + (text.cx as f64 / FINE as f64 / scale).min(420.0) + after;
            let (w, h) = (pixels(width), pixels(height));
            let back = icon::note(width, scale, 8.0, mac);
            let (letters, letter_bits) = bitmap(canvas, w * FINE, h * FINE);
            let (picture, picture_bits) = bitmap(canvas, w, h);
            if let Some((x, y)) = place((width, height)).map(|p| p.0)
                && !letters.is_null()
                && !picture.is_null()
                && back.len() == (w * h * 4) as usize
            {
                // White on black, so each value says how much of a letter is there.
                let bitmap_before = SelectObject(canvas, letters as HGDIOBJ);
                SetBkMode(canvas, TRANSPARENT as _);
                SetTextColor(canvas, 0xFFFFFF);
                let mut room = RECT {
                    left: pixels(before) * FINE,
                    top: 0,
                    right: (w - pixels(after) + 1) * FINE,
                    bottom: h * FINE,
                };
                let how = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
                DrawTextW(canvas, words.as_ptr(), length, &mut room, how);
                GdiFlush();

                let (wide, fine) = (w as usize, FINE as usize);
                let letters = std::slice::from_raw_parts(letter_bits, back.len() * fine * fine);
                let out = std::slice::from_raw_parts_mut(picture_bits, back.len());
                let ink: [u32; 3] = if mac { [0x15, 0x16, 0x1B] } else { [255; 3] };
                for (i, (to, from)) in out.chunks_mut(4).zip(back.chunks(4)).enumerate() {
                    let (x, y) = (i % wide * fine, i / wide * fine);
                    let rows = (y..y + fine).flat_map(|y| (x..x + fine).map(move |x| (y * wide * fine + x) * 4));
                    let full = (fine * fine) as u32 * 255;
                    let part = rows.map(|at| letters[at] as u32).sum::<u32>();
                    for (k, ink) in ink.iter().enumerate() {
                        let mixed = (from[k] as u32 * (full - part) + ink * part) / full;
                        // Windows wants blue first, and already multiplied by the opacity.
                        to[2 - k] = (mixed * from[3] as u32 / 255) as u8;
                    }
                    to[3] = from[3];
                }
                SelectObject(canvas, picture as HGDIOBJ);
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let (at, size, from) =
                    (POINT { x: x as i32, y: y as i32 }, SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
                UpdateLayeredWindow(self.0, null_mut(), &at, &size, canvas, &from, 0, &blend, ULW_ALPHA);
                ShowWindow(self.0, SW_SHOWNOACTIVATE);
                SelectObject(canvas, bitmap_before);
            }
            DeleteObject(letters as HGDIOBJ);
            DeleteObject(picture as HGDIOBJ);
            SelectObject(canvas, font_before);
            DeleteObject(font as HGDIOBJ);
            DeleteDC(canvas);
        }
    }

    pub fn hide(&self) {
        unsafe { ShowWindow(self.0, SW_HIDE) };
    }
}

/// An empty picture and its bytes: blue, green, red, opacity.
unsafe fn bitmap(canvas: HDC, width: i32, height: i32) -> (HBITMAP, *mut u8) {
    unsafe {
        let mut about: BITMAPINFO = std::mem::zeroed();
        about.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // from the top down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(canvas, &about, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        (bitmap, bits.cast())
    }
}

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
pub fn open_permissions(_: Option<&str>) {}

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

#[cfg(test)]
mod tests {
    use super::*;

    /// Puts both notes on the real screen and reads one back.
    /// `ABRA_PICTURE` leaves them there long enough to take a picture.
    #[test]
    #[ignore = "opens windows; needs a desktop"]
    fn notes_appear() {
        let notes = [(true, "Back on MacBook-Air", 100.0), (false, "Controlling DESKTOP-7Q2K", 160.0)];
        let shown: Vec<Note> = notes
            .iter()
            .map(|(mac, words, y)| {
                let note = Note::new();
                note.show(*mac, words, |_| Some(((100.0, *y), 1.0)));
                assert_ne!(unsafe { IsWindowVisible(note.0) }, 0, "not on screen");
                note
            })
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let (r, g, b) = unsafe {
            let screen = GetDC(null_mut());
            let color = GetPixel(screen, 104, 180); // left of the pointer
            ReleaseDC(null_mut(), screen);
            (color & 255, color >> 8 & 255, color >> 16 & 255)
        };
        assert!(b > 180 && b > r + 80 && b > g, "expected blue, got {r} {g} {b}");
        if std::env::var_os("ABRA_PICTURE").is_some() {
            std::thread::sleep(std::time::Duration::from_secs(8)); // for the camera
        }
        shown.iter().for_each(Note::hide);
        assert_eq!(unsafe { IsWindowVisible(shown[0].0) }, 0);
    }
}
