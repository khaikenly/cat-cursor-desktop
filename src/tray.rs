//! The icon next to the clock and its menu.

use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
                NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CheckMenuRadioItem, CreatePopupMenu, DestroyMenu, GetCursorPos, GetSystemMetrics, HICON,
                MF_BYCOMMAND, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, SM_MENUDROPALIGNMENT,
                SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON,
                TrackPopupMenu, WM_APP,
            },
        },
    },
    core::{HSTRING, PCWSTR, Result},
};

use crate::{coat::Fur, keys, settings::Settings};

/// The message that says what the mouse did to the icon
pub const CLICKED: u32 = WM_APP + 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Cat(Fur),
    Sound,
    Yarn,
    Bigger,
    Smaller,
    ResetSize,
    Show,
    PauseInGames,
    Hotkey,
    Autostart,
    Quit,
}

#[derive(Debug, PartialEq)]
enum Mark {
    None,
    Check(bool),
    Radio(bool),
}

#[derive(Debug)]
enum Item {
    Separator,
    Entry { label: String, enabled: bool, mark: Mark, command: Option<Command> },
}

/// What the menu shows
pub struct View<'a> {
    pub settings: &'a Settings,
    pub visible: bool,
    /// The game or full-screen app the cat makes way for
    pub paused_for: Option<&'a str>,
    /// The hotkey works
    pub hotkey_active: bool,
    /// The hotkey is released on purpose while a new one is recorded
    pub recording: bool,
    /// `None` when this build can't start with Windows
    pub autostart: Option<bool>,
}

fn items(view: &View) -> Vec<Item> {
    let settings = view.settings;
    let entry = |label: &str, enabled, mark, command| Item::Entry { label: label.into(), enabled, mark, command };
    let cat = |label, fur| entry(label, true, Mark::Radio(settings.cat == fur), Some(Command::Cat(fur)));
    let check = |label, on, command| entry(label, true, Mark::Check(on), Some(command));
    let plain = |label: &str, enabled, command| entry(label, enabled, Mark::None, Some(command));
    let hotkey = settings.hotkey.as_deref().map(keys::display);
    let show = match hotkey.as_ref().filter(|_| view.hotkey_active) {
        Some(hotkey) => format!("Show cat\t{hotkey}"),
        None => "Show cat".into(),
    };
    let change = match &hotkey {
        None => "Set show/hide hotkey…".into(),
        Some(hotkey) if view.hotkey_active || view.recording => format!("Change hotkey ({hotkey})…"),
        Some(hotkey) => format!("Change hotkey ({hotkey}, taken by another app)…"),
    };
    let mut items = vec![
        cat("Black cat", Fur::Black),
        cat("Orange striped cat", Fur::Orange),
        cat("Brown tabby cat", Fur::Tabby),
        cat("Grey tabby cat", Fur::Grey),
        cat("Calico cat", Fur::Calico),
        Item::Separator,
        check("Sound", settings.sound, Command::Sound),
        check("Show yarn", settings.yarn, Command::Yarn),
        Item::Separator,
        entry(&format!("Cat size: {:.0}%", settings.size * 100.0), false, Mark::None, None),
        plain("+  Bigger", settings.next_size(true).is_some(), Command::Bigger),
        plain("−  Smaller", settings.next_size(false).is_some(), Command::Smaller),
        plain("Reset size", settings.size != 1.0, Command::ResetSize),
        Item::Separator,
        check(&show, view.visible, Command::Show),
    ];
    if let Some(name) = view.paused_for {
        items.push(entry(&format!("Paused while {name} is in front"), false, Mark::None, None));
    }
    items.extend([
        check("Pause in games and full-screen apps", settings.pause_in_games, Command::PauseInGames),
        plain(&change, true, Command::Hotkey),
        entry(
            "Start with Windows",
            view.autostart.is_some(),
            Mark::Check(view.autostart == Some(true)),
            Some(Command::Autostart),
        ),
        Item::Separator,
        plain("Quit", true, Command::Quit),
    ]);
    items
}

