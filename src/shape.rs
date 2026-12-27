//! The cat's outline. Its body is a set of ellipsoids; neighbours are wrapped
//! in a shared hull, the distances to all hulls are blended on a grid, and the
//! outline is traced from that grid. A port of the original's CatRig module.

use std::f64::consts::{SQRT_2, TAU};

use crate::{
    coat::{self, Coat},
    effects::{self, Layer},
    face,
    math::{V3, bezier, mix, smooth, v3},
    ops::{Line, Op, Ops},
    patches::{Patches, Placed},
    pose::Pose,
    rig::{
        CE, EAR_HEIGHT, LegJoints, SE, SKULL, Skeleton, TAIL_JOINTS, ear_slice, project, solve, spine_at, tail_radius,
    },
};

/// A closed line through these points
type Loop = Vec<(f64, f64)>;

const STICKER: u32 = 0xF6F6F3;
const STICKER_WIDTH: f64 = 3.1;

/// Directions a hull is sampled in; the outline uses every second one when
/// the cat is small, the shadow every fourth
const DIRS: usize = 48;
const SHADOW_STEP: usize = 4;

const MARGIN: f64 = 7.0;
const FAR: f32 = 30.0;

pub const BODY: usize = 0; // 1 to 4 are the legs
pub const TAIL: usize = 5;
pub const HEAD: usize = 6;
pub const EAR_LEFT: usize = 7;
pub const EAR_RIGHT: usize = 8;
const PARTS: usize = 9;

/// Symmetric 3x3 matrix describing an ellipsoid
#[derive(Clone, Copy)]
struct Metric {
    xx: f64,
    xy: f64,
    xz: f64,
    yy: f64,
    yz: f64,
    zz: f64,
}

impl Metric {
    const ZERO: Self = Self { xx: 0.0, xy: 0.0, xz: 0.0, yy: 0.0, yz: 0.0, zz: 0.0 };

    fn add(self, axis: V3, k: f64) -> Self {
        Self {
            xx: self.xx + axis.x * axis.x * k,
            xy: self.xy + axis.x * axis.y * k,
            xz: self.xz + axis.x * axis.z * k,
            yy: self.yy + axis.y * axis.y * k,
            yz: self.yz + axis.y * axis.z * k,
            zz: self.zz + axis.z * axis.z * k,
        }
    }

    fn axes(axes: [V3; 3], r: [f64; 3]) -> Self {
        (0..3).fold(Self::ZERO, |m, i| m.add(axes[i], r[i] * r[i]))
    }

    fn scale(self, k: f64) -> Self {
        Self { xx: self.xx * k, xy: self.xy * k, xz: self.xz * k, yy: self.yy * k, yz: self.yz * k, zz: self.zz * k }
    }
}

/// An ellipsoid as seen on screen
struct Blob {
    part: usize,
    height: f64,
    /// Screen position and depth
    u: f64,
    v: f64,
    depth: f64,
    /// Screen ellipse, and its inverse
    a: f64,
    b: f64,
    c: f64,
    ia: f64,
    ib: f64,
    ic: f64,
    /// How depth changes across the ellipse
    du: f64,
    dv: f64,
    bulge: f64,
    reach: f64,
    radius: f64,
    /// Shadow ellipse on the floor
    su: f64,
    sv: f64,
    sa: f64,
    sb: f64,
    sc: f64,
    shadow_radius: f64,
    /// Distance from the origin to the ellipse's edge line in each direction
    support: [f64; DIRS],
}

/// Consecutive blobs `first..=last` joined into one limb
struct Chain {
    part: usize,
    first: usize,
    last: usize,
    rim: Rim,
}

#[derive(Clone, Copy, PartialEq)]
enum Rim {
    None,
    Limb,
    Head,
    Ear,
}

/// Keeps its buffers between frames
pub struct Shaper {
    dirs: [(f64, f64); DIRS],
    blobs: Vec<Blob>,
    chains: Vec<Chain>,
    /// The blob at the end of the spine
    chest: usize,
    grid: Grid,
    fields: [Vec<f32>; PARTS],
    whole: Vec<f32>,
    sharp: Vec<f32>,
    scratch: Vec<f32>,
    links: Vec<i32>,
    /// How many of the last drawing's commands are the cat itself. Those after
    /// it are above it, like its speech bubble.
    pub above: usize,
}

#[derive(Default, Clone, Copy)]
struct Grid {
    cell: f64,
    x: f64,
    y: f64,
    w: usize,
    h: usize,
}

