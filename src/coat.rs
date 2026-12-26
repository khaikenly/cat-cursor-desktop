//! The cats' colours, and their stripes.

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::{
    math::{V3, bezier, mix, smooth, v3},
    ops::{Line, Ops},
    patches::{On, Patch, Patches},
    pose::Pose,
    rig::{CE, SE, SKULL, Skeleton, TAIL_JOINTS, project, spine_at, tail_radius},
    shape::{Shaper, TAIL, body_radii, leg_radius},
};

pub struct Coat {
    pub fur: u32,
    pub rim: u32,
    pub eye: u32,
    /// Closed, happy and dizzy eyes: left, right
    pub lids: [u32; 2],
    pub pupil: Option<u32>,
    /// Brightest and darkest spoke
    pub spinner: (u32, u32),
    pub stripe: Option<u32>,
    /// The later ones cover the earlier ones
    pub patches: &'static [Patches],
    pub mouth: u32,
}

/// Which cat it is
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fur {
    #[default]
    Black,
    Orange,
    Tabby,
    Grey,
    Calico,
}

impl Fur {
    pub fn coat(self) -> &'static Coat {
        match self {
            Self::Black => &BLACK,
            Self::Orange => &ORANGE,
            Self::Tabby => &TABBY,
            Self::Grey => &GREY,
            Self::Calico => &CALICO,
        }
    }
}

pub const BLACK: Coat = Coat {
    fur: 0x050505,
    rim: 0x414141,
    eye: 0xEAB73C,
    lids: [0xEAB73C; 2],
    pupil: None,
    spinner: (0xFFFFFF, 0x3E3E3E),
    stripe: None,
    patches: &[],
    mouth: 0xA32A38,
};

pub const ORANGE: Coat = Coat {
    fur: 0xEE8E35,
    rim: 0xB4520F,
    eye: 0xFFF3D6,
    lids: [0x4A1F06; 2],
    pupil: Some(0x1D0D04),
    spinner: (0xFFFFFF, 0xBE5C14),
    stripe: Some(0xC55F14),
    patches: &[],
    mouth: 0x6B1420,
};

/// Not one of the original's cats. The colours come from a photo of a real one.
pub const TABBY: Coat = Coat {
    fur: 0xA37D5A,
    rim: 0x5A4330,
    eye: 0xC2D67A,
    lids: [0x2A1C12; 2],
    pupil: Some(0x17120B),
    spinner: (0xFFFFFF, 0x5A4330),
    stripe: Some(0x35261B),
    patches: &[],
    mouth: 0x6B1420,
};

/// The tabby in grey
pub const GREY: Coat = Coat {
    fur: 0x8E9299,
    rim: 0x4C5057,
    lids: [0x1F2126; 2],
    pupil: Some(0x111316),
    spinner: (0xFFFFFF, 0x4C5057),
    stripe: Some(0x2C2F35),
    ..TABBY
};

/// White with orange and black patches
pub const CALICO: Coat = Coat {
    fur: 0xEFE5D6,
    rim: 0xB5A797,
    eye: 0xF0C64A,
    lids: [0xF0C64A, 0x4A1F06],
    pupil: Some(0x17120B),
    spinner: (0xFFFFFF, 0x7A6A5A),
    stripe: None,
    patches: &[
        Patches {
            color: 0xE58A35,
            list: &[
                Patch { on: On::Head([-17.0, 19.0, 4.0]), size: [15.0, 26.0, 27.0], seed: 0.7 },
                Patch { on: On::Back(0.55, 0.75), size: [11.0, 13.0, 12.0], seed: 2.1 },
                Patch { on: On::Back(0.0, -0.8), size: [11.0, 14.0, 13.0], seed: 4.0 },
            ],
        },
        Patches {
            color: 0x1C1A19,
            list: &[
                Patch { on: On::Head([17.0, 19.0, 4.0]), size: [15.0, 26.0, 27.0], seed: 3.3 },
                Patch { on: On::Back(0.08, 0.7), size: [10.0, 13.0, 12.0], seed: 5.2 },
                Patch { on: On::Back(0.62, -0.75), size: [11.0, 13.0, 12.0], seed: 1.4 },
                Patch { on: On::Tail, size: [40.0; 3], seed: 0.0 },
            ],
        },
    ],
    mouth: 0xA32A38,
};

const UP: V3 = v3(0.0, 1.0, 0.0);

/// A point on a stripe, with the skin's normal and the direction across it
#[derive(Clone, Copy)]
struct Skin {
    at: V3,
    normal: V3,
    across: V3,
}

/// How a stripe is drawn
struct Style {
    /// Half its width
    width: f64,
    samples: usize,
    /// How far behind other body parts it may be and still show
    slack: f64,
    /// Thinner towards the ends
    tapered: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Hidden {
    No,
    FacesAway,
    Covered,
}

#[derive(Clone, Copy)]
struct Sample {
    /// Along the stripe, -1 to 1
    k: f64,
    skin: Skin,
    at: (f64, f64),
    hidden: Hidden,
}

struct Stripes<'a> {
    shaper: &'a Shaper,
    line: Line,
}

