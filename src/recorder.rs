//! The window that records a new hotkey.

use std::cell::RefCell;

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_BTNFACE, COLOR_WINDOW, CreateFontW, DEFAULT_CHARSET,
            DeleteObject, FW_NORMAL, FW_SEMIBOLD, GetSysColorBrush, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS, SetBkMode,
            SetTextColor, TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                EnableWindow, GetKeyState, SetFocus, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
            },
            WindowsAndMessaging::{
                BS_DEFPUSHBUTTON, CreateWindowExW, DefWindowProcW, DestroyWindow, GetDlgItem, HICON, HMENU, HWND_TOP,
                IDC_ARROW, IsChild, LoadCursorW, MSG, RegisterClassW, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
                SendMessageW, SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow, WINDOW_STYLE, WM_CLOSE,
                WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_KEYFIRST, WM_KEYLAST,
                WM_SETFONT, WM_SYSKEYDOWN, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_TOPMOST, WS_SYSMENU,
                WS_VISIBLE,
            },
        },
    },
    core::{HSTRING, PCWSTR, Result, w},
};

use crate::{display::Display, keys};

const CLASS: PCWSTR = w!("CatNativeHotkey");
/// Size of the whole window at 100% scaling
const SIZE: (i32, i32) = (420, 270);

/// Styles of static text, which the windows crate keeps elsewhere
const SS_CENTER: u32 = 0x1;
const SS_CENTERIMAGE: u32 = 0x200;

const HEADING: i32 = 1;
const COMBO: i32 = 2;
const HELP: i32 = 3;
const ERROR: i32 = 4;
const CLEAR: i32 = 5;
const CANCEL: i32 = 6;
const SAVE: i32 = 7;

/// What the recorder asks of the app
pub trait Owner {
    /// Tries a new hotkey, or none; the error is shown to the user
    fn save(&self, hotkey: Option<&str>) -> std::result::Result<(), String>;
    fn closed(&self);
}

struct State {
    owner: Box<dyn Owner>,
    hotkey: Option<String>,
    fonts: Vec<HFONT>,
}

thread_local! {
    /// While the window is open. Never borrowed while calling Windows, which
    /// may call back.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub fn open(owner: Box<dyn Owner>, current: Option<&str>, icon: HICON, display: &Display) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        // Fails when it's already registered, which is fine
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            lpszClassName: CLASS,
            ..Default::default()
        });
        let scaled = |v: i32| (f64::from(v) * display.scale) as i32;
        let (width, height) = (scaled(SIZE.0), scaled(SIZE.1));
        let window = CreateWindowExW(
            WS_EX_TOPMOST,
            CLASS,
            w!("Cat Cursor hotkey"),
            WS_CAPTION | WS_SYSMENU,
            display.x + (display.width - width) / 2,
            display.y + (display.height - height) / 2,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )?;
        let add = |class: PCWSTR, text: PCWSTR, style: u32, id: i32| {
            let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style);
            let menu = HMENU(id as usize as *mut _);
            CreateWindowExW(Default::default(), class, text, style, 0, 0, 0, 0, Some(window), Some(menu), None, None)
        };
        let (label, button) = (w!("STATIC"), w!("BUTTON"));
        let current = HSTRING::from(current.map_or("Press a key combination".into(), keys::display));
        add(label, w!("Cat island hotkey"), 0, HEADING)?;
        add(label, PCWSTR(current.as_ptr()), SS_CENTER | SS_CENTERIMAGE | WS_BORDER.0, COMBO)?;
        let help = w!("Hold Ctrl, Alt, Shift or Win and press a key. F1–F24 also work alone. Esc cancels.");
        add(label, help, 0, HELP)?;
        add(label, w!(""), 0, ERROR)?;
        add(button, w!("Clear"), 0, CLEAR)?;
        add(button, w!("Cancel"), 0, CANCEL)?;
        let save = add(button, w!("Save"), BS_DEFPUSHBUTTON as u32, SAVE)?;
        let _ = EnableWindow(save, false);
        STATE.set(Some(State { owner, hotkey: None, fonts: Vec::new() }));
        arrange(window);
        let _ = ShowWindow(window, SW_SHOW);
        focus(window);
        Ok(window)
    }
}

pub fn focus(window: HWND) {
    unsafe {
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(Some(window));
    }
}