/// Inclusive cell range
#[derive(Clone, Copy)]
struct Area {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

impl Grid {
    fn all(&self) -> Area {
        Area { x0: 0, y0: 0, x1: self.w - 1, y1: self.h - 1 }
    }
}

impl Default for Shaper {
    fn default() -> Self {
        Self {
            dirs: std::array::from_fn(|i| {
                let a = i as f64 / DIRS as f64 * TAU;
                (a.cos(), a.sin())
            }),
            blobs: Vec::new(),
            chains: Vec::new(),
            chest: 0,
            grid: Grid::default(),
            fields: Default::default(),
            whole: Vec::new(),
            sharp: Vec::new(),
            scratch: Vec::new(),
            links: Vec::new(),
            above: 0,
        }
    }
}

impl Shaper {
    /// Lists what to paint. `scale` is how many screen pixels one unit covers,
    /// `view` the edges of the screen (left, top, right, bottom).
    pub fn draw(&mut self, pose: &Pose, scale: f64, coat: &Coat, view: Option<[f64; 4]>) -> Vec<Op> {
        // Big cats get more detail
        let fine = scale > 3.0;
        let s = solve(pose);
        let mut out = Ops::default();
        self.add_blobs(&s, pose, false);
        self.shadow(&mut out, pose, if fine { 11 } else { 8 });
        effects::draw(&mut out, &s, pose, Layer::Behind, view);
        if fine {
            self.add_blobs(&s, pose, true);
        }
        self.fill_fields(&s, pose, scale, fine);
        let area = self.grid.all();
        for (level, rounds, color) in [(STICKER_WIDTH, 6, STICKER), (0.0, 1, coat.fur)] {
            let mut line = Line::default();
            for l in trace(&self.whole, level as f32, rounds, area, &self.grid, &mut self.links) {
                line.curve(&l);
            }
            out.fill(line, color, 1.0);
        }
        if let Some(stripe) = coat.stripe {
            out.clip = out.list.last().map(|fur| fur.path.clone());
            coat::stripes(&mut out, self, &s, pose, stripe, fine);
            out.clip = None;
        }
        if !coat.patches.is_empty() {
            out.clip = out.list.last().map(|fur| fur.path.clone());
            for patches in coat.patches {
                self.patches(&mut out, &s, patches);
            }
            out.clip = None;
        }
        face::draw(&mut out, self, &s, pose, coat, scale, fine);
        self.rim(&mut out, &s, scale, coat.rim);
        self.above = out.list.len();
        effects::draw(&mut out, &s, pose, Layer::InFront, view);
        out.list
    }

    /// `floor` is the height of the floor for parts that rest on it
    fn add_blob(&mut self, part: usize, at: V3, mut m: Metric, floor: Option<f64>) {
        if let Some(floor) = floor {
            // Flatten what would sink into the floor
            let half = m.yy.sqrt();
            if at.y - floor < half {
                let k = ((at.y - floor) / half).max(0.3);
                let widen = k.powf(-0.22);
                m = Metric {
                    xx: m.xx * widen * widen,
                    xy: m.xy * k * widen,
                    xz: m.xz * widen * widen,
                    yy: m.yy * k * k,
                    yz: m.yz * k * widen,
                    zz: m.zz * widen * widen,
                };
            }
        }
        let (u, v) = project(at);
        let a = m.xx;
        let b = m.xz * SE - m.xy * CE;
        let c = m.zz * SE * SE - 2.0 * m.yz * SE * CE + m.yy * CE * CE;
        let t = m.xz * CE + m.xy * SE;
        let r = m.zz * SE * CE + m.yz * (SE * SE - CE * CE) - m.yy * SE * CE;
        let depth2 = m.zz * CE * CE + 2.0 * m.yz * SE * CE + m.yy * SE * SE;
        let det = (a * c - b * b).max(1e-6);
        let (ia, ib, ic) = (c / det, -b / det, a / det);
        let (du, dv) = (ia * t + ib * r, ib * t + ic * r);

        // Light from the upper left, softened with height
        let fade = (-at.y.max(0.0) / 34.0).exp();
        let (lx, lz) = (0.34 * fade, 0.13 * fade);
        let far = 34.0 * (1.0 - fade);
        let sa = a + 2.0 * lx * m.xy + lx * lx * m.yy;
        let sb = m.xz + lx * m.yz + lz * m.xy + lx * lz * m.yy;
        let sc = m.zz + 2.0 * lz * m.yz + lz * lz * m.yy;
        let (middle, spread) = ((sa + sc) / 2.0, ((sa - sc) / 2.0).hypot(sb));

        self.blobs.push(Blob {
            part,
            height: at.y,
            u,
            v,
            depth: at.z * CE + at.y * SE,
            a,
            b,
            c,
            ia,
            ib,
            ic,
            du,
            dv,
            bulge: (depth2 - (du * t + dv * r)).max(0.0),
            reach: a + c,
            radius: ((a + c) / 2.0).sqrt(),
            su: at.x + 0.34 * far,
            sv: at.z + 0.13 * far,
            sa,
            sb,
            sc,
            shadow_radius: (if part >= EAR_LEFT { middle + spread } else { middle - spread }).max(0.0).sqrt(),
            support: self.dirs.map(|(x, y)| {
                let (gx, gy) = (a * x + b * y, b * x + c * y);
                u * x + v * y + (gx * x + gy * y).sqrt()
            }),
        });
    }

    fn end_chain(&mut self, part: usize, first: usize, rim: Rim) {
        self.chains.push(Chain { part, first, last: self.blobs.len() - 1, rim });
    }

    fn add_blobs(&mut self, s: &Skeleton, pose: &Pose, fine: bool) {
        self.blobs.clear();
        self.chains.clear();
        let floor = Some(pose.root.y);
        // A ball of the body's stuff, squashed along with it
        let unit = Metric::axes(
            [v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, 0.0, 1.0)].map(|axis| s.frame.extent(axis)),
            [1.0; 3],
        );
        let ball = |r: f64| unit.scale(r * r);

        let [hips, belly, chest] = body_radii(s);
        let (spine, neck) = if fine { (10, 8) } else { (5, 3) };
        for i in 0..=spine {
            let t = f64::from(i) / f64::from(spine);
            let r = (1.0 - t).powi(2) * hips + 2.0 * t * (1.0 - t) * belly + t * t * chest;
            self.add_blob(BODY, spine_at(s, t), ball(r), floor);
        }
        self.chest = self.blobs.len() - 1;
        for i in 1..=neck {
            let t = f64::from(i) / f64::from(neck);
            let r = mix(chest, mix(10.6, 12.6, s.up), t.sqrt());
            self.add_blob(BODY, bezier(s.chest, s.neck, s.head, t), ball(r), floor);
        }
        self.end_chain(BODY, 0, Rim::None);

