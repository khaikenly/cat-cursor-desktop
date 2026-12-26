//! The eyes, the mouth and the loading spinner, painted on the skull.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::{
    coat::Coat,
    math::{V3, fract, mix, smooth, v3},
    ops::{Line, Ops},
    pose::Pose,
    rig::{CE, HEAD_SCALE, SE, SKULL, Skeleton, project},
    shape::{HEAD, Shaper},
};

/// Points on the skull around one spot
struct Spot<'a> {
    shaper: &'a Shaper,
    s: &'a Skeleton,
    at: V3,
    right: V3,
    up: V3,
    /// How far behind other body parts it may be and still show
    slack: f64,
}

#[derive(Clone, Copy)]
struct Dot {
    at: (f64, f64),
    /// 1 when the skin faces the camera, 0 at the edge of the head
    facing: f64,
    shown: bool,
}

impl<'a> Spot<'a> {
    fn new(shaper: &'a Shaper, s: &'a Skeleton, around: f64, height: f64, slack: f64) -> Self {
        let at = on_skull(v3(around.sin() * height.cos(), height.sin(), around.cos() * height.cos()));
        let out = skull_normal(at).unit();
        let right = v3(out.z, 0.0, -out.x).unit_or(v3(1.0, 0.0, 0.0));
        Self { shaper, s, at, right, up: out.cross(right), slack }
    }

    fn dot(&self, x: f64, y: f64) -> Dot {
        let p = on_skull(self.at + self.right * x + self.up * y);
        let n = skull_normal(p);
        let [ax, ay, az] = self.s.axes;
        let ny = ax.y * n.x + ay.y * n.y + az.y * n.z;
        let nz = ax.z * n.x + ay.z * n.y + az.z * n.z;
        let world = self.s.head_point(p.x, p.y, p.z);
        let at = project(world);
        let facing = (ny * SE + nz * CE) / n.len() / HEAD_SCALE;
        let depth = world.z * CE + world.y * SE + self.slack;
        Dot { at, facing, shown: facing > 0.06 && self.shaper.depth_at(at.0, at.1, 1 << HEAD) < depth }
    }
}

fn on_skull(p: V3) -> V3 {
    p * (1.0 / v3(p.x / SKULL[0], p.y / SKULL[1], p.z / SKULL[2]).len())
}

fn skull_normal(p: V3) -> V3 {
    v3(p.x / SKULL[0].powi(2), p.y / SKULL[1].powi(2), p.z / SKULL[2].powi(2))
}

pub fn draw(out: &mut Ops, shaper: &Shaper, s: &Skeleton, pose: &Pose, coat: &Coat, scale: f64, fine: bool) {
    // Lines never get thinner than a pixel
    let thinnest = 0.95 / scale;
    for side in [1.0, -1.0] {
        eye(out, shaper, s, pose, coat, side, thinnest, fine);
    }
    mouth(out, shaper, s, pose.voice.open.clamp(0.0, 1.15), coat.mouth, fine);
    spinner(out, shaper, s, pose, coat);
}

