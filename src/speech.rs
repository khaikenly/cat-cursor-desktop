//! The hand-drawn speech bubble of a meow.

use std::f64::consts::{PI, TAU};

use crate::{
    math::{mix, smooth},
    ops::{Line, Ops},
    pose::Voice,
    rig::{HEAD_SCALE, Skeleton, project},
};

const INK: u32 = 0x050505;
const WHITE: u32 = 0xFFFFFF;
const GAP: f64 = 3.1;

type Points = &'static [(f64, f64)];

struct Letter {
    width: f64,
    strokes: &'static [Points],
    /// Corners are rounded off
    round: bool,
    /// Degrees and units it's off the line
    tilt: f64,
    drop: f64,
}

const MEOW: [Letter; 5] = [
    Letter {
        width: 10.6,
        strokes: &[&[(0.2, 10.3), (0.9, 0.1), (4.7, 6.6), (8.5, -0.3), (9.5, 10.0)]],
        round: false,
        tilt: -7.0,
        drop: 0.7,
    },
    Letter {
        width: 6.6,
        strokes: &[&[(6.3, 0.2), (0.5, 0.0), (0.0, 9.8), (6.6, 10.1)], &[(-0.3, 5.1), (5.3, 4.6)]],
        round: false,
        tilt: 4.0,
        drop: -0.8,
    },
    Letter {
        width: 9.4,
        strokes: &[&[
            (5.4, -0.2),
            (1.5, 0.9),
            (-0.1, 5.2),
            (1.8, 9.4),
            (5.2, 10.1),
            (8.8, 8.0),
            (9.3, 4.0),
            (7.3, 0.6),
            (4.0, 0.1),
        ]],
        round: true,
        tilt: -3.0,
        drop: 0.5,
    },
    Letter {
        width: 12.0,
        strokes: &[&[(0.0, -0.2), (2.8, 10.1), (6.0, 2.6), (8.9, 9.8), (12.1, -0.6)]],
        round: false,
        tilt: 6.0,
        drop: -0.3,
    },
    Letter {
        width: 1.2,
        strokes: &[&[(0.9, -0.9), (0.4, 6.3)], &[(0.1, 9.7), (0.4, 10.0)]],
        round: false,
        tilt: 9.0,
        drop: -0.9,
    },
];

/// The same number every time, between -1 and 1
fn jitter(seed: f64) -> f64 {
    let x = (seed * 127.1 + 3.7).sin() * 43_758.545_3;
    (x - x.floor()) * 2.0 - 1.0
}

/// Keeps `x` in a range; its start wins when the range is empty
fn within(x: f64, from: f64, to: f64) -> f64 {
    if x < from { from } else { x.min(to) }
}

pub fn draw(out: &mut Ops, s: &Skeleton, voice: &Voice, view: Option<[f64; 4]>) {
    let loud = voice.loud.clamp(0.0, 1.0);
    let shown = voice.bubble.clamp(0.0, 1.0);
    // Only a loud meow gets the exclamation mark
    let word = &MEOW[..if loud > 0.5 { 5 } else { 4 }];
    let boil = voice.boil * 31.0;
    let size = mix(0.72, 1.0, loud) * mix(0.35, 1.0, shown);
    let length = word.iter().map(|l| l.width + GAP).sum::<f64>() - GAP;
    let (w, h) = ((length / 2.0 + 10.5) * size, 13.6 * size);

    let head = project(s.head);
    let facing = (s.axes[2].x / HEAD_SCALE * 1.5).clamp(-1.0, 1.0);
    let (mut x, mut y) = (head.0 + facing * 24.0, head.1 - 53.5 - 4.0 * loud);
    if let Some([left, top, right, bottom]) = view {
        x = within(x, left + w + 5.0, right - w - 5.0);
        y = within(y, top + h + 4.5, bottom);
    }
    let alpha = smooth(shown, 0.05, 0.4);

    // Two small bubbles lead from the mouth to the big one
    let mouth = head.0 + facing * 5.0;
    let from = x + within((mouth - x) * 0.55, -w * 0.62, w * 0.62);
    let below = y + h * (1.0 - ((from - x) / w).powi(2)).sqrt() + 1.2 * size;
    let lean = (mouth - from).clamp(-8.0, 8.0) * size;
    for bubble in [
        Bubble {
            at: (from + lean * 0.35, below + 4.6 * size),
            radii: (3.9 * size, 3.0 * size),
            seed: 1.3 + boil,
            wobble: 0.1,
            overlap: 0.4,
            pen: 1.7 * size,
            small: true,
        },
        Bubble {
            at: (from + lean, below + 11.2 * size),
            radii: (2.2 * size, 1.8 * size),
            seed: 4.1 + boil,
            wobble: 0.1,
            overlap: 0.4,
            pen: 1.4 * size,
            small: true,
        },
        Bubble {
            at: (x, y),
            radii: (w, h),
            seed: 0.6 + boil * 0.4,
            wobble: 0.045,
            overlap: 0.3,
            pen: 3.0 * size,
            small: false,
        },
    ] {
        bubble.draw(out, size, alpha);
    }

    let mut left = x - length / 2.0 * size;
    for (n, letter) in word.iter().enumerate() {
        let n = n as f64;
        let (sin, cos) = ((letter.tilt + 1.6 * jitter(n + boil)) * PI / 180.0).sin_cos();
        for (k, stroke) in letter.strokes.iter().enumerate() {
            let k = k as f64;
            let points: Vec<_> = stroke
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let seed = n * 40.0 + k * 9.0 + i as f64 + boil;
                    let u = (p.0 - letter.width / 2.0 + jitter(seed) * 0.32) * size;
                    let v = (p.1 - 5.0 + jitter(seed + 0.5) * 0.32) * size;
                    let middle = (left + letter.width / 2.0 * size, y + letter.drop * size);
                    (middle.0 + u * cos - v * sin, middle.1 + u * sin + v * cos)
                })
                .collect();
            let mut line = Line::default();
            line.move_to(points[0].0, points[0].1);
            for (i, two) in points.windows(2).enumerate() {
                let (a, b) = (two[0], two[1]);
                let halfway = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                if letter.round {
                    match points.get(i + 2) {
                        Some(&next) => line.quad_to(b, halfway(b, next)),
                        None => line.line_to(b.0, b.1),
                    }
                } else {
                    // Straight lines bend a little
                    let bend = 0.045 * jitter(n * 7.0 + k * 3.0 + (i + 1) as f64);
                    let m = halfway(a, b);
                    line.quad_to((m.0 - (b.1 - a.1) * bend, m.1 + (b.0 - a.0) * bend), b);
                }
            }
            out.stroke(line, INK, alpha, (2.45 + 0.35 * jitter(n * 3.0 + k)) * size);
        }
        left += (letter.width + GAP) * size;
    }
}

