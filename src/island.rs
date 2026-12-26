//! The little island where the cat plays and naps on its own.
//!
//! Its floor is a circle that looks flat because the page shows the floor
//! tilted: x goes right and z towards the viewer, both in page pixels.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::{
    ops::{Line, Ops},
    rig::SE,
};

type P = (f64, f64);

/// Between the island and the edges of the page
const MARGIN: f64 = 24.0;
/// How far the rock goes down below the floor's edge, for a radius of 1
const DEPTH: f64 = 0.28;
/// From the floor's middle to the top of the tree, for a radius of 1
const TOP: f64 = 0.84;
/// The radius the drawing below is made for
const DRAWN: f64 = 210.0;

/// Where on the page the island is
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Island {
    /// The middle of its floor
    pub x: f64,
    pub z: f64,
    pub r: f64,
    /// Page pixels per cat unit, which the cushion is made for
    cat: f64,
}

impl Island {
    /// `size` and `cat_size` are what the user chose, `cat` is the cat's page
    /// pixels per unit
    pub fn new((width, height): P, size: f64, cat_size: f64, cat: f64, corner: Corner) -> Self {
        let r = (size * (100.0 + 122.0 * cat_size)).min(width * 0.3).min(height * 0.34);
        let (left, right) = (MARGIN + r, width - MARGIN - r);
        // Room for the tree, or for a large cat at the back
        let top = MARGIN + (TOP * r).max(SE * r + 80.0 * cat);
        // Stands on the taskbar
        let bottom = height - 1.0 - (SE + DEPTH) * r;
        let (x, y) = match corner {
            Corner::BottomRight => (right, bottom),
            Corner::BottomLeft => (left, bottom),
            Corner::TopRight => (right, top),
            Corner::TopLeft => (left, top),
        };
        Self { x, z: y / SE, r, cat }
    }

    /// How far from the middle the paws may go. The body is behind them, on
    /// any side when the cat turns, so there's room for it all round, and a
    /// little more for stepping back.
    fn paws(&self) -> f64 {
        (self.r - 50.0 * self.cat - 4.0).max(self.r * 0.3)
    }

    /// The nearest point where the cat may put its paws
    pub fn for_paws(&self, (x, z): P) -> P {
        let (dx, dz) = (x - self.x, z - self.z);
        let k = self.paws() / dx.hypot(dz).max(self.paws());
        (self.x + dx * k, self.z + dz * k)
    }

    /// Where yarn of this radius can roll without getting out of the paws'
    /// reach: the middle and radius of a circle
    pub fn for_yarn(&self, ball: f64) -> [f64; 3] {
        [self.x, self.z, (self.paws() + 28.0).min(self.r - ball - 6.0)]
    }

    fn cushion(&self) -> P {
        (self.x + 0.4 * self.r, self.z - 0.36 * self.r)
    }

    fn cushion_radius(&self) -> f64 {
        (62.0 * self.cat + 10.0).min(self.r * 0.45)
    }

    /// Where the paws go for the body to lie on the cushion
    pub fn bed(&self) -> P {
        let (x, z) = self.cushion();
        self.for_paws((x - 30.0 * self.cat, z + 26.0 * self.cat))
    }

    /// In a unit of its own; also returns how many page pixels that is
    pub fn draw(&self) -> (Ops, f64) {
        let unit = self.r / DRAWN;
        let (x, z) = self.cushion();
        let cushion = ((x - self.x) / unit, (z - self.z) / unit * SE);
        (draw(cushion, self.cushion_radius() / unit), unit)
    }
}

const STICKER: u32 = 0xF6F6F3;
const GRASS: u32 = 0x9FCF6E;
const GRASS_LIGHT: u32 = 0xB3DC84;
const GRASS_DARK: u32 = 0x74AB4B;
const ROCK: u32 = 0xA57B57;
const ROCK_DARK: u32 = 0x84603F;
const ROCK_LIGHT: u32 = 0xBF9670;
const TRUNK: u32 = 0x8A5F42;
const LEAVES: u32 = 0x5E9F4E;
const LEAVES_LIGHT: u32 = 0x7DBC62;
const LEAVES_DARK: u32 = 0x4C8741;
const CUSHION: u32 = 0xE98A76;
const CUSHION_LIGHT: u32 = 0xF4AE9C;
const CUSHION_DARK: u32 = 0xC96B5A;

/// Cut off flat at the bottom
const UNDERSIDE: [P; 11] = [
    (-196.0, -6.0),
    (-199.0, 30.0),
    (-186.0, 62.0),
    (-172.0, 84.0),
    (-164.0, 132.0),
    (0.0, 132.0),
    (164.0, 132.0),
    (174.0, 82.0),
    (188.0, 58.0),
    (200.0, 28.0),
    (198.0, -6.0),
];

/// The tree stands at the back, outside the cat's way
const TREE: P = (-112.0, -50.0);
const CROWN: [(P, f64); 4] =
    [((-23.0, -72.0), 27.0), ((22.0, -76.0), 25.0), ((0.0, -96.0), 29.0), ((2.0, -66.0), 26.0)];

