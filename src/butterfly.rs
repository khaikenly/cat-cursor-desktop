//! A butterfly that flies over the island by day and rests on its flowers.
//! At night there are fireflies in its place. The cat stalks them, but never
//! gets one.

use std::f64::consts::TAU;

use crate::{
    daylight::Light,
    island::Island,
    math::{mix, smooth},
    ops::{Line, Ops},
    pilot::Dice,
    rig::{CE, SE},
};

type P = (f64, f64);

/// How close the cat's paws may come before it flies off, in cat units
const SHY: f64 = 24.0;
/// How long it takes to appear
const APPEARS: f64 = 0.8;
/// How long it stays frightened
const FRIGHT: f64 = 1.1;

const INK: u32 = 0x4A2F2A;
const WING: u32 = 0xF7932F;
const WING_LOW: u32 = 0xFBB24A;
const SPOT: u32 = 0xFFF1C9;
const RIM: u32 = 0xF6F6F3;
const GLOW: u32 = 0xD4F25C;
const GLOW_HOT: u32 = 0xFBFFD8;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Doing {
    /// To this place over the floor and this high, and how many more places
    /// come before a flower
    Fly { to: P, up: f64, more: u32 },
    /// Down to a flower
    Land { on: P },
    /// On a flower for so many seconds
    Rest { left: f64 },
}

pub struct Butterfly {
    /// On the floor in page pixels
    pub x: f64,
    pub z: f64,
    /// and how high above it
    pub up: f64,
    speed: (f64, f64, f64),
    doing: Doing,
    /// The flower it was on last, so that it takes another
    last: P,
    /// Where it gets away to, and for how much longer
    fright: f64,
    dice: Dice,
    t: f64,
    /// How far its wings are through a flap, in turns
    flap: f64,
    /// Which way it leans, from -1 for the left to 1
    lean: f64,
    shown: f64,
}

/// Half as wide as its open wings, in page pixels
fn size(island: &Island, cat: f64) -> f64 {
    (7.5 * cat + 4.8).min(0.08 * island.r)
}

impl Butterfly {
    pub fn new(island: &Island, seed: u64) -> Self {
        let mut dice = Dice(seed | 1);
        let side = if dice.within(0.0, 1.0) < 0.5 { -1.0 } else { 1.0 };
        let mut new = Self {
            x: island.x + side * 0.7 * island.r,
            z: island.z,
            up: 0.6 * island.r,
            speed: (0.0, 0.0, 0.0),
            doing: Doing::Rest { left: 0.0 },
            last: (f64::MAX, 0.0),
            fright: 0.0,
            dice,
            t: 0.0,
            flap: 0.0,
            lean: 0.0,
            shown: 0.0,
        };
        new.fly(island, 2);
        new
    }

    /// Sits on a flower
    pub fn rests(&self) -> bool {
        matches!(self.doing, Doing::Rest { .. })
    }

    /// Flies to `more` places after this one
    fn fly(&mut self, island: &Island, more: u32) {
        let (s, c) = self.dice.within(0.0, TAU).sin_cos();
        let away = 0.78 * island.r * self.dice.within(0.0, 1.0).sqrt();
        let up = self.dice.within(0.26, 0.55) * island.r;
        self.doing = Doing::Fly { to: (island.x + away * c, island.z + away * s), up, more };
    }

    /// The cat jumps at it from here
    pub fn startle(&mut self, island: &Island, from: P) {
        self.fright = FRIGHT;
        let more = self.dice.count(2, 4);
        self.fly(island, more);
        // Straight up and to the other side of the cat's paws
        let (dx, dz) = (self.x - from.0, self.z - from.1);
        let far = dx.hypot(dz);
        let (dx, dz) = if far < 1.0 { (0.0, -1.0) } else { (dx / far, dz / far) };
        self.speed = (dx * 0.5 * island.r, dz * 0.5 * island.r, 1.7 * island.r);
        if let Doing::Fly { up, .. } = &mut self.doing {
            *up = 0.62 * island.r;
        }
    }