struct Bubble {
    at: (f64, f64),
    radii: (f64, f64),
    seed: f64,
    wobble: f64,
    /// How far the pen goes on after a full round
    overlap: f64,
    pen: f64,
    small: bool,
}

impl Bubble {
    fn edge(&self, a: f64) -> (f64, f64) {
        let (s, c) = a.sin_cos();
        let seed = self.seed;
        let waves =
            (2.0 * a + seed).sin() * 0.5 + (3.0 * a + seed * 1.7).sin() * 0.35 + (5.0 * a + seed * 2.3).sin() * 0.18;
        let k = 1.0 + self.wobble * waves;
        // The big one is a little square
        let round = |v: f64| if self.small { v } else { v.signum() * v.abs().powf(0.86) };
        (self.at.0 + round(c) * self.radii.0 * k, self.at.1 + round(s) * self.radii.1 * k)
    }

    fn draw(&self, out: &mut Ops, size: f64, alpha: f64) {
        const START: f64 = -2.2;
        let n = if self.small { 24 } else { 64 };
        let shape = || {
            let mut line = Line::default();
            line.polygon((0..n).map(|i| self.edge(START + f64::from(i) / f64::from(n) * TAU)));
            line
        };
        out.fill(shape(), WHITE, alpha);
        let outline: Vec<_> = (0..=n)
            .map(|i| {
                let t = f64::from(i) / f64::from(n);
                let p = self.edge(START + t * (TAU + self.overlap));
                // The ends miss each other
                let k = 1.0 + self.wobble * 1.5 * (smooth(t, 0.8, 1.0) - smooth(1.0 - t, 0.86, 1.0) * 0.5);
                (self.at.0 + (p.0 - self.at.0) * k, self.at.1 + (p.1 - self.at.1) * k)
            })
            .collect();
        if self.small {
            out.stroke(shape(), WHITE, alpha, self.pen + 3.0 * size);
        }
        self.ink(out, &outline, alpha);
    }

    /// A pen line that gets thinner at its ends
    fn ink(&self, out: &mut Ops, points: &[(f64, f64)], alpha: f64) {
        let last = points.len() - 1;
        let width = |t: f64| {
            let pressure = 0.8 + 0.3 * (t * 9.0 + self.seed).sin() * (t * 4.0 + 1.0).sin();
            self.pen * pressure * (0.45 + 0.55 * smooth(t.min(1.0 - t), 0.0, 0.09))
        };
        let (mut one, mut other) = (Vec::new(), Vec::new());
        for (i, p) in points.iter().enumerate() {
            let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(last)]);
            let l = (b.0 - a.0).hypot(b.1 - a.1);
            let half = width(i as f64 / last as f64) / 2.0 / if l == 0.0 { 1.0 } else { l };
            let (dx, dy) = (-(b.1 - a.1) * half, (b.0 - a.0) * half);
            one.push((p.0 + dx, p.1 + dy));
            other.push((p.0 - dx, p.1 - dy));
        }
        let mut line = Line::default();
        line.polygon(one.into_iter().chain(other.into_iter().rev()));
        out.fill(line, INK, alpha);
        for (at, t) in [(points[0], 0.0), (points[last], 1.0)] {
            let mut line = Line::default();
            line.arc(at, width(t) / 2.0, 0.0, TAU);
            out.fill(line, INK, alpha);
        }
    }
}
