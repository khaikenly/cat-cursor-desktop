//! The ball of yarn: it rolls, bounces off the edges and drags its loose end.
//!
//! Distances are in page pixels. On the floor, x goes right and z towards the
//! viewer; y is the height.

use std::{f64::consts::TAU, sync::LazyLock};

use crate::{
    ops::{Line, Ops},
    rig::{CE, SE},
};

const WOOL: u32 = 0xE9B53A;
const THREAD: u32 = 0xB98717;
const STICKER: u32 = 0xF6F6F3;
/// Radius at scale 1
const RADIUS: f64 = 17.0;
const LOOSE_END: usize = 15;

type P = (f64, f64);

/// The threads around the ball, as points on a sphere of radius 1
static THREADS: LazyLock<Vec<Vec<[f64; 3]>>> = LazyLock::new(|| {
    let mut out = Vec::new();
    for axis in 0..3 {
        for side in [1.0, -1.0] {
            for row in -2..=2 {
                let across = (axis + 1) % 3;
                let along = 3 - axis - across;
                let offset = f64::from(row) * 0.27;
                let r = (1.0 - offset * offset).sqrt();
                let thread: Vec<_> = (-9..=9)
                    .map(|i| {
                        let (s, c) = (f64::from(i) / 9.0 * 0.86).sin_cos();
                        let mut p = [0.0; 3];
                        (p[across], p[axis], p[along]) = (offset, side * r * c, r * s);
                        p
                    })
                    .filter(|p| p[axis].abs() >= p[across].abs().max(p[along].abs()) - 0.03)
                    .collect();
                if thread.len() > 1 {
                    out.push(thread);
                }
            }
        }
    }
    out
});

#[derive(Clone, Copy, Default)]
struct Range {
    from: f64,
    to: f64,
}

impl Range {
    /// Its start wins when the range is empty
    fn clamp(self, v: f64) -> f64 {
        if v < self.from { self.from } else { v.min(self.to) }
    }
}

#[derive(Clone)]
pub struct Yarn {
    pub x: f64,
    pub z: f64,
    pub y: f64,
    pub vx: f64,
    pub vz: f64,
    vy: f64,
    pub r: f64,
    /// Points of the loose end on the floor, from the ball outwards
    pub tail: [P; LOOSE_END],
    /// How the ball is turned, as a rotation matrix
    turn: [f64; 9],
    /// Where the ball can go
    xs: Range,
    zs: Range,
    /// Where it can go instead, on the island: middle and radius
    circle: Option<[f64; 3]>,
    /// Round things on the floor it rolls away from: middle and radius
    things: Vec<[f64; 3]>,
}

impl Yarn {
    /// `top` and `bottom` are page positions
    pub fn new(width: f64, top: f64, bottom: f64, scale: f64) -> Self {
        let narrow = width < 560.0;
        let r = RADIUS * scale;
        let x = width * if narrow { 0.8 } else { 0.74 };
        let z = (top + (bottom - top) * if narrow { 0.88 } else { 0.78 }) / SE;
        let mut yarn = Self {
            x,
            z,
            y: 0.0,
            vx: 0.0,
            vz: 0.0,
            vy: 0.0,
            r,
            tail: std::array::from_fn(|i| {
                let i = i as f64;
                (x + r * 0.2 + i * r * 0.2, z + r * 0.5 + (i * 0.62).sin() * r * 0.42)
            }),
            turn: [0.8, 0.36, 0.48, -0.6, 0.48, 0.64, 0.0, -0.8, 0.6],
            xs: Range::default(),
            zs: Range::default(),
            circle: None,
            things: Vec::new(),
        };
        yarn.set_bounds(width, top, bottom, scale);
        yarn
    }

    pub fn set_bounds(&mut self, width: f64, top: f64, bottom: f64, scale: f64) {
        self.r = RADIUS * scale;
        let edge = self.r + 8.0;
        self.xs = Range { from: edge, to: width - edge - self.r * 0.4 };
        self.zs = Range { from: (top + edge * 1.2) / SE, to: (bottom - self.r * 0.6) / SE };
        self.x = self.xs.clamp(self.x);
        self.z = self.zs.clamp(self.z);
    }

    /// Keeps it on the island, or lets it back on the page
    pub fn set_circle(&mut self, circle: Option<[f64; 3]>) {
        self.circle = circle;
    }

    pub fn set_things(&mut self, things: Vec<[f64; 3]>) {
        self.things = things;
    }

    /// Bounces off what stands on the island, or rolls down from it
    fn leave_things(&mut self) {
        if self.y < self.r * 0.5 {
            for i in 0..self.things.len() {
                self.leave(self.things[i]);
            }
        }
    }

