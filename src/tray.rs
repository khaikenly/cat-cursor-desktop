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
                HMENU, MF_BYCOMMAND, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, SM_MENUDROPALIGNMENT,
                SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON,
                TrackPopupMenu, WM_APP,
            },
        },
    },
    core::{HSTRING, PCWSTR, Result},
};

use crate::{
    coat::Fur,
    daylight::Daylight,
    holiday::Holidays,
    island::{Bed, Corner},
    keys,
    settings::Settings,
};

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
    Island,
    Feed,
    IslandCorner(Corner),
    IslandBigger,
    IslandSmaller,
    ResetIslandSize,
    Daylight(Daylight),
    Holidays(Holidays),
    Bed(Bed),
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
    /// Opens a menu of its own
    Group {
        label: &'static str,
        items: Vec<Item>,
    },
    Entry {
        label: String,
        enabled: bool,
        mark: Mark,
        command: Option<Command>,
    },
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
    let island = match hotkey.as_ref().filter(|_| view.hotkey_active) {
        Some(hotkey) => format!("Cat island\t{hotkey}"),
        None => "Cat island".into(),
    };
    let corner =
        |label, corner| entry(label, true, Mark::Radio(settings.island == corner), Some(Command::IslandCorner(corner)));
    let island_settings = Item::Group {
        label: "Island corner and size",
        items: vec![
            corner("Bottom right", Corner::BottomRight),
            corner("Bottom left", Corner::BottomLeft),
            corner("Top right", Corner::TopRight),
            corner("Top left", Corner::TopLeft),
            Item::Separator,
            entry(&format!("Island size: {:.0}%", settings.island_size * 100.0), false, Mark::None, None),
            plain("+  Bigger", settings.next_island_size(true).is_some(), Command::IslandBigger),
            plain("−  Smaller", settings.next_island_size(false).is_some(), Command::IslandSmaller),
            plain("Reset size", settings.island_size != 1.0, Command::ResetIslandSize),
        ],
    };
    let light =
        |label, light| entry(label, true, Mark::Radio(settings.daylight == light), Some(Command::Daylight(light)));
    let daylight = Item::Group {
        label: "Day and night",
        items: vec![
            light("Auto (by the clock)", Daylight::Auto),
            light("Always day", Daylight::Day),
            light("Always night", Daylight::Night),
        ],
    };
    let holiday =
        |label, chosen| entry(label, true, Mark::Radio(settings.holidays == chosen), Some(Command::Holidays(chosen)));
    let holidays = Item::Group {
        label: "Holidays",
        items: vec![
            holiday("Auto (by the date)", Holidays::Auto),
            holiday("None", Holidays::None),
            holiday("New Year", Holidays::NewYear),
            holiday("Tết", Holidays::Tet),
            holiday("Halloween", Holidays::Halloween),
            holiday("Christmas", Holidays::Christmas),
        ],
    };
    let bed = |label, bed| entry(label, true, Mark::Radio(settings.bed == bed), Some(Command::Bed(bed)));
    let beds =
        Item::Group { label: "Cat bed", items: vec![bed("Cushion", Bed::Cushion), bed("Cardboard house", Bed::House)] };
    let change = match &hotkey {
        None => "Set island hotkey…".into(),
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
        check(&island, settings.on_island, Command::Island),
        plain("Feed the cat", true, Command::Feed),
        island_settings,
        daylight,
        holidays,
        beds,
        Item::Separator,
        check("Show cat", view.visible, Command::Show),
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

/// Makes a menu whose entries have the numbers of their commands in `commands`,
/// counted from 1
fn build(items: &[Item], commands: &mut Vec<Option<Command>>) -> Result<HMENU> {
    unsafe {
        let menu = CreatePopupMenu()?;
        for item in items {
            match item {
                Item::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?,
                Item::Group { label, items } => {
                    // Belongs to `menu` from here on and goes away with it
                    let inner = build(items, commands)?;
                    AppendMenuW(menu, MF_POPUP, inner.0 as usize, &HSTRING::from(*label))?;
                }
                Item::Entry { label, enabled, mark, command } => {
                    commands.push(*command);
                    let id = commands.len();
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
        Ok(menu)
    }
}

/// Shows the menu at the mouse until the user picks something or leaves
pub fn show_menu(window: HWND, view: &View) -> Result<Option<Command>> {
    let mut commands = Vec::new();
    let menu = build(&items(view), &mut commands)?;
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p)?;
        // Otherwise the menu doesn't close when the user clicks elsewhere
        let _ = SetForegroundWindow(window);
        let side = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 { TPM_RIGHTALIGN } else { TPM_LEFTALIGN };
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | side;
        let chosen = TrackPopupMenu(menu, flags, p.x, p.y, None, window, None).0 as usize;
        DestroyMenu(menu)?;
        Ok(chosen.checked_sub(1).and_then(|i| commands.get(i).copied()).flatten())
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
    use windows::Win32::UI::WindowsAndMessaging::GetMenuState;

    use super::*;

    fn labels(view: &View) -> Vec<(String, bool)> {
        items(view)
            .into_iter()
            .filter_map(|item| match item {
                Item::Separator => None,
                Item::Group { label, .. } => Some((label.into(), true)),
                Item::Entry { label, enabled, .. } => Some((label, enabled)),
            })
            .collect()
    }

    #[test]
    fn has_all_its_items() {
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
            on("Cat island\tCtrl+Win+C"),
            on("Feed the cat"),
            on("Island corner and size"),
            on("Day and night"),
            on("Holidays"),
            on("Cat bed"),
            on("Show cat"),
            on("Pause in games and full-screen apps"),
            on("Change hotkey (Ctrl+Win+C)…"),
            off("Start with Windows"),
            on("Quit"),
        ];
        assert_eq!(labels(&view), expected);
        view.hotkey_active = false;
        view.paused_for = Some("vlc");
        assert_eq!(labels(&view)[18], off("Paused while vlc is in front"));
        assert!(labels(&view).contains(&on("Change hotkey (Ctrl+Win+C, taken by another app)…")));
        view.recording = true;
        assert!(labels(&view).contains(&on("Change hotkey (Ctrl+Win+C)…")));
        let settings = Settings::default();
        view.settings = &settings;
        assert!(labels(&view).contains(&on("Set island hotkey…")) && labels(&view).contains(&off("Reset size")));
    }

    #[test]
    fn numbers_every_entry_also_those_of_the_inner_menu() {
        let settings = Settings { island: Corner::TopRight, on_island: true, ..Default::default() };
        let view = View {
            settings: &settings,
            visible: true,
            paused_for: None,
            hotkey_active: false,
            recording: false,
            autostart: None,
        };
        let mut commands = Vec::new();
        let menu = build(&items(&view), &mut commands).unwrap();
        let at = |command| commands.iter().position(|c| *c == Some(command)).unwrap() as u32 + 1;
        let checked = |command| {
            let state = unsafe { GetMenuState(menu, at(command), MF_BYCOMMAND) };
            state & MF_CHECKED.0 != 0
        };
        assert!(checked(Command::Island) && checked(Command::IslandCorner(Corner::TopRight)));
        assert!(!checked(Command::IslandCorner(Corner::BottomRight)));
        assert!(checked(Command::Daylight(Daylight::Auto)) && !checked(Command::Daylight(Daylight::Night)));
        assert!(checked(Command::Holidays(Holidays::Auto)) && !checked(Command::Holidays(Holidays::Tet)));
        assert!(checked(Command::Bed(Bed::Cushion)) && !checked(Command::Bed(Bed::House)));
        assert_ne!(at(Command::IslandBigger), at(Command::Bigger));
        assert_eq!(commands.last(), Some(&Some(Command::Quit)));
        unsafe { DestroyMenu(menu) }.unwrap();
    }
}
