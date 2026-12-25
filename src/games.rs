//! Finds out whether a game or a full-screen app is in front, where the cat
//! would be in the way. Only looks at window positions and the list of running
//! programs: it never opens the other program or sends it a message, which
//! games with anti-cheat watch for.

use windows::Win32::{
    Foundation::{CloseHandle, HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    },
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId},
};

/// Pause the cat whenever they're in front, even in a window
const GAMES: [&str; 1] = ["League of Legends"];
/// Windows' own programs, which cover the screen without being a full-screen
/// app (the desktop itself, Task View, the lock screen)
const SHELL: [&str; 5] = ["explorer", "ShellExperienceHost", "StartMenuExperienceHost", "SearchHost", "LockApp"];

/// Asked about once a second, so it remembers the last program's name
#[derive(Default)]
pub struct Watch {
    process: u32,
    name: String,
}

impl Watch {
    /// The name of the program in front if the cat should pause for it.
    /// `None` when that's not known, e.g. while switching windows.
    pub fn check(&mut self) -> Option<Option<&str>> {
        let window = unsafe { GetForegroundWindow() };
        if window.is_invalid() {
            return None;
        }
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        if process != self.process {
            self.name = program_name(process)?;
            self.process = process;
        }
        Some(pauses(&self.name, covers_monitor(window)).then_some(&self.name))
    }
}

fn pauses(name: &str, full_screen: bool) -> bool {
    let is_one_of = |list: &[&str]| list.iter().any(|n| n.eq_ignore_ascii_case(name));
    is_one_of(&GAMES) || (full_screen && !is_one_of(&SHELL))
}

fn covers_monitor(window: HWND) -> bool {
    let mut place = RECT::default();
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        GetWindowRect(window, &mut place).is_ok()
            && GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info).as_bool()
            && place == info.rcMonitor
    }
}

/// Without ".exe"
fn program_name(process: u32) -> Option<String> {
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut name = None;
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut found = Process32FirstW(list, &mut entry);
        while found.is_ok() {
            if entry.th32ProcessID == process {
                let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
                name = Some(String::from_utf16_lossy(&entry.szExeFile[..end]));
                break;
            }
            found = Process32NextW(list, &mut entry);
        }
        let _ = CloseHandle(list);
    }
    let name = name?;
    let stem =
        name.len().checked_sub(4).filter(|at| name.is_char_boundary(*at) && name[*at..].eq_ignore_ascii_case(".exe"));
    Some(stem.map_or(name.as_str(), |at| &name[..at]).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_for_games_and_full_screen_apps_only() {
        assert!(pauses("league of legends", false));
        assert!(pauses("vlc", true));
        assert!(!pauses("vlc", false));
        assert!(!pauses("Explorer", true) && !pauses("LockApp", true));
    }

    #[test]
    fn finds_this_programs_name() {
        let name = program_name(std::process::id()).unwrap();
        assert!(name.starts_with("cat_native") && !name.ends_with(".exe"), "{name}");
        assert_eq!(program_name(u32::MAX), None);
    }
}
