//! A pose of the cat: where each body part is, in the cat's own units.

use crate::math::{DEG, mix, wrap};

macro_rules! part {
    ($name:ident { $($field:ident),* }) => {
        #[derive(Debug, Clone, Copy, Default, PartialEq)]
        pub struct $name { $(pub $field: f64),* }
        impl $name {
            fn channels(&mut self) -> impl Iterator<Item = &mut f64> {
                [$(&mut self.$field),*].into_iter()
            }
        }
    };
}

part!(Root { x, y, z, yaw, pitch, roll, pivot_y, squash });
part!(Body { x, y, z, roll });
part!(Head { x, y, z, yaw, pitch, roll });
part!(Ear { pitch, splay });
part!(Leg { x, y, z, curl });
part!(Tail { lift, side, curl_up, curl_side, wave, phase, ground });
part!(Eyes { open, look_x, look_y, happy, dizzy, phase });
part!(Spinner { alpha, phase });
part!(Shadow { alpha, scale });
part!(Effects { zzz, hearts, stars, impact_left, impact_right, purr, phase });
// Meowing: how far the mouth is open, and the speech bubble
part!(Voice { open, bubble, loud, boil });

pub const FL: usize = 0;
pub const FR: usize = 1;
pub const BL: usize = 2;
pub const BR: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub root: Root,
    pub pelvis: Body,
    pub chest: Body,
    pub head: Head,
    /// Left, right
    pub ears: [Ear; 2],
    /// Front left, front right, back left, back right
    pub legs: [Leg; 4],
    pub tail: Tail,
    pub eyes: Eyes,
    pub spinner: Spinner,
    pub shadow: Shadow,
    pub fx: Effects,
    pub voice: Voice,
}

/// Every number of a pose in a fixed order
pub const CHANNELS: usize = 70;
pub type Values = [f64; CHANNELS];

pub const ROOT_YAW: usize = 3;
pub const HEAD: std::ops::Range<usize> = 16..22;
pub const EARS: std::ops::Range<usize> = 22..26;
pub const TAIL: std::ops::Range<usize> = 42..49;

/// Angles, which take the short way round
pub fn is_angle(channel: usize) -> bool {
    matches!(channel, 3 | 4 | 5 | 19 | 47)
}

/// Clocks and the spinner, which don't fade from one pose to the next
pub fn is_blended(channel: usize) -> bool {
    !matches!(channel, 54 | 55 | 56 | 65)
}

impl Default for Pose {
    fn default() -> Self {
        let leg = |x, z| Leg { x, z, ..Default::default() };
        Self {
            root: Root { squash: 1.0, ..Default::default() },
            pelvis: Body { y: 25.0, z: -15.0, ..Default::default() },
            chest: Body { y: 27.0, z: 13.0, ..Default::default() },
            head: Head { y: 50.0, z: 22.0, ..Default::default() },
            ears: [Ear::default(); 2],
            legs: [leg(10.0, 17.0), leg(-10.0, 17.0), leg(10.0, -17.0), leg(-10.0, -17.0)],
            tail: Tail { lift: 35.0 * DEG, curl_up: 40.0 * DEG, ground: 1.0, ..Default::default() },
            eyes: Eyes { open: 1.0, ..Default::default() },
            spinner: Spinner::default(),
            shadow: Shadow { alpha: 1.0, scale: 1.0 },
            fx: Effects::default(),
            voice: Voice { loud: 1.0, ..Default::default() },
        }
    }
}

impl Pose {
    fn channels(&mut self) -> impl Iterator<Item = &mut f64> {
        self.root
            .channels()
            .chain(self.pelvis.channels())
            .chain(self.chest.channels())
            .chain(self.head.channels())
            .chain(self.ears.iter_mut().flat_map(Ear::channels))
            .chain(self.legs.iter_mut().flat_map(Leg::channels))
            .chain(self.tail.channels())
            .chain(self.eyes.channels())
            .chain(self.spinner.channels())
            .chain(self.shadow.channels())
            .chain(self.fx.channels())
            .chain(self.voice.channels())
    }

    pub fn values(mut self) -> Values {
        let mut out = [0.0; CHANNELS];
        for (to, from) in out.iter_mut().zip(self.channels()) {
            *to = *from;
        }
        out
    }

    pub fn from_values(values: &Values) -> Self {
        let mut pose = Self::default();
        for (to, from) in pose.channels().zip(values) {
            *to = *from;
        }
        pose
    }

    /// Changes a copy, to describe one pose by its difference from another
    pub fn with(mut self, change: impl FnOnce(&mut Self)) -> Self {
        change(&mut self);
        self
    }

    pub fn lerp(self, other: Self, t: f64) -> Self {
        let (mut a, b) = (self.values(), other.values());
        for (i, (a, b)) in a.iter_mut().zip(b).enumerate() {
            *a = if is_angle(i) { *a + wrap(b - *a) * t } else { mix(*a, b, t) };
        }
        Self::from_values(&a)
    }

    /// Left and right swapped
    pub fn mirrored(mut self) -> Self {
        self.ears.swap(0, 1);
        self.legs.swap(FL, FR);
        self.legs.swap(BL, BR);
        std::mem::swap(&mut self.fx.impact_left, &mut self.fx.impact_right);
        let legs = self.legs.iter_mut().map(|l| &mut l.x);
        for v in [
            &mut self.root.x,
            &mut self.root.yaw,
            &mut self.root.roll,
            &mut self.pelvis.x,
            &mut self.pelvis.roll,
            &mut self.chest.x,
            &mut self.chest.roll,
            &mut self.head.x,
            &mut self.head.yaw,
            &mut self.head.roll,
            &mut self.tail.side,
            &mut self.tail.curl_side,
            &mut self.eyes.look_x,
        ]
        .into_iter()
        .chain(legs)
        {
            *v = -*v;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_numbers_match_the_fields() {
        let mut n = 0;
        let mut p = Pose::default();
        for v in p.channels() {
            *v = f64::from(n);
            n += 1;
        }
        assert_eq!(n as usize, CHANNELS);
        assert_eq!((p.root.yaw, p.root.pitch, p.root.roll, p.head.yaw, p.tail.phase), (3.0, 4.0, 5.0, 19.0, 47.0));
        assert_eq!((p.head.x, p.ears[0].pitch, p.tail.lift), (16.0, 22.0, 42.0));
        assert_eq!((p.eyes.phase, p.spinner.alpha, p.spinner.phase, p.fx.phase), (54.0, 55.0, 56.0, 65.0));
        assert_eq!(Pose::from_values(&p.values()), p);
    }
}