    /// `cat` is in page pixels per unit. `paws` are the cat's, unless it
    /// `stalks` the butterfly: then that waits for it.
    pub fn update(&mut self, dt: f64, island: &Island, cat: f64, paws: P, stalks: bool) {
        self.t += dt;
        self.shown = (self.shown + dt / APPEARS).min(1.0);
        self.fright = (self.fright - dt).max(0.0);
        let near = (self.x - paws.0).hypot(self.z - paws.1) < SHY * cat;
        if near && !stalks && self.up < 0.2 * island.r && self.fright == 0.0 {
            self.startle(island, paws);
        }
        if let Doing::Rest { left } = &mut self.doing {
            *left -= dt;
            // Opens and closes its wings slowly
            self.flap += dt * mix(0.18, 0.5, smooth((self.t * 0.23).sin(), 0.2, 0.8));
            self.lean += (0.3 - self.lean) * (1.0 - (-dt / 0.3).exp());
            if *left <= 0.0 && !stalks {
                let more = self.dice.count(1, 4);
                self.fly(island, more);
            }
            return;
        }

        let (to, up) = match self.doing {
            Doing::Fly { to, up, .. } => (to, up),
            Doing::Land { on } => (on, 0.0),
            Doing::Rest { .. } => return,
        };
        let (dx, dz, dy) = (to.0 - self.x, to.1 - self.z, up - self.up);
        let far = dx.hypot(dz).hypot(dy);
        let lands = matches!(self.doing, Doing::Land { .. });
        let mut fast = (if self.fright > 0.0 { 1.15 } else { 0.42 }) * island.r;
        if lands {
            fast = fast.min(2.2 * far + 0.06 * island.r);
        }
        let k = fast / far.max(1e-6);
        // It flutters: up and down with its wings, and never straight ahead
        let wobble = if lands { smooth(far, 0.0, 0.3 * island.r) } else { 1.0 } * 0.3 * island.r;
        let goal = (
            dx * k + wobble * (self.t * 4.3).sin(),
            dz * k + wobble * (self.t * 3.1 + 1.0).sin(),
            dy * k + 1.3 * wobble * (self.t * 7.7).sin(),
        );
        let turns = 1.0 - (-dt / if self.fright > 0.0 { 0.45 } else { 0.22 }).exp();
        self.speed.0 += (goal.0 - self.speed.0) * turns;
        self.speed.1 += (goal.1 - self.speed.1) * turns;
        self.speed.2 += (goal.2 - self.speed.2) * turns;
        self.x += self.speed.0 * dt;
        self.z += self.speed.1 * dt;
        self.up = (self.up + self.speed.2 * dt).clamp(0.0, 0.72 * island.r);
        // Never out over the edge
        let (ox, oz) = (self.x - island.x, self.z - island.z);
        let k = (0.86 * island.r / ox.hypot(oz).max(1e-6)).min(1.0);
        (self.x, self.z) = (island.x + ox * k, island.z + oz * k);
        self.flap += dt * if self.fright > 0.0 { 11.0 } else { 7.0 };
        let lean = (self.speed.0 / (0.4 * island.r)).clamp(-1.0, 1.0);
        self.lean += (lean - self.lean) * (1.0 - (-dt / 0.18).exp());

        match self.doing {
            Doing::Fly { more, .. } if far < 0.14 * island.r => {
                if more > 0 {
                    self.fly(island, more - 1);
                } else {
                    self.land(island, cat, paws);
                }
            }
            Doing::Land { on } if far < 1.6 => {
                (self.x, self.z, self.up) = (on.0, on.1, 0.0);
                self.speed = (0.0, 0.0, 0.0);
                self.doing = Doing::Rest { left: self.dice.within(10.0, 18.0) };
            }
            _ => {}
        }
    }

    /// Chooses a flower the cat isn't at
    fn land(&mut self, island: &Island, cat: f64, paws: P) {
        let mut flowers = island.flowers();
        flowers.retain(|f| *f != self.last && (f.0 - paws.0).hypot(f.1 - paws.1) > 2.0 * SHY * cat);
        if flowers.is_empty() {
            return self.fly(island, 1);
        }
        let on = flowers[self.dice.count(0, flowers.len() as u32 - 1) as usize];
        self.last = on;
        self.doing = Doing::Land { on };
    }

