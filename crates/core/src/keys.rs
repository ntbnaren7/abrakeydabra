//! Key codes. macOS and Windows number the same physical key differently, so
//! the wire uses a third, neutral numbering: USB HID usages (usage page 7).
//! These name a *position* on the keyboard, not a character, which leaves
//! layout (QWERTY, AZERTY, Hindi...) to the machine that receives the key.

/// A USB HID keyboard usage, e.g. 0x04 is the key labelled A on a US keyboard.
pub type Usage = u8;

pub const CAPS_LOCK: Usage = 0x39;
pub const PAUSE: Usage = 0x48;
pub const NUM_LOCK: Usage = 0x53;
pub const L_CTRL: Usage = 0xE0;
pub const L_SHIFT: Usage = 0xE1;
pub const L_ALT: Usage = 0xE2;
/// "GUI" is the USB name for Cmd on a Mac and the Windows key on a PC.
pub const L_GUI: Usage = 0xE3;
pub const R_CTRL: Usage = 0xE4;
pub const R_SHIFT: Usage = 0xE5;
pub const R_ALT: Usage = 0xE6;
pub const R_GUI: Usage = 0xE7;

pub fn is_modifier(u: Usage) -> bool {
    (L_CTRL..=R_GUI).contains(&u)
}

/// Exchange Ctrl and Cmd/Win, so that Cmd+C on a Mac arrives as Ctrl+C on
/// Windows and Ctrl+C on Windows arrives as Cmd+C on a Mac. The swap is its own
/// inverse, which is why one function serves both directions.
pub fn swap_ctrl_gui(u: Usage) -> Usage {
    match u {
        L_CTRL => L_GUI,
        L_GUI => L_CTRL,
        R_CTRL => R_GUI,
        R_GUI => R_CTRL,
        other => other,
    }
}

/// A set of held keys: one bit for each of the 256 possible usages.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct KeySet([u64; 4]);

impl KeySet {
    pub fn contains(&self, u: Usage) -> bool {
        self.0[u as usize / 64] & (1 << (u % 64)) != 0
    }
    pub fn insert(&mut self, u: Usage) {
        self.0[u as usize / 64] |= 1 << (u % 64);
    }
    /// Returns whether the key was in the set.
    pub fn remove(&mut self, u: Usage) -> bool {
        let had = self.contains(u);
        self.0[u as usize / 64] &= !(1 << (u % 64));
        had
    }
    pub fn iter(&self) -> impl Iterator<Item = Usage> + use<> {
        let copy = *self;
        (0..=u8::MAX).filter(move |u| copy.contains(*u))
    }
}

impl FromIterator<Usage> for KeySet {
    fn from_iter<T: IntoIterator<Item = Usage>>(iter: T) -> Self {
        let mut set = KeySet::default();
        iter.into_iter().for_each(|u| set.insert(u));
        set
    }
}

impl std::fmt::Debug for KeySet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// The key that switches where your keyboard and pointer go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    ctrl: bool,
    shift: bool,
    alt: bool,
    gui: bool,
    pub key: Usage,
}

impl Hotkey {
    /// Parses text such as `ctrl+alt+space`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut hk = Hotkey { ctrl: false, shift: false, alt: false, gui: false, key: 0 };
        for part in text.split('+').map(|p| p.trim().to_lowercase()) {
            match part.as_str() {
                "ctrl" | "control" => hk.ctrl = true,
                "shift" => hk.shift = true,
                "alt" | "option" | "opt" => hk.alt = true,
                "cmd" | "win" | "gui" => hk.gui = true,
                name => {
                    let key = by_name(name).ok_or_else(|| format!("unknown key {name:?} in hotkey {text:?}"))?;
                    if hk.key != 0 {
                        return Err(format!("hotkey {text:?} has more than one main key"));
                    }
                    hk.key = key;
                }
            }
        }
        if hk.key == 0 {
            return Err(format!("hotkey {text:?} needs a main key, e.g. ctrl+alt+space"));
        }
        if !(hk.ctrl || hk.alt || hk.gui) && !(0x3A..=0x73).contains(&hk.key) {
            return Err(format!("hotkey {text:?} would fire while typing; add ctrl, alt or cmd"));
        }
        Ok(hk)
    }

    /// Extra held modifiers are allowed on purpose. This is also the way *out*
    /// of the other machine, so it must not fail because an unrelated key is
    /// believed to be down.
    pub fn matches(&self, pressed: Usage, held: &KeySet) -> bool {
        let any = |a, b| held.contains(a) || held.contains(b);
        pressed == self.key
            && (!self.ctrl || any(L_CTRL, R_CTRL))
            && (!self.shift || any(L_SHIFT, R_SHIFT))
            && (!self.alt || any(L_ALT, R_ALT))
            && (!self.gui || any(L_GUI, R_GUI))
    }
}