        for (i, leg) in s.legs.iter().enumerate() {
            let first = self.blobs.len();
            let (top, knee) = (leg.top(s), leg.bend());
            let n = if fine { 8 } else { 4 };
            for j in 0..=n {
                let t = f64::from(j) / f64::from(n);
                self.add_blob(1 + i, bezier(top, knee, leg.paw, t), ball(leg_radius(leg, s.up, t)), floor);
            }
            let (w, l, h) = (4.5f64.powi(2), 7.0f64.powi(2), 5.2f64.powi(2));
            // The foot points forward even when the body is turned
            let forward = s.frame.extent(leg.dir);
            let across = s.frame.extent(v3(0.0, 1.0, 0.0).cross(leg.dir).unit_or(v3(1.0, 0.0, 0.0)));
            self.add_blob(1 + i, leg.foot, ball(4.5).add(forward, l - w).add(across, h - w), floor);
            self.end_chain(1 + i, first, Rim::Limb);
        }

        let first = self.blobs.len();
        for (i, &joint) in s.tail.iter().enumerate() {
            self.add_blob(TAIL, joint, ball(tail_radius(i as f64)), None);
            if fine && i < TAIL_JOINTS {
                let outer = s.tail[i.saturating_sub(1)] + s.tail[(i + 2).min(TAIL_JOINTS)];
                let halfway = ((joint + s.tail[i + 1]) * 9.0 - outer) * (1.0 / 16.0);
                self.add_blob(TAIL, halfway, ball(tail_radius(i as f64 + 0.5)), None);
            }
        }
        self.end_chain(TAIL, first, Rim::Limb);

        let first = self.blobs.len();
        self.add_blob(HEAD, s.head, Metric::axes(s.axes, SKULL), None);
        self.end_chain(HEAD, first, Rim::Head);

        for (i, sign) in [1.0, -1.0].into_iter().enumerate() {
            let part = EAR_LEFT + i;
            let first = self.blobs.len();
            let slices = if fine { 12 } else { 6 };
            for j in 0..slices {
                let t = f64::from(j) / f64::from(slices - 1);
                let down = EAR_HEIGHT * (0.4 * t + 0.6 * t * t);
                let slice = ear_slice(sign, &pose.ears[i], down);
                let (ps, pc) = slice.pitch.sin_cos();
                let (ss, sc) = slice.splay.sin_cos();
                let axis = |x: f64, y: f64, z: f64| {
                    let (y, z) = (y * pc - z * ps, y * ps + z * pc);
                    let (x, y) = (x * sc - y * ss, x * ss + y * sc);
                    s.axes[0] * x + s.axes[1] * y + s.axes[2] * z
                };
                let axes = [axis(1.0, 0.0, 0.0), axis(0.0, 1.0, 0.0), axis(0.0, 0.0, 1.0)];
                let size = [slice.half_width, 1.0 + 0.03 * down, slice.thickness];
                let at = s.head_point(slice.at.x, slice.at.y, slice.at.z);
                self.add_blob(part, at, Metric::axes(axes, size), None);
            }
            self.end_chain(part, first, Rim::Ear);
            // Join the last slice to the skull, so the ear grows out of it
            let first = self.blobs.len() - 1;
            self.add_blob(HEAD, s.head, Metric::axes(s.axes, SKULL.map(|r| r * 0.995)), None);
            self.end_chain(part, first, Rim::None);
        }
    }

    fn shadow(&self, out: &mut Ops, pose: &Pose, layers: i32) {
        let darkness = pose.shadow.alpha.clamp(0.0, 1.0) * 0.16;
        if darkness <= 0.002 {
            return;
        }
        let alpha = 1.0 - (1.0 - darkness).powf(1.0 / f64::from(layers));
        let size = pose.shadow.scale;
        const N: usize = DIRS / SHADOW_STEP;
        struct Edge {
            points: [(f64, f64); N],
            support: [f64; N],
            shrink: [f64; N],
        }
        let dirs: [(f64, f64); N] = std::array::from_fn(|i| self.dirs[i * SHADOW_STEP]);
        let edges: Vec<Edge> = self
            .blobs
            .iter()
            .map(|b| {
                let mut e = Edge { points: [(0.0, 0.0); N], support: [0.0; N], shrink: [0.0; N] };
                for (i, (x, y)) in dirs.into_iter().enumerate() {
                    let (gx, gy) = (b.sa * x + b.sb * y, b.sb * x + b.sc * y);
                    let r = (gx * x + gy * y).sqrt();
                    let (gx, gy, r) = (gx / r * size, gy / r * size, r * size);
                    let (u, v) = (mix(pose.root.x, b.su, size), mix(pose.root.z, b.sv, size));
                    e.points[i] = (u + gx, v + gy);
                    e.support[i] = u * x + v * y + r;
                    e.shrink[i] = r * 0.95;
                }
                e
            })
            .collect();

        for layer in 0..layers {
            let grow = mix(-4.5, 4.5, f64::from(layer) / f64::from(layers - 1));
            let soft = |i: usize| grow * (0.55 + self.blobs[i].height.max(0.0) / 38.0);
            let mut line = Line::default();
            for chain in &self.chains {
                let step = match chain.part {
                    EAR_LEFT | EAR_RIGHT if chain.last > chain.first => chain.last - chain.first,
                    TAIL => 2,
                    _ => 1,
                };
                for i in (chain.first..chain.last.max(chain.first + 1)).step_by(step) {
                    let j = (i + step).min(chain.last);
                    let (gi, gj) = (soft(i), soft(j));
                    if gi < -self.blobs[i].shadow_radius && gj < -self.blobs[j].shadow_radius {
                        continue;
                    }
                    line.polygon((0..N).map(|k| {
                        let (p, q) = (gi.max(-edges[i].shrink[k]), gj.max(-edges[j].shrink[k]));
                        let (at, by) = if edges[i].support[k] + p >= edges[j].support[k] + q {
                            (edges[i].points[k], p)
                        } else {
                            (edges[j].points[k], q)
                        };
                        (at.0 + dirs[k].0 * by, at.1 + dirs[k].1 * by)
                    }));
                }
            }
            out.fill_floor(line, 0, alpha);
        }
    }