const TUFTS: [P; 9] = [
    (-150.0, 6.0),
    (-92.0, 40.0),
    (-30.0, -58.0),
    (-12.0, 58.0),
    (62.0, 30.0),
    (138.0, 34.0),
    (170.0, -14.0),
    (-60.0, -12.0),
    (24.0, -30.0),
];
const FLOWERS: [(P, u32); 6] = [
    ((-168.0, -14.0), 0xFFFFFF),
    ((-122.0, 28.0), 0xF7C6D9),
    ((-46.0, 50.0), 0xFFFFFF),
    ((104.0, 46.0), 0xF7C6D9),
    ((156.0, 14.0), 0xFFFFFF),
    ((-8.0, -62.0), 0xF7C6D9),
];

fn ellipse(at: P, rx: f64, ry: f64) -> Line {
    let mut line = Line::default();
    line.ellipse(at, rx, ry);
    line
}

fn curve(points: &[P]) -> Line {
    let mut line = Line::default();
    line.curve(points);
    line
}

fn between(from: P, to: P) -> Line {
    let mut line = Line::default();
    line.points([from, to]);
    line
}

/// A point on the floor's edge, which isn't quite round
fn edge(a: f64) -> P {
    let r = DRAWN * (1.0 + 0.012 * (a * 5.0 + 0.8).sin() + 0.008 * (a * 9.0).cos());
    (r * a.cos(), r * a.sin() * SE)
}

fn floor() -> Vec<P> {
    (0..40).map(|i| edge(f64::from(i) / 40.0 * TAU)).collect()
}

/// Grass that hangs over the front edge in tufts
fn fringe() -> Vec<P> {
    // Its ends hide under the floor
    let mut out = vec![(-DRAWN * 0.9, -8.0)];
    out.extend((1..34).map(|i| {
        let a = PI - f64::from(i) / 34.0 * PI;
        let hangs = if i % 2 == 0 { 7.0 } else { 19.0 + 6.0 * (f64::from(i) * 1.7).sin() };
        let (x, y) = edge(a);
        (x, y + hangs * a.sin().sqrt())
    }));
    out.push((DRAWN * 0.9, -8.0));
    out
}

fn trunk() -> Line {
    let (x, y) = TREE;
    let mut line = Line::default();
    line.move_to(x - 11.0, y + 3.0);
    line.quad_to((x - 4.0, y - 14.0), (x - 5.0, y - 60.0));
    line.line_to(x + 6.0, y - 60.0);
    line.quad_to((x + 5.0, y - 14.0), (x + 12.0, y + 3.0));
    line.quad_to((x, y + 8.0), (x - 11.0, y + 3.0));
    line.close();
    line
}

fn crown(grow: f64, by: P) -> Line {
    let mut line = Line::default();
    for ((x, y), r) in CROWN {
        line.ellipse((TREE.0 + x + by.0, TREE.1 + y + by.1), r + grow, r + grow);
    }
    line
}

