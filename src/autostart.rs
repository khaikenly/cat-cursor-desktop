//! Starting with Windows: an entry in the user's own Run list.

use windows::{
    Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    },
    core::{HSTRING, PCWSTR, Result, w},
};

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Not the Electron version's name, so both can be installed
const NAME: PCWSTR = w!("Cat Cursor Native");

fn command() -> Option<HSTRING> {
    let exe = std::env::current_exe().ok()?;
    Some(HSTRING::from(format!("\"{}\"", exe.display())))
}

/// Whether this copy of the app starts with Windows
pub fn is_on() -> bool {
    let mut value = [0u16; 1024];
    let mut size = size_of_val(&value) as u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let length = value.iter().position(|c| *c == 0).unwrap_or(0);
    found.is_ok() && command().is_some_and(|c| *c == value[..length])
}

pub fn set(on: bool) -> Result<()> {
    unsafe {
        match command().filter(|_| on) {
            Some(command) => {
                let size = (command.len() + 1) * 2;
                RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(command.as_ptr().cast()), size as u32).ok()
            }
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME).ok(),
        }
    }
}
