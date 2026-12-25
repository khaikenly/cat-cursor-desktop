//! Small transparent, click-through windows that hold one part of the picture
//! each. Unlike a full-screen overlay, Windows only has to blend the areas
//! where there's something to see.

use tiny_skia::{Color, PixmapMut};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, SIZE},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
            CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC, SelectObject,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_TOPMOST, MSG, PM_REMOVE,
            PeekMessageW, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
            SWP_SHOWWINDOW, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::{PCWSTR, Result, w},
};

use crate::{
    display::Display,
    draw::{self, Place},
    ops::Op,
    painter::Picture,
};

const CLASS: PCWSTR = w!("CatNativeLayer");
/// Sizes are multiples of this, so the bitmap isn't replaced all the time
const STEP: i32 = 32;

/// One such window. Belongs to the thread that made it.
pub struct Layer {
    hwnd: HWND,
    dc: HDC,
    bitmap: Option<Bitmap>,
    visible: bool,
}

struct Bitmap {
    handle: HBITMAP,
    pixels: *mut u8,
    width: i32,
    height: i32,
}

impl Layer {
    pub fn new() -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            unsafe extern "system" fn on_message(
                hwnd: HWND,
                message: u32,
                w: windows::Win32::Foundation::WPARAM,
                l: windows::Win32::Foundation::LPARAM,
            ) -> windows::Win32::Foundation::LRESULT {
                unsafe { DefWindowProcW(hwnd, message, w, l) }
            }
            // Fails when it's already registered, which is fine
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            });
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let hwnd = CreateWindowExW(
                style,
                CLASS,
                w!("Cat cursor"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance),
                None,
            )?;
            Ok(Self { hwnd, dc: CreateCompatibleDC(None), bitmap: None, visible: false })
        }
    }

    /// Paints the commands and shows them on the display; `place` is relative
    /// to the display's corner
    pub fn show(&mut self, ops: &[Op], place: Place, display: &Display) -> Result<()> {
        let Some(area @ [left, top, ..]) = draw::area(ops, place, display) else {
            self.hide();
            return Ok(());
        };
        let inside = Place { x: place.x - f64::from(left), y: place.y - f64::from(top), ..place };
        self.present(area, display, |out| draw::paint(out, ops, inside))
    }

    /// Shows what's already painted
    pub fn show_picture(&mut self, picture: &Picture, display: &Display) -> Result<()> {
        let &Picture { left, top, width, height, ref pixels } = picture;
        if width == 0 || height == 0 {
            self.hide();
            return Ok(());
        }
        self.present([left, top, left + width, top + height], display, |out| {
            out.fill(Color::TRANSPARENT);
            let to = out.width() as usize * 4;
            for (to, from) in out.data_mut().chunks_exact_mut(to).zip(pixels.chunks_exact(width as usize * 4)) {
                to[..from.len()].copy_from_slice(from);
            }
        })
    }

    /// Shows what `paint` paints in this area of the display
    fn present(
        &mut self,
        [left, top, right, bottom]: [i32; 4],
        display: &Display,
        paint: impl FnOnce(&mut PixmapMut),
    ) -> Result<()> {
        let room = (display.width - left, display.height - top);
        let bitmap = self.bitmap(right - left, bottom - top)?;
        let (width, height) = (bitmap.width.min(room.0), bitmap.height.min(room.1));
        // SAFETY: the bitmap has this size and isn't touched by anyone else
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(bitmap.pixels, bitmap.width as usize * bitmap.height as usize * 4)
        };
        if let Some(mut out) = PixmapMut::from_bytes(pixels, bitmap.width as u32, bitmap.height as u32) {
            paint(&mut out);
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&POINT { x: display.x + left, y: display.y + top }),
                Some(&SIZE { cx: width, cy: height }),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
            if !self.visible {
                self.visible = true;
                // Unlike ShowWindow, this leaves the order of the layers alone
                let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                SetWindowPos(self.hwnd, None, 0, 0, 0, 0, keep | SWP_SHOWWINDOW)?;
            }
        }
        Ok(())
    }

    pub fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }

    /// A bitmap of at least this size, but not a much larger one
    fn bitmap(&mut self, width: i32, height: i32) -> Result<&Bitmap> {
        let up = |v: i32| (v + STEP - 1) / STEP * STEP;
        let fits = |have: i32, need: i32| have >= need && have <= up(need) + 3 * STEP;
        if !self.bitmap.as_ref().is_some_and(|b| fits(b.width, width) && fits(b.height, height)) {
            let new = Bitmap::new(self.dc, up(width), up(height))?;
            unsafe { SelectObject(self.dc, new.handle.into()) };
            // The old one is freed here, after the new one took its place
            self.bitmap = Some(new);
        }
        self.bitmap.as_ref().ok_or_else(windows::core::Error::empty)
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Bitmap {
    fn new(dc: HDC, width: i32, height: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = std::ptr::null_mut();
        let handle = unsafe { CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0)? };
        Ok(Self { handle, pixels: pixels.cast(), width, height })
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.handle.into()) };
    }
}

/// Puts the layers above every other window, the last one on top
pub fn raise<'a>(layers: impl IntoIterator<Item = &'a Layer>) {
    for layer in layers {
        let _ = unsafe {
            SetWindowPos(layer.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
        };
    }
}

/// Handles the messages waiting for this thread's windows
pub fn pump_messages() {
    let mut msg = MSG::default();
    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe { DispatchMessageW(&msg) };
    }
}
