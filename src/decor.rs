//! What the island wears on holidays: another crown on its tree, a lantern to
//! match, and things at the tree's foot, where the cat doesn't go. Everything
//! is in the unit of the island's drawing.

use std::f64::consts::{PI, TAU};

use crate::{
    daylight::Light,
    holiday::Holiday,
    island::{LANTERN, TREE, between, crown, curve, ellipse},
    math::mix,
    ops::{Line, Ops},
};

type P = (f64, f64);

const RED: u32 = 0xE2483D;
const RED_DARK: u32 = 0xB5302B;
const GOLD: u32 = 0xF6C445;
const BLUE: u32 = 0x4FA3E3;
const MINT: u32 = 0x6FD3A0;
const PINK: u32 = 0xF58FB8;
const SNOW: u32 = 0xF7FAFD;
const PUMPKIN: u32 = 0xF08A2C;
const PUMPKIN_DARK: u32 = 0xD26D1C;
const CARVED: u32 = 0x5A2A12;
const STEM: u32 = 0x5F8B45;
const LIT: u32 = 0xFFD76A;

/// The bulbs and baubles that also shine at night: where, how big and what
/// color
const BAUBLES: [(P, f64, u32); 8] = [
    ((-27.0, -40.0), 4.6, RED),
    ((2.0, -41.0), 4.6, GOLD),
    ((22.0, -52.0), 4.2, BLUE),
    ((-13.0, -61.0), 4.2, GOLD),
    ((13.0, -71.0), 4.2, RED),
    ((-15.0, -80.0), 3.8, BLUE),
    ((8.0, -93.0), 3.6, GOLD),
    ((-5.0, -104.0), 3.2, RED),
];
/// Three strings of lights around the crown: both ends and how low they hang
const STRINGS: [(P, P, f64); 3] = [
    ((-46.0, -66.0), (43.0, -64.0), 17.0),
    ((-47.0, -86.0), (45.0, -90.0), 17.0),
    ((-26.0, -110.0), (26.0, -112.0), 12.0),
];
const BULBS: [u32; 5] = [RED, GOLD, BLUE, MINT, PINK];
/// The pumpkins at the tree's foot: the middle of the bottom and half the width
const PUMPKINS: [(P, f64); 2] = [((-152.0, -22.0), 15.0), ((-126.0, -27.0), 9.5)];
const BLOSSOMS: [(P, f64, u32); 8] = [
    ((-34.0, -72.0), 6.4, 0xFFF4F7),
    ((-12.0, -62.0), 5.4, 0xFFE1EA),
    ((12.0, -70.0), 6.4, 0xFFF4F7),
    ((35.0, -80.0), 5.6, 0xFFE1EA),
    ((-29.0, -94.0), 5.4, 0xFFE1EA),
    ((-7.0, -88.0), 6.0, 0xFFF4F7),
    ((17.0, -101.0), 6.2, 0xFFF4F7),
    ((-8.0, -113.0), 5.6, 0xFFE1EA),
];
const ENVELOPES: [P; 2] = [(-25.0, -53.0), (2.0, -44.0)];
const STAR: P = (0.0, -119.0);
/// Where the balloons are tied and where they float
const TIED: P = (-183.0, -6.0);
const BALLOONS: [(P, u32); 3] = [((-196.0, -66.0), BLUE), ((-172.0, -72.0), RED), ((-184.0, -92.0), GOLD)];

fn on_tree((x, y): P) -> P {
    (TREE.0 + x, TREE.1 + y)
}

/// Three layers of branches, for a fir
fn fir() -> Line {
    let mut line = Line::default();
    for (top, bottom, half) in [(-82.0, -31.0, 47.0), (-103.0, -57.0, 38.0), (-121.0, -82.0, 27.0)] {
        let at = |x: f64, k: f64| on_tree((x * half, mix(top, bottom, k)));
        let (start, right, left) = (at(0.0, 0.0), at(1.0, 1.0), at(-1.0, 1.0));
        line.move_to(start.0, start.1);
        line.quad_to(at(0.32, 0.62), right);
        line.quad_to(at(0.5, 1.2), at(0.0, 1.12));
        line.quad_to(at(-0.5, 1.2), left);
        line.quad_to(at(-0.32, 0.62), start);
        line.close();
    }
    line
}

/// The outline of the tree's crown
pub fn leaves(holiday: Option<Holiday>) -> Line {
    if holiday == Some(Holiday::Christmas) { fir() } else { crown(0.0, (0.0, 0.0)) }
}

