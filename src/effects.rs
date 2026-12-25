//! Little pictures around the cat: stars when dizzy, Zs, hearts, purring and
//! the lines where a paw hits.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::{
    math::{V3, fract, mix, smooth, v3},
    ops::{Line, Ops},
    pose::{FL, FR, Pose},
    rig::{CE, SE, Skeleton, project},
    speech,
};

const STICKER: u32 = 0xF6F6F3;
const AMBER: u32 = 0xEAB73C;
const GREY: u32 = 0x8D8D8D;

#[derive(Clone, Copy, PartialEq)]
pub enum Layer {
    Behind,
    InFront,
}

/// `view` is the part of the screen the speech bubble must stay in: left, top,
/// right, bottom
pub fn draw(out: &mut Ops, s: &Skeleton, pose: &Pose, layer: Layer, view: Option<[f64; 4]>) {
    let fx = &pose.fx;
    let phase = fract(fx.phase);
    let front = layer == Layer::InFront;
    if fx.stars > 0.01 {
        stars(out, s.head, fx.stars, phase, layer);
    }
    let head = project(s.head);
    if front && fx.zzz > 0.01 {
        zzz(out, head, fx.zzz, phase);
    }
    if front && fx.hearts > 0.01 {
        hearts(out, head, fx.hearts, phase);
    }
    if front && pose.voice.bubble > 0.01 {
        speech::draw(out, s, &pose.voice, view);
    }
    if !front && fx.purr > 0.01 {
        purr(out, s, head, fx.purr, phase);
    }
    impacts(out, s, pose, front);
}

/// Five stars circle around the head
fn stars(out: &mut Ops, head: V3, strength: f64, phase: f64, layer: Layer) {
    let orbit = 24.0 * (0.7 + 0.3 * strength);
    let mut stars: [V3; 5] = std::array::from_fn(|i| {
        let a = (i as f64 / 5.0 + phase) * TAU;
        v3(head.x + a.cos() * orbit, head.y + 40.0 + 1.5 * (a * 2.0).sin(), head.z + a.sin() * orbit)
    });
    stars.sort_by(|a, b| a.z.total_cmp(&b.z));
    for star in stars.iter().filter(|p| (p.z < head.z) == (layer == Layer::Behind)) {
        let (x, y) = project(*star);
        let size = 4.1 * (0.85 + 0.15 * (star.z - head.z) / orbit) * mix(0.4, 1.0, strength);
        let shape = || {
            let mut line = Line::default();
            line.polygon((0..10).map(|k| {
                let (s, c) = (f64::from(k) * PI / 5.0 - FRAC_PI_2).sin_cos();
                let r = if k % 2 == 1 { size * 0.52 } else { size };
                (x + c * r, y + s * r)
            }));
            line
        };
        let alpha = (strength * 1.5).clamp(0.0, 1.0);
        out.stroke(shape(), STICKER, alpha, 2.6);
        out.fill(shape(), AMBER, alpha);
    }
}

fn zzz(out: &mut Ops, head: (f64, f64), strength: f64, phase: f64) {
    for i in 0..3 {
        let t = fract(phase + f64::from(i) / 3.0);
        let alpha = smooth(t, 0.0, 0.18) * (1.0 - smooth(t, 0.72, 1.0)) * strength;
        if alpha < 0.02 {
            continue;
        }
        let size = mix(2.4, 5.4, t);
        let (x, y) = (head.0 + 17.0 + t * 17.0 + (t * 7.0).sin() * 2.2, head.1 - 20.0 - t * 30.0);
        let (s, c) = (-0.14 + 0.1 * (t * 6.0).sin()).sin_cos();
        let shape = || {
            let mut line = Line::default();
            line.points([(-0.8, -1.0), (0.8, -1.0), (-0.8, 1.0), (0.8, 1.0)].map(|(u, v)| {
                let (u, v) = (u * size, v * size);
                (x + u * c - v * s, y + u * s + v * c)
            }));
            line
        };
        let width = mix(1.5, 2.2, t);
        out.stroke(shape(), STICKER, alpha, width + 2.6);
        out.stroke(shape(), 0x3A3A3A, alpha, width);
    }
}

