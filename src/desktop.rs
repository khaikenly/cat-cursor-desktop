//! Keeps windows on the desktop: above the wallpaper and its icons, below
//! every app. "Show desktop" moves the desktop itself above the apps, so the
//! place right above it has to be looked up again from time to time.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        UI::WindowsAndMessaging::{
            EnumWindows, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetWindowLongW, GetWindowRect, HWND_BOTTOM,
            HWND_NOTOPMOST, HWND_TOPMOST, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
            WS_EX_LAYERED, WS_EX_TOPMOST, WindowFromPoint,
        },
    },
    core::BOOL,
};

/// Left, top, right and bottom on the screen
pub type Area = [i32; 4];

/// A window that can be seen, unless others cover it
struct Seen {
    area: Area,
    /// It may let what's behind it shine through
    layered: bool,
    desktop: bool,
}

#[derive(Debug, PartialEq)]
pub struct View {
    /// Our windows are right above the desktop
    pub settled: bool,
    /// An app hides them completely
    pub covered: bool,
}

/// Every window, the highest first
fn all() -> Vec<HWND> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `all` passes its list, which outlives the call
        unsafe { (*std::ptr::with_exposed_provenance_mut::<Vec<HWND>>(list.0 as usize)).push(window) };
        true.into()
    }
    let mut list = Vec::with_capacity(256);
    let _ = unsafe { EnumWindows(Some(add), LPARAM((&raw mut list).expose_provenance() as isize)) };
    list
}

fn has(window: HWND, style: u32) -> bool {
    unsafe { GetWindowLongW(window, GWL_EXSTYLE) as u32 & style != 0 }
}

fn seen(window: HWND) -> Option<Seen> {
    let (mut rect, mut cloaked) = (RECT::default(), 0u32);
    let mut class = [0; 16];
    let length = unsafe {
        if !IsWindowVisible(window).as_bool() {
            return None;
        }
        GetWindowRect(window, &mut rect).ok()?;
        // Set for apps on other virtual desktops and suspended ones
        let read = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
        if read.is_ok() && cloaked != 0 {
            return None;
        }
        GetClassNameW(window, &mut class) as usize
    };
    let area = [rect.left, rect.top, rect.right, rect.bottom];
    let class = String::from_utf16_lossy(&class[..length]);
    let desktop = class == "Progman" || class == "WorkerW";
    (area[0] < area[2] && area[1] < area[3]).then(|| Seen { area, layered: has(window, WS_EX_LAYERED.0), desktop })
}

/// Whether the desktop is what the mouse touches at this point of the screen.
/// Our own windows let it through.
pub fn is_open_at(x: i32, y: i32) -> bool {
    let window = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    seen(window).is_some_and(|s| s.desktop)
}

/// Whether `ours` are where they belong and can be seen in `area`
pub fn look(ours: &[HWND], area: Area) -> View {
    judge(all().into_iter().map(|window| (ours.contains(&window), move || seen(window))), ours.len(), area)
}

/// `windows` from the highest to the lowest, each with whether it's one of
/// our `count` windows
fn judge(
    windows: impl Iterator<Item = (bool, impl FnOnce() -> Option<Seen>)>,
    count: usize,
    [left, top, right, bottom]: Area,
) -> View {
    let mut found = 0;
    let mut view = View { settled: true, covered: false };
    for (is_ours, seen) in windows {
        if is_ours {
            found += 1;
            continue;
        }
        let Some(Seen { area: [l, t, r, b], layered, desktop }) = seen() else { continue };
        if desktop {
            break;
        }
        if found > 0 {
            // Something else is between them and the desktop
            view.settled &= l >= right || r <= left || t >= bottom || b <= top;
        } else if !layered && l <= left && t <= top && r >= right && b >= bottom {
            view.covered = true;
        }
    }
    view.settled &= found == count;
    view
}

/// Whether another window that can be seen is above one of `ours`
pub fn is_above(ours: &[HWND]) -> bool {
    outranks(all().into_iter().map(|window| (ours.contains(&window), move || seen(window).is_some())), ours.len())
}