impl Stripes<'_> {
    fn sample(&self, path: &impl Fn(f64) -> Skin, k: f64, slack: f64) -> Sample {
        let skin = path(k);
        let at = project(skin.at);
        let depth = skin.at.z * CE + skin.at.y * SE;
        let hidden = if skin.normal.y * SE + skin.normal.z * CE < -0.12 {
            Hidden::FacesAway
        } else if self.shaper.depth_at(at.0, at.1, 0) > depth + slack {
            Hidden::Covered
        } else {
            Hidden::No
        };
        Sample { k, skin, at, hidden }
    }

    /// Draws the visible stretches of a stripe; `path` runs from -1 to 1
    fn add(&mut self, path: impl Fn(f64) -> Skin, style: &Style) {
        // Finds where it disappears between a visible and a hidden sample
        let edge = |stripes: &Self, mut shown: Sample, mut hidden: Sample| {
            for _ in 0..4 {
                let middle = stripes.sample(&path, (shown.k + hidden.k) / 2.0, style.slack);
                if middle.hidden == Hidden::No { shown = middle } else { hidden = middle }
            }
            (shown, hidden.hidden == Hidden::Covered)
        };
        let mut piece: Vec<Sample> = Vec::new();
        let mut cut_start = false;
        let mut before: Option<Sample> = None;
        for i in 0..=style.samples {
            let here = self.sample(&path, i as f64 / style.samples as f64 * 2.0 - 1.0, style.slack);
            let was_shown = before.is_some_and(|b| b.hidden == Hidden::No);
            if here.hidden != Hidden::No {
                if let Some(last) = before.filter(|_| was_shown) {
                    let (end, cut) = edge(self, last, here);
                    if end.k != last.k {
                        piece.push(end);
                    }
                    self.stretch(&piece, cut_start, cut, style);
                    piece.clear();
                }
            } else {
                if let Some(last) = before.filter(|_| !was_shown) {
                    let (start, cut) = edge(self, here, last);
                    cut_start = cut;
                    if start.k != here.k {
                        piece.push(start);
                    }
                }
                piece.push(here);
            }
            before = Some(here);
        }
        self.stretch(&piece, cut_start, false, style);
    }

    fn stretch(&mut self, piece: &[Sample], cut_start: bool, cut_end: bool, style: &Style) {
        if piece.len() < 2 {
            return;
        }
        let mut along = vec![0.0];
        for (i, two) in piece.windows(2).enumerate() {
            along.push(along[i] + (two[1].at.0 - two[0].at.0).hypot(two[1].at.1 - two[0].at.1));
        }
        let length = along[piece.len() - 1];
        let full = smooth(length, style.width * 1.4, style.width * 4.0);
        if full <= 0.05 {
            return;
        }
        let fade = style.width * 4.0;
        let edges: Vec<_> = piece
            .iter()
            .zip(&along)
            .map(|(p, along)| {
                let mut w = style.width * full;
                if style.tapered {
                    w *= (1.0 - p.k * p.k).max(0.0).powf(0.6);
                    if cut_start {
                        w *= (along / fade).min(1.0).sqrt();
                    }
                    if cut_end {
                        w *= ((length - along) / fade).min(1.0).sqrt();
                    }
                }
                let Skin { at, across, .. } = p.skin;
                (project(at + across * w), project(at - across * w))
            })
            .collect();
        let one: Vec<_> = edges.iter().map(|e| e.0).collect();
        let other: Vec<_> = edges.iter().rev().map(|e| e.1).collect();
        self.line.move_to(one[0].0, one[0].1);
        self.side(&one);
        self.line.line_to(other[0].0, other[0].1);
        self.side(&other);
        self.line.close();
    }

    fn side(&mut self, points: &[(f64, f64)]) {
        for two in points.windows(2) {
            self.line.quad_to(two[0], ((two[0].0 + two[1].0) / 2.0, (two[0].1 + two[1].1) / 2.0));
        }
        if let Some(last) = points.last() {
            self.line.line_to(last.0, last.1);
        }
    }
}

/// Around a limb: `out` is the middle of the stripe, `reach` the angle to its ends
fn ring(at: V3, along: V3, out: V3, radius: f64, reach: f64) -> impl Fn(f64) -> Skin {
    let out = out.without(along).unit_or(UP);
    let side = along.cross(out);
    move |k| {
        let (s, c) = (k * reach).sin_cos();
        let normal = out * c + side * s;
        Skin { at: at + normal * radius, normal, across: along }
    }
}

