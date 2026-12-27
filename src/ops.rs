//! Drawing commands: what to paint, in the cat's own units around its feet.

use std::{
    f64::consts::{FRAC_PI_2, TAU},
    rc::Rc,
};

use tiny_skia::{Path, PathBuilder, Transform};

pub struct Op {
    pub path: Rc<Path>,
    /// 0xRRGGBB
    pub color: u32,
    pub alpha: f64,
    /// Line width; filled when there's none
    pub stroke: Option<f64>,
    /// Flat on the floor: x and z instead of x and y on screen
    pub on_floor: bool,
    /// Paint only inside this
    pub clip: Option<Rc<Path>>,
    /// Take away what's painted so far instead
    pub erase: bool,
}

#[derive(Default)]
pub struct Ops {
    pub list: Vec<Op>,
    pub clip: Option<Rc<Path>>,
}

impl Ops {
    fn add(&mut self, line: Line, color: u32, alpha: f64, stroke: Option<f64>) {
        if let Some(path) = line.0.finish() {
            let clip = self.clip.clone();
            self.list.push(Op {
                path: path.into(),
                color,
                alpha: alpha.min(1.0),
                stroke,
                on_floor: false,
                clip,
                erase: false,
            });
        }
    }

    /// Takes away what's painted so far, except inside the inner lines
    pub fn erase(&mut self, line: Line) {
        self.fill(line, 0, 1.0);
        if let Some(op) = self.list.last_mut() {
            op.erase = true;
        }
    }

    pub fn fill(&mut self, line: Line, color: u32, alpha: f64) {
        self.add(line, color, alpha, None);
    }

    pub fn stroke(&mut self, line: Line, color: u32, alpha: f64, width: f64) {
        self.add(line, color, alpha, Some(width));
    }

    pub fn fill_floor(&mut self, line: Line, color: u32, alpha: f64) {
        let before = self.list.len();
        self.fill(line, color, alpha);
        for op in &mut self.list[before..] {
            op.on_floor = true;
        }
    }
}

/// A path under construction
#[derive(Default)]
pub struct Line(PathBuilder);

impl Line {
    pub fn move_to(&mut self, x: f64, y: f64) {
        self.0.move_to(x as f32, y as f32);
    }

    pub fn line_to(&mut self, x: f64, y: f64) {
        self.0.line_to(x as f32, y as f32);
    }

    pub fn quad_to(&mut self, a: (f64, f64), to: (f64, f64)) {
        self.0.quad_to(a.0 as f32, a.1 as f32, to.0 as f32, to.1 as f32);
    }

    pub fn cubic_to(&mut self, a: (f64, f64), b: (f64, f64), to: (f64, f64)) {
        self.0.cubic_to(a.0 as f32, a.1 as f32, b.0 as f32, b.1 as f32, to.0 as f32, to.1 as f32);
    }

    pub fn close(&mut self) {
        self.0.close();
    }

    /// An open line through the points
    pub fn points(&mut self, points: impl IntoIterator<Item = (f64, f64)>) {
        for (i, (x, y)) in points.into_iter().enumerate() {
            if i == 0 { self.move_to(x, y) } else { self.line_to(x, y) }
        }
    }

    pub fn polygon(&mut self, points: impl IntoIterator<Item = (f64, f64)>) {
        self.points(points);
        self.close();
    }

    /// A smooth closed curve through the middle of every edge
    pub fn curve(&mut self, points: &[(f64, f64)]) {
        let Some(&last) = points.last() else { return };
        let mid = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let start = mid(last, points[0]);
        self.move_to(start.0, start.1);
        for (i, &p) in points.iter().enumerate() {
            self.quad_to(p, mid(p, points[(i + 1) % points.len()]));
        }
        self.close();
    }

    /// A closed ellipse
    pub fn ellipse(&mut self, (x, y): (f64, f64), rx: f64, ry: f64) {
        let mut circle = Self::default();
        circle.arc((0.0, 0.0), 1.0, 0.0, TAU);
        let place = Transform::from_row(rx as f32, 0.0, 0.0, ry as f32, x as f32, y as f32);
        if let Some(path) = circle.0.finish().and_then(|p| p.transform(place)) {
            self.0.push_path(&path);
        }
    }