/// Places the controls and gives them fonts for the window's scaling
fn arrange(window: HWND) {
    let scale = f64::from(unsafe { GetDpiForWindow(window) }) / 96.0;
    let scaled = |v: i32| (f64::from(v) * scale).round() as i32;
    let font = |size: i32, weight: u32| unsafe {
        CreateFontW(
            -scaled(size),
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    };
    let [heading, combo, text] = [font(16, FW_SEMIBOLD.0), font(20, FW_SEMIBOLD.0), font(14, FW_NORMAL.0)];
    let places = [
        (HEADING, heading, [20, 14, 364, 24]),
        (COMBO, combo, [20, 44, 364, 50]),
        (HELP, text, [20, 104, 364, 40]),
        (ERROR, text, [20, 146, 364, 40]),
        (CLEAR, text, [20, 190, 76, 30]),
        (CANCEL, text, [104, 190, 76, 30]),
        (SAVE, text, [308, 190, 76, 30]),
    ];
    for (id, font, place) in places {
        let [x, y, width, height] = place.map(scaled);
        unsafe {
            if let Ok(control) = GetDlgItem(Some(window), id) {
                SendMessageW(control, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
                let _ = SetWindowPos(control, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }
    let old =
        STATE.with_borrow_mut(|s| s.as_mut().map(|s| std::mem::replace(&mut s.fonts, vec![heading, combo, text])));
    free(old.unwrap_or_default());
}

fn free(fonts: Vec<HFONT>) {
    for font in fonts {
        let _ = unsafe { DeleteObject(font.into()) };
    }
}

fn set_text(window: HWND, id: i32, text: &str) {
    unsafe {
        if let Ok(control) = GetDlgItem(Some(window), id) {
            let _ = SetWindowTextW(control, &HSTRING::from(text));
        }
    }
}

#[derive(Debug, PartialEq)]
enum Pressed {
    /// Only modifiers so far, or a key a hotkey can't use
    Incomplete(String),
    /// Would get in the way of typing
    NeedsModifier(String),
    Hotkey(String),
}

/// `modifiers` is whether Ctrl, Alt, Shift and Win are held
fn read(modifiers: [bool; 4], key: Option<String>) -> Pressed {
    let names = ["Ctrl", "Alt", "Shift", "Super"];
    let mut parts: Vec<_> = names.into_iter().zip(modifiers).filter(|(_, held)| *held).map(|(name, _)| name).collect();
    let Some(key) = key else {
        return Pressed::Incomplete(if parts.is_empty() {
            "Press a key combination".into()
        } else {
            keys::display(&parts.join("+")) + "+…"
        });
    };
    if parts.is_empty() && !(key.len() > 1 && key.starts_with('F')) {
        return Pressed::NeedsModifier(key);
    }
    parts.push(&key);
    Pressed::Hotkey(parts.join("+"))
}

/// The keyboard only records, whichever button has focus. True when the
/// message was a key press for this window.
pub fn take_key(window: HWND, msg: &MSG) -> bool {
    let is_key = (WM_KEYFIRST..=WM_KEYLAST).contains(&msg.message);
    if !is_key || !(msg.hwnd == window || unsafe { IsChild(window, msg.hwnd) }.as_bool()) {
        return false;
    }
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return true;
    }
    const ESCAPE: u32 = 0x01;
    let bits = msg.lParam.0 as u32;
    let scan = (bits >> 16 & 0xFF) | if bits & 1 << 24 != 0 { 0xE000 } else { 0 };
    let held = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0.into()) } < 0;
    let modifiers = [held(VK_CONTROL), held(VK_MENU), held(VK_SHIFT), held(VK_LWIN) || held(VK_RWIN)];
    if scan == ESCAPE && modifiers == [false; 4] {
        let _ = unsafe { DestroyWindow(window) };
        return true;
    }
    let (text, error, hotkey) = match read(modifiers, keys::name(scan)) {
        Pressed::Incomplete(text) => (text, "", None),
        Pressed::NeedsModifier(key) => (key, "Add Ctrl, Alt, Shift or Win, so normal typing isn't caught.", None),
        Pressed::Hotkey(hotkey) => (keys::display(&hotkey), "", Some(hotkey)),
    };
    set_text(window, COMBO, &text);
    set_text(window, ERROR, error);
    if let Ok(save) = unsafe { GetDlgItem(Some(window), SAVE) } {
        let _ = unsafe { EnableWindow(save, hotkey.is_some()) };
    }
    STATE.with_borrow_mut(|s| {
        if let Some(state) = s {
            state.hotkey = hotkey;
        }
    });
    true
}

fn on_button(window: HWND, id: i32) {
    let result = STATE.with_borrow(|s| match (id, s) {
        (CLEAR, Some(state)) => state.owner.save(None),
        (SAVE, Some(state)) if state.hotkey.is_some() => state.owner.save(state.hotkey.as_deref()),
        (CANCEL, _) => Ok(()),
        _ => Err(String::new()),
    });
    match result {
        Ok(()) => {
            let _ = unsafe { DestroyWindow(window) };
        }
        Err(error) => set_text(window, ERROR, &error),
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND => on_button(window, (w.0 & 0xFFFF) as i32),
        WM_CTLCOLORSTATIC => {
            let control = HWND(l.0 as *mut _);
            let is = |id| unsafe { GetDlgItem(Some(window), id) }.is_ok_and(|c| c == control);
            let dc = HDC(w.0 as *mut _);
            let brush: HBRUSH = unsafe {
                SetBkMode(dc, TRANSPARENT);
                if is(ERROR) {
                    SetTextColor(dc, COLORREF(0x001E26B3)); // #b3261e
                }
                GetSysColorBrush(if is(COMBO) { COLOR_WINDOW } else { COLOR_BTNFACE })
            };
            return LRESULT(brush.0 as isize);
        }
        WM_DPICHANGED => {
            // SAFETY: Windows passes the suggested place
            let RECT { left, top, right, bottom } = unsafe { *(l.0 as *const RECT) };
            let _ =
                unsafe { SetWindowPos(window, Some(HWND_TOP), left, top, right - left, bottom - top, SWP_NOACTIVATE) };
            arrange(window);
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(window) };
        }
        WM_DESTROY => {
            if let Some(state) = STATE.take() {
                free(state.fonts);
                state.owner.closed();
            }
        }
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_is_missing_from_a_hotkey() {
        let key = |k: &str| Some(k.to_string());
        let read = |modifiers: [u8; 4], key| read(modifiers.map(|m| m == 1), key);
        assert_eq!(read([0; 4], None), Pressed::Incomplete("Press a key combination".into()));
        assert_eq!(read([1, 0, 0, 1], None), Pressed::Incomplete("Ctrl+Win+…".into()));
        assert_eq!(read([0; 4], key("A")), Pressed::NeedsModifier("A".into()));
        assert_eq!(read([0; 4], key("F")), Pressed::NeedsModifier("F".into()));
        assert_eq!(read([0; 4], key("F9")), Pressed::Hotkey("F9".into()));
        assert_eq!(read([1, 1, 1, 1], key("-")), Pressed::Hotkey("Ctrl+Alt+Shift+Super+-".into()));
    }
}