fn by_name(name: &str) -> Option<Usage> {
    let bytes = name.as_bytes();
    if let [c] = bytes {
        match c {
            b'a'..=b'z' => return Some(0x04 + c - b'a'),
            b'1'..=b'9' => return Some(0x1E + c - b'1'),
            b'0' => return Some(0x27),
            _ => {}
        }
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return match n {
            1..=12 => Some(0x3A + n - 1),
            13..=24 => Some(0x68 + n - 13),
            _ => None,
        };
    }
    Some(match name {
        "enter" | "return" => 0x28,
        "esc" | "escape" => 0x29,
        "backspace" => 0x2A,
        "tab" => 0x2B,
        "space" => 0x2C,
        "minus" | "-" => 0x2D,
        "equal" | "=" => 0x2E,
        "[" => 0x2F,
        "]" => 0x30,
        "backslash" | "\\" => 0x31,
        ";" => 0x33,
        "'" => 0x34,
        "grave" | "`" => 0x35,
        "," => 0x36,
        "." => 0x37,
        "/" => 0x38,
        _ => return None,
    })
}

/// macOS virtual key code for each usage.
#[rustfmt::skip]
const MAC: &[(Usage, u16)] = &[
    // letters a..z
    (0x04, 0x00), (0x05, 0x0B), (0x06, 0x08), (0x07, 0x02), (0x08, 0x0E), (0x09, 0x03), (0x0A, 0x05),
    (0x0B, 0x04), (0x0C, 0x22), (0x0D, 0x26), (0x0E, 0x28), (0x0F, 0x25), (0x10, 0x2E), (0x11, 0x2D),
    (0x12, 0x1F), (0x13, 0x23), (0x14, 0x0C), (0x15, 0x0F), (0x16, 0x01), (0x17, 0x11), (0x18, 0x20),
    (0x19, 0x09), (0x1A, 0x0D), (0x1B, 0x07), (0x1C, 0x10), (0x1D, 0x06),
    // digits 1..9, 0
    (0x1E, 0x12), (0x1F, 0x13), (0x20, 0x14), (0x21, 0x15), (0x22, 0x17), (0x23, 0x16), (0x24, 0x1A),
    (0x25, 0x1C), (0x26, 0x19), (0x27, 0x1D),
    // enter esc backspace tab space - = [ ] \ ; ' ` , . / caps
    (0x28, 0x24), (0x29, 0x35), (0x2A, 0x33), (0x2B, 0x30), (0x2C, 0x31), (0x2D, 0x1B), (0x2E, 0x18),
    (0x2F, 0x21), (0x30, 0x1E), (0x31, 0x2A), (0x33, 0x29), (0x34, 0x27), (0x35, 0x32), (0x36, 0x2B),
    (0x37, 0x2F), (0x38, 0x2C), (CAPS_LOCK, 0x39),
    // F1..F12
    (0x3A, 0x7A), (0x3B, 0x78), (0x3C, 0x63), (0x3D, 0x76), (0x3E, 0x60), (0x3F, 0x61), (0x40, 0x62),
    (0x41, 0x64), (0x42, 0x65), (0x43, 0x6D), (0x44, 0x67), (0x45, 0x6F),
    // insert(help) home pgup delete end pgdn right left down up
    (0x49, 0x72), (0x4A, 0x73), (0x4B, 0x74), (0x4C, 0x75), (0x4D, 0x77), (0x4E, 0x79), (0x4F, 0x7C),
    (0x50, 0x7B), (0x51, 0x7D), (0x52, 0x7E),
    // keypad: numlock(clear) / * - + enter 1..9 0 . =
    (NUM_LOCK, 0x47), (0x54, 0x4B), (0x55, 0x43), (0x56, 0x4E), (0x57, 0x45), (0x58, 0x4C), (0x59, 0x53),
    (0x5A, 0x54), (0x5B, 0x55), (0x5C, 0x56), (0x5D, 0x57), (0x5E, 0x58), (0x5F, 0x59), (0x60, 0x5B),
    (0x61, 0x5C), (0x62, 0x52), (0x63, 0x41), (0x67, 0x51),
    // ISO key beside left shift, menu key
    (0x64, 0x0A), (0x65, 0x6E),
    // F13..F20
    (0x68, 0x69), (0x69, 0x6B), (0x6A, 0x71), (0x6B, 0x6A), (0x6C, 0x40), (0x6D, 0x4F), (0x6E, 0x50), (0x6F, 0x5A),
    // modifiers
    (L_CTRL, 0x3B), (L_SHIFT, 0x38), (L_ALT, 0x3A), (L_GUI, 0x37),
    (R_CTRL, 0x3E), (R_SHIFT, 0x3C), (R_ALT, 0x3D), (R_GUI, 0x36),
];

