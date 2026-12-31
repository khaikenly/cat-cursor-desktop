//! Fireworks behind the island on new year's nights.

use std::f64::consts::TAU;

use crate::{
    holiday,
    island::Island,
    math::{mix, smooth},
    ops::{Line, Ops},
    pilot::Dice,
    rig::SE,
};

type P = (f64, f64);

/// How long a rocket rises, and how long its sparks fly after that
const RISES: f64 = 0.75;
const SPARKS: f64 = 1.5;
/// How long a spark's trail is, in seconds
const TRAIL: f64 = 0.13;

const COLORS: [(u32, u32); 6] = [
    (0xFF5A5F, 0xFFD166),
    (0xFFC83D, 0xFFF3C4),
    (0x4CC9F0, 0xE0F7FF),
    (0xB388FF, 0xFFB3E6),
    (0x5CE08A, 0xFFF3C4),
    (0xFF7AC6, 0xFFE3F3),
];
const HOT: u32 = 0xFFFBEF;

/// One rocket. Everything on the page, in page pixels.
struct Rocket {
    from: P,
    to: P,
    /// How far its sparks fly
    size: f64,
    colors: (u32, u32),
    turn: f64,
    /// Below 0 it waits
    t: f64,
}

pub struct Show {
    rockets: Vec<Rocket>,
    /// Until the next one
    next: f64,
    dice: Dice,
}

impl Show {
    pub fn new(seed: u64) -> Self {
        Self { rockets: Vec::new(), next: 0.3, dice: Dice(seed | 1) }
    }

    /// `width` is the page's. Those in the air fly on when there are to be no
    /// more.
    pub fn update(&mut self, dt: f64, island: &Island, width: f64, how: holiday::Fireworks) {
        for rocket in &mut self.rockets {
            rocket.t += dt;
        }
        self.rockets.retain(|r| r.t < RISES + SPARKS);
        let pause = match how {
            holiday::Fireworks::None => return,
            holiday::Fireworks::Some => (1.8, 5.0),
            holiday::Fireworks::Many => (0.35, 0.95),
        };
        self.next -= dt;
        if self.next > 0.0 {
            return;
        }
        self.next = self.dice.within(pause.0, pause.1);
        // Sometimes two at once
        for i in 0..if self.dice.within(0.0, 1.0) < 0.3 { 2 } else { 1 } {
            let rocket = self.launch(island, width, f64::from(i) * 0.2);
            self.rockets.push(rocket);
        }
    }

    fn launch(&mut self, island: &Island, width: f64, wait: f64) -> Rocket {
        let dice = &mut self.dice;
        let floor = island.z * SE;
        let size = island.r * dice.within(0.34, 0.56);
        let room = 1.2 * size + 6.0;
        let x = (island.x + island.r * dice.within(-0.85, 0.85)).clamp(room, width - room);
        let y = (floor - island.r * dice.within(1.0, 1.65)).max(room);
        Rocket {
            from: (mix(x, island.x, 0.45), floor),
            to: (x, y),
            size,
            colors: COLORS[dice.count(0, COLORS.len() as u32 - 1) as usize],
            turn: dice.within(0.0, TAU),
            t: -wait,
        }
    }

    pub fn draw(&self) -> Ops {
        let mut out = Ops::default();
        for rocket in self.rockets.iter().filter(|r| r.t > 0.0) {
            if rocket.t < RISES { rocket.draw_rise(&mut out) } else { rocket.draw_sparks(&mut out) }
        }
        out
    }
}

impl Rocket {
    fn draw_rise(&self, out: &mut Ops) {
        let at = |t: f64| {
            // Slower and slower
            let k = 1.0 - (1.0 - (t / RISES).clamp(0.0, 1.0)).powi(2);
            (mix(self.from.0, self.to.0, k), mix(self.from.1, self.to.1, k))
        };
        let wide = 0.035 * self.size;
        for (long, alpha) in [(0.22, 0.25), (0.12, 0.45), (0.05, 1.0)] {
            let mut line = Line::default();
            line.points([at(self.t - long), at(self.t)]);
            out.stroke(line, self.colors.1, alpha, wide);
        }
    }

    fn draw_sparks(&self, out: &mut Ops) {
        let t = self.t - RISES;
        // They slow down in the air and sink
        let far = |t: f64| self.size * (1.0 - (-3.4 * t.max(0.0)).exp());
        let sink = |t: f64| 0.16 * self.size * t.max(0.0).powi(2);
        let fades = 1.0 - smooth(t, 0.55, SPARKS);
        let flash = 1.0 - smooth(t, 0.0, 0.22);
        if flash > 0.0 {
            for r in [0.34, 0.22, 0.12] {
                let mut line = Line::default();
                line.ellipse(self.to, r * self.size, r * self.size);
                out.fill(line, HOT, 0.3 * flash);
            }
        }
        for (count, reach, color) in [(22, 1.0, self.colors.0), (12, 0.56, self.colors.1)] {
            for i in 0..count {
                let n = f64::from(i);
                let (s, c) = (self.turn + reach + n / f64::from(count) * TAU).sin_cos();
                // Not all equally far, so it doesn't look like a wheel
                let reach = reach * (0.88 + 0.12 * (n * 2.4).sin());
                let at = |t: f64| (self.to.0 + c * reach * far(t), self.to.1 + s * reach * far(t) + sink(t));
                let mut line = Line::default();
                line.points([at(t - TRAIL * (1.0 + t)), at(t)]);
                out.stroke(line, color, fades, mix(0.045, 0.026, t / SPARKS) * self.size);
                let mut head = Line::default();
                let r = mix(0.026, 0.014, t / SPARKS) * self.size;
                head.ellipse(at(t), r, r);
                out.fill(head, HOT, fades);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        draw::{Place, bounds},
        island::Corner,
    };

    #[test]
    fn stays_on_the_page_and_ends() {
        for corner in [Corner::BottomRight, Corner::BottomLeft, Corner::TopRight, Corner::TopLeft] {
            for (size, cat) in [(0.6, 0.4), (0.8, 0.6), (2.0, 1.0)] {
                let island = Island::new((2048.0, 1151.0), size, cat, 1.16 * cat, corner);
                let mut show = Show::new(5);
                let mut most = [0, 0];
                for (i, how) in [holiday::Fireworks::Some, holiday::Fireworks::Many].into_iter().enumerate() {
                    for _ in 0..3000 {
                        show.update(1.0 / 75.0, &island, 2048.0, how);
                        most[i] = most[i].max(show.rockets.len());
                        let page = Place { x: 0.0, y: 0.0, scale: 1.0 };
                        let Some([l, t, r, b]) = bounds(&show.draw().list, page) else { continue };
                        assert!(l >= 0.0 && t >= 0.0 && r <= 2048.0, "{corner:?} {l} {t} {r}");
                        assert!(b < island.z * SE + 0.9 * island.r, "{corner:?}: in front of the island");
                    }
                }
                assert!((1..=5).contains(&most[0]) && (4..=12).contains(&most[1]), "{most:?}");
                (0..300).for_each(|_| show.update(1.0 / 75.0, &island, 2048.0, holiday::Fireworks::None));
                assert!(show.draw().list.is_empty());
            }
        }
    }
}
