//! Hotkeys as text ("Ctrl+Alt+C"), written like the Electron version does so
//! its settings keep working.

use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

/// Name, scan code (0xE0.. for the extended keys) and virtual key. Going by
/// scan code, a key has the same name whatever the keyboard layout.
const KEYS: [(&str, u32, u32); 30] = [
    ("Space", 0x39, 0x20),
    ("Tab", 0x0F, 0x09),
    ("Enter", 0x1C, 0x0D),
    ("Backspace", 0x0E, 0x08),
    ("Delete", 0xE053, 0x2E),
    ("Insert", 0xE052, 0x2D),
    ("Home", 0xE047, 0x24),
    ("End", 0xE04F, 0x23),
    ("PageUp", 0xE049, 0x21),
    ("PageDown", 0xE051, 0x22),
    ("Up", 0xE048, 0x26),
    ("Down", 0xE050, 0x28),
    ("Left", 0xE04B, 0x25),
    ("Right", 0xE04D, 0x27),
    ("-", 0x0C, 0xBD),
    ("=", 0x0D, 0xBB),
    ("[", 0x1A, 0xDB),
    ("]", 0x1B, 0xDD),
    ("\\", 0x2B, 0xDC),
    (";", 0x27, 0xBA),
    ("'", 0x28, 0xDE),
    (",", 0x33, 0xBC),
    (".", 0x34, 0xBE),
    ("/", 0x35, 0xBF),
    ("`", 0x29, 0xC0),
    ("numadd", 0x4E, 0x6B),
    ("numsub", 0x4A, 0x6D),
    ("nummult", 0x37, 0x6A),
    ("numdiv", 0xE035, 0x6F),
    ("numdec", 0x53, 0x6E),
];
/// Letters and digits in the order of their scan codes
const ROWS: [(u32, &str); 4] = [(0x02, "1234567890"), (0x10, "QWERTYUIOP"), (0x1E, "ASDFGHJKL"), (0x2C, "ZXCVBNM")];
/// The number pad's digits from scan code 0x47 on
const PAD: &str = "789-456+1230";

/// The name of the key with this scan code, if a hotkey can use it
pub fn name(scan: u32) -> Option<String> {
    if let Some((key, ..)) = KEYS.iter().find(|k| k.1 == scan) {
        return Some((*key).into());
    }
    let nth = |row: &str, first: u32| row.chars().nth(scan.checked_sub(first)? as usize);
    if let Some(key) = ROWS.iter().find_map(|(first, row)| nth(row, *first)) {
        return Some(key.into());
    }
    if let Some(digit) = nth(PAD, 0x47).filter(char::is_ascii_digit) {
        return Some(format!("num{digit}"));
    }
    let number = match scan {
        0x3B..=0x44 => scan - 0x3A,
        0x57 | 0x58 => scan - 0x4C,
        0x64..=0x6E => scan - 0x57,
        0x76 => 24,
        _ => return None,
    };
    Some(format!("F{number}"))
}

fn virtual_key(name: &str) -> Option<u32> {
    if let Some(key) = KEYS.iter().find(|k| k.0.eq_ignore_ascii_case(name)) {
        return Some(key.2);
    }
    if let [c] = name.as_bytes()
        && c.is_ascii_alphanumeric()
    {
        return Some(c.to_ascii_uppercase().into());
    }
    let number = |prefix: &str| name.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok());
    match (number("num"), number("F")) {
        (Some(n @ 0..=9), _) => Some(0x60 + n),
        (_, Some(n @ 1..=24)) => Some(0x6F + n),
        _ => None,
    }
}

/// A hotkey as Windows wants it
pub fn parse(hotkey: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let (modifiers, key) = hotkey.rsplit_once('+').unwrap_or(("", hotkey));
    let mut all = HOT_KEY_MODIFIERS::default();
    for modifier in modifiers.split('+').filter(|m| !m.is_empty()) {
        all |= match modifier {
            "Ctrl" => MOD_CONTROL,
            "Alt" => MOD_ALT,
            "Shift" => MOD_SHIFT,
            "Super" => MOD_WIN,
            _ => return None,
        };
    }
    Some((all, virtual_key(key)?))
}

/// How the hotkey is written for the user
pub fn display(hotkey: &str) -> String {
    hotkey.replacen("Super", "Win", 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_can_be_registered_and_is_unique() {
        let mut names: Vec<_> = (0..0x80).chain(0xE000..0xE080).filter_map(name).collect();
        // 30 named keys, 26 letters, 10 digits, 10 on the number pad, F1-F24
        assert_eq!(names.len(), 100);
        let mut keys: Vec<_> = names.iter().map(|n| parse(n).unwrap_or_else(|| panic!("{n}")).1).collect();
        keys.sort();
        keys.dedup();
        names.sort();
        names.dedup();
        assert_eq!((keys.len(), names.len()), (100, 100));
        assert_eq!(names.iter().filter(|n| n.len() > 1 && n.starts_with('F')).count(), 24);
    }

    #[test]
    fn names_keys_like_the_electron_version() {
        let names = [0x02, 0x0B, 0x10, 0x2E, 0x3B, 0x57, 0x58, 0x64, 0x76, 0x52, 0x4F, 0x35, 0xE035].map(name);
        let names = names.map(|n| n.unwrap());
        assert_eq!(names, ["1", "0", "Q", "C", "F1", "F11", "F12", "F13", "F24", "num0", "num1", "/", "numdiv"]);
        for other in [0x01, 0x1D, 0x2A, 0x38, 0x3A, 0xE01C, 0xE05B] {
            assert_eq!(name(other), None, "{other:x}");
        }
    }

    #[test]
    fn reads_saved_hotkeys() {
        assert_eq!(parse("Ctrl+Alt+C"), Some((MOD_CONTROL | MOD_ALT, 0x43)));
        assert_eq!(parse("Shift+Super+F12"), Some((MOD_SHIFT | MOD_WIN, 0x7B)));
        assert_eq!(parse("F2"), Some((HOT_KEY_MODIFIERS(0), 0x71)));
        assert_ne!(parse("Ctrl+numsub"), parse("Ctrl+-"));
        for bad in ["", "Ctrl+", "Hyper+A", "Ctrl+Nope", "F25", "Ctrl+é"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn shows_super_as_win() {
        assert_eq!(display("Ctrl+Super+C"), "Ctrl+Win+C");
    }
}