/// `windows` from the highest to the lowest, each with whether it's one of
/// our `count` windows and whether it can be seen
fn outranks(windows: impl Iterator<Item = (bool, impl FnOnce() -> bool)>, count: usize) -> bool {
    let mut left = count;
    for (is_ours, is_seen) in windows {
        if left == 0 {
            return false;
        }
        if is_ours {
            left -= 1;
        } else if is_seen() {
            return true;
        }
    }
    false
}

/// Puts `ours`, the highest first, right above the desktop
pub fn settle(ours: &[HWND]) {
    let place = |window: HWND, after: HWND| {
        let _ = unsafe { SetWindowPos(window, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    };
    for window in ours.iter().filter(|w| has(**w, WS_EX_TOPMOST.0)) {
        place(*window, HWND_NOTOPMOST);
    }
    let others: Vec<HWND> = all().into_iter().filter(|w| !ours.contains(w)).collect();
    let mut after = match others.iter().position(|w| seen(*w).is_some_and(|s| s.desktop)) {
        // Explorer isn't running
        None => HWND_BOTTOM,
        Some(desktop) => match others[..desktop].last() {
            Some(app) if !has(*app, WS_EX_TOPMOST.0) => *app,
            // The desktop is above every app, after "Show desktop". It's also
            // the active window then, and Windows ignores HWND_TOP from other
            // programs, but not a window that stops being always on top.
            _ => {
                for window in ours.iter().rev() {
                    place(*window, HWND_TOPMOST);
                    place(*window, HWND_NOTOPMOST);
                }
                return;
            }
        },
    };
    for window in ours {
        place(*window, after);
        after = *window;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Area = [100, 100, 200, 200];
    const DESKTOP: Option<(Area, bool, bool)> = Some(([0, 0, 1000, 1000], false, true));

    /// `None` is one of our windows; the others are an area, whether they're
    /// layered and whether they're the desktop
    fn view(windows: &[Option<(Area, bool, bool)>]) -> (bool, bool) {
        let count = windows.iter().filter(|w| w.is_none()).count();
        let each = windows.iter().map(|w| {
            let seen = w.map(|(area, layered, desktop)| Seen { area, layered, desktop });
            (w.is_none(), move || seen)
        });
        let View { settled, covered } = judge(each, count, HERE);
        (settled, covered)
    }

    #[test]
    fn knows_when_apps_cover_the_island() {
        let app = |area| Some((area, false, false));
        assert_eq!(view(&[None, None, DESKTOP]), (true, false));
        assert_eq!(view(&[app([0, 0, 900, 900]), None, None, DESKTOP]), (true, true));
        // Partly covered, or by something that may be see-through
        assert_eq!(view(&[app([0, 0, 150, 900]), None, DESKTOP]), (true, false));
        assert_eq!(view(&[Some(([0, 0, 900, 900], true, false)), None, DESKTOP]), (true, false));
    }

    #[test]
    fn knows_when_something_is_above_the_cat() {
        let above = |windows: &[(bool, bool)]| {
            let count = windows.iter().filter(|w| w.0).count();
            outranks(windows.iter().map(|&(is_ours, is_seen)| (is_ours, move || is_seen)), count)
        };
        let (ours, app, hidden) = ((true, false), (false, true), (false, false));
        // Nothing to do, so clicks leave the order of the windows alone
        assert!(!above(&[ours, ours, app]));
        assert!(!above(&[hidden, ours, hidden, ours, app]));
        assert!(above(&[app, ours, ours, app]));
        assert!(above(&[ours, app, ours]));
    }

    #[test]
    fn knows_when_it_is_in_the_wrong_place() {
        let app = |area| Some((area, false, false));
        // Above an app, but one that's elsewhere doesn't matter
        assert_eq!(view(&[None, app([0, 0, 900, 900]), None, DESKTOP]), (false, false));
        assert_eq!(view(&[None, app([500, 0, 900, 900]), DESKTOP]), (true, false));
        // "Show desktop" was pressed
        assert_eq!(view(&[DESKTOP, None, None]), (false, false));
        assert_eq!(view(&[None, DESKTOP, None]), (false, false));
    }
}
