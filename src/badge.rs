//! The small sign that shows the new size next to the cat.

use tiny_skia::{Path, Transform};
use windows::Win32::Graphics::Gdi::{
    BeginPath, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateFontW, DEFAULT_CHARSET, DeleteDC,
    DeleteObject, EndPath, FW_SEMIBOLD, GetPath, GetTextExtentPoint32W, HDC, OUT_TT_PRECIS, PT_BEZIERTO,
    PT_CLOSEFIGURE, PT_LINETO, PT_MOVETO, SelectObject, SetBkMode, TRANSPARENT, TextOutW,
};
use windows::{
    Win32::Foundation::{POINT, SIZE},
    core::w,
};

use crate::{
    draw,
    ops::{Line, Op, Ops},
};

const SHOWN_FOR: f64 = 1.2;
const FADE: f64 = 0.2;
const TEXT_SIZE: f64 = 12.0;
const HEIGHT: f64 = TEXT_SIZE * 1.4 + 6.0;

pub struct Badge {
    /// Left, top, right, bottom on the page
    area: [f64; 4],
    text: Option<Path>,
    since: f64,
}

impl Badge {
    /// Next to the mouse on a page of this size
    pub fn new(size: f64, mouse: (f64, f64), page: (f64, f64), now: f64) -> Self {
        let left = (mouse.0 + 18.0).min(page.0 - 70.0);
        let top = (mouse.1 + 18.0).min(page.1 - 40.0);
        let (text, width) = outline(&format!("{:.0}%", size * 100.0), TEXT_SIZE);
        // The text is centred by its line height, which Segoe UI has at 1.33
        let down = top + (HEIGHT - TEXT_SIZE * 1.33) / 2.0;
        let place = Transform::from_translate((left + 9.0) as f32, down as f32);
        Self {
            area: [left, top, left + width + 18.0, top + HEIGHT],
            text: text.and_then(|t| t.transform(place)),
            since: now,
        }
    }

    pub fn is_over(&self, now: f64) -> bool {
        now - self.since > SHOWN_FOR + FADE
    }

    pub fn draw(&self, now: f64) -> Ops {
        let t = now - self.since;
        let alpha = (t / FADE).min((SHOWN_FOR + FADE - t) / FADE).clamp(0.0, 1.0);
        let mut out = Ops::default();
        let mut pill = Line::default();
        pill.pill(self.area, HEIGHT / 2.0);
        out.fill(pill, 0x050505, 0.8 * alpha);
        if let Some(text) = &self.text {
            let path = text.clone().into();
            out.list.push(Op { path, color: 0xF6F6F3, alpha, stroke: None, on_floor: false, clip: None, erase: false });
        }
        out
    }
}

/// The text's outline from its top left corner, and its width
fn outline(text: &str, size: f64) -> (Option<Path>, f64) {
    // Windows gives whole numbers, so ask for large letters
    const LARGE: f64 = 1000.0;
    let text: Vec<u16> = text.encode_utf16().collect();
    let mut width = SIZE::default();
    let (mut points, mut types) = (Vec::new(), Vec::new());
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = CreateFontW(
            -LARGE as i32,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let before = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        let _ = GetTextExtentPoint32W(dc, &text, &mut width);
        let _ = BeginPath(dc);
        let _ = TextOutW(dc, 0, 0, &text);
        let _ = EndPath(dc);
        read_path(dc, &mut points, &mut types);
        SelectObject(dc, before);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
    }
    let k = size / LARGE;
    let at = |p: &POINT| ((f64::from(p.x) * k) as f32, (f64::from(p.y) * k) as f32);
    let path = draw::path(|path| {
        let mut i = 0;
        while i < points.len() {
            let (kind, (x, y)) = (types[i], at(&points[i]));
            let mut last = i;
            match u32::from(kind) & !PT_CLOSEFIGURE {
                k if k == PT_MOVETO => path.move_to(x, y),
                k if k == PT_LINETO => path.line_to(x, y),
                k if k == PT_BEZIERTO && i + 2 < points.len() => {
                    let (b, c) = (at(&points[i + 1]), at(&points[i + 2]));
                    path.cubic_to(x, y, b.0, b.1, c.0, c.1);
                    last = i + 2;
                }
                _ => return,
            }
            if u32::from(types[last]) & PT_CLOSEFIGURE != 0 {
                path.close();
            }
            i = last + 1;
        }
    });
    (path, f64::from(width.cx) * k)
}

unsafe fn read_path(dc: HDC, points: &mut Vec<POINT>, types: &mut Vec<u8>) {
    let count = unsafe { GetPath(dc, None, None, 0) };
    if let Ok(size) = usize::try_from(count) {
        points.resize(size, POINT::default());
        types.resize(size, 0);
        let read = unsafe { GetPath(dc, Some(points.as_mut_ptr()), Some(types.as_mut_ptr()), count) };
        if read != count {
            points.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_text_inside_the_page_and_fades() {
        let badge = Badge::new(1.25, (2040.0, 1140.0), (2048.0, 1151.0), 5.0);
        assert_eq!(badge.area[..2], [1978.0, 1111.0]);
        let text = badge.text.as_ref().unwrap().bounds();
        let [left, top, right, bottom] = badge.area.map(|v| v as f32);
        assert!(text.left() > left + 8.0 && text.right() < right - 8.0, "{text:?}");
        assert!(text.top() > top + 5.0 && text.bottom() < bottom - 5.0, "{text:?}");
        assert!(text.height() > 7.0);
        assert_eq!(badge.draw(6.0).list[0].alpha, 0.8);
        assert!(badge.draw(6.35).list[0].alpha < 0.3);
        assert!(badge.is_over(6.5) && !badge.is_over(6.3));
    }
}