#[allow(clippy::too_many_arguments)]
fn eye(out: &mut Ops, shaper: &Shaper, s: &Skeleton, pose: &Pose, coat: &Coat, side: f64, thinnest: f64, fine: bool) {
    const SIZE: f64 = 5.6;
    const WIDTH: f64 = 1.5;
    let eyes = &pose.eyes;
    let lid = coat.lids[usize::from(side < 0.0)];
    let look = |v: f64| v.clamp(-1.0, 1.0) * 0.09;
    let spot = Spot::new(shaper, s, side * 0.485 + look(eyes.look_x), 0.12 + look(eyes.look_y), 0.3);
    let alpha = smooth(spot.dot(0.0, 0.0).facing, 0.08, 0.26);
    if alpha <= 0.0 {
        return;
    }
    let (open, happy, dizzy) = (eyes.open.clamp(0.0, 1.25), eyes.happy.clamp(0.0, 1.0), eyes.dizzy.clamp(0.0, 1.0));
    if dizzy > 0.5 {
        let n = if fine { 44 } else { 30 };
        let spiral = (0..=n).map(|i| {
            let t = f64::from(i) / f64::from(n);
            let (y, x) = (t * TAU * 2.15 + eyes.phase * side).sin_cos();
            let r = (SIZE + 0.5) * (0.06 + 0.94 * t);
            spot.dot(x * r * side, y * r)
        });
        stroke(out, &spiral.collect::<Vec<_>>(), false, WIDTH * 0.92, thinnest, lid, alpha);
        return;
    }
    let shut = happy.max(1.0 - smooth(open, 0.3, 0.55)) > 0.5;
    let size = SIZE * mix(1.0, 0.75, dizzy * 2.0);
    let o = open.min(1.0);
    let mut top = if o > 0.12 { mix(0.3, 1.0, (o - 0.12) / 0.88) } else { mix(-0.5, 0.3, o / 0.12) };
    let mut bottom = mix(-0.5, -1.0, (o / 0.3).min(1.0));
    if open > 1.0 {
        (top, bottom) = (open, -open);
    }
    // Happy eyes are arcs: both lids bend up
    (top, bottom) = (mix(top, 0.62, happy), mix(bottom, 0.62, happy));
    let slant = 0.16 * smooth(o, 0.0, 0.3) * (1.0 - smooth(o, 0.45, 0.95)) * (1.0 - happy) * side;
    let drop = mix(mix(1.2, 0.0, o), -2.0, happy);
    let n = if fine { 40 } else { 26 };
    let dots: Vec<Dot> = (0..n)
        .map(|i| {
            let (y, x) = (f64::from(i) / f64::from(n) * TAU).sin_cos();
            let lid = if y > 0.0 { top * y - slant * x * y } else { -bottom * y };
            spot.dot(x * size * mix(1.0, 1.04, happy.max(1.0 - o)), drop + size * lid)
        })
        .collect();
    if let Some(pupil) = coat.pupil.filter(|_| !shut) {
        let shown = dots.iter().filter(|d| d.shown);
        if shown.clone().count() > 5 {
            let mut line = Line::default();
            line.polygon(shown.map(|d| d.at));
            out.fill(line, pupil, alpha);
        }
    }
    let color = if shut { lid } else { coat.eye };
    stroke(out, &dots, true, WIDTH * mix(1.0, 1.12, happy), thinnest, color, alpha);
}

/// Draws the parts of a line that can be seen, thinner when seen from the side
fn stroke(out: &mut Ops, dots: &[Dot], closed: bool, width: f64, thinnest: f64, color: u32, alpha: f64) {
    let shown = dots.iter().filter(|d| d.shown);
    let count = shown.clone().count();
    if count < 2 {
        return;
    }
    let facing = shown.map(|d| d.facing).sum::<f64>() / count as f64;
    let width = (width * (0.45 + 0.55 * (facing * 1.15).clamp(0.0, 1.0))).max(thinnest);
    let mut line = Line::default();
    if closed && count == dots.len() {
        line.polygon(dots.iter().map(|d| d.at));
    } else {
        // Start after a hidden point, so no visible stretch is cut in two
        let start = if closed { dots.iter().position(|d| !d.shown).unwrap_or(0) } else { 0 };
        let (before, after) = dots.split_at(start);
        for piece in [after, before].concat().split(|d| !d.shown) {
            line.points(piece.iter().map(|d| d.at));
        }
    }
    out.stroke(line, color, alpha, width);
}