/// Marks a Windows scancode that is sent with the "extended" (0xE0) prefix.
pub const EXTENDED: u16 = 0xE000;

/// Windows (PS/2 set 1) scancode for each usage.
#[rustfmt::skip]
const WIN: &[(Usage, u16)] = &[
    // letters a..z
    (0x04, 0x1E), (0x05, 0x30), (0x06, 0x2E), (0x07, 0x20), (0x08, 0x12), (0x09, 0x21), (0x0A, 0x22),
    (0x0B, 0x23), (0x0C, 0x17), (0x0D, 0x24), (0x0E, 0x25), (0x0F, 0x26), (0x10, 0x32), (0x11, 0x31),
    (0x12, 0x18), (0x13, 0x19), (0x14, 0x10), (0x15, 0x13), (0x16, 0x1F), (0x17, 0x14), (0x18, 0x16),
    (0x19, 0x2F), (0x1A, 0x11), (0x1B, 0x2D), (0x1C, 0x15), (0x1D, 0x2C),
    // digits 1..9, 0
    (0x1E, 0x02), (0x1F, 0x03), (0x20, 0x04), (0x21, 0x05), (0x22, 0x06), (0x23, 0x07), (0x24, 0x08),
    (0x25, 0x09), (0x26, 0x0A), (0x27, 0x0B),
    // enter esc backspace tab space - = [ ] \ ; ' ` , . / caps
    (0x28, 0x1C), (0x29, 0x01), (0x2A, 0x0E), (0x2B, 0x0F), (0x2C, 0x39), (0x2D, 0x0C), (0x2E, 0x0D),
    (0x2F, 0x1A), (0x30, 0x1B), (0x31, 0x2B), (0x33, 0x27), (0x34, 0x28), (0x35, 0x29), (0x36, 0x33),
    (0x37, 0x34), (0x38, 0x35), (CAPS_LOCK, 0x3A),
    // F1..F12
    (0x3A, 0x3B), (0x3B, 0x3C), (0x3C, 0x3D), (0x3D, 0x3E), (0x3E, 0x3F), (0x3F, 0x40), (0x40, 0x41),
    (0x41, 0x42), (0x42, 0x43), (0x43, 0x44), (0x44, 0x57), (0x45, 0x58),
    // print screen, scroll lock, pause
    (0x46, EXTENDED | 0x37), (0x47, 0x46), (PAUSE, 0x45),
    // insert home pgup delete end pgdn right left down up
    (0x49, EXTENDED | 0x52), (0x4A, EXTENDED | 0x47), (0x4B, EXTENDED | 0x49), (0x4C, EXTENDED | 0x53),
    (0x4D, EXTENDED | 0x4F), (0x4E, EXTENDED | 0x51), (0x4F, EXTENDED | 0x4D), (0x50, EXTENDED | 0x4B),
    (0x51, EXTENDED | 0x50), (0x52, EXTENDED | 0x48),
    // keypad: numlock / * - + enter 1..9 0 . =
    (NUM_LOCK, EXTENDED | 0x45), (0x54, EXTENDED | 0x35), (0x55, 0x37), (0x56, 0x4A), (0x57, 0x4E),
    (0x58, EXTENDED | 0x1C), (0x59, 0x4F), (0x5A, 0x50), (0x5B, 0x51), (0x5C, 0x4B), (0x5D, 0x4C),
    (0x5E, 0x4D), (0x5F, 0x47), (0x60, 0x48), (0x61, 0x49), (0x62, 0x52), (0x63, 0x53), (0x67, 0x59),
    // ISO key beside left shift, menu key
    (0x64, 0x56), (0x65, EXTENDED | 0x5D),
    // F13..F24
    (0x68, 0x64), (0x69, 0x65), (0x6A, 0x66), (0x6B, 0x67), (0x6C, 0x68), (0x6D, 0x69), (0x6E, 0x6A),
    (0x6F, 0x6B), (0x70, 0x6C), (0x71, 0x6D), (0x72, 0x6E), (0x73, 0x76),
    // mute, volume up, volume down
    (0x7F, EXTENDED | 0x20), (0x80, EXTENDED | 0x30), (0x81, EXTENDED | 0x2E),
    // modifiers
    (L_CTRL, 0x1D), (L_SHIFT, 0x2A), (L_ALT, 0x38), (L_GUI, EXTENDED | 0x5B),
    (R_CTRL, EXTENDED | 0x1D), (R_SHIFT, 0x36), (R_ALT, EXTENDED | 0x38), (R_GUI, EXTENDED | 0x5C),
];