    fn leave(&mut self, [x, z, r]: [f64; 3]) {
        let (dx, dz) = (self.x - x, self.z - z);
        let (away, reach) = (dx.hypot(dz), r + self.r * 0.75);
        if away >= reach {
            return;
        }
        let mut out = if away > 0.1 { (dx / away, dz / away) } else { (-1.0, 0.0) };
        if let Some([cx, cz, cr]) = self.circle
            && (x + out.0 * reach - cx).hypot(z + out.1 * reach - cz) > cr
        {
            // There's no room on that side
            let (dx, dz) = (cx - x, cz - z);
            let l = dx.hypot(dz).max(0.1);
            out = (dx / l, dz / l);
        }
        const SLOWEST: f64 = 95.0;
        let speed = self.vx * out.0 + self.vz * out.1;
        if speed < SLOWEST {
            let by = SLOWEST.max(-speed * 0.6) - speed;
            self.vx += out.0 * by;
            self.vz += out.1 * by;
        }
    }

    /// Lets it fall to this place on the floor
    pub fn drop_at(&mut self, x: f64, z: f64) {
        let (dx, dz) = (x - self.x, z - self.z);
        for p in &mut self.tail {
            *p = (p.0 + dx, p.1 + dz);
        }
        (self.x, self.z, self.y) = (x, z, 230.0);
        (self.vx, self.vz, self.vy) = (0.0, 0.0, 0.0);
    }

    pub fn speed(&self) -> f64 {
        self.vx.hypot(self.vz)
    }

    pub fn is_still(&self) -> bool {
        self.speed() == 0.0 && self.y == 0.0 && self.vy == 0.0
    }

    /// Where its middle is on the page
    pub fn center(&self) -> P {
        (self.x, self.z * SE - (self.y + self.r) * CE)
    }

    pub fn push(&mut self, vx: f64, vz: f64, up: f64) {
        const FASTEST: f64 = 1500.0;
        self.vx += vx;
        self.vz += vz;
        self.vy = self.vy.max(up);
        self.slow_to(FASTEST);
    }

    fn slow_to(&mut self, limit: f64) {
        let speed = self.speed();
        if speed > limit {
            self.vx *= limit / speed;
            self.vz *= limit / speed;
        }
    }

    /// Lets go after carrying: stops, or rolls on at a sensible speed
    pub fn release(&mut self) {
        if self.speed() < 60.0 {
            (self.vx, self.vz) = (0.0, 0.0);
        } else {
            self.slow_to(1100.0);
        }
    }

    /// Moves it aside, but not out of its circle
    pub fn shove(&mut self, dx: f64, dz: f64) {
        let (mut x, mut z) = (self.x + dx, self.z + dz);
        if let Some([cx, cz, r]) = self.circle {
            let away = |x: f64, z: f64| (x - cx).hypot(z - cz);
            // It may already be out there, and then rolls back by itself
            let k = (r.max(away(self.x, self.z)) / away(x, z).max(1e-6)).min(1.0);
            (x, z) = (cx + (x - cx) * k, cz + (z - cz) * k);
        }
        (self.x, self.z) = (x, z);
    }

    /// Moves it by hand
    pub fn carry(&mut self, x: f64, z: f64, dt: f64) {
        let (dx, dz) = (x - self.x, z - self.z);
        (self.x, self.z, self.y, self.vy) = (x, z, 0.0, 0.0);
        self.roll(dx, dz);
        let k = 1.0 - (-dt / 0.06).exp();
        let per_second = 1.0 / dt.max(0.004);
        self.vx += (dx * per_second - self.vx) * k;
        self.vz += (dz * per_second - self.vz) * k;
    }

    fn roll(&mut self, dx: f64, dz: f64) {
        let l = dx.hypot(dz);
        if l < 1e-4 {
            return;
        }
        let (a, b) = (dz / l, -dx / l);
        let (s, c) = (l / self.r).sin_cos();
        let v = 1.0 - c;
        let by = [v * a * a + c, -s * b, v * a * b, s * b, c, -s * a, v * a * b, s * a, v * b * b + c];
        let old = self.turn;
        self.turn = std::array::from_fn(|i| (0..3).map(|k| by[i / 3 * 3 + k] * old[k * 3 + i % 3]).sum());
    }

