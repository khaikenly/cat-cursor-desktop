//! The cat's animations. Each clip gives a pose for a time from 0 to 1.

use std::{
    f64::consts::{PI, TAU},
    sync::LazyLock,
};

use crate::{
    math::{DEG, fract, mix, smooth},
    pose::{BL, BR, CHANNELS, EARS, Ear, FL, FR, HEAD, Leg, Pose, TAIL, Values},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clip {
    Idle,
    Walk,
    Run,
    Sit,
    Loading,
    LieDown,
    Sleep,
    Wake,
    PawLeft,
    PawRight,
    PawBoth,
    SpinFall,
    Purr360,
    Roll,
}

impl Clip {
    pub fn seconds(self) -> f64 {
        match self {
            Self::Idle | Self::Sit => 4.0,
            Self::Walk => 0.72,
            Self::Run => 0.44,
            Self::Loading => 3.2,
            Self::LieDown => 2.1,
            Self::Sleep | Self::SpinFall => 3.6,
            Self::Wake => 2.8,
            Self::PawLeft | Self::PawRight => 0.42,
            Self::PawBoth => 0.52,
            Self::Purr360 => 2.6,
            Self::Roll => 0.64,
        }
    }

    pub fn loops(self) -> bool {
        matches!(self, Self::Idle | Self::Walk | Self::Run | Self::Sit | Self::Loading | Self::Sleep | Self::Roll)
    }

    /// `yaw` is the way the cat faces; only the paw clips depend on it
    pub fn pose(self, t: f64, yaw: f64) -> Pose {
        match self {
            Self::Idle => idle(t),
            Self::Walk => walk(t),
            Self::Run => run(t),
            Self::Sit => sit(t),
            Self::Loading => loading(t),
            Self::LieDown => lie_down(t),
            Self::Sleep => sleep(t),
            Self::Wake => wake(t),
            Self::PawLeft => paw(t, yaw, 1.0),
            Self::PawRight => paw(t, yaw, -1.0),
            Self::PawBoth => paw_both(t, yaw),
            Self::SpinFall => spin_fall(t),
            Self::Purr360 => purr_360(t),
            Self::Roll => roll(t),
        }
    }
}

/// When a paw touches the floor in the paw clips
pub const HIT: f64 = 0.4;
/// Where it does
pub const PAW_X: f64 = 5.0;
pub const PAW_Z: f64 = 40.0;
pub const STRETCH_SECONDS: f64 = 2.8;

fn sin(turns: f64) -> f64 {
    (turns * TAU).sin()
}

fn cos(turns: f64) -> f64 {
    (turns * TAU).cos()
}

/// A single smooth bump of height 1 around `at`
fn bump(t: f64, at: f64, width: f64) -> f64 {
    let d = (t - at).abs() / width;
    if d >= 1.0 { 0.0 } else { (1.0 + (d * PI).cos()) / 2.0 }
}

/// 1 between `from` and `to`, with soft edges of width `edge` inside
fn window(t: f64, from: f64, to: f64, edge: f64) -> f64 {
    smooth(t, from, from + edge) * (1.0 - smooth(t, to - edge, to))
}

// Key frames

struct Key {
    at: f64,
    values: Values,
    /// Slopes arriving and leaving
    into: Values,
    out: Values,
}

/// Poses with smooth motion in between that never overshoots
struct Sequence {
    keys: Vec<Key>,
    /// How far the tail, ears and head trail behind the body
    lags: [f64; 3],
}

impl Sequence {
    /// `hit` is the key that is reached at full speed and stops dead
    fn new(poses: &[(f64, Pose)], hit: Option<usize>, lags: [f64; 3]) -> Self {
        let zero = [0.0; CHANNELS];
        let mut keys: Vec<Key> =
            poses.iter().map(|(at, p)| Key { at: *at, values: p.values(), into: zero, out: zero }).collect();
        for i in 1..keys.len() - 1 {
            let (before, after) = (keys[i].at - keys[i - 1].at, keys[i + 1].at - keys[i].at);
            for c in 0..CHANNELS {
                let a = (keys[i].values[c] - keys[i - 1].values[c]) / before;
                let b = (keys[i + 1].values[c] - keys[i].values[c]) / after;
                if hit == Some(i) {
                    keys[i].into[c] = 2.0 * a;
                } else if a * b > 0.0 {
                    let (p, q) = (2.0 * after + before, after + 2.0 * before);
                    let slope = (p + q) / (p / a + q / b);
                    keys[i].into[c] = slope;
                    keys[i].out[c] = slope;
                }
            }
        }
        Self { keys, lags }
    }

    fn pose(&self, t: f64) -> Pose {
        let mut out = [0.0; CHANNELS];
        let late = self.lags.map(|lag| {
            if lag == 0.0 {
                return t;
            }
            let fade = smooth(t, 0.0, 3.0 * lag) * (1.0 - smooth(t, 1.0 - 3.0 * lag, 1.0));
            (t - lag * fade).clamp(0.0, 1.0)
        });
        self.fill(&mut out, 0..CHANNELS, t);
        for (part, t) in [TAIL, EARS, HEAD].into_iter().zip(late) {
            self.fill(&mut out, part, t);
        }
        Pose::from_values(&out)
    }

    fn fill(&self, out: &mut Values, channels: std::ops::Range<usize>, t: f64) {
        let last = self.keys.len() - 2;
        let i = self.keys[1..=last].iter().take_while(|k| t >= k.at).count();
        let (a, b) = (&self.keys[i], &self.keys[i + 1]);
        let gap = b.at - a.at;
        let u = ((t - a.at) / gap).clamp(0.0, 1.0);
        let (u2, u3) = (u * u, u * u * u);
        for c in channels {
            out[c] = (2.0 * u3 - 3.0 * u2 + 1.0) * a.values[c]
                + (u3 - 2.0 * u2 + u) * gap * a.out[c]
                + (3.0 * u2 - 2.0 * u3) * b.values[c]
                + (u3 - u2) * gap * b.into[c];
        }
    }
}

// Standing and moving

fn standing() -> Pose {
    Pose::default().with(|p| {
        (p.pelvis.y, p.pelvis.z) = (28.0, -16.5);
        (p.chest.y, p.chest.z) = (29.5, 14.0);
        (p.head.y, p.head.z) = (53.0, 23.0);
    })
}

static REST: LazyLock<Pose> = LazyLock::new(|| idle(0.0));

fn idle(t: f64) -> Pose {
    let mut p = standing();
    let breath = 0.5 - 0.5 * cos(2.0 * t);
    p.chest.y += 0.9 * breath;
    p.pelvis.y += 0.5 * breath;
    p.head.y += 1.4 * (0.5 - 0.5 * cos(2.0 * t - 0.08));
    p.head.x += 0.9 * sin(t);
    p.head.yaw += 6.0 * DEG * bump(t, 0.62, 0.2);
    p.head.roll += 4.0 * DEG * bump(t, 0.62, 0.22);
    p.pelvis.x += 0.7 * sin(t);
    p.chest.x += 0.7 * sin(t);
    p.tail.lift = 50.0 * DEG;
    p.tail.side = 14.0 * DEG * sin(t);
    p.tail.curl_side = 30.0 * DEG * sin(t - 0.14);
    p.tail.curl_up = 55.0 * DEG + 8.0 * DEG * sin(2.0 * t - 0.2);
    p.eyes.open = 1.0 - bump(t, 0.3, 0.035);
    let twitch = bump(t, 0.545, 0.022) + 0.7 * bump(t, 0.6, 0.022);
    p.ears[0].splay += 24.0 * DEG * twitch;
    p.ears[0].pitch += 14.0 * DEG * twitch;
    p
}

pub const WALK_STRIDE: f64 = 40.0;
pub const RUN_STRIDE: f64 = 100.0;

fn walk(t: f64) -> Pose {
    let mut p = standing();
    for (leg, offset) in [(BL, 0.0), (FL, 0.25), (BR, 0.5), (FR, 0.75)] {
        let side = if leg == FL || leg == BL { 1.0 } else { -1.0 };
        let step = step(t - offset, WALK_STRIDE, 0.62, if leg < BL { 10.5 } else { 9.0 });
        let foot = &mut p.legs[leg];
        foot.z += step.z;
        foot.y = step.y;
        foot.curl = 0.8 * step.curl;
        foot.x = side * (8.6 - 1.4 * step.swing);
    }
    p.pelvis.y = 27.4 + 1.3 * cos(2.0 * t - 0.62);
    p.chest.y = 29.0 + 1.3 * cos(2.0 * t - 0.62 - 0.5);
    p.pelvis.x = 1.6 * cos(t - 0.31);
    p.chest.x = 1.4 * cos(t - 0.56);
    p.pelvis.roll = 6.0 * DEG * cos(t - 0.31);
    p.chest.roll = 5.0 * DEG * cos(t - 0.56);
    p.head.x = cos(t - 0.62);
    p.head.y = 52.0 + 1.2 * cos(2.0 * t - 1.28);
    p.head.z = 24.5 + 0.8 * cos(2.0 * t - 0.3);
    p.head.pitch = 3.0 * DEG + 2.2 * DEG * cos(2.0 * t - 0.2);
    p.head.roll = -2.0 * DEG * cos(t - 0.6);
    for ear in &mut p.ears {
        ear.pitch = 5.0 * DEG + 3.0 * DEG * cos(2.0 * t - 0.45);
    }
    p.tail.lift = 48.0 * DEG + 4.0 * DEG * cos(2.0 * t - 0.8);
    p.tail.curl_up = 62.0 * DEG + 9.0 * DEG * cos(2.0 * t - 1.05);
    p.tail.side = 12.0 * DEG * cos(t - 0.45);
    p.tail.curl_side = 30.0 * DEG * cos(t - 0.68);
    p
}

fn run(t: f64) -> Pose {
    let mut p = standing();
    let gather = cos(t - 0.36);
    let up = 0.5 + 0.5 * cos(2.0 * t - 0.74);
    for (leg, offset) in [(BL, 0.0), (BR, 0.07), (FR, 0.43), (FL, 0.51)] {
        let front = leg < BL;
        let side = if leg == FL || leg == BL { 1.0 } else { -1.0 };
        let step = step(t - offset, RUN_STRIDE, 0.27, if front { 13.0 } else { 12.0 });
        p.legs[leg] = Leg {
            x: side * if front { 7.5 } else { 9.0 },
            y: step.y,
            z: if front { 22.0 } else { -16.0 } + step.z,
            curl: 0.9 * step.curl,
        };
    }
    p.pelvis.y = 26.0 + 4.0 * up + 4.5 * cos(t - 0.86);
    p.chest.y = 27.0 + 4.0 * up + 4.0 * cos(t - 0.3);
    p.pelvis.z = -16.0 - 4.5 * gather;
    p.chest.z = 14.0 + 5.0 * gather;
    p.head.y = 47.0 + 4.0 * up + 2.6 * cos(t - 0.36);
    p.head.z = 27.0 + 5.0 * gather;
    p.head.pitch = 7.0 * DEG - 6.0 * DEG * cos(t - 0.42);
    p.ears = [Ear { pitch: 18.0 * DEG + 7.0 * DEG * cos(t - 0.62), splay: 6.0 * DEG }; 2];
    p.tail.lift = 20.0 * DEG + 13.0 * DEG * cos(t - 0.16);
    p.tail.curl_up = 12.0 * DEG + 28.0 * DEG * cos(t - 0.42);
    p.tail.side = 5.0 * DEG * sin(t);
    p.tail.curl_side = 10.0 * DEG * sin(t - 0.15);
    p.tail.wave = 0.1;
    p.tail.phase = -TAU * t;
    p.shadow.scale = 1.0 - 0.1 * up;
    p.shadow.alpha = 1.0 - 0.15 * up;
    p
}

#[derive(Default)]
struct Step {
    z: f64,
    y: f64,
    curl: f64,
    swing: f64,
}

/// One foot during a stride; it's on the floor for the share `duty` of it
fn step(t: f64, stride: f64, duty: f64, height: f64) -> Step {
    let t = fract(t);
    let reach = stride * duty / 2.0;
    if t < duty {
        return Step { z: reach - stride * t, ..Default::default() };
    }
    let u = (t - duty) / (1.0 - duty);
    let slope = -stride * (1.0 - duty);
    let (u2, u3) = (u * u, u * u * u);
    Step {
        z: (2.0 * u3 - 3.0 * u2 + 1.0) * -reach
            + (u3 - 2.0 * u2 + u) * slope
            + (3.0 * u2 - 2.0 * u3) * reach
            + (u3 - u2) * slope,
        y: height * (PI * u.powf(0.85)).sin().max(0.0).powf(1.25),
        curl: (PI * u.powf(0.7)).sin().powi(2),
        swing: (PI * u).sin(),
    }
}

// Resting

fn sitting() -> Pose {
    Pose::default().with(|p| {
        (p.pelvis.y, p.pelvis.z) = (14.0, -6.0);
        (p.chest.y, p.chest.z) = (33.0, 3.5);
        (p.head.y, p.head.z, p.head.yaw, p.head.roll, p.head.pitch) = (62.5, 12.0, 0.47, 0.15, -0.04);
        for (leg, x, z) in [(FL, 7.5, 18.0), (FR, -7.5, 18.0), (BL, 16.0, 8.0), (BR, -16.0, 8.0)] {
            (p.legs[leg].x, p.legs[leg].z) = (x, z);
        }
        (p.tail.lift, p.tail.side, p.tail.curl_up, p.tail.curl_side) = (0.0, 2.35, 0.0, -2.1);
    })
}

fn sit(t: f64) -> Pose {
    let mut p = sitting();
    p.chest.y += 0.9 * (0.5 - 0.5 * cos(2.0 * t));
    p.head.y += 1.3 * (0.5 - 0.5 * cos(2.0 * t - 0.08));
    p.head.x += 0.5 * sin(t);
    p.head.roll += 3.0 * DEG * sin(t);
    p.tail.curl_side += 16.0 * DEG * sin(t - 0.1);
    p.tail.side += 4.0 * DEG * sin(t);
    p.tail.curl_up += 14.0 * DEG * bump(t, 0.55, 0.13);
    p.eyes.open = 1.0 - bump(t, 0.4, 0.035);
    let twitch = bump(t, 0.7, 0.025);
    p.ears[1].splay += 22.0 * DEG * twitch;
    p.ears[1].pitch += 12.0 * DEG * twitch;
    p
}

fn loading(t: f64) -> Pose {
    let mut p = sitting();
    p.chest.y += 0.8 * (0.5 - 0.5 * cos(2.0 * t));
    p.head.y += 1.3 * (0.5 - 0.5 * cos(2.0 * t - 0.08));
    let left = window(t, 0.12, 0.46, 0.09);
    let right = window(t, 0.58, 0.92, 0.09);
    p.head.roll += 9.0 * DEG * left - 8.0 * DEG * right;
    p.head.x += 1.6 * left - 1.4 * right;
    p.ears[0].splay += 5.0 * DEG * left;
    p.ears[1].splay += 5.0 * DEG * right;
    p.eyes.open = 1.0 - bump(t, 0.53, 0.03);
    p.tail.curl_side += 16.0 * DEG * sin(t - 0.1);
    p.tail.side += 4.0 * DEG * sin(t);
    p.spinner.alpha = 1.0;
    p.spinner.phase = fract(0.75 + 4.0 * t);
    p
}

fn lying() -> Pose {
    Pose::default().with(|p| {
        (p.pelvis.x, p.pelvis.y, p.pelvis.z) = (6.0, 12.0, -15.0);
        (p.chest.x, p.chest.y, p.chest.z) = (-2.0, 12.0, 5.0);
        (p.head.x, p.head.y, p.head.z) = (4.0, 14.0, 22.0);
        (p.head.yaw, p.head.pitch, p.head.roll) = (52.0 * DEG, 10.0 * DEG, 14.0 * DEG);
        p.ears = [Ear { pitch: 8.0 * DEG, splay: 6.0 * DEG }, Ear { pitch: 8.0 * DEG, splay: 4.0 * DEG }];
        for (leg, x, z, curl) in
            [(FL, 13.0, 9.0, 1.0), (FR, -4.0, 16.0, 1.0), (BL, 17.0, 1.0, 0.6), (BR, -9.0, -10.0, 0.6)]
        {
            p.legs[leg] = Leg { x, y: 0.0, z, curl };
        }
        (p.tail.lift, p.tail.side) = (-10.0 * DEG, 84.0 * DEG);
        (p.tail.curl_up, p.tail.curl_side) = (0.0, 140.0 * DEG);
        p.eyes.open = 0.0;
        p.shadow.scale = 1.05;
    })
}

fn sleep(t: f64) -> Pose {
    let mut p = lying();
    let breath = 0.5 - 0.5 * cos(t);
    p.root.squash = 1.0 + 0.035 * breath;
    p.chest.y += 1.3 * breath;
    p.pelvis.y += breath;
    p.head.y += 0.7 * (0.5 - 0.5 * cos(t - 0.08));
    p.tail.curl_side += 5.0 * DEG * breath;
    p.ears[0].splay += 14.0 * DEG * (bump(t, 0.72, 0.03) + 0.6 * bump(t, 0.79, 0.03));
    p.fx.zzz = 1.0;
    p.fx.phase = t;
    p
}

static LIE_DOWN: LazyLock<Sequence> = LazyLock::new(|| {
    let sit = sitting().with(|p| p.head.pitch = 3.0 * DEG);
    let crouch = sitting().with(|p| {
        (p.pelvis.y, p.pelvis.z) = (11.0, -12.0);
        (p.chest.y, p.chest.z) = (12.0, 6.0);
        (p.head.y, p.head.z, p.head.pitch, p.head.yaw) = (32.0, 16.0, 6.0 * DEG, 8.0 * DEG);
        for (leg, x, z) in [(FL, 8.0, 24.0), (FR, -8.0, 24.0), (BL, 13.0, -5.0), (BR, -12.0, -6.0)] {
            (p.legs[leg].x, p.legs[leg].z) = (x, z);
        }
        (p.tail.side, p.tail.curl_side) = (112.0 * DEG, 0.0);
        p.eyes.open = 0.78;
    });
    let settle = lying().with(|p| {
        p.pelvis.y = 13.0;
        p.chest.y = 13.0;
        (p.head.x, p.head.y, p.head.z) = (5.0, 22.0, 21.0);
        (p.head.yaw, p.head.roll, p.head.pitch) = (36.0 * DEG, 5.0 * DEG, 2.0 * DEG);
        for leg in [FL, FR] {
            (p.legs[leg].z, p.legs[leg].curl) = (19.0, 0.6);
        }
        p.tail.curl_side = 100.0 * DEG;
        p.eyes.open = 0.08;
    });
    let sink = sleep(0.0).with(|p| {
        p.root.squash = 0.95;
        p.head.y = 13.2;
        p.fx.zzz = 0.0;
    });
    Sequence::new(
        &[
            (0.0, *REST),
            (0.26, sit),
            (0.36, sit.with(|p| p.head.y = 61.0)),
            (0.58, crouch),
            (0.78, settle),
            (0.9, sink),
            (1.0, sleep(0.0)),
        ],
        None,
        [0.05, 0.03, 0.02],
    )
});

fn lie_down(t: f64) -> Pose {
    let mut p = LIE_DOWN.pose(t);
    p.eyes.open *= 1.0 - bump(t, 0.33, 0.045);
    p.legs[BL].y += 3.5 * bump(t, 0.12, 0.07);
    p.legs[BR].y += 3.5 * bump(t, 0.19, 0.07);
    p.legs[FL].y += 3.0 * bump(t, 0.43, 0.05);
    p.legs[FR].y += 3.0 * bump(t, 0.5, 0.05);
    p.fx.zzz = smooth(t, 0.92, 1.0);
    p.fx.phase = 0.0;
    p
}

static WAKE: LazyLock<Sequence> = LazyLock::new(|| {
    let look = lying().with(|p| {
        (p.head.x, p.head.y, p.head.yaw, p.head.roll, p.head.pitch) = (8.0, 24.0, 26.0 * DEG, 4.0 * DEG, 0.0);
        p.eyes.open = 0.55;
    });
    let rise = REST.with(|p| {
        (p.pelvis.y, p.pelvis.z) = (21.0, -14.0);
        (p.chest.y, p.chest.z) = (19.0, 7.0);
        (p.head.y, p.head.z, p.head.pitch) = (40.0, 18.0, 4.0 * DEG);
        p.legs[FL].z = 20.0;
        p.legs[FR].z = 20.0;
        (p.tail.lift, p.tail.side, p.tail.curl_side) = (30.0 * DEG, 20.0 * DEG, 30.0 * DEG);
        p.eyes.open = 0.6;
    });
    let bow = REST.with(|p| {
        (p.pelvis.y, p.pelvis.z) = (32.0, -18.0);
        (p.chest.y, p.chest.z) = (13.0, 7.0);
        (p.head.y, p.head.z, p.head.pitch) = (27.0, 21.0, -8.0 * DEG);
        for (leg, x, z) in [(FL, 11.0, 38.0), (FR, -11.0, 38.0), (BL, 11.0, -18.0), (BR, -11.0, -18.0)] {
            (p.legs[leg].x, p.legs[leg].z) = (x, z);
        }
        p.ears = [Ear { pitch: 13.0 * DEG, splay: 10.0 * DEG }; 2];
        (p.tail.lift, p.tail.curl_up) = (88.0 * DEG, 55.0 * DEG);
        p.eyes.open = 0.0;
    });
    let deep = bow.with(|p| {
        (p.pelvis.y, p.pelvis.z) = (33.5, -19.0);
        p.chest.y = 11.5;
        (p.head.y, p.head.pitch) = (25.0, -14.0 * DEG);
        p.legs[FL].z = 40.0;
        p.legs[FR].z = 40.0;
        (p.tail.lift, p.tail.curl_up) = (96.0 * DEG, 40.0 * DEG);
    });
    let stand = REST.with(|p| {
        p.pelvis.y = 27.0;
        (p.chest.y, p.chest.z) = (31.0, 15.0);
        (p.head.y, p.head.z, p.head.pitch) = (55.0, 24.0, -3.0 * DEG);
        p.eyes.open = 0.35;
    });
    Sequence::new(
        &[
            (0.0, sleep(0.0)),
            (0.13, look),
            (0.2, look.with(|p| p.head.y = 24.6)),
            (0.34, rise),
            (0.46, bow),
            (0.6, deep),
            (0.74, stand),
            (0.9, *REST),
            (1.0, *REST),
        ],
        None,
        [0.035, 0.025, 0.0],
    )
});

fn wake(t: f64) -> Pose {
    let mut p = WAKE.pose(t);
    p.fx.zzz = 1.0 - smooth(t, 0.0, 0.09);
    p.fx.phase = 0.0;
    p.legs[FL].y += 4.0 * bump(t, 0.27, 0.05) + 3.0 * bump(t, 0.4, 0.05) + 5.0 * bump(t, 0.66, 0.05);
    p.legs[FR].y += 4.0 * bump(t, 0.31, 0.05) + 3.0 * bump(t, 0.43, 0.05) + 5.0 * bump(t, 0.7, 0.05);
    p.tail.curl_side += 8.0 * DEG * window(t, 0.44, 0.62, 0.05) * (t * 230.0).sin();
    shake_head(&mut p, t, 0.76, 0.93, 3.5);
    p.eyes.open *= 1.0 - bump(t, 0.17, 0.03);
    p
}

fn shake_head(p: &mut Pose, t: f64, from: f64, to: f64, times: f64) {
    if t <= from || t >= to {
        return;
    }
    let u = (t - from) / (to - from);
    let strength = (PI * u).sin().powf(1.2);
    let now = sin(times * u);
    let late = sin(times * u - 0.16);
    p.head.roll += 15.0 * DEG * strength * now;
    p.head.yaw += 13.0 * DEG * strength * now;
    p.ears[0].splay += 20.0 * DEG * strength * (0.6 - late);
    p.ears[1].splay += 20.0 * DEG * strength * (0.6 + late);
    p.chest.roll += 4.0 * DEG * strength * sin(times * u - 0.1);
    p.tail.curl_side -= 14.0 * DEG * strength * sin(times * u - 0.3);
    p.eyes.open *= 1.0 - 0.95 * smooth(u, 0.0, 0.2) * (1.0 - smooth(u, 0.8, 1.0));
}

// Swatting

/// The left paw from the pose `rest`; `side_on` swings it out to the side,
/// for when the cat isn't seen from the front
fn swat(rest: Pose, side_on: bool) -> Sequence {
    let raise = rest.with(|p| {
        let [chest_z, head_z, head_yaw, head_roll] =
            if side_on { [7.0, 14.0, 2.0, -16.0] } else { [2.0, 6.0, 4.0, -14.0] };
        p.root.yaw = if side_on { 24.0 * DEG } else { 0.0 };
        (p.pelvis.x, p.pelvis.y, p.pelvis.z) = (0.0, 21.0, if side_on { -13.0 } else { -15.0 });
        (p.chest.x, p.chest.y, p.chest.z, p.chest.roll) = (-4.0, 36.0, chest_z, 10.0 * DEG);
        (p.head.x, p.head.y, p.head.z) = (-9.0, 57.0, head_z);
        (p.head.yaw, p.head.pitch, p.head.roll) = (head_yaw * DEG, 2.0 * DEG, head_roll * DEG);
        p.legs[FL] = if side_on {
            Leg { x: 38.0, y: 55.0, z: 10.0, curl: 0.1 }
        } else {
            Leg { x: 27.0, y: 47.0, z: 26.0, curl: 0.15 }
        };
        p.legs[FR].z = 16.0;
        p.ears[0].pitch = 10.0 * DEG;
        p.ears[1].pitch = 10.0 * DEG;
        (p.tail.side, p.tail.curl_side) = (-10.0 * DEG, -24.0 * DEG);
    });
    let hit = rest.with(|p| {
        (p.pelvis.x, p.pelvis.y, p.pelvis.z) = (0.0, 26.5, -12.0);
        (p.chest.x, p.chest.y, p.chest.z, p.chest.roll) = (2.0, 20.5, 18.0, 7.0 * DEG);
        (p.head.x, p.head.y, p.head.z) = (0.0, 39.0, 25.0);
        (p.head.yaw, p.head.pitch, p.head.roll) = (6.0 * DEG, 14.0 * DEG, 5.0 * DEG);
        p.legs[FL] = Leg { x: PAW_X, y: 0.0, z: PAW_Z, curl: 0.0 };
        p.legs[FR].z = 16.0;
        p.ears = [Ear { pitch: 24.0 * DEG, splay: 6.0 * DEG }; 2];
        (p.tail.lift, p.tail.side, p.tail.curl_side) = (60.0 * DEG, 4.0 * DEG, 4.0 * DEG);
    });
    let press = hit.with(|p| {
        p.chest.y = 19.8;
        p.head.y = 38.0;
        p.legs[FL].z = PAW_Z + 0.6;
    });
    let lift = rest.with(|p| {
        (p.chest.y, p.chest.z) = (28.0, 14.5);
        (p.head.y, p.head.z, p.head.pitch) = (50.0, 23.5, 4.0 * DEG);
        p.legs[FL] = Leg { x: 9.0, y: 7.0, z: 25.0, curl: 0.5 };
    });
    Sequence::new(
        &[(0.0, rest), (0.24, raise), (HIT, hit), (0.55, press), (0.76, lift), (1.0, rest)],
        Some(2),
        [0.07, 0.03, 0.0],
    )
}

/// Front and side-on, for the left paw and for the mirrored right one
static SWATS: LazyLock<[[Sequence; 2]; 2]> =
    LazyLock::new(|| [*REST, REST.mirrored()].map(|rest| [swat(rest, false), swat(rest, true)]));

fn impact(t: f64) -> f64 {
    if t < HIT { 0.0 } else { (1.0 - (t - HIT) / 0.36).clamp(0.0, 1.0).powf(1.4) }
}

fn impact_phase(t: f64) -> f64 {
    if (HIT..1.0).contains(&t) { ((t - HIT) / 0.36).clamp(0.0, 1.0) } else { 0.0 }
}

/// Turns where a foot stands around the cat's middle
fn swing(leg: &mut Leg, angle: f64) {
    let (s, c) = angle.sin_cos();
    (leg.x, leg.z) = (leg.x * c + leg.z * s, leg.z * c - leg.x * s);
}

/// `side` is 1 for the left paw, -1 for the right
fn paw(t: f64, yaw: f64, side: f64) -> Pose {
    let side_on = smooth(-side * yaw.sin(), -0.6, 0.6).max(smooth(-yaw.cos(), -0.1, 0.6));
    let [front, across] = &SWATS[usize::from(side < 0.0)];
    let mut p = front.pose(t).lerp(across.pose(t), side_on);
    let turned = p.root.yaw;
    for leg in [FR, BL, BR] {
        // The standing feet stay put while the body turns
        swing(&mut p.legs[leg], -turned);
    }
    p.fx.impact_left = impact(t);
    if t >= HIT {
        p.fx.phase = impact_phase(t);
    }
    if side > 0.0 { p } else { p.mirrored() }
}

static PAW_BOTH: LazyLock<Sequence> = LazyLock::new(|| {
    let both = |p: &mut Pose, x: f64, y: f64, z: f64, curl: f64| {
        p.legs[FL] = Leg { x, y, z, curl };
        p.legs[FR] = Leg { x: -x, y, z, curl };
    };
    let crouch = REST.with(|p| {
        (p.pelvis.y, p.pelvis.z) = (22.0, -15.0);
        (p.chest.y, p.chest.z) = (25.0, 9.0);
        (p.head.x, p.head.y, p.head.z, p.head.pitch) = (0.0, 46.0, 19.0, 6.0 * DEG);
        p.ears[0].pitch = 8.0 * DEG;
        p.ears[1].pitch = 8.0 * DEG;
        both(p, 11.0, 4.0, 19.0, 0.5);
    });
    let rear = REST.with(|p| {
        (p.pelvis.x, p.pelvis.y, p.pelvis.z) = (0.0, 21.0, -13.0);
        (p.chest.x, p.chest.y, p.chest.z) = (0.0, 43.0, 0.0);
        (p.head.x, p.head.y, p.head.z) = (0.0, 65.0, 6.0);
        (p.head.yaw, p.head.pitch, p.head.roll) = (0.0, -4.0 * DEG, 0.0);
        p.ears = [Ear { pitch: 10.0 * DEG, splay: 8.0 * DEG }; 2];
        (p.tail.lift, p.tail.curl_up, p.tail.side, p.tail.curl_side) = (25.0 * DEG, 50.0 * DEG, 0.0, 0.0);
        p.eyes.open = 1.12;
        both(p, 39.0, 58.0, 9.0, 0.1);
    });
    let hit = REST.with(|p| {
        (p.pelvis.x, p.pelvis.y, p.pelvis.z) = (0.0, 28.0, -11.0);
        (p.chest.x, p.chest.y, p.chest.z) = (0.0, 19.5, 18.0);
        (p.head.x, p.head.y, p.head.z) = (0.0, 37.0, 26.0);
        (p.head.yaw, p.head.pitch, p.head.roll) = (0.0, 16.0 * DEG, 0.0);
        p.ears = [Ear { pitch: 28.0 * DEG, splay: 10.0 * DEG }; 2];
        (p.tail.lift, p.tail.side, p.tail.curl_side) = (72.0 * DEG, 0.0, 0.0);
        both(p, 7.5, 0.0, PAW_Z, 0.0);
    });
    let press = hit.with(|p| {
        p.chest.y = 18.6;
        p.head.y = 35.5;
    });
    let lift = REST.with(|p| {
        (p.chest.y, p.chest.z) = (28.0, 14.5);
        (p.head.x, p.head.y, p.head.z, p.head.pitch) = (0.0, 50.0, 23.5, 4.0 * DEG);
        both(p, 9.5, 6.0, 25.0, 0.5);
    });
    Sequence::new(
        &[(0.0, *REST), (0.07, crouch), (0.27, rear), (HIT, hit), (0.56, press), (0.78, lift), (1.0, *REST)],
        Some(3),
        [0.07, 0.03, 0.0],
    )
});

fn paw_both(t: f64, yaw: f64) -> Pose {
    let mut p = PAW_BOTH.pose(t);
    // Face the viewer a little more while the paws are up
    let turned = -38.0 * DEG * yaw.sin() * smooth(t, 0.04, 0.24) * (1.0 - smooth(t, 0.28, HIT));
    p.root.yaw += turned;
    for leg in [BL, BR] {
        swing(&mut p.legs[leg], -turned);
    }
    (p.fx.impact_left, p.fx.impact_right) = (impact(t), impact(t));
    if t >= HIT {
        p.fx.phase = impact_phase(t);
    }
    p
}

// Turning on the spot

/// Steps that turn the body: `turned` so far, `stride` per step, feet on the
/// floor for the share `duty`
fn paddle(p: &mut Pose, turned: f64, stride: f64, duty: f64, height: f64, strength: f64) {
    for (leg, offset) in [(FL, 0.0), (BR, 0.04), (FR, 0.5), (BL, 0.54)] {
        let t = fract(turned / stride - offset);
        let (mut angle, mut lift) = (stride * (duty / 2.0 - t), 0.0);
        if t >= duty {
            let u = (t - duty) / (1.0 - duty);
            angle = stride * duty * (smooth(u, 0.0, 1.0) - 0.5);
            lift = (PI * u).sin();
        }
        let foot = &mut p.legs[leg];
        swing(foot, angle * strength);
        foot.y += height * strength * lift;
        foot.curl = foot.curl.max(0.9 * strength * lift * lift);
    }
}

static PURR: LazyLock<Sequence> = LazyLock::new(|| {
    let low = REST.with(|p| {
        p.chest.y = 27.0;
        (p.head.y, p.head.pitch) = (49.0, 6.0 * DEG);
        p.pelvis.y = 26.0;
        p.tail.lift = 60.0 * DEG;
    });
    let proud = REST.with(|p| {
        (p.chest.y, p.chest.z) = (32.0, 14.0);
        p.pelvis.y = 29.5;
        (p.head.y, p.head.z, p.head.pitch) = (57.0, 22.0, -7.0 * DEG);
        (p.tail.lift, p.tail.curl_up) = (90.0 * DEG, 6.0 * DEG);
    });
    let land = REST.with(|p| {
        p.chest.y = 28.5;
        p.head.y = 51.0;
    });
    Sequence::new(
        &[(0.0, *REST), (0.07, low), (0.17, proud), (0.84, proud), (0.93, land), (1.0, *REST)],
        None,
        [0.03, 0.02, 0.0],
    )
});

fn purr_360(t: f64) -> Pose {
    let mut p = PURR.pose(t);
    let on = window(t, 0.07, 0.95, 0.1);
    let u = ((t - 0.09) / 0.8).clamp(0.0, 1.0);
    const EASE: f64 = 0.16;
    let eased = if u < EASE {
        u * u / (2.0 * EASE)
    } else if u > 1.0 - EASE {
        1.0 - EASE - (1.0 - u) * (1.0 - u) / (2.0 * EASE)
    } else {
        u - EASE / 2.0
    };
    p.root.yaw = if t >= 0.89 { TAU } else { TAU * eased / (1.0 - EASE) };
    const STEPS: f64 = 6.0;
    let steps = p.root.yaw / TAU * STEPS;
    let turned = p.root.yaw;
    paddle(&mut p, turned, TAU / STEPS, 0.56, 12.0, window(t, 0.08, 0.92, 0.07));
    p.chest.y += 1.9 * on * (0.5 - 0.5 * cos(2.0 * steps - 0.05));
    p.pelvis.y += 1.6 * on * (0.5 - 0.5 * cos(2.0 * steps - 0.12));
    p.head.y += 2.0 * on * (0.5 - 0.5 * cos(2.0 * steps - 0.16));
    p.head.roll += 7.0 * DEG * on * sin(steps - 0.1);
    p.head.yaw += 14.0 * DEG * on;
    p.chest.roll += 4.0 * DEG * on * sin(steps);
    p.pelvis.roll -= 4.0 * DEG * on * sin(steps);
    p.tail.wave += 0.1 * on;
    p.tail.phase = -TAU * 9.0 * t;
    p.tail.curl_side += 9.0 * DEG * on * (TAU * 17.0 * t).sin() - 10.0 * DEG * on * window(t, 0.1, 0.9, 0.15);
    p.eyes.happy = smooth(t, 0.09, 0.14) * (1.0 - smooth(t, 0.9, 0.95));
    p.fx.purr = on;
    p.fx.hearts = window(t, 0.16, 0.97, 0.1);
    p.fx.phase = if t < 1.0 { fract(t * 2.0) } else { 0.0 };
    p
}

/// The spin lasts from A to B and makes this many turns
const SPIN_A: f64 = 0.05;
const SPIN_B: f64 = 0.4;
const SPIN_TURNS: f64 = 3.0;

/// How far the spin has turned, a fast start that dies down
static SPIN: LazyLock<Vec<f64>> = LazyLock::new(|| {
    let mut total = 0.0;
    std::iter::once(0.0)
        .chain((0..200).map(|i| {
            let u = (f64::from(i) + 0.5) / 200.0;
            total += (u / 0.14).min(1.0) * (1.0 - u).powf(0.75);
            total
        }))
        .collect()
});

fn spin(t: f64) -> f64 {
    let at = ((t - SPIN_A) / (SPIN_B - SPIN_A)).clamp(0.0, 1.0) * 200.0;
    let i = at.floor().min(199.0) as usize;
    SPIN_TURNS * TAU * mix(SPIN[i], SPIN[i + 1], at - i as f64) / SPIN[200]
}

static SPIN_FALL: LazyLock<Sequence> = LazyLock::new(|| {
    let wide = REST.with(|p| {
        for (leg, x, z) in [(FL, 14.0, 19.0), (FR, -14.0, 19.0), (BL, 14.0, -19.0), (BR, -14.0, -19.0)] {
            (p.legs[leg].x, p.legs[leg].z) = (x, z);
        }
    });
    let wind_up = REST.with(|p| {
        p.root.yaw = -26.0 * DEG;
        p.chest.y = 22.0;
        p.pelvis.y = 21.0;
        (p.head.y, p.head.yaw) = (42.0, -14.0 * DEG);
        (p.tail.side, p.tail.curl_side) = (20.0 * DEG, 40.0 * DEG);
        p.ears[0].pitch = 8.0 * DEG;
        p.ears[1].pitch = 8.0 * DEG;
    });
    let whirl = wide.with(|p| {
        p.chest.y = 26.0;
        p.pelvis.y = 24.0;
        (p.head.y, p.head.pitch) = (48.0, -2.0 * DEG);
        p.ears = [Ear { pitch: 8.0 * DEG, splay: 14.0 * DEG }; 2];
        (p.tail.lift, p.tail.curl_up) = (30.0 * DEG, 10.0 * DEG);
        (p.tail.side, p.tail.curl_side) = (-25.0 * DEG, -95.0 * DEG);
        p.eyes.dizzy = 0.7;
    });
    let sway = wide.with(|p| {
        p.root.roll = -10.0 * DEG;
        (p.chest.x, p.chest.y) = (6.0, 24.0);
        (p.pelvis.x, p.pelvis.y) = (3.0, 22.0);
        (p.head.x, p.head.y, p.head.roll, p.head.pitch) = (12.0, 44.0, -18.0 * DEG, 4.0 * DEG);
        (p.tail.lift, p.tail.side, p.tail.curl_side) = (45.0 * DEG, 25.0 * DEG, 60.0 * DEG);
        p.eyes.dizzy = 1.0;
        p.legs[FR] = Leg { x: -14.0, y: 9.0, z: 21.0, curl: 0.3 };
        p.legs[BR].y = 4.0;
    });
    let sway_back = wide.with(|p| {
        (p.root.roll, p.root.yaw) = (13.0 * DEG, -10.0 * DEG);
        (p.chest.x, p.chest.y) = (-6.0, 25.0);
        (p.pelvis.x, p.pelvis.y) = (-4.0, 22.0);
        (p.head.x, p.head.y, p.head.roll, p.head.pitch) = (-14.0, 45.0, 20.0 * DEG, -6.0 * DEG);
        (p.tail.lift, p.tail.side, p.tail.curl_side) = (60.0 * DEG, -20.0 * DEG, -50.0 * DEG);
        p.eyes.dizzy = 1.0;
        p.legs[FL] = Leg { x: 18.0, y: 17.0, z: 22.0, curl: 0.2 };
        (p.legs[BL].x, p.legs[BL].y) = (17.0, 9.0);
    });
    let feet = |p: &mut Pose, at: [[f64; 3]; 4]| {
        for (leg, [x, y, z]) in p.legs.iter_mut().zip(at) {
            (leg.x, leg.y, leg.z) = (x, y, z);
        }
    };
    let fall = REST.with(|p| {
        (p.root.roll, p.root.yaw) = (90.0 * DEG, -30.0 * DEG);
        (p.root.x, p.root.y, p.root.z) = (24.0, 7.0, 6.0);
        (p.chest.y, p.chest.z) = (25.0, 11.0);
        p.pelvis.y = 25.0;
        (p.head.x, p.head.y, p.head.z) = (-2.0, 38.0, 27.0);
        (p.head.yaw, p.head.pitch) = (8.0 * DEG, 40.0 * DEG);
        feet(p, [[12.0, -6.0, 18.0], [-6.0, -8.0, 23.0], [12.0, -6.0, -18.0], [-6.0, -8.0, -23.0]]);
        (p.tail.lift, p.tail.side) = (25.0 * DEG, -10.0 * DEG);
        (p.tail.curl_up, p.tail.curl_side) = (25.0 * DEG, 0.0);
        p.eyes.dizzy = 1.0;
    });
    let on_back = fall.with(|p| {
        (p.root.roll, p.root.yaw) = (150.0 * DEG, -35.0 * DEG);
        (p.root.x, p.root.y, p.root.z) = (12.0, 9.0, 9.0);
        (p.head.y, p.head.yaw, p.head.pitch) = (34.0, -25.0 * DEG, 62.0 * DEG);
        feet(p, [[24.0, -13.0, 13.0], [-24.0, -9.0, 12.0], [26.0, -8.0, -22.0], [-18.0, -13.0, -22.0]]);
        (p.tail.side, p.tail.curl_up, p.tail.curl_side) = (0.0, -20.0 * DEG, -55.0 * DEG);
    });
    let bounce = on_back.with(|p| {
        (p.root.roll, p.root.y) = (162.0 * DEG, 13.0);
        p.head.pitch = 50.0 * DEG;
        feet(p, [[28.0, -14.0, 18.0], [-23.0, -10.0, 12.0], [30.0, -8.0, -28.0], [-21.0, -14.0, -22.0]]);
        p.tail.curl_up = 20.0 * DEG;
    });
    let get_up = REST.with(|p| {
        (p.root.roll, p.root.yaw, p.root.x, p.root.y) = (34.0 * DEG, -14.0 * DEG, 8.0, 3.0);
        p.chest.y = 18.0;
        p.pelvis.y = 17.0;
        (p.head.x, p.head.y, p.head.z) = (5.0, 37.0, 21.0);
        (p.head.pitch, p.head.roll) = (14.0 * DEG, -16.0 * DEG);
        p.eyes.dizzy = 0.5;
        (p.legs[FL].x, p.legs[FL].z) = (15.0, 20.0);
        (p.legs[FR].x, p.legs[FR].z) = (-6.0, 17.0);
        p.legs[BL].x = 14.0;
        p.legs[BR].x = -7.0;
    });
    let steady = wide.with(|p| {
        p.chest.y = 25.0;
        p.pelvis.y = 23.5;
        (p.head.y, p.head.pitch) = (46.0, 5.0 * DEG);
    });
    Sequence::new(
        &[
            (0.0, *REST),
            (0.05, wind_up),
            (0.13, whirl),
            (0.34, whirl),
            (0.43, sway),
            (0.51, sway_back),
            (0.57, fall),
            (0.61, bounce),
            (0.65, on_back),
            (0.82, on_back),
            (0.885, get_up),
            (0.925, steady),
            (1.0, *REST),
        ],
        Some(6),
        [0.02, 0.012, 0.0],
    )
});

fn spin_fall(t: f64) -> Pose {
    let mut p = SPIN_FALL.pose(t);
    // Move the parts instead of the root, so the cat turns around its feet
    let (x, z) = (std::mem::take(&mut p.root.x), std::mem::take(&mut p.root.z));
    let (s, c) = p.root.roll.sin_cos();
    let parts = [&mut p.pelvis, &mut p.chest].map(|b| [&mut b.x, &mut b.y, &mut b.z]);
    let head = [&mut p.head.x, &mut p.head.y, &mut p.head.z];
    let legs = p.legs.iter_mut().map(|l| [&mut l.x, &mut l.y, &mut l.z]);
    for [px, py, pz] in parts.into_iter().chain([head]).chain(legs) {
        *px += x * c;
        *py -= x * s;
        *pz += z;
    }

    let u = ((t - SPIN_A) / (SPIN_B - SPIN_A)).clamp(0.0, 1.0);
    let turned = spin(t);
    let on = window(t, 0.07, 0.43, 0.05);
    p.root.yaw += turned;
    paddle(&mut p, turned, TAU * 0.42, 0.5, 12.0, on);
    p.root.x += 3.5 * on * turned.sin();
    p.root.z += 3.5 * on * turned.cos();
    p.root.roll += 6.0 * DEG * on * sin(u * 3.0);
    p.head.roll += 9.0 * DEG * on * sin(u * 3.0 - 0.12);
    // Paws in the air wave slowly
    let wave = window(t, 0.64, 0.85, 0.05);
    let w = (t - 0.64) / 0.115;
    p.legs[FL].z += 3.5 * wave * sin(w);
    p.legs[BL].z += 3.0 * wave * sin(w - 0.3);
    p.legs[FR].z += 2.0 * wave * sin(w - 0.5);
    p.legs[BR].y += 2.0 * wave * sin(w - 0.2);
    p.head.roll += 7.0 * DEG * wave * sin(w * 0.5);
    p.tail.curl_up += 40.0 * DEG * bump(t, 0.745, 0.05);
    p.eyes.dizzy = smooth(t, 0.12, 0.2) * (1.0 - smooth(t, 0.885, 0.9));
    shake_head(&mut p, t, 0.885, 0.985, 3.0);
    p.eyes.phase = if t < 0.92 { 3.0 * t * TAU } else { 0.0 };
    p.fx.stars = smooth(t, 0.52, 0.6) * (1.0 - smooth(t, 0.85, 0.9));
    p.fx.phase = if t < 0.95 { fract(t * 3.0) } else { 0.0 };
    p
}

/// Reaching forward with both paws at `height`, to hold something
pub fn stretch(t: f64, height: f64) -> Pose {
    let up = (height / 34.0).clamp(0.0, 1.0);
    let breath = 0.5 - 0.5 * cos(2.0 * t);
    let pull = 0.5 - 0.5 * cos(t);
    REST.with(|p| {
        (p.pelvis.x, p.pelvis.y, p.pelvis.z) = (0.0, 32.0 - 2.0 * up, -20.0 - 1.5 * pull);
        (p.chest.x, p.chest.y, p.chest.z) = (0.0, 15.5 + 8.0 * up + 0.6 * breath, 11.0 - pull);
        (p.head.x, p.head.y, p.head.z) = (0.0, 32.0 + 27.0 * up + 0.8 * breath, 21.0 - 9.0 * up - pull);
        (p.head.yaw, p.head.roll, p.head.pitch) = (0.0, 3.0 * DEG * sin(t), (4.0 - 2.0 * up) * DEG);
        p.ears = [Ear { pitch: 14.0 * DEG, splay: 8.0 * DEG }; 2];
        (p.tail.lift, p.tail.curl_up) = (74.0 * DEG, 34.0 * DEG);
        (p.tail.side, p.tail.curl_side) = (12.0 * DEG * sin(t), 34.0 * DEG * sin(t - 0.14));
        p.legs[FL] = Leg { x: 6.5 - up, y: height, z: PAW_Z, curl: 0.0 };
        p.legs[FR] = Leg { x: up - 6.5, y: height, z: PAW_Z, curl: 0.0 };
        p.legs[BL].z = -22.0;
        p.legs[BR].z = -22.0;
        p.eyes.open = 1.0 - bump(t, 0.5, 0.05);
    })
}

/// Head down in a bowl, chewing; `clock` is in seconds
pub fn eat(clock: f64) -> Pose {
    const CHEWS: f64 = 2.6;
    let chew = 0.5 - 0.5 * cos(CHEWS * clock);
    // Now and then it reaches for the next mouthful
    let dip = bump(fract(clock / 1.9), 0.5, 0.22);
    REST.with(|p| {
        (p.pelvis.x, p.pelvis.y, p.pelvis.z) = (0.0, 30.0, -14.0);
        (p.chest.x, p.chest.y, p.chest.z) = (0.0, 20.5 - dip, 19.0);
        (p.head.x, p.head.y, p.head.z) = (0.7 * sin(clock * 0.8), 28.0 + 1.5 * chew - 2.5 * dip, 46.0);
        (p.head.yaw, p.head.roll) = (3.0 * DEG * sin(clock * 0.55), 3.0 * DEG * sin(clock * 0.8));
        p.head.pitch = (34.0 - 4.0 * chew + 6.0 * dip) * DEG;
        p.ears = [Ear { pitch: (8.0 + 5.0 * chew) * DEG, splay: 7.0 * DEG }; 2];
        (p.tail.lift, p.tail.curl_up) = (62.0 * DEG, 46.0 * DEG);
        (p.tail.side, p.tail.curl_side) = (13.0 * DEG * sin(clock / 2.6), 32.0 * DEG * sin(clock / 2.6 - 0.14));
        p.eyes.open = 0.5;
    })
}

/// Enjoys being stroked, on top of any resting pose. `side` is where the hand
/// is, from its right (-1) to its left; `up` is 0 when it lies down.
pub fn petted(p: &mut Pose, strength: f64, clock: f64, side: f64, up: f64) {
    let k = strength.clamp(0.0, 1.0);
    // Rubs its head against the hand
    let nuzzle = sin(clock * 0.62);
    let lifted = k * mix(0.25, 1.0, up);
    p.chest.y += 1.4 * lifted;
    p.head.y += (3.0 + 1.3 * nuzzle) * lifted;
    p.head.x += (2.6 * side + 0.8 * nuzzle) * lifted;
    p.head.pitch -= 10.0 * DEG * lifted;
    p.head.roll -= (11.0 * side + 4.0 * nuzzle) * DEG * lifted;
    p.chest.roll -= 3.0 * side * DEG * lifted;
    for ear in &mut p.ears {
        ear.pitch += 13.0 * DEG * k;
        ear.splay += 9.0 * DEG * k;
    }
    p.tail.curl_side += 12.0 * DEG * k * sin(clock * 0.4);
    p.eyes.happy = p.eyes.happy.max(smooth(strength, 0.25, 0.7));
    p.fx.zzz *= 1.0 - k;
}

pub const MEOW_SECONDS: f64 = 1.1;
/// The mouth is open from here
pub const MEOW_UP: f64 = 0.17;
/// and starts to close here
pub const MEOW_DOWN: f64 = 0.72;

/// How wide the mouth is open during a meow; a little below 0 just before
pub fn meow_at(t: f64) -> f64 {
    smooth(t, 0.03, MEOW_UP) * (1.0 - smooth(t, MEOW_DOWN, 0.95)) - 0.16 * bump(t, 0.03, 0.05)
}

/// Meows on top of any pose: chin up, ears back, trembling when loud
pub fn meow(p: &mut Pose, strength: f64, loud: f64, clock: f64) {
    let k = strength * (0.6 + 0.4 * loud);
    let shown = strength.clamp(0.0, 1.0);
    let tremble = strength.max(0.0) * loud;
    p.pelvis.y -= 1.5 * k;
    p.chest.y += 3.0 * k;
    p.chest.z += 1.5 * k;
    p.head.y += 6.0 * k;
    p.head.z += 3.0 * k;
    p.head.pitch -= 19.0 * DEG * k;
    for ear in &mut p.ears {
        ear.pitch += 20.0 * DEG * k;
        ear.splay += 16.0 * DEG * k;
    }
    p.tail.lift += 16.0 * DEG * k;
    p.tail.curl_up -= 22.0 * DEG * k;
    p.head.x += 0.5 * tremble * (clock * 67.0).sin();
    p.head.roll += 1.6 * DEG * tremble * (clock * 53.0).sin();
    p.eyes.happy = p.eyes.happy.max(smooth(strength, 0.3, 0.7));
    p.voice.open = p.voice.open.max(shown * (0.62 + 0.38 * loud) * (1.0 + 0.07 * (clock * 41.0).sin()));
    p.voice.bubble = p.voice.bubble.max(shown);
    p.voice.loud = loud;
    p.voice.boil = (clock * 7.0).floor() % 3.0;
}

fn roll(t: f64) -> Pose {
    Pose::default().with(|p| {
        let turned = TAU * t;
        let ears = (0.5 + 0.5 * (turned - 130.0 * DEG).cos()).powf(1.5);
        (p.root.pivot_y, p.root.pitch, p.root.y) = (22.0, turned, 2.0 * ears);
        (p.pelvis.y, p.pelvis.z) = (18.0, -10.0);
        (p.chest.y, p.chest.z) = (26.0, 0.0);
        (p.head.y, p.head.z, p.head.pitch) = (21.0, 14.0, 32.0 * DEG);
        for (leg, x, y, z) in [(FL, 7.0, 3.0, 6.0), (FR, -7.0, 3.0, 6.0), (BL, 9.0, 2.0, -2.0), (BR, -9.0, 2.0, -2.0)] {
            p.legs[leg] = Leg { x, y, z, curl: 1.0 };
        }
        (p.tail.lift, p.tail.curl_up, p.tail.ground) = (-115.0 * DEG, -120.0 * DEG, 0.0);
        p.ears[0].pitch = (10.0 + 85.0 * ears) * DEG;
        p.ears[1].pitch = p.ears[0].pitch;
        p.shadow.scale = 1.0 - 0.06 * ears;
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn by_name(name: &str) -> Clip {
        match name {
            "idle" => Clip::Idle,
            "walk" => Clip::Walk,
            "run" => Clip::Run,
            "sit" => Clip::Sit,
            "loading" => Clip::Loading,
            "lieDown" => Clip::LieDown,
            "sleep" => Clip::Sleep,
            "wake" => Clip::Wake,
            "pawLeft" => Clip::PawLeft,
            "pawRight" => Clip::PawRight,
            "pawBoth" => Clip::PawBoth,
            "spinFall" => Clip::SpinFall,
            "purr360" => Clip::Purr360,
            "roll" => Clip::Roll,
            other => panic!("{other}"),
        }
    }

    /// Every number of every clip, compared with the original JavaScript
    #[test]
    fn poses_match_the_original() {
        let golden: serde_json::Value = serde_json::from_str(include_str!("../tests/clips.json")).unwrap();
        for case in golden.as_array().unwrap() {
            let (name, t, extra) = (case[0].as_str().unwrap(), case[1].as_f64().unwrap(), case[2].as_f64().unwrap());
            let ours = if name == "stretch" { stretch(t, extra) } else { by_name(name).pose(t, extra) }.values();
            for (i, theirs) in case[3].as_array().unwrap().iter().enumerate() {
                let theirs = theirs.as_f64().unwrap();
                assert!(
                    (ours[i] - theirs).abs() < 2e-4,
                    "{name} at {t}, {extra}: channel {i} is {}, not {theirs}",
                    ours[i]
                );
            }
        }
    }
}