    fn fill_fields(&mut self, s: &Skeleton, pose: &Pose, scale: f64, fine: bool) {
        let cell = if fine { 0.55 } else { (3.2 / scale).clamp(1.0, 1.25) };
        let step = if fine { 1 } else { 2 };
        let (mut x0, mut y0, mut x1, mut y1) = (1e9f64, 1e9f64, -1e9f64, -1e9f64);
        for b in &self.blobs {
            let (w, h) = (b.a.sqrt(), b.c.sqrt());
            (x0, x1) = (x0.min(b.u - w), x1.max(b.u + w));
            (y0, y1) = (y0.min(b.v - h), y1.max(b.v + h));
        }
        let (x, y) = (((x0 - MARGIN) / cell).floor() * cell, ((y0 - MARGIN) / cell).floor() * cell);
        self.grid = Grid {
            cell,
            x,
            y,
            w: ((x1 + MARGIN - x) / cell).ceil() as usize + 1,
            h: ((y1 + MARGIN - y) / cell).ceil() as usize + 1,
        };
        let size = self.grid.w * self.grid.h;
        for field in &mut self.fields {
            field.clear();
            field.resize(size, FAR);
        }
        self.whole.resize(size, 0.0);
        self.scratch.resize(size, 0.0);
        self.links.resize(size * 2, -1);

        for chain in &self.chains {
            let limb = chain.rim == Rim::Limb && chain.part != TAIL;
            let end = chain.last.max(chain.first + 1);
            for i in chain.first..end {
                let blend = if limb && i == end - 1 { 2.5 } else { 0.0 };
                let (a, b) = (&self.blobs[i], &self.blobs[(i + 1).min(chain.last)]);
                let hull = Hull::around(a, b, &self.dirs, step, 0.0);
                hull.add_to(&mut self.fields[chain.part], &self.grid, blend);
            }
        }

        // Folded legs leave gaps next to the body: fill those
        let floor = pose.root.y;
        let low = (1.0 - smooth(s.pelvis.y - floor, 17.0, 24.0)) * (1.0 - smooth(pose.root.roll.abs(), 0.2, 0.6));
        if low > 0.02 {
            let limbs = self.chains.iter().filter(|c| c.rim == Rim::Limb && c.part != TAIL);
            let feet: Vec<_> = limbs.map(|c| &self.blobs[c.last]).collect();
            let raised = |foot: &Blob| (foot.height - floor - 5.0).max(0.0);
            let mut fill = |a: &Blob, b: &Blob, inset: f64| {
                Hull::around(a, b, &self.dirs, step, inset).add_to(&mut self.fields[BODY], &self.grid, 0.0);
            };
            for (i, foot) in feet.iter().enumerate() {
                for other in &feet[i + 1..] {
                    fill(foot, other, 14.0 * (1.0 - low) + 1.2 * raised(foot).max(raised(other)));
                }
                if i < 2 && s.up > 0.05 {
                    fill(&self.blobs[self.chest], foot, 14.0 * (1.0 - low * s.up) + 1.2 * raised(foot));
                }
            }
        }
        let leg_melt = (0.5 + 4.5 * (1.0 - low)) as f32;

        let passes = |radius: f64| (2.0 * radius * radius / (cell * cell)).round() as usize;
        for part in 1..=4 {
            let area = self.area(part);
            blur(&mut self.fields[part], &mut self.scratch, self.grid.w, passes(1.1), area);
        }
        let f = &self.fields;
        for (i, out) in self.whole.iter_mut().enumerate() {
            let body = f[BODY][i];
            let head = f[HEAD][i];
            let mut d = melt(body, head, 4.0);
            for leg in &f[1..=4] {
                d = d.min(melt(body, leg[i], leg_melt));
            }
            *out = d.min(melt(head, f[EAR_LEFT][i].min(f[EAR_RIGHT][i]), 2.0));
        }
        self.sharp.clone_from(&self.whole);
        blur(&mut self.whole, &mut self.scratch, self.grid.w, passes(1.7), self.grid.all());
        // Keep the ear tips pointed, then add the tail
        let tips = s.ear_tips.map(project);
        for row in 0..self.grid.h {
            let y = self.grid.y + row as f64 * cell;
            for col in 0..self.grid.w {
                let x = self.grid.x + col as f64 * cell;
                let i = row * self.grid.w + col;
                let near = tips.iter().map(|t| (x - t.0).powi(2) + (y - t.1).powi(2)).fold(f64::MAX, f64::min);
                if near < 144.0 {
                    let k = smooth(near.sqrt(), 4.0, 12.0) as f32;
                    self.whole[i] = self.sharp[i] + (self.whole[i] - self.sharp[i]) * k;
                }
                self.whole[i] = melt(self.whole[i], self.fields[TAIL][i], 5.0);
            }
        }
        blur(&mut self.whole, &mut self.scratch, self.grid.w, 1, self.grid.all());
    }