/// The outline of the lantern
pub fn lantern(holiday: Option<Holiday>) -> Option<Line> {
    (holiday == Some(Holiday::Tet)).then(|| ellipse(LANTERN, 11.0, 9.6))
}

/// What sticks out from the island and needs a rim too
pub fn outlines(holiday: Option<Holiday>) -> Vec<Line> {
    match holiday {
        Some(Holiday::Christmas) => vec![star(on_tree(STAR), 9.0)],
        Some(Holiday::NewYear) => BALLOONS.iter().map(|(at, _)| ellipse(*at, 10.0, 12.0)).collect(),
        _ => Vec::new(),
    }
}

fn star((x, y): P, r: f64) -> Line {
    let mut line = Line::default();
    line.polygon((0..10).map(|i| {
        let (s, c) = (f64::from(i) * PI / 5.0).sin_cos();
        let r = if i % 2 == 0 { r } else { 0.46 * r };
        (x + r * s, y - r * c)
    }));
    line
}

/// Five petals around a yellow middle
fn blossom(out: &mut Ops, (x, y): P, r: f64, color: u32, alpha: f64) {
    for i in 0..5 {
        let (s, c) = (f64::from(i) / 5.0 * TAU).sin_cos();
        out.fill(ellipse((x + 0.62 * r * s, y - 0.62 * r * c), 0.46 * r, 0.46 * r), color, alpha);
    }
    out.fill(ellipse((x, y), 0.28 * r, 0.28 * r), GOLD, alpha);
}

/// On the grass, below everything; clipped to it
pub fn draw_ground(out: &mut Ops, holiday: Option<Holiday>) {
    match holiday {
        Some(Holiday::Christmas) => {
            for (at, rx) in [
                ((-168.0, 10.0), 42.0),
                ((-52.0, 48.0), 58.0),
                ((66.0, 56.0), 62.0),
                ((170.0, 12.0), 38.0),
                ((6.0, -62.0), 46.0),
                ((-34.0, -2.0), 26.0),
            ] {
                out.fill(ellipse(at, rx, rx * 0.33), SNOW, 0.92);
            }
        }
        Some(Holiday::Tet) => {
            for i in 0..15 {
                let n = f64::from(i);
                // Spread evenly without looking regular
                let (s, c) = (n * 2.4).sin_cos();
                let far = 20.0 + 7.0 * n.sqrt() * 2.2;
                let at = (TREE.0 + 8.0 + far * c, TREE.1 + 12.0 + 0.4 * far * s);
                out.fill(ellipse(at, 2.6, 1.6), 0xF9B9CC, 1.0);
            }
        }
        Some(Holiday::Halloween) => {
            for i in 0..12 {
                let n = f64::from(i);
                let (s, c) = (n * 2.4 + 0.7).sin_cos();
                let far = 22.0 + 15.0 * n.sqrt();
                let at = (TREE.0 + 8.0 + far * c, TREE.1 + 12.0 + 0.4 * far * s);
                out.fill(ellipse(at, 3.2, 1.8), [0xDB7A2B, 0xC2552A, 0xF0A24A][i as usize % 3], 1.0);
            }
        }
        _ => {}
    }
}

