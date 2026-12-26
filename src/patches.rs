//! Patches of another colour in the fur, like a calico cat has. Each one is an
//! egg shape fixed to the head or the back; the skin inside it is coloured, so
//! the patches move with the cat.

use crate::{
    math::{V3, v3},
    rig::{Skeleton, project, spine_at},
    shape::{BODY, EAR_LEFT, EAR_RIGHT, HEAD, TAIL, body_radii},
};

/// Patches of one colour
pub struct Patches {
    pub color: u32,
    pub list: &'static [Patch],
}

pub struct Patch {
    pub on: On,
    /// Half its width, height and depth on the head, or half its length along
    /// the spine, height and width on the back
    pub size: [f64; 3],
    /// Gives each patch its own uneven edge
    pub seed: f64,
}

pub enum On {
    /// The middle in head coordinates: left, up, forward
    Head([f64; 3]),
    /// Along the spine from 0 (hips) to 1 (chest), and the angle from the
    /// middle of the back towards the left
    Back(f64, f64),
    /// The whole tail
    Tail,
}

/// A patch where the skeleton puts it
pub struct Placed {
    /// Bits of the body parts it can colour
    pub parts: u32,
    middle: V3,
    /// Turn a direction into the patch's own units, 1 being the edge
    axes: [V3; 3],
    size: f64,
    /// How far from the middle it can reach
    pub reach: f64,
    seed: f64,
}

impl Placed {
    /// The middle on the screen
    pub fn center(&self) -> (f64, f64) {
        project(self.middle)
    }

    /// Roughly how far a point on the skin is outside the patch
    pub fn distance(&self, p: V3) -> f64 {
        let d = p - self.middle;
        let [x, y, z] = self.axes.map(|axis| d.dot(axis));
        let uneven = 0.09 * ((4.1 * x + 2.3 * y + self.seed).sin() + (3.7 * z - 2.9 * y + self.seed * 2.0).sin());
        ((x * x + y * y + z * z).sqrt() * (1.0 + uneven) - 1.0) * self.size
    }
}

impl Patch {
    pub fn place(&self, s: &Skeleton) -> Placed {
        let [a, b, c] = self.size;
        let largest = a.max(b).max(c);
        let (parts, middle, axes, size) = match self.on {
            On::Head([x, y, z]) => {
                let parts = 1 << HEAD | 1 << EAR_LEFT | 1 << EAR_RIGHT;
                // The axes are scaled, so dividing twice gives head coordinates
                let axis = |i: usize, size: f64| s.axes[i] * (1.0 / s.axes[i].dot(s.axes[i]).max(1e-6) / size);
                (parts, s.head_point(x, y, z), [axis(0, a), axis(1, b), axis(2, c)], s.axes[0].len())
            }
            On::Back(t, around) => {
                let along = (spine_at(s, (t + 0.05).min(1.0)) - spine_at(s, (t - 0.05).max(0.0))).unit();
                let up = s.back.without(along).unit();
                let left = up.cross(along);
                let [hips, belly, chest] = body_radii(s);
                let radius = (1.0 - t).powi(2) * hips + 2.0 * t * (1.0 - t) * belly + t * t * chest;
                let (sin, cos) = around.sin_cos();
                let out = up * cos + left * sin;
                let middle = spine_at(s, t) + out * radius;
                // The thighs lie on the flanks, so patches go on over them
                let parts = 1 << BODY | 1 << (BODY + 3) | 1 << (BODY + 4);
                (parts, middle, [along * (1.0 / a), up * (1.0 / b), left * (1.0 / c)], 1.0)
            }
            On::Tail => {
                let middle = s.tail[s.tail.len() / 2];
                (1 << TAIL, middle, [v3(0.0, 0.0, 0.0); 3], 1.0)
            }
        };
        Placed { parts, middle, axes, size: size * a.min(b).min(c), reach: size * largest * 1.25, seed: self.seed }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        coat::CALICO,
        pose::Pose,
        rig::{SKULL, solve},
        shape::Shaper,
    };

    #[test]
    fn the_calico_has_one_eye_in_each_colour_and_a_white_muzzle() {
        let s = solve(&Pose::default());
        let skin = |x: f64, y: f64| {
            let z = (1.0 - (x / SKULL[0]).powi(2) - (y / SKULL[1]).powi(2)).sqrt() * SKULL[2];
            s.head_point(x, y, z)
        };
        let on_head = |patch: &Patch| matches!(patch.on, On::Head(_));
        let colors_at = |p: V3| {
            let covers = |p: V3, patches: &&Patches| {
                patches.list.iter().any(|patch| on_head(patch) && patch.place(&s).distance(p) < 0.0)
            };
            CALICO.patches.iter().filter(|patches| covers(p, patches)).map(|patches| patches.color).collect::<Vec<_>>()
        };
        let [orange, black] = [CALICO.patches[0].color, CALICO.patches[1].color];
        assert_eq!(colors_at(skin(12.0, 3.0)), [black]);
        assert_eq!(colors_at(skin(-12.0, 3.0)), [orange]);
        assert!(colors_at(skin(0.0, -8.0)).is_empty());
    }

    #[test]
    fn patches_stay_inside_the_fur() {
        let ops = Shaper::default().draw(&Pose::default(), 1.0, &CALICO, None);
        for patches in CALICO.patches {
            let op = ops.iter().find(|op| op.color == patches.color).expect("drawn");
            assert!(op.clip.is_some());
        }
    }
}