    pub fn step(&mut self, dt: f64, carried: bool) {
        if !carried {
            self.leave_things();
        }
        // Back inside after being carried out
        let k = 1.0 - (-dt / 0.09).exp();
        if let Some([x, z, r]) = self.circle.filter(|_| !carried) {
            let (dx, dz) = (self.x - x, self.z - z);
            let away = dx.hypot(dz);
            let off = away - r;
            if off > 0.01 {
                let by = if off < 0.5 { off } else { off * k } / away;
                self.x -= dx * by;
                self.z -= dz * by;
                (self.vx, self.vz) = (0.0, 0.0);
            }
        } else if !carried {
            for (at, v, range) in [(&mut self.x, &mut self.vx, self.xs), (&mut self.z, &mut self.vz, self.zs)] {
                let off = range.clamp(*at) - *at;
                if off != 0.0 {
                    *at += if off.abs() < 0.5 { off } else { off * k };
                    *v = 0.0;
                }
            }
        }
        let speed = if carried { 0.0 } else { self.speed() };
        if speed > 0.0 {
            let slower = (speed * (-1.05 * dt).exp() - 46.0 * dt).max(0.0) / speed;
            self.vx *= slower;
            self.vz *= slower;
            let (dx, dz) = (self.vx * dt, self.vz * dt);
            self.x += dx;
            self.z += dz;
            self.roll(dx, dz);
            const BOUNCE: f64 = 0.72;
            if let Some([x, z, r]) = self.circle {
                let (dx, dz) = (self.x - x, self.z - z);
                let away = dx.hypot(dz);
                if away > r {
                    let (nx, nz) = (dx / away, dz / away);
                    (self.x, self.z) = (x + nx * r, z + nz * r);
                    let out = (self.vx * nx + self.vz * nz).max(0.0) * (1.0 + BOUNCE);
                    self.vx -= nx * out;
                    self.vz -= nz * out;
                }
            } else {
                for (at, v, range) in [(&mut self.x, &mut self.vx, self.xs), (&mut self.z, &mut self.vz, self.zs)] {
                    if (*at < range.from && *v < 0.0) || (*at > range.to && *v > 0.0) {
                        *at = if *v < 0.0 { range.from } else { range.to };
                        *v *= -BOUNCE;
                    }
                }
            }
        }
        if self.y > 0.0 || self.vy > 0.0 {
            self.vy -= 1500.0 * dt;
            self.y += self.vy * dt;
            if self.y <= 0.0 {
                self.y = 0.0;
                self.vy = if self.vy < -90.0 { -self.vy * 0.42 } else { 0.0 };
            }
        }
        self.drag_tail();
    }

    fn drag_tail(&mut self) {
        let mut before = (self.x, self.z);
        let mut reach = self.r * 0.55;
        for (i, p) in self.tail.iter_mut().enumerate() {
            let (dx, dz) = (p.0 - before.0, p.1 - before.1);
            let l = dx.hypot(dz);
            let l = if l == 0.0 { 1.0 } else { l };
            if l > reach {
                let (ux, uz) = (dx / l, dz / l);
                // It curls a little instead of pulling straight
                let curl = (l - reach).min(reach) * 0.5 * (i as f64 * 0.75).sin();
                *p = (before.0 + ux * reach - uz * curl, before.1 + uz * reach + ux * curl);
            }
            before = *p;
            reach = self.r * 0.24;
        }
    }