    /// The part of the grid a body part can touch
    fn area(&self, part: usize) -> Area {
        let (mut x0, mut y0, mut x1, mut y1) = (1e9f64, 1e9f64, -1e9f64, -1e9f64);
        for b in &self.blobs {
            if b.part == part || (part >= EAR_LEFT && b.part == HEAD) {
                let r = b.radius * 1.5 + 4.0;
                (x0, x1) = (x0.min(b.u - r), x1.max(b.u + r));
                (y0, y1) = (y0.min(b.v - r), y1.max(b.v + r));
            }
        }
        let g = &self.grid;
        Area {
            x0: ((x0 - g.x) / g.cell).floor().max(0.0) as usize,
            y0: ((y0 - g.y) / g.cell).floor().max(0.0) as usize,
            x1: (((x1 - g.x) / g.cell).ceil() as usize).min(g.w - 1),
            y1: (((y1 - g.y) / g.cell).ceil() as usize).min(g.h - 1),
        }
    }

    /// Depth of the frontmost blob at a point, ignoring the parts in `skip`
    pub fn depth_at(&self, x: f64, y: f64, skip: u32) -> f64 {
        let mut front = -1e9f64;
        for b in &self.blobs {
            if (skip >> b.part) & 1 == 1 {
                continue;
            }
            let (dx, dy) = (x - b.u, y - b.v);
            if dx * dx + dy * dy > b.reach {
                continue;
            }
            let inside = 1.0 - (dx * dx * b.ia + 2.0 * dx * dy * b.ib + dy * dy * b.ic);
            if inside > 0.0 {
                front = front.max(b.depth + b.du * dx + b.dv * dy + (inside * b.bulge).sqrt());
            }
        }
        front
    }

    /// The point in space on the skin of these parts, and how far the cell is
    /// from where that skin is seen: other parts may be in front. Just outside
    /// the cat, the skin of the nearest part goes on.
    fn skin_at(&self, blobs: &[&Blob], cell: usize, (x, y): (f64, f64), parts: u32) -> (V3, f64) {
        // How far inside (up to 0) and how close to the viewer each part is
        let mut best = [(-1e9f64, -1e9f64); PARTS];
        for b in blobs {
            let best = &mut best[b.part];
            let (dx, dy) = (x - b.u, y - b.v);
            let inside = 1.0 - (dx * dx * b.ia + 2.0 * dx * dy * b.ib + dy * dy * b.ic);
            if inside.min(0.0) < best.0 {
                continue;
            }
            let depth = b.depth + b.du * dx + b.dv * dy + (inside.max(0.0) * b.bulge).sqrt();
            if inside.min(0.0) > best.0 || depth > best.1 {
                *best = (inside.min(0.0), depth);
            }
        }
        let away = |part: usize| f64::from(self.fields[part][cell]);
        let is_own = |part: &usize| (parts >> part) & 1 == 1;
        let (mut own, mut skin) = (f64::MAX, (-1e9, -1e9));
        for part in (0..PARTS).filter(is_own) {
            own = own.min(away(part));
            if best[part] > skin {
                skin = best[part];
            }
        }
        let depth = skin.1;
        let hidden = (0..PARTS)
            .filter(|part| !is_own(part))
            .map(|part| {
                let other = away(part);
                let next_to = own - other.max(0.0);
                if best[part] > skin { next_to.max(-other) } else { next_to }
            })
            .fold(-1e9, f64::max);
        (v3(x, depth * SE - y * CE, y * SE + depth * CE), hidden)
    }

    fn patches(&mut self, out: &mut Ops, s: &Skeleton, patches: &Patches) {
        // Every second cell is enough for their soft shapes. Always the same
        // ones, so that the edges don't tremble when the grid grows.
        let all = self.grid;
        let odd = |origin: f64| (origin / all.cell).round().rem_euclid(2.0) as usize;
        let (left, top) = (odd(all.x), odd(all.y));
        let g = Grid {
            cell: all.cell * 2.0,
            x: all.x + left as f64 * all.cell,
            y: all.y + top as f64 * all.cell,
            w: (all.w - left).div_ceil(2),
            h: (all.h - top).div_ceil(2),
        };
        let mut field = std::mem::take(&mut self.scratch);
        // Beyond one cell, only the sign matters
        let limit = g.cell * 1.2;
        field[..g.w * g.h].fill(limit as f32);
        let mut blobs = Vec::new();
        for patch in patches.list {
            let patch: Placed = patch.place(s);
            let ((x, y), r) = (patch.center(), patch.reach);
            let cells = |middle: f64, origin: f64, count: usize| {
                let first = ((middle - r - origin) / g.cell).floor().max(0.0) as usize;
                let last = ((middle + r - origin) / g.cell).ceil().clamp(0.0, (count - 1) as f64) as usize;
                first..=last
            };
            // Only the blobs that can touch it
            blobs.clear();
            blobs.extend(self.blobs.iter().filter(|b| (b.u - x).hypot(b.v - y) < r + b.reach.sqrt() + 3.0));
            let own: Vec<_> = (0..PARTS).filter(|part| (patch.parts >> part) & 1 == 1).collect();
            for row in cells(y, g.y, g.h) {
                for col in cells(x, g.x, g.w) {
                    let i = (row * 2 + top) * all.w + col * 2 + left;
                    let at = (g.x + col as f64 * g.cell, g.y + row as f64 * g.cell);
                    let near = g.cell as f32;
                    if (at.0 - x).powi(2) + (at.1 - y).powi(2) > r * r
                        || self.whole[i] > near
                        || own.iter().all(|&part| self.fields[part][i] > near)
                    {
                        continue;
                    }
                    let (skin, hidden) = self.skin_at(&blobs, i, at, patch.parts);
                    let outside = patch.distance(skin).max(hidden);
                    let out = &mut field[row * g.w + col];
                    *out = out.min(outside.clamp(-limit, limit) as f32);
                }
            }
        }
        let mut line = Line::default();
        for l in trace(&field[..g.w * g.h], 0.0, 1, g.all(), &g, &mut self.links) {
            // Leaves out specks
            if size(&l) > 14.0 {
                line.curve(&l);
            }
        }
        self.scratch = field;
        out.fill(line, patches.color, 1.0);
    }