fn forward(table: &[(Usage, u16)], u: Usage) -> Option<u16> {
    table.iter().find(|(x, _)| *x == u).map(|(_, code)| *code)
}
fn backward(table: &[(Usage, u16)], code: u16) -> Option<Usage> {
    table.iter().find(|(_, c)| *c == code).map(|(u, _)| *u)
}

pub fn to_mac(u: Usage) -> Option<u16> {
    forward(MAC, u)
}
pub fn from_mac(code: u16) -> Option<Usage> {
    backward(MAC, code)
}
pub fn to_windows(u: Usage) -> Option<u16> {
    forward(WIN, u)
}
pub fn from_windows(code: u16) -> Option<Usage> {
    backward(WIN, code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn tables_have_no_duplicates() {
        for table in [MAC, WIN] {
            let usages: HashSet<_> = table.iter().map(|x| x.0).collect();
            let codes: HashSet<_> = table.iter().map(|x| x.1).collect();
            assert_eq!(usages.len(), table.len());
            assert_eq!(codes.len(), table.len());
        }
    }

    #[test]
    fn every_mac_key_exists_on_windows() {
        for (u, _) in MAC {
            assert!(to_windows(*u).is_some(), "usage {u:#x} has no Windows scancode");
        }
    }

    #[test]
    fn known_keys() {
        // Mac kVK_ANSI_C -> usage c -> PC scancode for C.
        assert_eq!(from_mac(0x08).and_then(to_windows), Some(0x2E));
        // Left arrow is an extended key on Windows; keypad 4 shares its low byte.
        assert_eq!(from_mac(0x7B).and_then(to_windows), Some(EXTENDED | 0x4B));
        assert_eq!(from_mac(0x56).and_then(to_windows), Some(0x4B));
    }

    #[test]
    fn hotkey_parsing_and_matching() {
        let hk = Hotkey::parse("Ctrl+Alt+Space").unwrap();
        let held: KeySet = [L_CTRL, R_ALT].into_iter().collect();
        assert!(hk.matches(0x2C, &held));
        assert!(!hk.matches(0x2C, &[L_CTRL].into_iter().collect()));
        assert!(!hk.matches(0x2B, &held));
        assert!(Hotkey::parse("a").is_err());
        assert!(Hotkey::parse("ctrl+alt").is_err());
        assert!(Hotkey::parse("ctrl+a+b").is_err());
        assert!(Hotkey::parse("f19").is_ok());
    }
}