fn draw(cushion: P, cushion_radius: f64) -> Ops {
    let mut out = Ops::default();

    // The same light rim as the cat and the yarn have
    const RIM: f64 = 9.0;
    for line in [curve(&UNDERSIDE), curve(&fringe()), curve(&floor()), trunk(), crown(0.0, (0.0, 0.0))] {
        out.stroke(line, STICKER, 1.0, RIM);
    }

    // Rock
    out.fill(curve(&UNDERSIDE), ROCK, 1.0);
    out.clip = out.list.last().map(|op| op.path.clone());
    let mut shade = Line::default();
    shade.polygon([(92.0, 40.0), (68.0, 140.0), (230.0, 140.0), (230.0, -20.0)]);
    out.fill(shade, ROCK_DARK, 0.45);
    for (from, to) in [
        ((-172.0, 66.0), (-140.0, 88.0)),
        ((-108.0, 120.0), (-62.0, 121.0)),
        ((-24.0, 124.0), (22.0, 124.0)),
        ((82.0, 118.0), (118.0, 112.0)),
    ] {
        out.stroke(between(from, to), ROCK_DARK, 0.7, 3.6);
    }
    for (at, size) in [((-138.0, 110.0), 9.0), ((48.0, 118.0), 8.0), ((140.0, 98.0), 7.0), ((-40.0, 114.0), 5.0)] {
        out.fill(ellipse(at, size, size * 0.62), ROCK_LIGHT, 1.0);
    }
    // The grass throws a shadow on it
    out.fill(curve(&fringe().iter().map(|p| (p.0, p.1 + 8.0)).collect::<Vec<_>>()), 0, 0.16);
    out.clip = None;

    // Grass
    out.fill(curve(&fringe()), GRASS_DARK, 1.0);
    out.fill(curve(&floor()), GRASS, 1.0);
    out.clip = out.list.last().map(|op| op.path.clone());
    for (at, rx) in [((-64.0, 22.0), 74.0), ((96.0, 38.0), 56.0), ((20.0, -48.0), 60.0)] {
        out.fill(ellipse(at, rx, rx * SE), GRASS_LIGHT, 0.6);
    }
    out.clip = None;
    let hidden = |p: P| {
        let (dx, dy) = (p.0 - cushion.0, (p.1 - cushion.1) / SE);
        dx.hypot(dy) < cushion_radius + 12.0
    };
    for (x, y) in TUFTS.into_iter().filter(|p| !hidden(*p)) {
        for lean in [-4.5, 0.0, 4.5_f64] {
            out.stroke(between((x + lean * 0.5, y), (x + lean, y - 8.0 + lean.abs() * 0.5)), GRASS_DARK, 1.0, 2.2);
        }
    }
    for ((x, y), color) in FLOWERS.into_iter().filter(|(p, _)| !hidden(*p)) {
        for i in 0..5 {
            let (s, c) = (f64::from(i) / 5.0 * TAU).sin_cos();
            out.fill(ellipse((x + 3.6 * c, y + 2.6 * s), 2.7, 2.1), color, 1.0);
        }
        out.fill(ellipse((x, y), 2.0, 1.6), 0xF2C14B, 1.0);
    }

    // Cushion
    let (x, y) = cushion;
    let r = cushion_radius;
    let tall = r * SE;
    let thick = r * 0.13;
    out.fill(ellipse((x + r * 0.05, y + thick), r * 1.09, tall * 1.13), 0, 0.13);
    out.fill(ellipse((x, y + thick * 0.6), r, tall), CUSHION_DARK, 1.0);
    out.fill(ellipse((x, y - thick * 0.4), r, tall), CUSHION, 1.0);
    out.fill(ellipse((x, y - thick * 0.2), r * 0.77, tall * 0.74), CUSHION_LIGHT, 1.0);

    // Tree
    let (x, y) = TREE;
    out.fill(ellipse((x + 10.0, y + 4.0), 40.0, 40.0 * SE), 0, 0.13);
    out.fill(trunk(), TRUNK, 1.0);
    out.stroke(between((x + 1.0, y - 40.0), (x + 12.0, y - 58.0)), TRUNK, 1.0, 5.0);
    out.fill(crown(0.0, (0.0, 0.0)), LEAVES_DARK, 1.0);
    out.clip = out.list.last().map(|op| op.path.clone());
    out.fill(crown(-1.0, (-3.0, -6.0)), LEAVES, 1.0);
    for (at, r) in [((-26.0, -84.0), 12.0), ((-4.0, -110.0), 15.0), ((20.0, -88.0), 9.0)] {
        out.fill(ellipse((x + at.0, y + at.1), r, r * 0.8), LEAVES_LIGHT, 1.0);
    }
    out.clip = None;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{Place, bounds};

    const CORNERS: [Corner; 4] = [Corner::BottomRight, Corner::BottomLeft, Corner::TopRight, Corner::TopLeft];

    #[test]
    fn fits_on_the_page_in_every_corner_and_size() {
        for page in [(2048.0, 1104.0), (1366.0, 720.0), (800.0, 560.0)] {
            for size in crate::settings::SIZES {
                for (i, corner) in CORNERS.into_iter().enumerate() {
                    let island = Island::new(page, [0.6, 1.0, 2.0][i % 3], size, 1.16 * size, corner);
                    let (ops, unit) = island.draw();
                    let place = Place { x: island.x, y: island.z * SE, scale: unit };
                    let [l, t, r, b] = bounds(&ops.list, place).unwrap();
                    let fits = l >= 0.0 && r <= page.0 && b <= page.1 && t >= 0.0;
                    assert!(fits, "{page:?} {size} {corner:?}: {l} {t} {r} {b}");
                }
            }
        }
    }

    #[test]
    fn grows_with_the_cat_and_as_the_user_likes() {
        let wide =
            |size: f64, cat: f64| 2.0 * Island::new((2048.0, 1104.0), size, cat, 1.16 * cat, Corner::BottomRight).r;
        assert!((wide(1.0, 0.6) - 346.4).abs() < 1.0);
        assert!(wide(1.0, 1.0) > 400.0 && wide(1.0, 0.4) < 300.0);
        assert!(wide(0.6, 0.6) < 210.0 && wide(1.3, 0.6) > 440.0);
    }

    #[test]
    fn paws_body_and_yarn_stay_on_the_floor() {
        for size in crate::settings::SIZES {
            let cat = 1.16 * size;
            let island = Island::new((2048.0, 1104.0), 1.0, size, cat, Corner::TopLeft);
            let away = |p: P| (p.0 - island.x).hypot(p.1 - island.z);
            assert!(away(island.for_paws((island.x + 5000.0, island.z - 5000.0))) + 42.0 * cat < island.r, "{size}");
            assert_eq!(island.for_paws((island.x + 3.0, island.z)), (island.x + 3.0, island.z));
            let [x, z, r] = island.for_yarn(19.55);
            assert!(away((x, z)) + r + 19.55 < island.r, "{size}");
            // The cushion is far enough from the edge to lie on it
            assert!(away(island.cushion()) + 0.9 * island.cushion_radius() < island.r, "{size}");
        }
    }
}
