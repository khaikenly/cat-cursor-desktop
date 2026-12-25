//! Answers whether a point (physical pixels) is on an Explorer file or folder,
//! or on an open menu. Uses MSAA, which sees desktop icons and File Explorer
//! items alike.

use std::{
    sync::mpsc::{self, Sender},
    thread,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, POINT},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
            Variant::VARIANT,
        },
        UI::{
            Accessibility::{AccessibleObjectFromPoint, IAccessible},
            WindowsAndMessaging::{
                GA_ROOT, GetAncestor, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId, WindowFromPoint,
            },
        },
    },
    core::{Error, Interface, PWSTR, Result},
};

const TIMEOUT: Duration = Duration::from_millis(150);

#[derive(Clone, Copy)]
enum About {
    Item,
    Menu,
}

struct Question {
    about: About,
    x: i32,
    y: i32,
    answer: Sender<bool>,
}

/// Runs the lookups on their own thread: a hung Explorer can block them
#[derive(Clone)]
pub struct Probe(Sender<Question>);

impl Probe {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel::<Question>();
        thread::spawn(move || {
            // Never uninitialized: the thread lives as long as the app
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            for q in rx {
                // The asker may have given up waiting
                let point = POINT { x: q.x, y: q.y };
                let answer = match q.about {
                    About::Item => is_item(point),
                    About::Menu => is_menu(point),
                };
                let _ = q.answer.send(answer.unwrap_or(false));
            }
        });
        Self(tx)
    }

    /// Whether there's a file or folder; false when the lookup fails or is slow
    pub fn is_item(&self, x: i32, y: i32) -> bool {
        self.ask(About::Item, x, y)
    }

    /// Whether there's an open menu, of any app
    pub fn is_menu(&self, x: i32, y: i32) -> bool {
        self.ask(About::Menu, x, y)
    }

    fn ask(&self, about: About, x: i32, y: i32) -> bool {
        let (answer, rx) = mpsc::channel();
        self.0.send(Question { about, x, y, answer }).is_ok() && rx.recv_timeout(TIMEOUT).unwrap_or(false)
    }
}

#[derive(Debug, PartialEq)]
enum Role {
    Item,
    /// Reaching a container means the point was on empty space
    Container,
    Other,
}

fn classify(role: i32) -> Role {
    match role {
        34 | 36 => Role::Item,               // list item, outline item
        9 | 10 | 33 | 35 => Role::Container, // window, client, list, outline
        _ => Role::Other,
    }
}

/// What's at a point: an object, or a numbered part of one
struct Hit {
    object: IAccessible,
    child: VARIANT,
}

impl Hit {
    fn at(point: POINT) -> Result<Self> {
        let mut object = None;
        let mut child = VARIANT::default();
        unsafe { AccessibleObjectFromPoint(point, &mut object, &mut child)? };
        Ok(Self { object: object.ok_or_else(Error::empty)?, child })
    }

    fn role(&self) -> Result<i32> {
        i32::try_from(&unsafe { self.object.get_accRole(&self.child)? })
    }

    /// What contains it
    fn parent(self) -> Result<Self> {
        let is_part = i32::try_from(&self.child).is_ok_and(|id| id != 0);
        let object = if is_part { self.object } else { unsafe { self.object.accParent()? }.cast()? };
        Ok(Self { object, child: VARIANT::from(0i32) })
    }
}

fn is_item(point: POINT) -> Result<bool> {
    if !is_explorer(unsafe { WindowFromPoint(point) })? {
        return Ok(false);
    }
    let mut hit = Hit::at(point)?;
    // The hit may be a cell or label inside the item, so look a few levels up
    for _ in 0..4 {
        match classify(hit.role()?) {
            Role::Item => return Ok(true),
            Role::Container => return Ok(false),
            Role::Other => hit = hit.parent()?,
        }
    }
    Ok(false)
}

fn is_menu(point: POINT) -> Result<bool> {
    // Windows 11's own menus expose nothing to MSAA, so recognise menu windows
    // by class first
    let root = unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) };
    let (mut class, mut title) = ([0; 256], [0; 64]);
    let (class, title) = unsafe {
        let class_length = GetClassNameW(root, &mut class) as usize;
        let title_length = GetWindowTextW(root, &mut title) as usize;
        (String::from_utf16_lossy(&class[..class_length]), String::from_utf16_lossy(&title[..title_length]))
    };
    if is_menu_window(&class, &title) {
        return Ok(true);
    }
    // Other apps' menus
    let mut hit = Hit::at(point)?;
    for level in 0..5 {
        match hit.role()? {
            11 | 12 => return Ok(true),         // menu, menu item
            9 if level > 0 => return Ok(false), // window
            _ => hit = hit.parent()?,
        }
    }
    Ok(false)
}

fn is_menu_window(class: &str, title: &str) -> bool {
    match class {
        // Classic menus and older XAML popups
        "#32768" | "Xaml_WindowedPopupClass" => true,
        // Windows 11's right-click menu
        "Microsoft.UI.Content.PopupWindowSiteBridge" => title == "PopupHost",
        _ => false,
    }
}

fn is_explorer(window: HWND) -> Result<bool> {
    let mut pid = 0;
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        result?;
    }
    let path = String::from_utf16_lossy(&path[..len as usize]);
    Ok(path.rsplit('\\').next().is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_menu_windows() {
        assert!(is_menu_window("#32768", ""));
        assert!(is_menu_window("Microsoft.UI.Content.PopupWindowSiteBridge", "PopupHost"));
        assert!(!is_menu_window("Microsoft.UI.Content.PopupWindowSiteBridge", ""));
        assert!(!is_menu_window("CabinetWClass", "PopupHost"));
    }

    #[test]
    fn classifies_roles_like_the_powershell_probe() {
        assert_eq!([34, 36].map(classify), [Role::Item, Role::Item]);
        assert!([9, 10, 33, 35].into_iter().all(|r| classify(r) == Role::Container));
        assert_eq!(classify(42), Role::Other);
    }
}
