//! Windows dialogs, start-up entry and opening files.

use anyhow::{Result, bail};
use std::path::Path;
use std::ptr::{null, null_mut};
use tao::event_loop::EventLoop;
use tray_icon::{Icon, TrayIcon};
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

pub fn setup<T>(_: &mut EventLoop<T>) {}

pub fn set_icon(tray: &TrayIcon, image: Icon, _template: bool) {
    let _ = tray.set_icon(Some(image));
}

/// Windows text is UTF-16 with a zero at the end.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn message(title: &str, text: &str) {
    let (title, text) = (wide(title), wide(text));
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_SETFOREGROUND | MB_TOPMOST) };
}

const ADDRESS: i32 = 101;
const CODE: i32 = 102;

/// Windows has no ready-made "type something" dialog. This builds one from a
/// `DLGTEMPLATE`, the binary layout that dialogs in an .exe normally have.
pub fn ask_code() -> Option<(String, String)> {
    const BUTTON: u16 = 0x80;
    const EDIT: u16 = 0x81;
    const LABEL: u16 = 0x82;
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_MODALFRAME | DS_CENTER | DS_SETFONT | DS_SETFOREGROUND) as u32;
    let field = WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32;
    let button = WS_TABSTOP | BS_PUSHBUTTON as u32;
    // Sizes are in "dialog units", which grow with the font.
    let mut t = Template::new(style, 7, (230, 122), "Pair with a Mac");
    t.item(
        LABEL,
        0,
        (10, 8, 210, 18),
        -1,
        "On the Mac, click the Abrakeydabra icon and choose \"Pair with a Windows PC\". Then enter what it shows.",
    );
    t.item(LABEL, 0, (10, 32, 210, 9), -1, "Address (ends in .local):");
    t.item(EDIT, field, (10, 42, 210, 13), ADDRESS, "");
    t.item(LABEL, 0, (10, 62, 210, 9), -1, "Code:");
    t.item(EDIT, field | ES_UPPERCASE as u32, (10, 72, 210, 13), CODE, "");
    t.item(BUTTON, button | BS_DEFPUSHBUTTON as u32, (116, 100, 50, 14), IDOK, "Pair");
    t.item(BUTTON, button, (170, 100, 50, 14), IDCANCEL, "Cancel");

    // The layout must start on a 4-byte boundary, which Vec<u32> guarantees.
    let aligned: Vec<u32> = t.0.chunks(2).map(|c| c[0] as u32 | (*c.get(1).unwrap_or(&0) as u32) << 16).collect();
    let mut answer: Option<(String, String)> = None;
    unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            aligned.as_ptr().cast(),
            null_mut(),
            Some(on_dialog),
            (&raw mut answer) as LPARAM,
        );
    }
    answer.filter(|(address, code)| !address.is_empty() && !code.is_empty())
}

unsafe extern "system" fn on_dialog(dialog: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    unsafe {
        match msg {
            WM_INITDIALOG => {
                SetWindowLongPtrW(dialog, GWLP_USERDATA, lparam); // where to leave the answer
                1 // let Windows focus the first field
            }
            WM_COMMAND => {
                let pressed = (wparam & 0xFFFF) as i32;
                if pressed == IDOK {
                    let answer = GetWindowLongPtrW(dialog, GWLP_USERDATA) as *mut Option<(String, String)>;
                    *answer = Some((field_text(dialog, ADDRESS), field_text(dialog, CODE)));
                }
                if pressed == IDOK || pressed == IDCANCEL {
                    EndDialog(dialog, 0);
                }
                1
            }
            _ => 0,
        }
    }
}

fn field_text(dialog: HWND, id: i32) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetDlgItemTextW(dialog, id, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n as usize]).trim().to_owned()
}

/// Builds a dialog layout as 16-bit words.
struct Template(Vec<u16>);

impl Template {
    fn new(style: u32, items: u16, (width, height): (u16, u16), title: &str) -> Self {
        let mut t = Template(Vec::new());
        t.long(style);
        t.long(0); // extended style
        t.0.extend([items, 0, 0, width, height]);
        t.0.extend([0, 0]); // no menu, standard window class
        t.0.extend(wide(title));
        t.0.push(9); // font size, present because of DS_SETFONT
        t.0.extend(wide("Segoe UI"));
        t
    }

    fn item(&mut self, class: u16, style: u32, (x, y, w, h): (u16, u16, u16, u16), id: i32, text: &str) {
        if !self.0.len().is_multiple_of(2) {
            self.0.push(0); // every item starts on a 4-byte boundary
        }
        self.long(style | WS_CHILD | WS_VISIBLE);
        self.long(0);
        self.0.extend([x, y, w, h, id as u16, 0xFFFF, class]);
        self.0.extend(wide(text));
        self.0.push(0); // no extra data
    }

    fn long(&mut self, v: u32) {
        self.0.extend([v as u16, (v >> 16) as u16]);
    }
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

pub fn open_text(path: &Path) -> Result<()> {
    std::process::Command::new("notepad.exe").arg(path).spawn()?;
    Ok(())
}