/// Shows the menu at the mouse until the user picks something or leaves
pub fn show_menu(window: HWND, view: &View) -> Result<Option<Command>> {
    let items = items(view);
    unsafe {
        let menu = CreatePopupMenu()?;
        for (i, item) in items.iter().enumerate() {
            let id = i + 1;
            match item {
                Item::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?,
                Item::Entry { label, enabled, mark, .. } => {
                    let mut flags = MF_STRING;
                    if !enabled {
                        flags |= MF_GRAYED;
                    }
                    if *mark == Mark::Check(true) {
                        flags |= MF_CHECKED;
                    }
                    AppendMenuW(menu, flags, id, &HSTRING::from(label))?;
                    if *mark == Mark::Radio(true) {
                        let id = id as u32;
                        CheckMenuRadioItem(menu, id, id, id, MF_BYCOMMAND.0)?;
                    }
                }
            }
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p)?;
        // Otherwise the menu doesn't close when the user clicks elsewhere
        let _ = SetForegroundWindow(window);
        let side = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 { TPM_RIGHTALIGN } else { TPM_LEFTALIGN };
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | side;
        let chosen = TrackPopupMenu(menu, flags, p.x, p.y, None, window, None).0 as usize;
        DestroyMenu(menu)?;
        Ok(match chosen.checked_sub(1).and_then(|i| items.get(i)) {
            Some(Item::Entry { command, .. }) => *command,
            _ => None,
        })
    }
}

pub struct Icon {
    window: HWND,
    image: HICON,
}

impl Icon {
    pub fn new(window: HWND, image: HICON) -> Self {
        Self { window, image }
    }

    fn send(&self, message: NOTIFY_ICON_MESSAGE, tooltip: &str) -> bool {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: CLICKED,
            hIcon: self.image,
            ..Default::default()
        };
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // The last character stays 0
        let room = data.szTip.len() - 1;
        for (to, from) in data.szTip[..room].iter_mut().zip(tooltip.encode_utf16()) {
            *to = from;
        }
        unsafe { Shell_NotifyIconW(message, &data) }.as_bool()
    }

    /// Adds the icon, also again after Explorer restarted
    pub fn add(&self, tooltip: &str) {
        if !self.send(NIM_ADD, tooltip) || !self.send(NIM_SETVERSION, tooltip) {
            eprintln!("Couldn't add the tray icon.");
        }
    }

    pub fn remove(&self) {
        self.send(NIM_DELETE, "");
    }

    pub fn set_tooltip(&self, tooltip: &str) {
        self.send(NIM_MODIFY, tooltip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(view: &View) -> Vec<(String, bool)> {
        items(view)
            .into_iter()
            .filter_map(|item| match item {
                Item::Separator => None,
                Item::Entry { label, enabled, .. } => Some((label, enabled)),
            })
            .collect()
    }

    #[test]
    fn has_the_items_of_the_electron_version_and_the_new_cats() {
        let settings = Settings { hotkey: Some("Ctrl+Super+C".into()), size: 3.0, ..Default::default() };
        let mut view = View {
            settings: &settings,
            visible: true,
            paused_for: None,
            hotkey_active: true,
            recording: false,
            autostart: None,
        };
        let on = |label: &str| (label.to_string(), true);
        let off = |label: &str| (label.to_string(), false);
        let expected = [
            on("Black cat"),
            on("Orange striped cat"),
            on("Brown tabby cat"),
            on("Grey tabby cat"),
            on("Calico cat"),
            on("Sound"),
            on("Show yarn"),
            off("Cat size: 300%"),
            off("+  Bigger"),
            on("−  Smaller"),
            on("Reset size"),
            on("Show cat\tCtrl+Win+C"),
            on("Pause in games and full-screen apps"),
            on("Change hotkey (Ctrl+Win+C)…"),
            off("Start with Windows"),
            on("Quit"),
        ];
        assert_eq!(labels(&view), expected);
        view.hotkey_active = false;
        view.paused_for = Some("vlc");
        assert_eq!(labels(&view)[12], off("Paused while vlc is in front"));
        assert!(labels(&view).contains(&on("Change hotkey (Ctrl+Win+C, taken by another app)…")));
        view.recording = true;
        assert!(labels(&view).contains(&on("Change hotkey (Ctrl+Win+C)…")));
        let settings = Settings::default();
        view.settings = &settings;
        assert!(labels(&view).contains(&on("Set show/hide hotkey…")) && labels(&view).contains(&off("Reset size")));
    }
}