    /// Light edges where a limb, the head or an ear overlaps what's behind it
    fn rim(&mut self, out: &mut Ops, s: &Skeleton, scale: f64, color: u32) {
        let thickness = (1.0 / scale).max(0.85);
        let mut slivers = Line::default();
        let mut links = std::mem::take(&mut self.links);
        let g = self.grid;
        for chain in self.chains.iter().filter(|c| c.rim != Rim::None) {
            let own = 1u32 << chain.part;
            let (skip, from, to) = match chain.rim {
                Rim::Limb => (own, 0.6, 3.6),
                Rim::Head => (own | 1 << EAR_LEFT | 1 << EAR_RIGHT, 0.8, 5.0),
                _ => (own | 1 << HEAD, 5.0, 14.0),
            };
            let tip = (chain.rim == Rim::Ear).then(|| project(s.ear_tips[chain.part - EAR_LEFT]));
            for line in trace(&self.fields[chain.part], 0.0, 3, self.area(chain.part), &g, &mut links) {
                let n = line.len();
                let mut strength = vec![0f32; n];
                let mut normals = vec![(0f32, 0f32); n];
                for i in 0..n {
                    let (before, after) = (line[(i + n - 2) % n], line[(i + 2) % n]);
                    let (dx, dy) = (after.0 - before.0, after.1 - before.1);
                    let l = dx.hypot(dy);
                    let l = if l == 0.0 { 1.0 } else { l };
                    normals[i] = ((dy / l) as f32, (-dx / l) as f32);
                    let (x, y) = line[i];
                    let (mut depth, mut weight) = (0.0, 0.0);
                    for b in &self.blobs[chain.first..=chain.last] {
                        let (dx, dy) = (x - b.u, y - b.v);
                        let away = (dx * dx + dy * dy).sqrt() - b.radius;
                        if away <= 12.0 {
                            let k = if away > 0.0 { (-away / 1.5).exp() } else { 1.0 };
                            depth += k * (b.depth + b.du * dx + b.dv * dy);
                            weight += k;
                        }
                    }
                    if weight < 1e-9 {
                        continue;
                    }
                    depth /= weight;
                    let (nx, ny) = (f64::from(normals[i].0), f64::from(normals[i].1));
                    let behind = self.depth_at(x + nx * 0.6, y + ny * 0.6, skip);
                    let row = js_round((y - g.y) / g.cell).clamp(0.0, (g.h - 1) as f64) as usize;
                    let col = js_round((x - g.x) / g.cell).clamp(0.0, (g.w - 1) as f64) as usize;
                    let inside = -f64::from(self.whole[row * g.w + col]);
                    if behind > -1e8 && behind < depth + 0.4 {
                        let near_tip = tip.map_or(1.0, |t| 1.0 - smooth((x - t.0).hypot(y - t.1), 7.0, 15.0));
                        strength[i] = (smooth(depth - behind, from, to) * smooth(inside, 0.8, 2.6) * near_tip) as f32;
                    }
                }
                if strength.iter().any(|&t| t > 0.0) {
                    let reach = js_round(2.6 / g.cell).max(1.0) as usize;
                    let strength = even_out(strength, reach);
                    add_rim(&mut slivers, &line, &strength, &normals, thickness);
                }
            }
        }
        self.links = links;
        out.fill(slivers, color, 1.0);
    }
}

/// Thickness of the body at the hips, the belly and the chest
pub fn body_radii(s: &Skeleton) -> [f64; 3] {
    let fat = (28.0 / s.spine_length.max(8.0)).powf(0.25).clamp(0.93, 1.13);
    [(14.8, 19.0), (14.4, 19.0), (14.6, 16.4)].map(|(level, upright)| mix(level, upright, s.up) * fat)
}

/// Thickness of a leg, `t` from top to paw
pub fn leg_radius(leg: &LegJoints, up: f64, t: f64) -> f64 {
    let (thigh, shin) = if leg.front { (7.4, 6.4) } else { (mix(8.6, 12.0, up), mix(7.2, 9.5, up)) };
    (1.0 - t).powi(2) * thigh + 2.0 * t * (1.0 - t) * shin + t * t * 5.1
}

