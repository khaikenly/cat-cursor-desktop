//! The part of the screen the cat lives on, and conversion from physical
//! screen pixels to the page's coordinates.

use std::time::Duration;

use windows::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MONITORINFOEXW, MonitorFromPoint,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::GetCursorPos,
    },
};

use windows::core::PCWSTR;

/// The page covers the monitor without the taskbar, so the cat stands on the
/// taskbar's edge instead of walking into it
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
    /// The whole monitor: left, top, right, bottom
    monitor: [i32; 4],
}

impl Display {
    pub fn nearest(x: i32, y: i32) -> Option<Self> {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut dpi_y) = (96, 96);
        unsafe {
            let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info).ok().ok()?;
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).ok()?;
        }
        let edges = |r: RECT| [r.left, r.top, r.right, r.bottom];
        Some(Self::new(edges(info.rcMonitor), edges(info.rcWork), f64::from(dpi) / 96.0))
    }

    pub fn new(monitor: [i32; 4], work: [i32; 4], scale: f64) -> Self {
        let [x, y, right, bottom] = work;
        // Without a taskbar (e.g. one that hides itself), stay one page pixel
        // short of the monitor. Otherwise Windows may take the cat for a
        // full-screen app.
        let bottom = bottom.min(monitor[3] - scale.round().max(1.0) as i32);
        Self { x, y, width: right - x, height: bottom - y, scale, monitor }
    }

    /// How long this display shows one frame; 60 Hz if Windows doesn't say
    pub fn frame(&self) -> Duration {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        let known = unsafe {
            let monitor = MonitorFromPoint(POINT { x: self.x, y: self.y }, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, (&raw mut info).cast()).as_bool()
                && EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool()
        };
        // 0 and 1 mean "the hardware's default rate"
        let rate = if known && mode.dmDisplayFrequency > 1 { mode.dmDisplayFrequency } else { 60 };
        Duration::from_secs(1) / rate
    }

    pub fn middle(&self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    /// Whether a point is on this monitor, taskbar included
    pub fn contains(&self, x: i32, y: i32) -> bool {
        let [left, top, right, bottom] = self.monitor;
        (left..right).contains(&x) && (top..bottom).contains(&y)
    }

    pub fn to_page(self, x: i32, y: i32) -> (f64, f64) {
        (f64::from(x - self.x) / self.scale, f64::from(y - self.y) / self.scale)
    }
}

pub fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_to_page_pixels_on_a_scaled_second_monitor() {
        let monitor = [-2560, 100, 0, 1540];
        let d = Display::new(monitor, [-2560, 100, 0, 1480], 1.25);
        assert_eq!(d.to_page(-2560, 100), (0.0, 0.0));
        assert_eq!(d.to_page(-2310, 225), (200.0, 100.0));
        assert!(d.contains(-2560, 100) && d.contains(-1, 1539) && !d.contains(0, 100) && !d.contains(-5, 99));
    }

    #[test]
    fn leaves_out_the_taskbar() {
        let monitor = [0, 0, 2560, 1440];
        // The size the Electron version's window really has: 2560 x 1380
        let d = Display::new(monitor, [0, 0, 2560, 1380], 1.25);
        assert_eq!((d.width, d.height), (2560, 1380));
        // On the left, and one that hides itself
        let left = Display::new(monitor, [80, 0, 2560, 1440], 1.25);
        assert_eq!((left.x, left.width, left.height), (80, 2480, 1439));
        assert_eq!(left.to_page(80, 0), (0.0, 0.0));
        assert_eq!(Display::new(monitor, monitor, 2.0).height, 1438);
    }
}
