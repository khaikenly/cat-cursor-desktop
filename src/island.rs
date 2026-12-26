//! The little island where the cat plays and naps on its own.
//!
//! Its floor is a circle that looks flat because the page shows the floor
//! tilted: x goes right and z towards the viewer, both in page pixels.

use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

use serde::{Deserialize, Serialize};

use crate::{
    cat::{EAT_YAW, REACH},
    daylight::Light,
    math::smooth,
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

/// Along the scratching board, away from the cat: towards the viewer and to
/// the left, the way a standing cat looks
const AHEAD: P = (-FRAC_1_SQRT_2, FRAC_1_SQRT_2);
/// How wide the board is, for a length of 1
const BOARD_WIDTH: f64 = 0.66;
/// How high the bowl is, for a radius of 1
const BOWL_HEIGHT: f64 = 0.4;
/// How far the feet of a standing cat are from its middle, along its body
const FEET: f64 = 20.0;
/// and how wide they stand
const FOOT: f64 = 5.0;
/// A full bowl
pub const FULL: u32 = 8;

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
    /// How much is in the bowl, up to `FULL`
    pub food: u32,
    pub light: Light,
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
        Self { x, z: y / SE, r, cat, food: FULL, light: Light::DAY }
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

    /// The middle of the scratching board, where the paws can reach it
    pub fn board(&self) -> P {
        self.for_paws((self.x - 0.42 * self.r, self.z + 0.45 * self.r))
    }

    /// Half its length
    fn board_size(&self) -> f64 {
        (30.0 * self.cat + 11.0).min(self.r * 0.21)
    }

    /// Where the paws come from, so that the cat looks along the board
    pub fn before_board(&self) -> P {
        let (x, z) = self.board();
        let back = (34.0 * self.cat).max(1.2 * self.board_size());
        self.for_paws((x - back * AHEAD.0, z - back * AHEAD.1))
    }

    pub fn is_on_board(&self, (x, z): P) -> bool {
        let board = self.board();
        let (dx, dz) = ((x - board.0) / self.board_size(), (z - board.1) / self.board_size());
        let (along, across) = (dx * AHEAD.0 + dz * AHEAD.1, dx * AHEAD.1 - dz * AHEAD.0);
        along.abs() <= 1.0 && across.abs() <= BOARD_WIDTH
    }

    /// The middle of the food bowl, in front of the tree
    pub fn bowl(&self) -> P {
        self.for_paws((self.x - 0.4 * self.r, self.z - 0.25 * self.r))
    }

    /// Its radius, and how high the food in it is
    pub fn bowl_size(&self) -> (f64, f64) {
        let r = (17.0 * self.cat + 8.0).min(self.r * 0.14);
        (r, r * BOWL_HEIGHT)
    }

    /// Where the mouse goes for the cat to eat: its feet stand clear of the
    /// bowl and only its head is over it
    pub fn at_bowl(&self) -> P {
        self.short_of_bowl(self.bowl_size().0 + (FEET + FOOT + 11.0 - REACH) * self.cat)
    }

    /// Where the paws come from, so that the cat looks at the bowl and its
    /// face can be seen. The body trails behind the paws, so it needs this far
    /// to turn.
    pub fn before_bowl(&self) -> P {
        self.short_of_bowl(self.bowl_size().0 + 44.0 * self.cat)
    }

    fn short_of_bowl(&self, back: f64) -> P {
        let ((x, z), (s, c)) = (self.bowl(), EAT_YAW.sin_cos());
        self.for_paws((x - back * s, z - back * c))
    }

    /// How far a standing cat's feet are from the bowl, in cat units; below 0
    /// when they're in it. It looks from its middle to `mouse`.
    pub fn off_bowl(&self, body: P, mouse: P) -> f64 {
        let (dx, dz) = (mouse.0 - body.0, mouse.1 - body.1);
        let long = dx.hypot(dz).max(1e-6);
        let (dx, dz) = (dx / long, dz / long);
        let (bowl, feet) = (self.bowl(), FEET * self.cat);
        let (x, z) = (bowl.0 - body.0, bowl.1 - body.1);
        let along = (x * dx + z * dz).clamp(-feet, feet);
        ((x - along * dx).hypot(z - along * dz) - self.bowl_size().0) / self.cat - FOOT
    }

    /// The same for a cat that has walked there and looks at the viewer
    pub fn rests_off_bowl(&self, mouse: P) -> f64 {
        let reach = REACH * self.cat;
        let off = |yaw: f64| self.off_bowl((mouse.0 - reach * yaw.sin(), mouse.1 - reach * yaw.cos()), mouse);
        [-1.35, -0.93, -0.5].map(off).into_iter().fold(f64::MAX, f64::min)
    }

    /// In a unit of its own; also returns how many page pixels that is
    pub fn draw(&self) -> (Ops, f64) {
        let unit = self.r / DRAWN;
        let on_floor = |(x, z): P| ((x - self.x) / unit, (z - self.z) / unit * SE);
        let cushion = (on_floor(self.cushion()), self.cushion_radius() / unit);
        let board = (on_floor(self.board()), self.board_size() / unit);
        let bowl = (on_floor(self.bowl()), self.bowl_size().0 / unit);
        (draw(cushion, board, bowl, self.food, self.light), unit)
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
const CARD: u32 = 0xE3C08D;
const CARD_DARK: u32 = 0xB98D58;
const CARD_INSIDE: u32 = 0xCDA26B;
/// Where it's scratched open, and the bits that fly off
pub const CARD_LIGHT: u32 = 0xF3DFBC;
const BOWL: u32 = 0x6FA9C9;
const BOWL_LIGHT: u32 = 0x9CCBE2;
const BOWL_INSIDE: u32 = 0x4C82A3;
pub const KIBBLE: u32 = 0xA8683A;
const KIBBLE_LIGHT: u32 = 0xC98A55;
const KIBBLE_DARK: u32 = 0x7F4B28;
const METAL: u32 = 0x5B5A66;
const GLASS: u32 = 0xE9E4D2;
const GLOW: u32 = 0xFFCE6B;
const RINGS: u32 = 16;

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

/// The middle of the lantern, which hangs from the tree
const LANTERN: P = (TREE.0 + 32.0, TREE.1 - 37.0);
/// How far its light reaches on the floor
const LIT: f64 = 96.0;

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

/// The lantern without its light
fn lantern() -> Line {
    let (x, y) = LANTERN;
    let mut line = Line::default();
    line.pill([x - 6.5, y - 9.0, x + 6.5, y + 9.0], 4.5);
    line
}

fn draw_lantern(out: &mut Ops, light: Light) {
    let (x, y) = LANTERN;
    let lamp = light.lamp();
    let bar = |out: &mut Ops, top: f64, bottom: f64, wide: f64| {
        let mut line = Line::default();
        line.pill([x - wide, y + top, x + wide, y + bottom], 1.3);
        out.fill(line, light.on(METAL, 0.3), 1.0);
    };
    bar(out, -24.0, -10.0, 1.3);
    bar(out, -12.0, -8.0, 3.2);
    out.fill(lantern(), light.on(GLASS, 0.0), 1.0);
    out.fill(lantern(), GLOW, lamp);
    out.fill(ellipse((x, y + 1.0), 3.6, 5.2), 0xFFF6D8, 0.35 + 0.65 * lamp);
    bar(out, -10.0, -6.6, 7.0);
    bar(out, 6.6, 10.0, 7.0);
    // Many faint rings make a soft edge
    for i in 1..=RINGS {
        let r = 9.0 + 25.0 * f64::from(i) / f64::from(RINGS);
        out.fill(ellipse(LANTERN, r, r), GLOW, 0.045 * lamp);
    }
}

/// The colors at this time of day; what's near the lantern stays bright
fn shine(ops: &mut Ops, light: Light) {
    let below = (LANTERN.0, LANTERN.1 + 46.0);
    for op in &mut ops.list {
        let b = op.path.bounds();
        let (wide, high) = (f64::from(b.width()), f64::from(b.height()));
        let (x, y) = (f64::from(b.left()) + wide / 2.0, f64::from(b.top()) + high / 2.0);
        let away = (x - below.0).hypot((y - below.1) / SE);
        // The ground is too big to be lit as a whole
        let near = if wide > 1.5 * LIT { 0.0 } else { 0.85 * (1.0 - smooth(away, 20.0, LIT)) };
        op.color = light.on(op.color, near);
    }
}

/// A flat board of corrugated card in a frame. `size` is half its length.
fn draw_board(out: &mut Ops, middle: P, size: f64) {
    let thick = size * 0.13;
    // From -1 to 1, along the board and across it
    let at = |along: f64, across: f64, up: f64| {
        let across = across * BOARD_WIDTH;
        let (dx, dz) = (along * AHEAD.0 + across * AHEAD.1, along * AHEAD.1 - across * AHEAD.0);
        (middle.0 + dx * size, middle.1 + dz * size * SE - up)
    };
    let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
    let plate = |k: f64, up: f64| {
        let mut line = Line::default();
        line.polygon(corners.map(|(a, b)| at(a * k, b * k, up)));
        line
    };
    out.fill(plate(1.1, -3.0), 0, 0.14);
    for i in 0..4 {
        let ((a, b), (c, d)) = (corners[i], corners[(i + 1) % 4]);
        let mut side = Line::default();
        side.polygon([at(a, b, 0.0), at(c, d, 0.0), at(c, d, thick), at(a, b, thick)]);
        out.fill(side, CARD_DARK, 1.0);
    }
    out.fill(plate(1.0, thick), CARD, 1.0);
    let mut inside = Line::default();
    inside.polygon(corners.map(|(a, b)| at(a * 0.87, b * 0.8, thick)));
    out.fill(inside, CARD_INSIDE, 1.0);
    for i in 0..9 {
        let along = -0.76 + 0.19 * f64::from(i);
        out.stroke(between(at(along, -0.78, thick), at(along, 0.78, thick)), CARD_DARK, 0.75, size * 0.045);
    }
    for (across, from, to) in [(-0.42, -0.3, 0.42), (-0.2, -0.46, 0.3), (0.16, -0.36, 0.5), (0.4, -0.5, 0.2)] {
        out.stroke(between(at(from, across, thick), at(to, across, thick)), CARD_LIGHT, 0.9, size * 0.06);
    }
}

/// A low bowl. `food` goes up to `FULL`.
fn draw_bowl(out: &mut Ops, (x, y): P, r: f64, food: u32) {
    let high = r * BOWL_HEIGHT;
    let ring = |k: f64, up: f64| ellipse((x, y - up), r * k, r * k * SE);
    out.fill(ellipse((x + r * 0.08, y + r * 0.06), r * 1.12, r * 1.16 * SE), 0, 0.15);
    // It's narrower at the top
    let mut side = Line::default();
    side.move_to(x - r, y);
    side.quad_to((x - r, y + r * SE * 1.33), (x, y + r * SE));
    side.quad_to((x + r, y + r * SE * 1.33), (x + r, y));
    side.line_to(x + r * 0.9, y - high);
    side.line_to(x - r * 0.9, y - high);
    side.close();
    out.fill(ring(1.0, 0.0), BOWL, 1.0);
    out.fill(side, BOWL, 1.0);
    out.fill(ring(0.9, high), BOWL_LIGHT, 1.0);
    out.fill(ring(0.76, high), BOWL_INSIDE, 1.0);
    if food == 0 {
        // The bottom, with a few crumbs
        out.fill(ring(0.5, high * 0.72), BOWL, 0.55);
        for (dx, dy) in [(-0.22, 0.04), (0.16, -0.05), (0.3, 0.08)] {
            out.fill(ellipse((x + r * dx, y - high * 0.8 + r * dy), r * 0.04, r * 0.03), KIBBLE_LIGHT, 1.0);
        }
        return;
    }
    let full = f64::from(food.min(FULL)) / f64::from(FULL);
    // A heap that gets lower and narrower; the back of it first
    let mut heap: Vec<(P, f64)> = (0..46)
        .map(|i| {
            let away = ((f64::from(i) + 0.5) / 46.0).sqrt();
            let (s, c) = (f64::from(i) * 2.399_963).sin_cos();
            let up = high * (0.86 + 0.85 * full * (1.0 - away * away));
            ((away * c, away * s), up)
        })
        .collect();
    heap.sort_by(|a, b| a.0.1.total_cmp(&b.0.1));
    let wide = r * (0.42 + 0.26 * full);
    out.fill(ellipse((x, y - high * 0.88), wide * 1.06, wide * 1.06 * SE), KIBBLE_DARK, 1.0);
    for (i, ((dx, dz), up)) in heap.into_iter().enumerate() {
        let at = (x + dx * wide, y + dz * wide * SE - up);
        let size = r * 0.095;
        out.fill(ellipse((at.0, at.1 + size * 0.35), size * 1.12, size * 0.9), KIBBLE_DARK, 1.0);
        out.fill(ellipse(at, size, size * 0.78), if i % 3 == 0 { KIBBLE_LIGHT } else { KIBBLE }, 1.0);
    }
}

fn draw(
    (cushion, cushion_radius): (P, f64),
    (board, board_size): (P, f64),
    (bowl, bowl_radius): (P, f64),
    food: u32,
    light: Light,
) -> Ops {
    let mut out = Ops::default();

    // The same light rim as the cat and the yarn have
    const RIM: f64 = 9.0;
    for line in [curve(&UNDERSIDE), curve(&fringe()), curve(&floor()), trunk(), crown(0.0, (0.0, 0.0)), lantern()] {
        out.stroke(line, STICKER, 1.0, RIM);
    }
    let rim = out.list.len();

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
    let on_grass = out.clip.clone();
    for (at, rx) in [((-64.0, 22.0), 74.0), ((96.0, 38.0), 56.0), ((20.0, -48.0), 60.0)] {
        out.fill(ellipse(at, rx, rx * SE), GRASS_LIGHT, 0.6);
    }
    out.clip = None;
    let hidden = |p: P| {
        let away = |from: P| (p.0 - from.0).hypot((p.1 - from.1) / SE);
        away(cushion) < cushion_radius + 12.0 || away(board) < board_size + 14.0 || away(bowl) < bowl_radius + 14.0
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

    let ground = out.list.len();
    draw_board(&mut out, board, board_size);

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

    draw_bowl(&mut out, bowl, bowl_radius, food);
    shine(&mut out, light);
    if light.lamp() > 0.0 {
        // On the grass, below everything that stands on it
        let mut pool = Ops { clip: on_grass, ..Default::default() };
        for i in 1..=RINGS {
            let r = LIT * f64::from(i) / f64::from(RINGS);
            pool.fill(ellipse((LANTERN.0, LANTERN.1 + 46.0), r, r * SE), GLOW, 0.05 * light.lamp());
        }
        out.list.splice(ground..ground, pool.list);
    }
    for op in &mut out.list[..rim] {
        // Dims less than the rest, as the rims of the cat and the yarn stay
        // white
        op.color = Light { dusk: 0.5 * light.dusk, dark: 0.5 * light.dark }.on(STICKER, 0.0);
    }
    draw_lantern(&mut out, light);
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
                    let mut island = Island::new(page, [0.6, 1.0, 2.0][i % 3], size, 1.16 * size, corner);
                    // The lantern's light needs room too
                    island.light = Light::NIGHT;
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
            // So is the scratching board, and the cat doesn't lie on it
            let (board, cushion) = (island.board(), island.cushion());
            assert!(away(board) + 1.2 * island.board_size() < island.r, "{size}");
            let between = (board.0 - cushion.0).hypot(board.1 - cushion.1);
            assert!(between > island.cushion_radius() + 1.2 * island.board_size(), "{size}");
            assert!(island.is_on_board(board) && !island.is_on_board(island.before_board()), "{size}");
            // And the bowl, which touches neither
            let (bowl, (bowl_radius, _)) = (island.bowl(), island.bowl_size());
            let from = |p: P| (bowl.0 - p.0).hypot(bowl.1 - p.1);
            assert!(away(bowl) + 1.2 * bowl_radius < island.r, "{size}");
            assert!(from(board) > bowl_radius + 1.2 * island.board_size(), "{size}");
            assert!(from(cushion) > bowl_radius + island.cushion_radius(), "{size}");
            assert!(from(island.before_bowl()) > bowl_radius, "{size}");
            assert!(!island.is_on_board(cushion) && !island.is_on_board((island.x, island.z)), "{size}");
        }
    }
}