    /// Its shadow, which lies on the grass
    pub fn draw_shadow(&self, out: &mut Ops, island: &Island, cat: f64) {
        let day = by_day(island.light) * self.shown;
        if day == 0.0 {
            return;
        }
        let high = (self.up / (0.6 * island.r)).min(1.0);
        let r = size(island, cat) * mix(0.75, 0.55, high);
        let mut line = Line::default();
        line.ellipse((self.x, self.z * SE), r, r * SE);
        out.fill(line, 0, mix(0.2, 0.08, high) * day);
    }

    pub fn draw(&self, out: &mut Ops, island: &Island, cat: f64) {
        let size = size(island, cat);
        // Its legs are on the flower when it rests
        let at = (self.x, self.z * SE - self.up * CE - 0.45 * size);
        let day = by_day(island.light);
        if day > 0.0 {
            self.draw_butterfly(out, at, size, island.light, day * self.shown);
        }
        let night = smooth(island.light.dark, 0.5, 0.8);
        if night > 0.0 {
            self.draw_fireflies(out, at, size, night * self.shown);
        }
    }

    fn draw_butterfly(&self, out: &mut Ops, (x, y): P, size: f64, light: Light, alpha: f64) {
        let open = 0.5 + 0.5 * (self.flap * TAU).cos();
        let (s, c) = (0.75 * self.lean).sin_cos();
        // The wing on the side it leans to is further away
        let wide = |side: f64| {
            mix(if self.rests() { 0.45 } else { 0.3 }, 1.0, open) * (1.0 - 0.18 * (side * self.lean).max(0.0))
        };
        let place = |side: f64, (a, b): P| {
            let (a, b) = (side * a * wide(side) * size, b * size);
            (x + a * c - b * s, y + a * s + b * c)
        };
        let shape = |side: f64, points: &[P]| {
            let points: Vec<P> = points.iter().map(|p| place(side, *p)).collect();
            let mut line = Line::default();
            line.curve(&points);
            line
        };
        const UPPER: [P; 6] = [(0.0, 0.05), (0.12, -0.55), (0.62, -1.15), (1.18, -0.95), (1.05, -0.2), (0.45, 0.2)];
        const LOWER: [P; 5] = [(0.0, -0.1), (0.62, -0.02), (0.98, 0.42), (0.58, 1.02), (0.12, 0.62)];
        const UPPER_IN: [P; 5] = [(0.1, -0.05), (0.25, -0.5), (0.65, -0.9), (0.92, -0.72), (0.72, -0.12)];
        const LOWER_IN: [P; 4] = [(0.1, 0.08), (0.6, 0.12), (0.76, 0.46), (0.36, 0.76)];
        let body = |r: f64| {
            let mut line = Line::default();
            let along = |b: f64| place(0.0, (0.0, b));
            line.points([along(-0.5), along(0.55)]);
            (line, r * size)
        };
        for side in [-1.0, 1.0] {
            for points in [&LOWER[..], &UPPER[..]] {
                out.stroke(shape(side, points), RIM, alpha, 0.34 * size);
            }
        }
        for side in [-1.0, 1.0] {
            for (points, inside, color) in [(&LOWER[..], &LOWER_IN[..], WING_LOW), (&UPPER[..], &UPPER_IN[..], WING)] {
                out.fill(shape(side, points), light.on(INK, 0.0), alpha);
                out.fill(shape(side, inside), light.on(color, 0.0), alpha);
            }
            let mut spot = Line::default();
            spot.ellipse(place(side, (0.66, -0.62)), 0.13 * size * wide(side), 0.13 * size);
            out.fill(spot, light.on(SPOT, 0.0), alpha);
        }
        let (line, wide) = body(0.24);
        out.stroke(line, light.on(INK, 0.0), alpha, wide);
        for side in [-1.0, 1.0] {
            let tip = |a: f64, b: f64| (x + (side * a * c - b * s) * size, y + (side * a * s + b * c) * size);
            let mut line = Line::default();
            line.points([tip(0.0, -0.5), tip(0.12, -0.8), tip(0.3, -1.02)]);
            out.stroke(line, light.on(INK, 0.0), alpha, 0.09 * size);
        }
    }

