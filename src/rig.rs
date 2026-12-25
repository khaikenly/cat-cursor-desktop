//! Turns a pose into joint positions in space. The cat's skeleton, seen from
//! 22 degrees above.

use crate::{
    math::{V3, bezier, mix, smooth, v3},
    pose::{Body, Ear, Pose, Root},
};

/// Sine and cosine of the camera's elevation (22 degrees)
pub const SE: f64 = 0.374_606_593_415_912;
pub const CE: f64 = 0.927_183_854_566_787_4;

pub const SKULL: [f64; 3] = [26.0, 20.0, 21.5];
pub const HEAD_SCALE: f64 = 0.8;
const HEAD_PULL: f64 = 0.85;
/// Upper and lower segment
const FRONT_LEG: (f64, f64) = (10.5, 10.5);
const BACK_LEG: (f64, f64) = (11.5, 11.0);
pub const TAIL_JOINTS: usize = 12;
const TAIL_LENGTH: f64 = 52.0;
pub const EAR_HEIGHT: f64 = 25.0;

const UP: V3 = v3(0.0, 1.0, 0.0);
const DOWN: V3 = v3(0.0, -1.0, 0.0);

/// Screen position (x right, y down) of a point in space
pub fn project(p: V3) -> (f64, f64) {
    (p.x, p.z * SE - p.y * CE)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LegJoints {
    pub hip: V3,
    pub knee: V3,
    pub paw: V3,
    pub foot: V3,
    pub dir: V3,
    pub front: bool,
}

impl LegJoints {
    /// Where the leg starts, inside the body
    pub fn top(&self, s: &Skeleton) -> V3 {
        self.hip.lerp(if self.front { s.chest } else { s.pelvis }, 0.22)
    }

    /// Control point that makes a curve pass the knee
    pub fn bend(&self) -> V3 {
        self.knee * 1.7 - (self.hip + self.paw) * 0.35
    }
}

pub struct Skeleton {
    pub pelvis: V3,
    pub mid: V3,
    pub chest: V3,
    pub neck: V3,
    pub head: V3,
    /// The head's right, up and forward, already scaled
    pub axes: [V3; 3],
    /// 0 when the spine is level, 1 when upright
    pub up: f64,
    pub spine_length: f64,
    pub frame: Frame,
    /// Points away from the belly
    pub back: V3,
    pub legs: [LegJoints; 4],
    pub tail: [V3; TAIL_JOINTS + 1],
    /// Left, right
    pub ear_tips: [V3; 2],
}

/// Places the whole body: turned, tilted, squashed and moved
#[derive(Clone, Copy)]
pub struct Frame {
    /// Sine and cosine
    yaw: (f64, f64),
    pitch: (f64, f64),
    roll: (f64, f64),
    /// Height of the point it tilts around
    pivot: f64,
    /// Sideways and upwards; keeps the volume
    size: (f64, f64),
    at: V3,
    lift: f64,
}

impl Frame {
    fn new(root: &Root) -> Self {
        let tall = root.squash.clamp(0.4, 2.0);
        Self {
            yaw: root.yaw.sin_cos(),
            pitch: root.pitch.sin_cos(),
            roll: root.roll.sin_cos(),
            pivot: root.pivot_y,
            size: (1.0 / tall.sqrt(), tall),
            at: v3(root.x, root.y, root.z),
            lift: 0.0,
        }
    }

    /// Turns a direction
    pub fn dir(&self, p: V3) -> V3 {
        let (s, c) = self.roll;
        let (x, y) = (p.x * c - p.y * s, p.x * s + p.y * c);
        let (s, c) = self.pitch;
        let (y, z) = (y * c - p.z * s, y * s + p.z * c);
        let (s, c) = self.yaw;
        v3(x * c + z * s, y, -x * s + z * c)
    }

    /// Turns and squashes an extent
    pub fn extent(&self, p: V3) -> V3 {
        let (wide, tall) = self.size;
        self.dir(v3(p.x * wide, p.y * tall, p.z * wide))
    }

    fn point(&self, p: V3) -> V3 {
        let (wide, tall) = self.size;
        let q = self.dir(v3(p.x * wide, p.y * tall - self.pivot, p.z * wide));
        q + self.at + v3(0.0, self.pivot + self.lift, 0.0)
    }
}

impl Skeleton {
    pub fn head_point(&self, x: f64, y: f64, z: f64) -> V3 {
        self.head + self.axes[0] * x + self.axes[1] * y + self.axes[2] * z
    }
}

pub fn tail_radius(joint: f64) -> f64 {
    mix(4.5, 1.7, (joint / TAIL_JOINTS as f64).powf(0.9))
}

pub fn solve(p: &Pose) -> Skeleton {
    let mut frame = Frame::new(&p.root);
    let pelvis = v3(p.pelvis.x, p.pelvis.y, p.pelvis.z);
    let chest = v3(p.chest.x, p.chest.y, p.chest.z);
    let along = chest - pelvis;
    let spine = along.unit();
    let length = along.len();
    let up = smooth(spine.y, 0.05, 0.85);
    let forward = v3(along.x, 0.0, along.z.max(-6.0) + 9.0 + 6.0 * up).unit();
    let side = v3(forward.z, 0.0, -forward.x);

    // Where a leg joins the body
    let hip = |body: &Body, at: V3, sign: f64, out: f64, down: f64, ahead: f64| {
        let (s, c) = body.roll.sin_cos();
        let (across, below) = (sign * out, -down);
        let (across, below) = (across * c - below * s, across * s + below * c);
        v3(at.x, at.y + below, at.z) + side * across + forward * ahead
    };

    let back = v3(-forward.x * up, 1.0 - up, -forward.z * up).without(spine).unit_or(UP);
    let arch = (1.5 + (28.0 - length) * 0.35).clamp(-2.0, 7.0);
    let mid = pelvis.lerp(chest, 0.5) + back * arch;
    let floor = p.root.y;
    frame.lift = (8.0 - (frame.point(pelvis).y.min(frame.point(chest).y) - floor)).max(0.0);

    let (yaw_sin, yaw_cos) = p.head.yaw.sin_cos();
    let (pitch_sin, pitch_cos) = p.head.pitch.sin_cos();
    let (roll_sin, roll_cos) = p.head.roll.sin_cos();
    let head_axis = |x: f64, y: f64, z: f64| {
        let (x, y) = (x * roll_cos - y * roll_sin, x * roll_sin + y * roll_cos);
        let (y, z) = (y * pitch_cos - z * pitch_sin, y * pitch_sin + z * pitch_cos);
        frame.extent(v3(x * yaw_cos + z * yaw_sin, y, -x * yaw_sin + z * yaw_cos))
    };
    let axes = [head_axis(HEAD_SCALE, 0.0, 0.0), head_axis(0.0, HEAD_SCALE, 0.0), head_axis(0.0, 0.0, HEAD_SCALE)];
    let mut head = frame.point(chest.lerp(v3(p.head.x, p.head.y, p.head.z), HEAD_PULL));
    // Keep the chin off the floor
    let half = v3(axes[0].y * SKULL[0], axes[1].y * SKULL[1], axes[2].y * SKULL[2]).len();
    head.y += (half - (head.y - floor)).max(0.0);

    let legs = std::array::from_fn(|i| {
        let foot = p.legs[i];
        let front = i < 2;
        let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
        let hip = if front {
            hip(&p.chest, chest, sign, 8.6, 5.0 + up, 1.0 + 9.5 * up)
        } else {
            hip(&p.pelvis, pelvis, sign, 9.2 + 2.0 * up, 5.0 - 4.0 * up, 2.5 * up)
        };
        let raised = smooth(foot.y, 4.0, 16.0);
        let flat = (v3(0.1 * sign, 0.0, 1.0) + forward * 0.6).unit();
        let ankle = v3(foot.x, foot.y + 4.6, foot.z);
        let down = (ankle - hip).unit_or(DOWN);
        let bend = down.cross(side) * if front { -1.0 } else { 1.0 };
        let twist = 0.7 * if front { -1.0 } else { 1.0 } * down.dot(side).powi(2);
        let bend = bend + if front { UP } else { forward } * twist + side * (0.28 * sign);
        let (knee, paw) = two_bones(hip, ankle, if front { FRONT_LEG } else { BACK_LEG }, bend);
        let shin = ((paw - knee).unit_or(DOWN) + forward * if front { 0.9 } else { 0.0 }).unit();
        let dir = flat.lerp(shin, raised * 0.85).unit_or(flat);
        let dir = dir.lerp(v3(0.0, -1.0, -0.25), foot.curl.clamp(0.0, 1.0) * 0.8).unit_or(flat);
        let mut toe = paw + dir * 1.8;
        toe.y -= 0.2;
        LegJoints {
            hip: frame.point(hip),
            knee: frame.point(knee),
            paw: frame.point(paw),
            foot: frame.point(toe),
            dir,
            front,
        }
    });

    let tail_root = pelvis + spine * (-9.0 - up) + forward * (-3.0 - 7.0 * up) + back * (3.0 * (1.0 - up));
    let mut s = Skeleton {
        pelvis: frame.point(pelvis),
        mid: frame.point(mid),
        chest: frame.point(chest),
        neck: frame.point(chest + spine * 6.0),
        head,
        axes,
        up,
        spine_length: length,
        frame,
        back: frame.dir(back),
        legs,
        tail: tail(p, &frame, forward, frame.point(tail_root)),
        ear_tips: [V3::default(); 2],
    };
    for (i, sign) in [1.0, -1.0].into_iter().enumerate() {
        let tip = ear_slice(sign, &p.ears[i], 0.0).at;
        s.ear_tips[i] = s.head_point(tip.x, tip.y, tip.z);
    }
    s
}

/// Bends a limb of two bones so it reaches from `from` to `to`; returns the
/// joint and the end
fn two_bones(from: V3, to: V3, (mut upper, mut lower): (f64, f64), bend: V3) -> (V3, V3) {
    let mut end = to;
    let mut line = to - from;
    let mut distance = line.len();
    let reach = (upper + lower) * 0.985;
    if distance > reach {
        let stretch = (distance / reach).min(1.7);
        upper *= stretch;
        lower *= stretch;
        if distance > reach * 1.7 {
            end = from + line * (reach * 1.7 / distance);
            line = end - from;
            distance = reach * 1.7;
        }
    }
    let dir = line.unit_or(DOWN);
    let d = distance.max((upper - lower).abs() + 0.5);
    let mut out = bend.without(dir);
    if out.len() < 0.05 {
        out = UP.without(dir);
    }
    let along = ((upper * upper - lower * lower + d * d) / (2.0 * d)).clamp(-upper, upper);
    let height = (upper * upper - along * along).max(0.0).sqrt();
    (from + dir * along + out.unit_or(UP) * height, end)
}

fn tail(p: &Pose, frame: &Frame, forward: V3, root: V3) -> [V3; TAIL_JOINTS + 1] {
    let segment = TAIL_LENGTH / TAIL_JOINTS as f64;
    let (lift_sin, lift_cos) = p.tail.lift.sin_cos();
    let swing = |v: V3| frame.dir(v.rotate(UP, -p.tail.side));
    let mut dir = swing(v3(-forward.x * lift_cos, lift_sin, -forward.z * lift_cos));
    let mut normal = swing(v3(forward.x * lift_sin, lift_cos, forward.z * lift_sin));
    let away = swing(v3(-forward.x, 0.0, -forward.z));
    let flat = away.x.hypot(away.z);
    let mut ground = if flat > 0.05 { (away.x / flat, away.z / flat) } else { (0.0, 1.0) };

    let on_floor = p.tail.ground.clamp(0.0, 1.0);
    let mut joints = [V3::default(); TAIL_JOINTS + 1];
    joints[0] = v3(root.x, root.y.max(mix(root.y, p.root.y + tail_radius(0.0), on_floor)), root.z);
    let (up_sin, up_cos) = (p.tail.curl_up / TAIL_JOINTS as f64).sin_cos();
    let mut wave = 0.0;
    for i in 1..=TAIL_JOINTS {
        let along = i as f64 / TAIL_JOINTS as f64;
        let next_wave = p.tail.wave * (p.tail.phase - 3.6 * along).sin() * (0.15 + 0.85 * along);
        let side_step = p.tail.curl_side / TAIL_JOINTS as f64 + (next_wave - wave);
        wave = next_wave;
        let turned = (dir + normal.cross(dir) * -side_step.clamp(-1.2, 1.2).tan()).unit();
        let bent = turned * up_cos + normal * up_sin;
        normal = (normal + turned * (-up_sin / up_cos.max(0.2))).unit();
        dir = bent.unit();
        normal = normal.without(dir).unit();
        let previous = joints[i - 1];
        let mut next = previous + dir * segment;
        let floor = p.root.y + tail_radius(i as f64);
        if on_floor > 0.0 && next.y < floor {
            // Lay the tail along the floor
            let (free, free_normal) = (next, normal);
            let press = ((floor - next.y) / segment).min(1.0);
            let height = mix(next.y, floor, on_floor);
            let rise = (height - previous.y).clamp(-segment, segment);
            let run = (segment * segment - rise * rise).max(0.05).sqrt();
            let push = (0.45 - (dir.x * ground.0 + dir.z * ground.1)).max(0.0);
            let (x, z) = (dir.x + ground.0 * push, dir.z + ground.1 * push);
            let l = x.hypot(z);
            next = v3(previous.x + x / l * run, height, previous.z + z / l * run);
            dir = (next - previous).unit();
            normal = (normal + UP * (3.0 * press * on_floor)).without(dir).unit_or(UP);
            if on_floor < 1.0 {
                next = free.lerp(next, on_floor);
                dir = (next - previous).unit();
                normal = free_normal.lerp(normal, on_floor).without(dir).unit_or(free_normal);
            }
        }
        let flat = dir.x.hypot(dir.z);
        let (x, z) = (ground.0 * (1.0 - flat) + dir.x, ground.1 * (1.0 - flat) + dir.z);
        let l = x.hypot(z);
        let l = if l == 0.0 { 1.0 } else { l };
        ground = (x / l, z / l);
        joints[i] = next;
    }
    joints
}

/// A slice through an ear, in head coordinates
pub struct EarSlice {
    pub at: V3,
    pub half_width: f64,
    pub thickness: f64,
    pub pitch: f64,
    pub splay: f64,
}

/// `down` is the distance below the ear's tip; `sign` is 1 for the left ear
pub fn ear_slice(sign: f64, ear: &Ear, down: f64) -> EarSlice {
    let flare = |size: f64, power: f64| 1.0 + size * (1.0 - (1.0 - (down / 34.0).min(1.0)).powf(power)).powf(0.86);
    let (outer, inner, thickness) = (flare(10.4, 1.9), flare(12.5, 1.6), flare(9.5, 1.5));
    // The base stays attached while the tip moves
    let follow = smooth(-down, -34.0, -10.0);
    let (pitch, splay) = (-ear.pitch * follow, -ear.splay * follow);
    let base = v3(15.0, 13.0, -2.0);
    let (x, y, z) = (15.5 + (outer - inner) / 2.0 - base.x, 41.0 - down - base.y, -2.5 + 0.06 * down - base.z);
    let (s, c) = pitch.sin_cos();
    let (y, z) = (y * c - z * s, y * s + z * c);
    let (s, c) = splay.sin_cos();
    let (x, y) = (x * c - y * s, x * s + y * c);
    EarSlice {
        at: v3(sign * (base.x + x), base.y + y, base.z + z),
        half_width: (outer + inner) / 2.0,
        thickness,
        pitch,
        splay: sign * splay,
    }
}

/// A point on the spine, `t` from pelvis to chest
pub fn spine_at(s: &Skeleton, t: f64) -> V3 {
    bezier(s.pelvis, s.mid, s.chest, t)
}