/// Only open while meowing
fn mouth(out: &mut Ops, shaper: &Shaper, s: &Skeleton, open: f64, color: u32, fine: bool) {
    if open <= 0.03 {
        return;
    }
    let spot = Spot::new(shaper, s, 0.0, -0.3, 0.6);
    let alpha = smooth(spot.dot(0.0, 0.0).facing, 0.06, 0.24);
    if alpha <= 0.0 {
        return;
    }
    let width = mix(2.8, 8.0, open.min(1.0).sqrt());
    let depth = 12.5 * open;
    let top = 3.2 - 1.6 * open;
    let mut patch = |points: &[(f64, f64)], color: u32| {
        let shown = points.iter().map(|p| spot.dot(p.0, p.1)).filter(|d| d.shown);
        let shown: Vec<_> = shown.map(|d| d.at).collect();
        if shown.len() >= 3 {
            let mut line = Line::default();
            line.polygon(shown);
            out.fill(line, color, alpha);
        }
    };
    let n = if fine { 36 } else { 22 };
    let around = |shape: &dyn Fn(f64, f64) -> (f64, f64)| -> Vec<_> {
        (0..n).map(|i| (f64::from(i) / f64::from(n) * TAU).sin_cos()).map(|(y, x)| shape(x, y)).collect()
    };
    let lips = around(&|x, y| {
        let narrow = if y < 0.0 { 1.0 - 0.1 * y * y } else { 1.0 };
        (x * width * narrow, top + y * if y > 0.0 { 2.2 * open } else { depth })
    });
    patch(&lips, color);
    let tongue = around(&|x, y| (x * width * 0.62, top - depth * 0.72 + y * depth * if y > 0.0 { 0.26 } else { 0.2 }));
    patch(&tongue, 0xF2878C);
    if open > 0.35 {
        for side in [1.0, -1.0] {
            let tooth = [(0.74, 3.2 - 0.5 * open), (0.34, 3.2 + 0.3 * open), (0.52, 3.2 - 4.2 * open)];
            patch(&tooth.map(|(x, y)| (side * width * x, y)), 0xFFFFFF);
        }
    }
}

/// Eight spokes on the forehead
fn spinner(out: &mut Ops, shaper: &Shaper, s: &Skeleton, pose: &Pose, coat: &Coat) {
    const RADIUS: f64 = 7.4;
    const LENGTH: f64 = 5.4;
    const WIDTH: f64 = 3.5;
    let forward = s.axes[2];
    let alpha = pose.spinner.alpha.clamp(0.0, 1.0) * smooth(forward.y * SE + forward.z * CE, -0.5, -0.15);
    if alpha <= 0.01 {
        return;
    }
    let spot = Spot::new(shaper, s, 0.0, 0.99, 5.0);
    let (bright, dark) = coat.spinner;
    for i in 0..8 {
        let place = f64::from(i) / 8.0;
        let (sin, cos) = (place * TAU).sin_cos();
        let dot = |along: f64, across: f64| spot.dot(-(sin * along) - cos * across, cos * along - sin * across);
        let middle = dot(RADIUS, 0.0);
        let shows = if middle.shown { smooth(middle.facing, 0.16, 0.42) } else { 0.0 };
        if shows < 0.02 {
            continue;
        }
        let age = smooth(fract(fract(pose.spinner.phase) - place), 0.12, 0.98);
        let channel = |shift: u32| {
            let of = |rgb: u32| f64::from(rgb >> shift & 0xFF);
            (mix(of(bright), of(dark), age).round() as u32) << shift
        };
        let color = channel(16) | channel(8) | channel(0);
        let mut line = Line::default();
        line.polygon((0..14).map(|k| {
            let (end, turn) = if k < 7 { (1.0, 0.0) } else { (-1.0, PI) };
            let (y, x) = (f64::from(k % 7) / 6.0 * PI - FRAC_PI_2 + turn).sin_cos();
            dot(RADIUS + end * (LENGTH - WIDTH) / 2.0 + x * WIDTH / 2.0, y * WIDTH / 2.0).at
        }));
        out.fill(line, color, alpha * shows);
    }
}