/// Along the skull between two directions (around, height)
fn over_skull(s: &Skeleton, from: (f64, f64), to: (f64, f64)) -> impl Fn(f64) -> Skin + '_ {
    let axes = s.axes.map(V3::unit);
    let skin = move |t: f64| {
        let ((az_sin, az_cos), (el_sin, el_cos)) = (mix(from.0, to.0, t).sin_cos(), mix(from.1, to.1, t).sin_cos());
        let p = v3(SKULL[0] * az_sin, SKULL[1] * az_cos * el_sin, SKULL[2] * az_cos * el_cos);
        let normal = axes[0] * (p.x / SKULL[0].powi(2))
            + axes[1] * (p.y / SKULL[1].powi(2))
            + axes[2] * (p.z / SKULL[2].powi(2));
        (s.head_point(p.x, p.y, p.z), normal.unit())
    };
    move |k| {
        let t = (k + 1.0) / 2.0;
        let ((at, normal), (next, _)) = (skin(t), skin(t + 0.03));
        Skin { at, normal, across: (next - at).cross(normal).unit() }
    }
}

pub fn stripes(out: &mut Ops, shaper: &Shaper, s: &Skeleton, pose: &Pose, color: u32, fine: bool) {
    let new = || Stripes { shaper, line: Line::default() };
    let direction =
        |curve: &dyn Fn(f64) -> V3, t: f64| (curve((t + 0.05).min(1.0)) - curve((t - 0.05).max(0.0))).unit();
    let bow = |t: f64, a: f64, b: f64, c: f64| (1.0 - t).powi(2) * a + 2.0 * t * (1.0 - t) * b + t * t * c;

    let mut coat = new();
    let [hips, belly, chest] = body_radii(s);
    for (t, reach, width) in
        [(-0.02, 1.5, 1.9), (0.24, 1.95, 2.1), (0.49, 1.5, 2.1), (0.74, 1.95, 2.1), (0.98, 1.45, 1.9)]
    {
        let along = direction(&|t| spine_at(s, t), f64::clamp(t, 0.0, 1.0));
        let radius = bow(t, hips, belly, chest);
        let style = Style { width, samples: if fine { 28 } else { 16 }, slack: 4.0, tapered: true };
        coat.add(ring(spine_at(s, t), along, s.back, radius, reach), &style);
    }
    for (i, leg) in s.legs.iter().enumerate() {
        let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
        let (top, knee) = (leg.top(s), leg.bend());
        let curve = |t: f64| bezier(top, knee, leg.paw, t);
        for t in [0.56, 0.86] {
            let outside = s.frame.dir(v3(sign, 0.0, 0.35));
            let style = Style { width: 1.35, samples: 10, slack: 2.5, tapered: true };
            coat.add(ring(curve(t), direction(&curve, t), outside, leg_radius(leg, s.up, t), 1.35), &style);
        }
    }
    for t in [2.5f64, 4.7, 6.9, 9.1] {
        let joint = t as usize;
        let (a, b) = (s.tail[joint], s.tail[joint + 1]);
        let style = Style { width: 1.25, samples: 10, slack: 2.0, tapered: false };
        let towards_viewer = v3(0.0, SE, CE);
        coat.add(ring(a.lerp(b, t.fract()), (b - a).unit_or(UP), towards_viewer, tail_radius(t), 1.75), &style);
    }
    out.fill(coat.line, color, 1.0);

    // The end of the tail is all dark
    let end = s.tail[TAIL_JOINTS];
    let (x, y) = project(end);
    if shaper.depth_at(x, y, 1 << TAIL) < end.z * CE + end.y * SE + 1.0 {
        let mut line = Line::default();
        for t in [10.9, 11.4, 12.0] {
            let joint = (t as usize).min(TAIL_JOINTS - 1);
            let at = s.tail[joint].lerp(s.tail[joint + 1], t - joint as f64);
            line.arc(project(at), tail_radius(t) + 0.9, 0.0, TAU);
        }
        out.fill(line, color, 1.0);
    }

    let on_head = |width: f64, samples: usize| Style { width, samples, slack: 1.2, tapered: true };
    let mut head = new();
    for m in [1.0, -1.0] {
        head.add(over_skull(s, (m * 0.98, 0.02), (m * 1.5, -0.25)), &on_head(1.25, 8));
        head.add(over_skull(s, (m * 0.94, -0.42), (m * 1.42, -0.95)), &on_head(1.2, 8));
        head.add(over_skull(s, (m * 0.36, 1.85), (m * 0.42, 2.75)), &on_head(1.5, 10));
    }
    head.add(over_skull(s, (0.0, 1.75), (0.0, 2.95)), &on_head(1.7, 12));
    out.fill(head.line, color, 1.0);

    // The spinner takes the place of the stripes on the forehead
    let alpha = 1.0 - pose.spinner.alpha.clamp(0.0, 1.0);
    if alpha > 0.01 {
        let mut forehead = new();
        forehead.add(over_skull(s, (0.0, 0.62), (0.0, 1.6)), &on_head(1.7, 12));
        for m in [1.0, -1.0] {
            forehead.add(over_skull(s, (m * 0.27, 0.68), (m * 0.3, 1.5)), &on_head(1.5, 12));
        }
        out.fill(forehead.line, color, alpha);
    }
}