fn hearts(out: &mut Ops, head: (f64, f64), strength: f64, phase: f64) {
    for i in 0..3 {
        let t = fract(phase + f64::from(i) / 3.0);
        let alpha = smooth(t, 0.0, 0.15) * (1.0 - smooth(t, 0.7, 1.0)) * strength;
        if alpha < 0.02 {
            continue;
        }
        let side = if i == 1 { -1.0 } else { 1.0 };
        let size = mix(2.6, 4.8, smooth(t, 0.0, 0.5));
        let wobble = f64::from(i);
        let x = head.0 + side * (22.0 + 9.0 * t + 2.5 * (t * 9.0 + wobble).sin());
        let y = head.1 - 14.0 - t * 32.0;
        let (s, c) = (0.16 * (t * 8.0 + wobble).sin()).sin_cos();
        let at = |u: f64, v: f64| (x + (u * c - v * s) * size, y + (u * s + v * c) * size);
        let shape = || {
            let mut line = Line::default();
            let tip = at(0.0, 1.0);
            line.move_to(tip.0, tip.1);
            line.cubic_to(at(-1.5, -0.05), at(-1.15, -1.15), at(-0.5, -1.05));
            line.cubic_to(at(-0.2, -1.0), at(0.0, -0.75), at(0.0, -0.5));
            line.cubic_to(at(0.0, -0.75), at(0.2, -1.0), at(0.5, -1.05));
            line.cubic_to(at(1.15, -1.15), at(1.5, -0.05), tip);
            line.close();
            line
        };
        out.stroke(shape(), STICKER, alpha, 2.6);
        out.fill(shape(), AMBER, alpha);
    }
}

/// Arcs that spread to both sides
fn purr(out: &mut Ops, s: &Skeleton, head: (f64, f64), strength: f64, phase: f64) {
    const OPEN: f64 = 0.3;
    let y = project(s.chest.lerp(s.head, 0.15)).1;
    let left = (s.pelvis.x - 17.0).min(s.chest.x - 18.0).min(head.0 - 24.0);
    let right = (s.pelvis.x + 17.0).max(s.chest.x + 18.0).max(head.0 + 24.0);
    for (x, towards) in [(left + 24.0, PI), (right - 24.0, 0.0)] {
        for i in 0..3 {
            let t = fract(phase * 2.0 + f64::from(i) / 3.0);
            let alpha = smooth(t, 0.0, 0.25) * (1.0 - smooth(t, 0.55, 1.0)) * strength;
            if alpha >= 0.02 {
                let mut line = Line::default();
                line.arc((x, y), 29.0 + t * 11.0, towards - OPEN, towards + OPEN);
                out.stroke(line, GREY, alpha, 1.5);
            }
        }
    }
}

/// Lines that burst from where a paw hits the floor
fn impacts(out: &mut Ops, s: &Skeleton, pose: &Pose, front: bool) {
    let ahead = s.frame.dir(v3(0.0, 0.0, 1.0));
    if (ahead.z > 0.1) != front {
        return;
    }
    let (left, right) = (pose.fx.impact_left, pose.fx.impact_right);
    let feet = [s.legs[FL].foot, s.legs[FR].foot];
    let both = left > 0.01 && right > 0.01;
    let hits = if both {
        vec![(left.max(right), feet[0].lerp(feet[1], 0.5))]
    } else {
        vec![(left, feet[0]), (right, feet[1])]
    };
    for (strength, foot) in hits.into_iter().filter(|h| h.0 >= 0.01) {
        let from = if both { 17.0 } else { 11.0 } + (1.0 - strength) * 7.0;
        let length = (3.0 + 5.0 * strength) * if both { 1.15 } else { 1.0 };
        let middle = ahead.x.atan2(ahead.z);
        let on_floor = |x: f64, z: f64| (x, z * SE - pose.root.y * CE);
        for (color, width) in [(STICKER, 4.4), (0x2B2B2B, 2.0)] {
            let mut line = Line::default();
            for k in -2..=2 {
                let (sin, cos) = (middle + f64::from(k) * 0.62).sin_cos();
                let to = from + length * if k % 2 == 0 { 1.0 } else { 0.6 };
                line.points([from, to].map(|r| on_floor(foot.x + sin * r, foot.z + cos * r)));
            }
            out.stroke(line, color, (strength * 1.8).clamp(0.0, 1.0), width);
        }
    }
}