    /// A rectangle (left, top, right, bottom) with round corners
    pub fn pill(&mut self, [left, top, right, bottom]: [f64; 4], r: f64) {
        // Distance of the control points that makes a quarter circle
        let k = r * (1.0 - 0.552_285);
        self.move_to(left + r, top);
        self.line_to(right - r, top);
        self.cubic_to((right - k, top), (right, top + k), (right, top + r));
        self.line_to(right, bottom - r);
        self.cubic_to((right, bottom - k), (right - k, bottom), (right - r, bottom));
        self.line_to(left + r, bottom);
        self.cubic_to((left + k, bottom), (left, bottom - k), (left, bottom - r));
        self.line_to(left, top + r);
        self.cubic_to((left, top + k), (left + k, top), (left + r, top));
        self.close();
    }

    /// Part of a circle, as a line of its own
    pub fn arc(&mut self, (x, y): (f64, f64), r: f64, from: f64, to: f64) {
        let parts = ((to - from) / FRAC_PI_2 - 1e-9).ceil().max(1.0);
        let step = (to - from) / parts;
        let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
        self.move_to(x + r * from.cos(), y + r * from.sin());
        for i in 0..parts as usize {
            let (s, c) = (from + i as f64 * step).sin_cos();
            let (e, d) = (from + (i + 1) as f64 * step).sin_cos();
            let end = (x + r * d, y + r * e);
            self.cubic_to((x + r * c - k * s, y + r * s + k * c), (end.0 + k * e, end.1 - k * d), end);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use serde_json::Value;
    use tiny_skia::{PathSegment, Point};

    use super::*;
    use crate::rig::SE;

    /// Every number of a path, as the original's drawing commands give them
    fn numbers(op: &Op, scale: f64) -> Vec<f64> {
        let tall = if op.on_floor { SE } else { 1.0 };
        let mut out = Vec::new();
        for segment in op.path.segments() {
            let points: &[Point] = match &segment {
                PathSegment::MoveTo(a) | PathSegment::LineTo(a) => &[*a],
                PathSegment::QuadTo(a, b) => &[*a, *b],
                PathSegment::CubicTo(a, b, c) => &[*a, *b, *c],
                PathSegment::Close => &[],
            };
            out.extend(points.iter().flat_map(|p| [f64::from(p.x) * scale, f64::from(p.y) * scale * tall]));
        }
        out
    }

    /// Compares drawing commands with those the original JavaScript gave
    pub fn matches_original(ops: &[Op], expected: &Value, scale: f64, case: &str) {
        let expected = expected.as_array().unwrap();
        for (i, (op, expected)) in ops.iter().zip(expected).enumerate() {
            let field = |k: usize| expected[k].as_f64().unwrap();
            let at = format!("{case}, command {i} {}", expected[4]);
            assert_eq!(u64::from(op.color), expected[0].as_u64().unwrap(), "{at}: color");
            assert!((op.alpha - field(1)).abs() < 2e-3, "{at}: alpha {}", op.alpha);
            assert!((op.stroke.unwrap_or(0.0) * scale - field(2)).abs() < 5e-3, "{at}: width {:?}", op.stroke);
            assert_eq!(u8::from(op.clip.is_some()), field(3) as u8, "{at}: clip");
            let ours = numbers(op, scale);
            assert_eq!(ours.len(), field(5) as usize, "{at}: number of points");
            let step = ((ours.len() / 12) | 1).max(7);
            for (k, theirs) in expected[7].as_array().unwrap().iter().enumerate() {
                let theirs = theirs.as_f64().unwrap();
                assert!((ours[k * step] - theirs).abs() < 0.02, "{at} {k}: {} {theirs}", ours[k * step]);
            }
            let off = (ours.iter().sum::<f64>() - field(6)).abs();
            assert!(off < 0.05 + 1e-3 * ours.len() as f64, "{at}: sum off by {off}");
        }
        assert_eq!(ops.len(), expected.len(), "{case}: number of commands");
    }
}