    pub fn draw(&self) -> Ops {
        let mut out = Ops::default();
        let r = self.r;
        let center = self.center();
        let shadow = (self.x + r * 0.5 + self.y * 0.34, self.z * SE + r * 0.1 + self.y * 0.08);
        for i in 0..6 {
            let size = r * (1.22 - f64::from(i) * 0.12);
            let mut line = Line::default();
            line.ellipse(shadow, size, size * SE);
            out.fill(line, 0, 0.03);
        }

        let ball = |r: f64| {
            let mut line = Line::default();
            line.arc(center, r, 0.0, TAU);
            line
        };
        let loose_end = || {
            // On the island the ball falls from high up. Its thread hangs from
            // it then, and what's long enough lies on the floor.
            let lift = if self.circle.is_some() { self.y } else { 0.0 };
            let up = |i: usize| (lift - i as f64 * r * 0.22).max(0.0) * CE;
            let points = self.tail.iter().enumerate().map(|(i, &(x, z))| (x, z * SE - 1.5 - up(i + 1)));
            let points: Vec<P> = std::iter::once((self.x, self.z * SE - 2.0 - up(0))).chain(points).collect();
            let mut line = Line::default();
            line.move_to(points[0].0, points[0].1);
            for two in points[1..].windows(2) {
                line.quad_to(two[0], ((two[0].0 + two[1].0) / 2.0, (two[0].1 + two[1].1) / 2.0));
            }
            let last = points[points.len() - 1];
            line.line_to(last.0, last.1);
            line
        };
        let width = r * 0.135;
        out.stroke(loose_end(), STICKER, 1.0, width + 5.0);
        out.fill(ball(r + 3.4), STICKER, 1.0);
        out.stroke(loose_end(), WOOL, 1.0, width);
        out.fill(ball(r), WOOL, 1.0);

        out.clip = out.list.last().map(|ball| ball.path.clone());
        let mut line = Line::default();
        for thread in THREADS.iter() {
            let on_page = |p: &[f64; 3]| {
                let row = |i: usize| (0..3).map(|k| self.turn[i * 3 + k] * p[k]).sum::<f64>();
                let (x, y, z) = (row(0), row(1), row(2));
                (z * CE + y * SE >= 0.0).then_some((center.0 + x * r, center.1 + (z * SE - y * CE) * r))
            };
            let points: Vec<Option<P>> = thread.iter().map(on_page).collect();
            for piece in points.split(Option::is_none) {
                line.points(piece.iter().flatten().copied());
            }
        }
        out.stroke(line, THREAD, 1.0, (r * 0.085).max(1.3));
        out.clip = None;
        out
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::ops::tests::matches_original;

    fn numbers(v: &Value) -> Vec<f64> {
        v.as_array().unwrap().iter().filter_map(Value::as_f64).collect()
    }

    fn close(ours: &[f64], theirs: &Value, what: &str) {
        for (a, b) in ours.iter().zip(numbers(theirs)) {
            assert!((a - b).abs() < 0.02, "{what}: {ours:?} {theirs}");
        }
    }

    #[test]
    fn rolls_and_looks_like_the_original() {
        let golden: Value = serde_json::from_str(include_str!("../tests/yarn.json")).unwrap();
        let mut yarn = Yarn::new(2048.0, 74.0, 992.0, 1.15);
        let mut expected = golden["out"].as_array().unwrap().iter();
        let mut check = |yarn: &Yarn, what: &str| {
            let expected = expected.next().unwrap();
            let Yarn { x, y, z, vx, vy, vz, .. } = *yarn;
            close(&[[x, z, y, vx, vz, vy].as_slice(), &yarn.turn].concat(), &expected["ball"], what);
            close(&yarn.tail.map(|p| [p.0, p.1]).concat(), &expected["tail"], what);
            matches_original(&yarn.draw().list, &expected["ops"], 1.0, what);
        };
        check(&yarn, "start");
        for (i, step) in golden["steps"].as_array().unwrap().iter().enumerate() {
            let n = numbers(step);
            match step[0].as_str().unwrap() {
                "push" => yarn.push(n[0], n[1], n[2]),
                "carry" => {
                    yarn.carry(n[0], n[1], n[2]);
                    yarn.step(n[2], true);
                }
                "bounds" => yarn.set_bounds(n[1], n[2], n[3], n[4]),
                "step" => yarn.step(n[0], false),
                _ => check(&yarn, &format!("step {i}")),
            }
        }
    }

    #[test]
    fn falls_to_the_island_and_stays_on_it() {
        let mut yarn = Yarn::new(2048.0, 74.0, 992.0, 1.15);
        yarn.set_circle(Some([400.0, 900.0, 150.0]));
        yarn.drop_at(420.0, 950.0);
        // The page positions of its thread: at the ball and the highest and
        // lowest after that
        let thread = |yarn: &Yarn| {
            let ops = yarn.draw().list;
            let path = &ops.iter().find(|op| op.color == WOOL && op.stroke.is_some()).unwrap().path;
            let ys: Vec<_> = path.points().iter().map(|p| f64::from(p.y)).collect();
            (ys[0], ys.iter().copied().fold(f64::MAX, f64::min), ys.iter().copied().fold(f64::MIN, f64::max))
        };
        let mut bounced = false;
        while !yarn.is_still() {
            let (start, highest, lowest) = thread(&yarn);
            let ball = yarn.center().1;
            assert!((start - ball - yarn.r * CE).abs() < 2.1, "the thread comes out of the ball");
            assert!(highest > ball && lowest < yarn.z * SE + yarn.r, "{highest} {lowest}");
            // Thread that's left over lies on the floor while the ball is a little above it
            bounced |= yarn.y > yarn.r && lowest > yarn.z * SE - yarn.r * 0.5;
            yarn.step(1.0 / 75.0, false);
        }
        assert!(bounced);
        for push in [0.0, 900.0, -1500.0, 700.0] {
            yarn.push(push, -0.6 * push, 100.0);
            for _ in 0..400 {
                yarn.step(1.0 / 75.0, false);
                assert!((yarn.x - 400.0).hypot(yarn.z - 900.0) <= 150.01);
            }
            assert!(yarn.is_still());
        }
        // However hard the cat pushes, it slides along the edge
        yarn.drop_at(400.0 + 148.0, 900.0);
        for _ in 0..50 {
            yarn.shove(5.0, 3.0);
        }
        let away = (yarn.x - 400.0).hypot(yarn.z - 900.0);
        assert!(away < 150.1 && yarn.z > 920.0, "{away} {}", yarn.z);
        // Back on the page it rolls out of the circle again
        yarn.set_circle(None);
        yarn.push(1500.0, 0.0, 0.0);
        (0..400).for_each(|_| yarn.step(1.0 / 75.0, false));
        assert!((yarn.x - 400.0).hypot(yarn.z - 900.0) > 200.0);
    }
}