/// `Math.round`
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The smaller distance, rounded off where both are within `k`
fn melt(a: f32, b: f32, k: f32) -> f32 {
    let over = (k - (a - b).abs()).max(0.0);
    a.min(b) - over * over / k / 4.0
}

/// The shape a rubber band around two blobs makes
struct Hull<'a> {
    dirs: &'a [(f64, f64); DIRS],
    /// Uses every `step`th direction
    step: usize,
    support: [f64; DIRS],
    middle: (f64, f64),
    reach: f64,
}

impl<'a> Hull<'a> {
    /// `inset` makes it smaller on all sides
    fn around(a: &Blob, b: &Blob, dirs: &'a [(f64, f64); DIRS], step: usize, inset: f64) -> Self {
        let size = |b: &Blob| (b.a.max(b.c) + b.b.abs()).sqrt();
        Self {
            dirs,
            step,
            support: std::array::from_fn(|i| a.support[i].max(b.support[i]) - inset),
            middle: ((a.u + b.u) / 2.0, (a.v + b.v) / 2.0),
            reach: size(a).max(size(b)) + (a.u - b.u).hypot(a.v - b.v) / 2.0 - inset,
        }
    }

    /// Lowers `field` to the distance from this hull
    fn add_to(&self, field: &mut [f32], g: &Grid, blend: f64) {
        const EIGHTH: usize = DIRS / 8;
        let Self { dirs, step, support, middle: (cx, cy), reach } = *self;
        let cells = |from: f64, to: f64, origin: f64, count: usize| {
            let first = ((from - MARGIN - origin) / g.cell).floor().max(0.0) as usize;
            let last = ((to + MARGIN - origin) / g.cell).ceil().min((count - 1) as f64).max(0.0) as usize;
            first..=last
        };
        let columns = cells(-support[DIRS / 2], support[0], g.x, g.w);
        let rows = cells(-support[DIRS * 3 / 4], support[DIRS / 4], g.y, g.h);
        let octants: [f64; 8] = std::array::from_fn(|i| support[i * EIGHTH]);
        let next = |i: usize| if i + step == DIRS { 0 } else { i + step };
        let previous = |i: usize| if i == 0 { DIRS - step } else { i - step };

        for row in rows {
            let y = g.y + row as f64 * g.cell;
            let dy2 = (y - cy) * (y - cy);
            for col in columns.clone() {
                let x = g.x + col as f64 * g.cell;
                let out = &mut field[row * g.w + col];
                let old = f64::from(*out);
                if old < -7.0 {
                    continue;
                }
                let near = reach + (old + blend).min(MARGIN);
                if near < 0.0 || (x - cx) * (x - cx) + dy2 > near * near {
                    continue;
                }
                // Distance to the hull's edge lines: the largest one counts. Find
                // it among eight directions, then climb to the exact maximum.
                let (p, q) = ((x + y) / SQRT_2, (y - x) / SQRT_2);
                let mut best = x - octants[0];
                let mut at = 0;
                for (i, along) in [p, y, q, -x, -p, -y, -q].into_iter().enumerate() {
                    let d = along - octants[i + 1];
                    if d > best {
                        best = d;
                        at = (i + 1) * EIGHTH;
                    }
                }
                if best > old + blend || best > MARGIN {
                    continue;
                }
                let distance = |i: usize| x * dirs[i].0 + y * dirs[i].1 - support[i];
                let mut after = distance(next(at));
                let mut before = distance(previous(at));
                if after > best {
                    while after > best {
                        before = best;
                        best = after;
                        at = next(at);
                        after = distance(next(at));
                    }
                } else {
                    while before > best {
                        after = best;
                        best = before;
                        at = previous(at);
                        before = distance(previous(at));
                    }
                }
                let curve = 2.0 * best - before - after;
                if curve > 1e-6 {
                    best += (after - before) * (after - before) / (8.0 * curve);
                }
                if blend > 0.0 {
                    let over = (blend - (best - old).abs()).max(0.0) / blend;
                    *out = (best.min(old) - over * over * blend / 4.0) as f32;
                } else if best < old {
                    *out = best as f32;
                }
            }
        }
    }
}

fn blur(field: &mut [f32], scratch: &mut [f32], w: usize, passes: usize, area: Area) {
    let Area { x0, y0, x1, y1 } = area;
    for _ in 0..passes {
        for y in y0..=y1 {
            let from = &field[y * w + x0..=y * w + x1];
            let to = &mut scratch[y * w + x0..=y * w + x1];
            let last = from.len() - 1;
            to[0] = from[0];
            to[last] = from[last];
            for (out, near) in to[1..].iter_mut().zip(from.windows(3)) {
                *out = (near[0] + 2.0 * near[1] + near[2]) * 0.25;
            }
        }
        for y in y0 + 1..y1 {
            let row = |y: usize| &scratch[y * w + x0..=y * w + x1];
            let (above, here, below) = (row(y - 1), row(y), row(y + 1));
            for (i, out) in field[y * w + x0..=y * w + x1].iter_mut().enumerate() {
                *out = (above[i] + 2.0 * here[i] + below[i]) * 0.25;
            }
        }
    }
}

