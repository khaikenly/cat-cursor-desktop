//! The volume pill at the left edge: it shows while the volume keys are used
//! and can be dragged. Like on the website it's a toy, the real volume is
//! changed by Windows.

use crate::{
    math::mix,
    ops::{Line, Ops},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    Up,
    Down,
    Mute,
}

const LEFT: f64 = 28.0;
const WIDTH: f64 = 40.0;
/// Seconds until it hides
const SHOWN_FOR: f64 = 1.6;
const PAPER: u32 = 0xF6F6F3;
const AMBER: u32 = 0xE9B53A;
const LINE: u32 = 0xD4D4D1;
const INK: u32 = 0x050505;

pub struct Volume {
    /// 0 to 100
    pub level: f64,
    muted: bool,
    held: bool,
    hides_at: f64,
    visible: bool,
    /// 0 when hidden, 1 when fully shown
    shown: f64,
    /// The level on screen, which follows smoothly
    bar: f64,
}

impl Default for Volume {
    fn default() -> Self {
        Self { level: 50.0, muted: false, held: false, hides_at: 0.0, visible: false, shown: 0.0, bar: 50.0 }
    }
}

/// Left, top, right, bottom on a page of this height
fn place(page_height: f64) -> [f64; 4] {
    const ABOVE: f64 = 74.0;
    let room = page_height - 160.0 - ABOVE;
    let height = (room - 28.0).min(230.0);
    let top = ABOVE + (room - height) / 2.0;
    [LEFT, top, LEFT + WIDTH, top + height]
}

impl Volume {
    pub fn key(&mut self, key: Key, repeated: bool, now: f64) {
        match key {
            Key::Mute if repeated => {}
            Key::Mute => self.muted = !self.muted,
            Key::Up => self.set(self.level + 2.0),
            Key::Down => self.set(self.level - 2.0),
        }
        self.show(now);
    }

    fn set(&mut self, level: f64) {
        self.muted = false;
        self.level = level.clamp(0.0, 100.0);
    }

    fn show(&mut self, now: f64) {
        self.visible = true;
        self.hides_at = now + SHOWN_FOR;
    }

    /// None when the press isn't on the pill; otherwise how loud to meow, if
    /// the level changed
    pub fn pressed(&mut self, x: f64, y: f64, page_height: f64, now: f64) -> Option<Option<f64>> {
        if !self.is_over(x, y, page_height) {
            return None;
        }
        self.held = true;
        Some(self.drag(y, page_height, now))
    }

    pub fn mouse_moved(&mut self, x: f64, y: f64, page_height: f64, now: f64) -> Option<f64> {
        if self.held {
            return self.drag(y, page_height, now);
        }
        if self.is_over(x, y, page_height) {
            self.show(now);
        }
        None
    }

    pub fn released(&mut self, now: f64) {
        if std::mem::take(&mut self.held) {
            self.show(now);
        }
    }

    fn is_over(&self, x: f64, y: f64, page_height: f64) -> bool {
        let [left, top, right, bottom] = place(page_height);
        self.visible && x >= left && x < right && y >= top && y < bottom
    }

    fn drag(&mut self, y: f64, page_height: f64, now: f64) -> Option<f64> {
        let [_, top, _, bottom] = place(page_height);
        let before = self.level;
        self.set(((bottom - y) / (bottom - top) * 100.0).round());
        self.bar = self.level;
        self.show(now);
        (self.level != before).then_some(if self.level > before { 1.0 } else { 0.0 })
    }

    pub fn update(&mut self, dt: f64, now: f64) {
        if self.visible && !self.held && now >= self.hides_at {
            self.visible = false;
        }
        let step = if self.visible { dt / 0.12 } else { -dt / 0.25 };
        self.shown = (self.shown + step).clamp(0.0, 1.0);
        self.bar += (self.level - self.bar) * (1.0 - (-dt / 0.045).exp());
        if (self.bar - self.level).abs() < 0.05 {
            self.bar = self.level;
        }
    }

    /// It's on the screen, or about to be
    pub fn is_showing(&self) -> bool {
        self.visible || self.shown > 0.0
    }