    /// One where the butterfly would be, and two that hover near it
    fn draw_fireflies(&self, out: &mut Ops, (x, y): P, size: f64, alpha: f64) {
        for i in 0..3 {
            let n = f64::from(i);
            let far = if i == 0 { 0.0 } else { 3.0 * size };
            let (a, b) = (self.t * (0.7 + 0.16 * n) + 2.6 * n, self.t * (1.05 - 0.2 * n) + 1.7 * n);
            let at = (x + far * a.sin() * 1.5, y - far * (0.7 + 0.6 * b.cos()));
            // Each glows in its own time
            let beat = 0.5 + 0.5 * (self.t * (2.3 - 0.35 * n) + 2.1 * n).sin();
            let bright = alpha * mix(0.35, 1.0, smooth(beat, 0.0, 1.0));
            for (r, color, a) in
                [(1.35, GLOW, 0.10), (0.95, GLOW, 0.16), (0.62, GLOW, 0.30), (0.36, GLOW, 0.85), (0.20, GLOW_HOT, 1.0)]
            {
                let mut line = Line::default();
                line.ellipse(at, r * size, r * size);
                out.fill(line, color, a * bright);
            }
        }
    }
}

fn by_day(light: Light) -> f64 {
    1.0 - smooth(light.dark, 0.2, 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::{Bed, Corner};

    const DT: f64 = 1.0 / 75.0;
    const FAR: P = (-9999.0, 0.0);

    fn island(size: f64, cat: f64) -> Island {
        Island::new((2048.0, 1151.0), size, cat, 1.16 * cat, Corner::BottomRight)
    }

    #[test]
    fn flies_over_the_island_and_rests_on_every_flower() {
        for (size, cat) in [(1.0, 0.6), (0.6, 0.4), (1.0, 3.0), (2.0, 1.0)] {
            for bed in [Bed::Cushion, Bed::House] {
                let mut island = island(size, cat);
                island.bed = bed;
                let flowers = island.flowers();
                assert!(flowers.len() >= 2, "{flowers:?}");
                let mut fly = Butterfly::new(&island, 7);
                let (mut visited, mut resting) = (Vec::new(), 0);
                for _ in 0..90_000 {
                    let before = (fly.x, fly.z, fly.up);
                    fly.update(DT, &island, 1.16 * cat, FAR, false);
                    let moved = (fly.x - before.0).hypot(fly.z - before.1).hypot(fly.up - before.2);
                    assert!(moved < 0.05 * island.r, "it jumps by {moved}");
                    assert!((fly.x - island.x).hypot(fly.z - island.z) < 0.9 * island.r);
                    assert!(fly.z * SE - fly.up * CE - size > 0.0);
                    if fly.rests() {
                        resting += 1;
                        let on = flowers.iter().position(|f| *f == (fly.x, fly.z)).unwrap();
                        if !visited.contains(&on) {
                            visited.push(on);
                        }
                    }
                }
                assert_eq!(visited.len(), flowers.len());
                assert!((25_000..75_000).contains(&resting), "{resting}");
            }
        }
    }

    fn resting(island: &Island, cat: f64) -> Butterfly {
        let mut fly = Butterfly::new(island, 3);
        while !fly.rests() {
            fly.update(DT, island, cat, FAR, false);
        }
        fly
    }

    #[test]
    fn waits_for_a_cat_that_stalks_it_but_not_for_one_that_walks_by() {
        let (island, cat) = (island(1.0, 0.6), 0.7);
        let mut fly = resting(&island, cat);
        let paws = (fly.x + 10.0, fly.z);
        for _ in 0..3000 {
            fly.update(DT, &island, cat, paws, true);
        }
        assert!(fly.rests());
        fly.update(DT, &island, cat, paws, false);
        assert!(!fly.rests());
        for _ in 0..20 {
            fly.update(DT, &island, cat, paws, false);
        }
        assert!(fly.up > 0.2 * island.r, "{}", fly.up);
    }

    #[test]
    fn turns_into_fireflies_at_night() {
        let mut island = island(1.0, 0.6);
        let fly = resting(&island, 0.7);
        let mut colors = |light: Light| {
            island.light = light;
            let mut out = Ops::default();
            fly.draw(&mut out, &island, 0.7);
            out.list.iter().map(|op| op.color).collect::<Vec<_>>()
        };
        let (day, night) = (colors(Light::DAY), colors(Light::NIGHT));
        assert!(day.contains(&WING) && !day.contains(&GLOW));
        assert!(night.contains(&GLOW) && night.iter().all(|c| [GLOW, GLOW_HOT].contains(c)));
    }
}