/// The crown of the tree and what hangs in it
pub fn draw_crown(out: &mut Ops, holiday: Option<Holiday>) {
    if holiday == Some(Holiday::Christmas) {
        return draw_fir(out);
    }
    let [dark, normal, light] = match holiday {
        Some(Holiday::Tet) => [0xE07C9C, 0xF3A0B9, 0xFBC8D6],
        Some(Holiday::Halloween) => [0xB9581F, 0xDD7E2D, 0xF2A94F],
        _ => [0x4C8741, 0x5E9F4E, 0x7DBC62],
    };
    out.fill(crown(0.0, (0.0, 0.0)), dark, 1.0);
    out.clip = out.list.last().map(|op| op.path.clone());
    out.fill(crown(-1.0, (-3.0, -6.0)), normal, 1.0);
    for (at, r) in [((-26.0, -84.0), 12.0), ((-4.0, -110.0), 15.0), ((20.0, -88.0), 9.0)] {
        out.fill(ellipse(on_tree(at), r, r * 0.8), light, 1.0);
    }
    out.clip = None;
    match holiday {
        Some(Holiday::Tet) => {
            BLOSSOMS.into_iter().for_each(|(at, r, color)| blossom(out, on_tree(at), r, color, 1.0));
            ENVELOPES.into_iter().for_each(|at| draw_envelope(out, on_tree(at)));
        }
        Some(Holiday::NewYear) => {
            for string in STRINGS {
                let mut line = Line::default();
                let (from, to) = (on_tree(string.0), on_tree(string.1));
                line.move_to(from.0, from.1);
                line.quad_to(((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0 + 2.0 * string.2), to);
                out.stroke(line, 0x35543A, 1.0, 1.4);
            }
            for (at, color) in bulbs() {
                out.fill(ellipse(at, 3.3, 3.7), color, 1.0);
            }
        }
        _ => {}
    }
}

fn bulbs() -> impl Iterator<Item = (P, u32)> {
    STRINGS.into_iter().enumerate().flat_map(|(row, (from, to, low))| {
        [0.1, 0.3, 0.5, 0.7, 0.9].into_iter().enumerate().map(move |(i, k)| {
            // On the same curve as the string
            let y = mix(from.1, to.1, k) + 4.0 * low * k * (1.0 - k);
            (on_tree((mix(from.0, to.0, k), y + 1.5)), BULBS[(i + 2 * row) % BULBS.len()])
        })
    })
}

fn draw_envelope(out: &mut Ops, (x, y): P) {
    out.stroke(between((x, y - 9.0), (x, y)), GOLD, 1.0, 0.9);
    let mut line = Line::default();
    line.pill([x - 4.6, y, x + 4.6, y + 13.0], 1.0);
    out.fill(line, RED, 1.0);
    let mut flap = Line::default();
    flap.polygon([(x - 4.6, y + 0.4), (x + 4.6, y + 0.4), (x, y + 4.6)]);
    out.fill(flap, RED_DARK, 1.0);
    out.fill(ellipse((x, y + 7.6), 2.1, 2.1), GOLD, 1.0);
}

fn draw_fir(out: &mut Ops) {
    out.fill(fir(), 0x2F6E4A, 1.0);
    out.clip = out.list.last().map(|op| op.path.clone());
    for (at, rx, ry) in [((-14.0, -42.0), 30.0, 9.0), ((-11.0, -68.0), 23.0, 8.0), ((-8.0, -93.0), 15.0, 8.0)] {
        out.fill(ellipse(on_tree(at), rx, ry), 0x3F8759, 1.0);
    }
    // Snow on the tips of the branches
    for (x, y, r) in [(47.0, -31.0, 13.0), (38.0, -57.0, 11.0), (27.0, -82.0, 9.0)] {
        for side in [-1.0, 1.0] {
            out.fill(ellipse(on_tree((side * x, y - 4.0)), r, 5.5), SNOW, 1.0);
        }
    }
    for (from, to) in
        [((-30.0, -52.0), (34.0, -44.0)), ((-24.0, -74.0), (26.0, -66.0)), ((-15.0, -95.0), (17.0, -87.0))]
    {
        let (from, to) = (on_tree(from), on_tree(to));
        let mut line = Line::default();
        line.move_to(from.0, from.1);
        line.quad_to(((from.0 + to.0) / 2.0 - 2.0, (from.1 + to.1) / 2.0 + 13.0), to);
        out.stroke(line, GOLD, 1.0, 2.0);
    }
    out.clip = None;
    for (at, r, color) in BAUBLES {
        let (x, y) = on_tree(at);
        out.fill(ellipse((x, y), r, r), color, 1.0);
        out.fill(ellipse((x - 0.3 * r, y - 0.35 * r), 0.3 * r, 0.25 * r), 0xFFFFFF, 0.75);
    }
    out.fill(star(on_tree(STAR), 9.0), GOLD, 1.0);
}

/// What stands at the tree's foot
pub fn draw_foot(out: &mut Ops, holiday: Option<Holiday>) {
    match holiday {
        Some(Holiday::Christmas) => {
            draw_gift(out, (-150.0, -21.0), (24.0, 17.0), RED, GOLD);
            draw_gift(out, (-128.0, -15.0), (17.0, 13.0), BLUE, SNOW);
        }
        Some(Holiday::NewYear) => {
            for ((x, y), color) in BALLOONS {
                let mut line = Line::default();
                line.move_to(x, y + 13.0);
                line.quad_to((mix(x, TIED.0, 0.2), mix(y, TIED.1, 0.6)), TIED);
                out.stroke(line, 0xF6F6F3, 0.95, 1.1);
                let mut knot = Line::default();
                knot.polygon([(x, y + 10.5), (x - 2.4, y + 14.6), (x + 2.4, y + 14.6)]);
                out.fill(knot, color, 1.0);
                out.fill(ellipse((x, y), 10.0, 12.0), color, 1.0);
                out.fill(ellipse((x - 3.6, y - 4.6), 2.4, 3.4), 0xFFFFFF, 0.6);
            }
        }
        Some(Holiday::Halloween) => PUMPKINS.into_iter().for_each(|(at, r)| draw_pumpkin(out, at, r)),
        Some(Holiday::Tet) => draw_kumquat(out, (-151.0, -21.0)),
        None => {}
    }
}

fn draw_gift(out: &mut Ops, (x, y): P, (wide, high): P, color: u32, ribbon: u32) {
    let half = wide / 2.0;
    out.fill(ellipse((x + 3.0, y), half + 5.0, 5.0), 0, 0.14);
    let block = |out: &mut Ops, [l, t, r, b]: [f64; 4], color: u32| {
        let mut line = Line::default();
        line.pill([x + l, y + t, x + r, y + b], 1.2);
        out.fill(line, color, 1.0);
    };
    block(out, [-half, -high, half, 0.0], color);
    block(out, [half * 0.45, -high, half, 0.0], if color == RED { RED_DARK } else { 0x3B83BC });
    block(out, [-2.0, -high, 2.0, 0.0], ribbon);
    block(out, [-half - 1.6, -high - 4.0, half + 1.6, -high + 1.0], color);
    block(out, [-2.0, -high - 4.0, 2.0, -high + 1.0], ribbon);
    for side in [-1.0, 1.0] {
        out.stroke(ellipse((x + side * 3.4, y - high - 6.4), 3.2, 2.3), ribbon, 1.0, 1.7);
    }
}

fn draw_kumquat(out: &mut Ops, (x, y): P) {
    out.fill(ellipse((x + 3.0, y), 17.0, 5.6), 0, 0.14);
    out.stroke(between((x, y - 14.0), (x, y - 24.0)), 0x8A5F42, 1.0, 3.0);
    out.fill(curve(&[(x - 11.0, y - 15.0), (x + 11.0, y - 15.0), (x + 9.0, y + 1.6), (x - 9.0, y + 1.6)]), RED, 1.0);
    let mut rim = Line::default();
    rim.pill([x - 11.0, y - 17.0, x + 11.0, y - 12.6], 1.6);
    out.fill(rim, RED_DARK, 1.0);
    out.stroke(between((x - 7.6, y - 7.0), (x + 7.6, y - 7.0)), GOLD, 1.0, 1.6);
    for (dx, dy, r) in [(-7.0, -26.0, 9.5), (7.0, -26.0, 9.5), (0.0, -36.0, 10.0)] {
        out.fill(ellipse((x + dx, y + dy), r, r), 0x3E7F41, 1.0);
    }
    for (dx, dy, r) in [(-8.0, -28.0, 5.5), (0.0, -39.0, 6.0), (6.0, -29.0, 5.0)] {
        out.fill(ellipse((x + dx - 1.0, y + dy - 1.0), r, r * 0.8), 0x57A052, 1.0);
    }
    for (dx, dy) in
        [(-11.0, -22.0), (-3.0, -26.0), (5.0, -20.0), (12.0, -28.0), (-6.0, -35.0), (3.0, -33.0), (1.0, -43.0)]
    {
        out.fill(ellipse((x + dx, y + dy), 2.7, 2.7), 0xFFA02E, 1.0);
    }
}

fn draw_pumpkin(out: &mut Ops, (x, y): P, r: f64) {
    out.fill(ellipse((x + 0.2 * r, y), 1.25 * r, 0.36 * r), 0, 0.15);
    let middle = y - 0.66 * r;
    out.stroke(between((x, middle - 0.6 * r), (x + 0.16 * r, middle - 1.0 * r)), STEM, 1.0, 0.24 * r);
    for side in [-1.0, 1.0] {
        out.fill(ellipse((x + side * 0.56 * r, middle), 0.48 * r, 0.68 * r), PUMPKIN_DARK, 1.0);
    }
    out.fill(ellipse((x, middle), 0.62 * r, 0.76 * r), PUMPKIN, 1.0);
    for face in carved((x, middle), r) {
        out.fill(face, CARVED, 1.0);
    }
}

fn carved((x, y): P, r: f64) -> Vec<Line> {
    let shape = |points: &[P]| {
        let mut line = Line::default();
        line.polygon(points.iter().map(|(a, b)| (x + a * r, y + b * r)));
        line
    };
    vec![
        shape(&[(-0.5, -0.08), (-0.3, -0.36), (-0.12, -0.08)]),
        shape(&[(0.12, -0.08), (0.3, -0.36), (0.5, -0.08)]),
        shape(&[
            (-0.58, 0.14),
            (-0.3, 0.24),
            (-0.16, 0.14),
            (0.0, 0.26),
            (0.16, 0.14),
            (0.3, 0.24),
            (0.58, 0.14),
            (0.34, 0.46),
            (0.0, 0.54),
            (-0.34, 0.46),
        ]),
    ]
}

/// A round red lantern with a tassel in place of the usual one. Returns
/// whether it's there.
pub fn draw_lantern(out: &mut Ops, holiday: Option<Holiday>, light: Light) -> bool {
    if holiday != Some(Holiday::Tet) {
        return false;
    }
    let ((x, y), lamp) = (LANTERN, light.lamp());
    out.stroke(between((x, y - 24.0), (x, y - 9.0)), light.on(GOLD, 0.6), 1.0, 1.4);
    out.stroke(between((x, y + 9.0), (x, y + 19.0)), light.on(RED, 0.8), 1.0, 2.6);
    out.fill(ellipse((x, y + 12.0), 1.9, 1.9), light.on(GOLD, 0.8), 1.0);
    out.fill(ellipse((x, y), 11.0, 9.6), light.on(RED, 1.0), 1.0);
    out.fill(ellipse((x, y), 9.0, 7.6), 0xFF8A3C, 0.55 * lamp);
    for rx in [3.6, 7.6] {
        out.stroke(ellipse((x, y), rx, 9.2), light.on(RED_DARK, 1.0), 0.7, 0.9);
    }
    out.fill(ellipse((x, y), 5.0, 4.6), 0xFFE08A, 0.6 * lamp);
    for (top, bottom) in [(-11.0, -7.8), (7.8, 11.0)] {
        let mut line = Line::default();
        line.pill([x - 5.4, y + top, x + 5.4, y + bottom], 1.2);
        out.fill(line, light.on(GOLD, 1.0), 1.0);
    }
    true
}

/// What shines by itself at night, over the darkened drawing
pub fn draw_glow(out: &mut Ops, holiday: Option<Holiday>, light: Light) {
    let lamp = light.lamp();
    if lamp == 0.0 {
        return;
    }
    let bulb = |out: &mut Ops, at: P, r: f64, color: u32| {
        for (k, alpha) in [(2.7, 0.10), (2.0, 0.14), (1.45, 0.22)] {
            out.fill(ellipse(at, k * r, k * r), color, alpha * lamp);
        }
        out.fill(ellipse(at, r, r), color, lamp);
        out.fill(ellipse(at, 0.45 * r, 0.45 * r), 0xFFFFFF, 0.7 * lamp);
    };
    match holiday {
        Some(Holiday::Tet) => {
            // The lantern lights up the crown over it
            out.fill(crown(0.0, (0.0, 0.0)), 0xF07FA2, 0.42 * lamp);
            for (at, r, color) in BLOSSOMS {
                out.fill(ellipse(on_tree(at), 1.7 * r, 1.7 * r), 0xFFC2D4, 0.16 * lamp);
                blossom(out, on_tree(at), r, color, 0.8 * lamp);
            }
            ENVELOPES.into_iter().for_each(|at| draw_envelope(out, on_tree(at)));
        }
        Some(Holiday::NewYear) => bulbs().for_each(|(at, color)| bulb(out, at, 3.3, color)),
        Some(Holiday::Christmas) => {
            BAUBLES.into_iter().for_each(|(at, r, color)| bulb(out, on_tree(at), 0.85 * r, color));
            let at = on_tree(STAR);
            for r in [17.0, 14.0, 11.0] {
                out.fill(ellipse(at, r, r), LIT, 0.12 * lamp);
            }
            out.fill(star(at, 9.0), LIT, lamp);
        }
        Some(Holiday::Halloween) => {
            for ((x, y), r) in PUMPKINS {
                for k in [1.9, 1.6, 1.3] {
                    out.fill(ellipse((x, y - 0.6 * r), k * r, 0.8 * k * r), 0xFF9B2E, 0.10 * lamp);
                }
                for face in carved((x, y - 0.66 * r), r) {
                    out.fill(face, LIT, lamp);
                }
            }
        }
        _ => {}
    }
}