    pub fn draw(&self, page_height: f64) -> Ops {
        let mut out = Ops::default();
        if self.shown == 0.0 {
            return out;
        }
        // Slides in from the left
        let alpha = self.shown;
        let slide = -16.0 * (1.0 - self.shown).powi(2);
        let [left, top, right, bottom] = place(page_height);
        let (left, right) = (left + slide, right + slide);
        let pill = |grow: f64, down: f64| {
            let r = WIDTH / 2.0 + grow;
            let mut line = Line::default();
            line.pill([left - grow, top - grow + down, right + grow, bottom + grow + down], r);
            line
        };
        // A soft shadow below it
        for i in 0..6 {
            out.fill(pill(7.0 - f64::from(i) * 2.5, 6.0), 0, 0.017 * alpha);
        }
        out.fill(pill(0.0, 0.0), PAPER, alpha);
        out.clip = out.list.last().map(|pill| pill.path.clone());
        let fill_top = mix(bottom, top, self.bar / 100.0);
        let mut bar = Line::default();
        bar.polygon([(left, fill_top), (right, fill_top), (right, bottom), (left, bottom)]);
        out.fill(bar, if self.muted { LINE } else { AMBER }, alpha);
        out.clip = None;
        self.speaker(&mut out, left, bottom, alpha);
        out
    }

    fn speaker(&self, out: &mut Ops, left: f64, bottom: f64, alpha: f64) {
        // A 24 by 24 drawing with 24% space around it
        let space = WIDTH * 0.24;
        let k = (WIDTH - 2.0 * space) / 24.0;
        let at = |x: f64, y: f64| (left + space + x * k, bottom - WIDTH + space + y * k);
        let body = || {
            let mut line = Line::default();
            line.polygon(
                [(3.0, 9.5), (6.5, 9.5), (11.0, 5.5), (11.0, 18.5), (6.5, 14.5), (3.0, 14.5)].map(|p| at(p.0, p.1)),
            );
            line
        };
        let width = 2.2 * k;
        out.fill(body(), INK, alpha);
        out.stroke(body(), INK, alpha, width);
        let silent = self.muted || self.level <= 0.0;
        let mut line = Line::default();
        if silent {
            line.points([at(15.5, 9.5), at(20.5, 14.5)]);
            line.points([at(20.5, 9.5), at(15.5, 14.5)]);
        } else {
            // Arcs through the ends the icon gives, with its radii
            let mut wave = |x: f64, half: f64, r: f64| {
                let a = (half / r).asin();
                line.arc(at(x - (r * r - half * half).sqrt(), 12.0), r * k, -a, a);
            };
            wave(14.8, 2.8, 4.0);
            if self.level > 50.0 {
                wave(17.8, 5.6, 8.0);
            }
        }
        out.stroke(line, INK, alpha, width);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: f64 = 1151.0;

    #[test]
    fn keys_change_the_level_and_show_it() {
        let mut v = Volume::default();
        assert!(v.draw(PAGE).list.is_empty());
        v.key(Key::Up, false, 0.0);
        v.key(Key::Up, true, 0.0);
        assert_eq!(v.level, 54.0);
        v.key(Key::Mute, false, 0.0);
        v.key(Key::Mute, true, 0.0); // holding it doesn't switch back
        assert!(v.muted);
        v.key(Key::Down, false, 0.0);
        assert!(!v.muted && v.level == 52.0);
        v.update(0.2, 0.2);
        assert!(!v.draw(PAGE).list.is_empty());
        v.update(0.05, 2.0);
        v.update(0.5, 2.5);
        assert!(v.draw(PAGE).list.is_empty());
    }

    #[test]
    fn drags_only_while_it_shows() {
        let mut v = Volume::default();
        let [left, top, _, bottom] = place(PAGE);
        let (x, middle) = (left + 5.0, (top + bottom) / 2.0);
        assert_eq!(v.pressed(x, top + 1.0, PAGE, 0.0), None);
        v.key(Key::Up, false, 0.0);
        assert_eq!(v.pressed(x, middle, PAGE, 0.0), Some(Some(0.0))); // 52 to 50
        assert_eq!(v.mouse_moved(x + 300.0, top - 50.0, PAGE, 0.1), Some(1.0));
        assert_eq!(v.level, 100.0);
        v.released(0.2);
        assert_eq!(v.mouse_moved(x, middle, PAGE, 0.3), None);
        assert_eq!(v.level, 100.0);
    }
}
