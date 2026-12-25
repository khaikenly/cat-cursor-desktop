//! Small vector helpers, named after what the original rig calls them for.

use std::ops::{Add, Mul, Sub};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v3(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, k: f64) -> V3 {
        v3(self.x * k, self.y * k, self.z * k)
    }
}

impl V3 {
    pub fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: V3) -> V3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn unit_or(self, fallback: V3) -> V3 {
        let l = self.len();
        if l > 1e-6 { v3(self.x / l, self.y / l, self.z / l) } else { fallback }
    }

    pub fn unit(self) -> V3 {
        self.unit_or(v3(0.0, 0.0, 1.0))
    }

    /// The part of `self` at right angles to the unit vector `axis`
    pub fn without(self, axis: V3) -> V3 {
        self - axis * self.dot(axis)
    }

    pub fn lerp(self, o: V3, t: f64) -> V3 {
        v3(mix(self.x, o.x, t), mix(self.y, o.y, t), mix(self.z, o.z, t))
    }

    pub fn rotate(self, axis: V3, angle: f64) -> V3 {
        let (s, c) = angle.sin_cos();
        self * c + axis.cross(self) * s + axis * (self.dot(axis) * (1.0 - c))
    }
}

/// One degree in radians
pub const DEG: f64 = std::f64::consts::PI / 180.0;

pub fn bezier(a: V3, b: V3, c: V3, t: f64) -> V3 {
    let k = 1.0 - t;
    a * (k * k) + b * (2.0 * k * t) + c * (t * t)
}

pub fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub fn smooth(x: f64, from: f64, to: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Wraps an angle to -π..π
pub fn wrap(a: f64) -> f64 {
    a.sin().atan2(a.cos())
}

pub fn fract(x: f64) -> f64 {
    x - x.floor()
}