/// Lines where `field` crosses `level` (marching squares), smoothed `rounds`
/// times. `links` maps each crossed cell edge to the next one.
fn trace(field: &[f32], level: f32, rounds: usize, area: Area, g: &Grid, links: &mut [i32]) -> Vec<Loop> {
    let w = g.w;
    links.fill(-1);
    for y in area.y0..area.y1 {
        for i in y * w + area.x0..y * w + area.x1 {
            let inside = |i: usize, bit: u8| if field[i] < level { bit } else { 0 };
            let corners = inside(i, 1) | inside(i + 1, 2) | inside(i + w + 1, 4) | inside(i + w, 8);
            if corners == 0 || corners == 15 {
                continue;
            }
            let (top, right, bottom, left) = (i * 2, (i + 1) * 2 + 1, (i + w) * 2, i * 2 + 1);
            let mut link = |from: usize, to: usize| links[from] = to as i32;
            match corners {
                1 => link(left, top),
                2 => link(top, right),
                3 => link(left, right),
                4 => link(right, bottom),
                6 => link(top, bottom),
                7 => link(left, bottom),
                8 => link(bottom, left),
                9 => link(bottom, top),
                11 => link(bottom, right),
                12 => link(right, left),
                13 => link(right, top),
                14 => link(top, left),
                5 => {
                    link(left, top);
                    link(right, bottom);
                }
                _ => {
                    link(top, right);
                    link(bottom, left);
                }
            }
        }
    }
    let mut out = Vec::new();
    for start in area.y0 * w * 2..field.len().min((area.y1 + 1) * w) * 2 {
        let mut line = Loop::new();
        let mut edge = start;
        while links[edge] >= 0 {
            let (cell, vertical) = (edge / 2, edge % 2 == 1);
            let a = f64::from(field[cell]);
            let b = f64::from(field[if vertical { cell + w } else { cell + 1 }]);
            let t = ((f64::from(level) - a) / (b - a)).clamp(0.0, 1.0);
            let (dx, dy) = if vertical { (0.0, t) } else { (t, 0.0) };
            line.push((g.x + ((cell % w) as f64 + dx) * g.cell, g.y + ((cell / w) as f64 + dy) * g.cell));
            edge = std::mem::replace(&mut links[edge], -1) as usize;
        }
        if line.len() < 6 {
            continue;
        }
        for _ in 0..rounds {
            let n = line.len();
            let old = line.clone();
            for (i, p) in line.iter_mut().enumerate() {
                let (a, b, c) = (old[(i + n - 1) % n], old[i], old[(i + 1) % n]);
                *p = ((a.0 + 2.0 * b.0 + c.0) / 4.0, (a.1 + 2.0 * b.1 + c.1) / 4.0);
            }
        }
        out.push(line);
    }
    out
}

/// The area inside a closed line
fn size(line: &Loop) -> f64 {
    let after = line.iter().cycle().skip(1);
    line.iter().zip(after).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>().abs() / 2.0
}

/// Closes gaps and removes specks along the line, then averages
fn even_out(mut t: Vec<f32>, reach: usize) -> Vec<f32> {
    let n = t.len();
    let around = |t: &[f32], i: usize, start: f32, f: fn(f32, f32) -> f32| {
        (0..=2 * reach).fold(start, |v, k| f(v, t[(i + k + n * reach - reach) % n]))
    };
    for f in [f32::max, f32::min, f32::min, f32::max] {
        t = (0..n).map(|i| around(&t, i, t[i], f)).collect();
    }
    for _ in 0..2 {
        t = (0..n).map(|i| around(&t, i, 0.0, |a, b| a + b) / (2 * reach + 1) as f32).collect();
    }
    t
}

/// Adds a sliver along each stretch of the line where the rim shows
fn add_rim(out: &mut Line, line: &Loop, strength: &[f32], normals: &[(f32, f32)], thickness: f64) {
    const SHOWS: f32 = 0.04;
    let n = line.len();
    let start = strength.iter().position(|&t| t <= SHOWS).unwrap_or(0);
    let mut from = 0;
    while from < n {
        if strength[(start + from) % n] <= SHOWS {
            from += 1;
            continue;
        }
        let (mut to, mut length, mut peak) = (from, 0.0, 0f32);
        while to < n && strength[(start + to) % n] > SHOWS {
            let i = (start + to) % n;
            let (a, b) = (line[i], line[(i + 1) % n]);
            length += (b.0 - a.0).hypot(b.1 - a.1);
            peak = peak.max(strength[i]);
            to += 1;
        }
        if length > 9.0 && peak > 0.45 {
            let outer = (from..to).map(|k| line[(start + k) % n]);
            let inner = (from..to).rev().map(|k| {
                let i = (start + k) % n;
                let by = f64::from(strength[i]) * thickness;
                (line[i].0 - f64::from(normals[i].0) * by, line[i].1 - f64::from(normals[i].1) * by)
            });
            out.polygon(outer.chain(inner));
        }
        from = to;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::ops::tests::matches_original;

    /// Compares what is drawn with what the original JavaScript draws
    #[test]
    fn draws_the_same_cat_as_the_original() {
        let golden: Vec<Value> = serde_json::from_str(include_str!("../tests/drawing.json")).unwrap();
        let mut shaper = Shaper::default();
        for (n, case) in golden.iter().enumerate() {
            let numbers_of = |v: &Value| v.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
            let (scale, coat) = (case["scale"].as_f64().unwrap(), case["coat"].as_str().unwrap());
            let pose = Pose::from_values(numbers_of(&case["pose"]).as_slice().try_into().unwrap());
            let view = case.get("view").map(|v| numbers_of(v).as_slice().try_into().unwrap());
            let ops = shaper.draw(&pose, scale, if coat == "black" { &coat::BLACK } else { &coat::ORANGE }, view);
            matches_original(&ops, &case["ops"], scale, &format!("{n} {} {coat} {scale}", case["name"]));
        }
    }
}
