//! The cat's behaviour: it keeps its front paws at the mouse and reacts to
//! clicks, scrolling, shaking and rest. A port of the original's
//! CatController.
//!
//! Positions are on the floor, in cat units: x to the right, z towards the
//! viewer. The mouse is in page pixels, times are in seconds.

use std::{
    collections::VecDeque,
    f64::consts::{FRAC_PI_4, PI, TAU},
    sync::LazyLock,
};

use crate::{
    clips::{self, Clip},
    math::{fract, mix, smooth, wrap},
    pose::{self, BL, BR, CHANNELS, FL, FR, Pose, Values},
    rig::SE,
    shake::{self, Reading, Shake},
};

/// How far in front of the cat's middle its paws land
pub const REACH: f64 = clips::PAW_Z + 1.8;
const START_YAW: f64 = -FRAC_PI_4;
/// Where it looks while it eats: it stands beside the bowl, which stays in
/// sight, and still shows its face
pub const EAT_YAW: f64 = -1.15;
const WALK_ON: f64 = 20.0;
/// Pause after a trick before the next one
const COOLDOWN: f64 = 1.2;
const LONGEST_JUMP: f64 = 150.0;

/// Squeezes vertical speed to how fast it looks on the tilted floor
static SQUEEZE: LazyLock<f64> = LazyLock::new(|| SE.powf(0.62));

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Floor {
    x: f64,
    z: f64,
}

impl Floor {
    fn len(self) -> f64 {
        self.x.hypot(self.z)
    }

    /// Length as it looks on screen
    fn seen(self) -> f64 {
        self.x.hypot(self.z * *SQUEEZE)
    }

    fn minus(self, o: Self) -> Self {
        Self { x: self.x - o.x, z: self.z - o.z }
    }

    fn lerp(self, o: Self, t: f64) -> Self {
        Self { x: mix(self.x, o.x, t), z: mix(self.z, o.z, t) }
    }

    fn shift(&mut self, by: Self) {
        self.x += by.x;
        self.z += by.z;
    }

    fn at_most(self, limit: f64) -> Self {
        let l = self.len();
        if l > limit { Self { x: self.x * limit / l, z: self.z * limit / l } } else { self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Both,
}

impl Side {
    fn clip(self) -> Clip {
        match self {
            Self::Left => Clip::PawLeft,
            Self::Right => Clip::PawRight,
            Self::Both => Clip::PawBoth,
        }
    }

    fn legs(self) -> &'static [usize] {
        match self {
            Self::Left => &[FL],
            Self::Right => &[FR],
            Self::Both => &[FL, FR],
        }
    }
}

/// What the cat looks like it's doing
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Doing(Clip),
    /// Holding something
    Stretch,
    Meow,
    Eat,
    /// Enjoys being stroked
    Petted,
}

/// A mouse position in page pixels
#[derive(Clone, Copy)]
struct Sample {
    x: f64,
    y: f64,
    at: f64,
}

/// A quick run to a mouse that jumped away
struct Dash {
    speed: f64,
    max: f64,
}

/// Turning on the spot
struct Turn {
    to: f64,
    speed: f64,
}

/// The main animation. `Clip::Idle` means the gait decides.
struct Action {
    clip: Clip,
    t: f64,
    /// Waking up slowly, with a stretch
    full: bool,
    /// Where a purring cat turns, how long the strokes were, and for how long
    /// the mouse has been away
    home: Floor,
    stroke: f64,
    far: f64,
    /// Rolling: turns per second and turns so far
    rate: f64,
    turned: f64,
}

impl Action {
    fn new(clip: Clip, t: f64) -> Self {
        Self { clip, t, full: false, home: Floor::default(), stroke: 0.0, far: 0.0, rate: 0.0, turned: 0.0 }
    }

    fn is_trick(&self) -> bool {
        is_trick(self.clip)
    }

    fn is_resting(&self) -> bool {
        matches!(self.clip, Clip::Sit | Clip::LieDown | Clip::Sleep)
    }
}

fn is_trick(clip: Clip) -> bool {
    matches!(clip, Clip::SpinFall | Clip::Purr360)
}

/// Fades from the pose shown when a clip changed
struct Blend {
    seconds: f64,
    elapsed: f64,
    fresh: bool,
    offset: Values,
    speed: Values,
}

struct Paw {
    side: Side,
    t: f64,
    hit: bool,
    /// Just hit, to report it
    now: bool,
    at: Floor,
    chained: bool,
    /// 0 when standing, 1 when walking
    moving: Option<f64>,
}

/// Eating from a bowl
#[derive(Default)]
struct Meal {
    on: bool,
    /// How far the head is down
    strength: f64,
    clock: f64,
}

/// Being stroked
#[derive(Default)]
struct Petted {
    /// There's a hand on it, which may only rest or pass by
    touched: bool,
    on: bool,
    strength: f64,
    clock: f64,
    /// Where the hand is, from -1 on the left of the screen to 1
    side: f64,
}

struct Meow {
    t: f64,
    clock: f64,
    loud: f64,
    /// How loud it's becoming
    to: f64,
}

#[derive(Clone, Copy)]
struct Grab {
    on: bool,
    strength: f64,
    height: f64,
    /// Lowers the mouse point to what is held, in page pixels
    lower: f64,
    lowered: f64,
    t: f64,
    at: Floor,
}

/// Rolling while the wheel turns
#[derive(Default)]
struct Scroll {
    pending: f64,
    way: f64,
    rate: f64,
    until: f64,
}

#[derive(Clone, Copy, Default)]
struct Foot {
    /// Where it stands
    at: Floor,
    y: f64,
    /// How far that is from where the pose wants it
    off: Floor,
    lift: f64,
    curl: f64,
    down: bool,
    step: Option<Step>,
}

#[derive(Clone, Copy)]
struct Step {
    from: Floor,
    to: Option<Floor>,
    progress: f64,
    seconds: f64,
    height: f64,
}

/// Body parts lag behind and overshoot
#[derive(Default)]
struct Sway {
    speed: Floor,
    follow: Floor,
    pull: Floor,
    tail: f64,
    tail_speed: f64,
    head_yaw: f64,
    look_x: f64,
    look_y: f64,
    strength: f64,
}

struct GaitFacts {
    stride: f64,
    /// Middle of each foot's range
    middle: [f64; 4],
    /// How far through a leap, at 72 moments of the stride
    air: [Option<f64>; 72],
}

/// Things about the clips the behaviour depends on
struct Facts {
    /// When lying down starts from sitting
    sit_at: f64,
    /// When waking up is done standing up
    rise_at: f64,
    walk: GaitFacts,
    run: GaitFacts,
}

static FACTS: LazyLock<Facts> = LazyLock::new(|| {
    let sit = Clip::Sit.pose(0.0, 0.0).values();
    let distance = |t: f64| -> f64 {
        let p = Clip::LieDown.pose(t, 0.0).values();
        // Positions of pelvis, chest and head
        [8, 9, 10, 12, 13, 14, 16, 17, 18].iter().map(|&i| (p[i] - sit[i]).powi(2)).sum()
    };
    let standing = Clip::Idle.pose(0.0, 0.0).pelvis.y;
    let steps = |n: i32, by: f64| (0..=n).map(move |i| f64::from(i) * by);
    Facts {
        sit_at: best(steps(80, 0.6 / 80.0), distance),
        rise_at: steps(100, 0.01).find(|t| Clip::Wake.pose(*t, 0.0).pelvis.y > 0.8 * standing).unwrap_or(0.35),
        walk: gait_facts(Clip::Walk, clips::WALK_STRIDE),
        run: gait_facts(Clip::Run, clips::RUN_STRIDE),
    }
});

/// The first value with the lowest cost
fn best(values: impl Iterator<Item = f64>, cost: impl Fn(f64) -> f64) -> f64 {
    values.map(|v| (v, cost(v))).reduce(|a, b| if b.1 < a.1 { b } else { a }).map_or(0.0, |(v, _)| v)
}

fn gait_facts(clip: Clip, stride: f64) -> GaitFacts {
    const N: usize = 72;
    let poses: [Pose; N] = std::array::from_fn(|i| clip.pose(i as f64 / N as f64, 0.0));
    let flying = poses.map(|p| p.legs.iter().all(|l| l.y > 0.4));
    GaitFacts {
        stride,
        middle: std::array::from_fn(|leg| {
            let z = || poses.iter().map(|p| p.legs[leg].z);
            (z().fold(f64::MAX, f64::min) + z().fold(f64::MIN, f64::max)) / 2.0
        }),
        air: std::array::from_fn(|i| {
            flying[i].then(|| {
                let before = (1..N).take_while(|k| flying[(i + N - k) % N]).count() as f64;
                let after = (1..N).take_while(|k| flying[(i + k) % N]).count() as f64;
                (before + 0.5) / (before + after + 1.0)
            })
        }),
    }
}

pub struct Cat {
    /// Page pixels per cat unit
    scale: f64,
    width: f64,
    height: f64,
    /// Windows' animation effects are off
    reduced_motion: bool,
    now: f64,

    mouse: Sample,
    mouse_known: bool,
    history: VecDeque<Sample>,
    /// Where the mouse last counted as moving, for how long it's been still,
    /// and how far it must move to count
    rest: (f64, f64),
    still: f64,
    ignore: f64,

    shake: Shake,
    reading: Reading,
    shaken_at: f64,
    /// Ready for the next trick
    armed: bool,
    trick: Option<Clip>,
    /// The current shaking already caused a trick
    tricked: bool,
    no_trick_until: f64,
    no_purr_until: f64,
    /// While the mouse shakes, the cat stays around its middle
    hold: f64,
    hold_at: Floor,

    target: Floor,
    at: Floor,
    velocity: Floor,
    yaw: f64,
    turning: f64,
    heading: f64,
    turn_way: f64,
    turn: Option<Turn>,
    dash: Option<Dash>,
    /// Walking backwards: distance so far, side it swerves to, and whether it
    /// gave up and turns round
    backing: f64,
    swerve: f64,
    turning_round: bool,

    speed: f64,
    /// Idle, Walk or Run
    gait: Clip,
    slow_for: f64,
    fast_for: f64,
    idle_phase: f64,
    walk_phase: f64,
    /// Legs can't keep up, so the feet slide
    slide: f64,
    leap: f64,
    hop: f64,

    action: Action,
    loading: bool,
    /// Stays sitting instead of falling asleep
    keep_awake: bool,
    spinner: f64,
    spinner_clock: f64,
    paw: Option<Paw>,
    paw_queue: Vec<Side>,
    /// Presses waiting for a dash to arrive
    waiting: Option<Vec<Side>>,
    grab: Option<Grab>,
    meow: Option<Meow>,
    meal: Meal,
    petted: Petted,
    scroll: Scroll,

    shown: Values,
    shown_before: Values,
    last_dt: f64,
    blend: Option<Blend>,
    fx_phase: f64,
    eye_phase: f64,
    feet: Option<[Foot; 4]>,
    sway: Sway,
    state: State,
}

/// What the front paws hold
#[derive(Clone, Copy)]
pub struct Grip {
    /// Page pixels
    pub x: f64,
    pub y: f64,
    pub strength: f64,
}

/// Where and how to draw the cat; positions in page pixels
pub struct Placed {
    pub pose: Pose,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub state: State,
    /// The state before, when it changed this time
    pub previous: Option<State>,
    pub mouse: (f64, f64),
    /// Between the paws and the mouse
    pub away: f64,
    pub grip: Option<Grip>,
    pub hit: Option<Side>,
}

/// Smoothing that doesn't depend on the frame rate
fn ease(dt: f64, time: f64) -> f64 {
    1.0 - (-dt / time).exp()
}

fn soft_limit(x: f64, limit: f64) -> f64 {
    limit * (x / limit).tanh()
}

/// `Math.sign`
fn sign(x: f64) -> f64 {
    if x == 0.0 { 0.0 } else { x.signum() }
}

impl Cat {
    /// `scale` is page pixels per cat unit
    pub fn new(x: f64, y: f64, scale: f64, reduced_motion: bool) -> Self {
        let target = Floor { x: x / scale, z: y / (scale * SE) };
        let (s, c) = START_YAW.sin_cos();
        let shown = Clip::Idle.pose(0.0, 0.0).values();
        const NEVER: f64 = f64::NEG_INFINITY;
        Self {
            scale,
            width: f64::INFINITY,
            height: f64::INFINITY,
            reduced_motion,
            now: 0.0,
            mouse: Sample { x, y, at: NEVER },
            mouse_known: false,
            history: VecDeque::new(),
            rest: (x, y),
            still: 0.0,
            ignore: 0.0,
            shake: Shake::default(),
            reading: Reading::default(),
            shaken_at: NEVER,
            armed: true,
            trick: None,
            tricked: false,
            no_trick_until: NEVER,
            no_purr_until: NEVER,
            hold: 0.0,
            hold_at: Floor::default(),
            target,
            at: Floor { x: target.x - REACH * s, z: target.z - REACH * c },
            velocity: Floor::default(),
            yaw: START_YAW,
            turning: 0.0,
            heading: START_YAW,
            turn_way: 0.0,
            turn: None,
            dash: None,
            backing: 0.0,
            swerve: 0.0,
            turning_round: false,
            speed: 0.0,
            gait: Clip::Idle,
            slow_for: 0.0,
            fast_for: 0.0,
            idle_phase: 0.0,
            walk_phase: 0.0,
            slide: 0.0,
            leap: 0.0,
            hop: 0.0,
            action: Action::new(Clip::Idle, 0.0),
            loading: false,
            keep_awake: false,
            spinner: 0.0,
            spinner_clock: 0.0,
            paw: None,
            paw_queue: Vec::new(),
            waiting: None,
            grab: None,
            meow: None,
            meal: Meal::default(),
            petted: Petted::default(),
            scroll: Scroll { way: 1.0, until: NEVER, ..Default::default() },
            shown,
            shown_before: shown,
            last_dt: 1.0 / 60.0,
            blend: None,
            fx_phase: 0.0,
            eye_phase: 0.0,
            feet: None,
            sway: Sway { strength: 1.0, ..Default::default() },
            state: State::Doing(Clip::Idle),
        }
    }

    fn on_floor(&self, x: f64, y: f64) -> Floor {
        Floor { x: x / self.scale, z: y / (self.scale * SE) }
    }

    // Input

    pub fn mouse_moved(&mut self, x: f64, y: f64, at: f64) {
        let (x, y) = (x.clamp(0.0, self.width), y.clamp(0.0, self.height));
        let far = (x - self.mouse.x).hypot(y - self.mouse.y) > LONGEST_JUMP;
        let jumped = far && (at - self.mouse.at > 0.07 || !self.mouse_known);
        self.mouse = Sample { x, y, at: at.max(self.mouse.at) };
        self.mouse_known = true;
        if jumped {
            self.start_dash();
            self.shake.reset();
            self.history.clear();
        }
        self.history.push_back(self.mouse);
        // One older sample than the 50 ms the speed needs
        while self.history.len() > 2 && self.history[1].at < self.mouse.at - 0.05 {
            self.history.pop_front();
        }
        if !jumped && self.shake.add(x, y, self.mouse.at) {
            self.read_shake(self.mouse.at);
        }
    }

    fn read_shake(&mut self, at: f64) {
        self.reading = self.shake.read(at);
        if self.reading.strokes >= 2 {
            self.shaken_at = at;
        }
        let Some(kind) = self.reading.kind else { return };
        let gentle = kind == shake::Kind::Gentle;
        if self.action.clip == Clip::SpinFall
            || self.grab.is_some()
            || !self.armed
            || at < self.no_trick_until
            || (gentle && (self.tricked || at < self.no_purr_until || self.action.clip == Clip::Purr360))
        {
            return;
        }
        self.trick = Some(if gentle { Clip::Purr360 } else { Clip::SpinFall });
        self.armed = false;
    }

    /// Page pixels scrolled
    pub fn scrolled(&mut self, dx: f64, dy: f64, at: f64) {
        let by = if dy.abs() >= dx.abs() { dy } else { dx };
        if by != 0.0 {
            self.scroll.pending += by.clamp(-600.0, 600.0);
            self.scroll.way = by.signum();
            self.scroll.until = self.scroll.until.max(at.min(self.now + 0.1) + 0.16);
        }
    }

    pub fn press(&mut self, side: Side, x: f64, y: f64, at: f64) {
        self.mouse_moved(x, y, at);
        self.still = 0.0;
        self.rest = (self.mouse.x, self.mouse.y);
        self.ignore = 0.0;
        if self.action.clip == Clip::SpinFall || self.grab.is_some_and(|g| g.on) {
            return;
        }
        if let Some(waiting) = &mut self.waiting {
            waiting.push(side);
            if waiting.len() > 3 {
                waiting.remove(0);
            }
        } else if self.dash.is_some() {
            self.get_going(true);
            self.waiting = Some(vec![side]);
        } else {
            self.swat(side);
        }
    }

    fn swat(&mut self, side: Side) {
        if self.action.clip == Clip::Purr360 {
            self.start(Clip::Idle, 0.12, 0.0);
        }
        if self.action.is_resting() || matches!(self.action.clip, Clip::Wake | Clip::Loading | Clip::Roll) {
            self.stand(0.13);
        }
        if self.paw.is_none() {
            self.paw = Some(Paw::new(side, 0.0, false));
            self.paw_queue.clear();
        } else if self.paw_queue.len() < 3 {
            self.paw_queue.push(side);
        } else {
            self.paw_queue[2] = side;
        }
    }

    /// Holds something `height` above the floor, `lower` page pixels below the
    /// mouse. False when the cat is busy falling over.
    pub fn grab(&mut self, height: f64, lower: f64) -> bool {
        if self.action.clip == Clip::SpinFall {
            return false;
        }
        self.turn = None;
        self.waiting = None;
        self.paw = None;
        self.paw_queue.clear();
        self.ignore = 0.0;
        if self.action.clip != Clip::Idle {
            self.stand(0.16);
        }
        let before = self.grab;
        self.grab = Some(Grab {
            on: true,
            strength: before.map_or(0.0, |g| g.strength),
            height,
            lower,
            lowered: before.map_or(0.0, |g| g.lowered),
            t: before.map_or(0.0, |g| g.t),
            at: Floor::default(),
        });
        true
    }

    pub fn drop(&mut self) {
        if let Some(grab) = &mut self.grab {
            grab.on = false;
        }
    }

    /// `loud` is from 0 to 1. False when the cat is busy falling over.
    pub fn meow(&mut self, loud: f64) -> bool {
        if self.action.clip == Clip::SpinFall {
            return false;
        }
        self.notice_mouse();
        self.ignore = 0.0;
        if matches!(self.action.clip, Clip::LieDown | Clip::Sleep | Clip::Wake) {
            self.stand(0.16);
        }
        let Some(meow) = &mut self.meow else {
            self.meow = Some(Meow { t: 0.0, clock: 0.0, loud, to: loud });
            return true;
        };
        meow.to = loud;
        if meow.t > clips::MEOW_DOWN {
            // Open the mouth again from where it is
            let now = clips::meow_at(meow.t);
            let (mut from, mut to) = (0.05, clips::MEOW_UP);
            for _ in 0..12 {
                let middle = (from + to) / 2.0;
                if clips::meow_at(middle) < now { from = middle } else { to = middle }
            }
            meow.t = from;
        } else {
            meow.t = meow.t.min(clips::MEOW_UP);
        }
        true
    }

    pub fn set_loading(&mut self, on: bool) {
        self.loading = on;
    }

    // Not in the original: for the island, where nobody moves the mouse

    pub fn keep_awake(&mut self, on: bool) {
        self.keep_awake = on;
    }

    /// Falls over or purrs without the mouse being shaken
    pub fn do_trick(&mut self, clip: Clip) {
        if self.grab.is_none() {
            self.trick = Some(clip);
        }
    }

    /// Puts its head down in front of the paws and eats
    pub fn eat(&mut self, on: bool) {
        if on && self.action.is_resting() {
            self.stand(0.16);
        }
        if on {
            // The bowl is straight ahead when it looks this way
            self.turn = Some(Turn { to: EAT_YAW, speed: 120.0 / REACH });
        }
        self.meal.on = on;
    }

    /// Turns until it looks this way, with its paws where they are
    pub fn face(&mut self, yaw: f64) {
        self.turn = Some(Turn { to: yaw, speed: 120.0 / REACH });
    }

    /// Holds still under a hand while it's `touched`, and enjoys one on this
    /// side of its head, from -1 to 1
    pub fn pet(&mut self, touched: bool, side: Option<f64>) {
        (self.petted.touched, self.petted.on) = (touched, side.is_some());
        if let Some(side) = side {
            self.petted.side = side;
        }
    }

    /// The point it follows, in page pixels
    pub fn mouse(&self) -> (f64, f64) {
        (self.mouse.x, self.mouse.y)
    }

    pub fn set_bounds(&mut self, width: f64, height: f64) {
        (self.width, self.height) = (width, height);
        let (x, y) = (self.mouse.x.clamp(0.0, width), self.mouse.y.clamp(0.0, height));
        if (x, y) != (self.mouse.x, self.mouse.y) {
            (self.mouse.x, self.mouse.y) = (x, y);
            self.history.clear();
            self.shake.reset();
            self.start_dash();
        }
    }

    pub fn set_reduced_motion(&mut self, on: bool) {
        if self.reduced_motion != on {
            self.reduced_motion = on;
            self.start_blend(0.15);
        }
    }

    /// Changes the size around the mouse
    pub fn set_scale(&mut self, scale: f64) {
        if scale == self.scale {
            return;
        }
        let before = self.on_floor(self.mouse.x, self.mouse.y);
        self.scale = scale;
        let by = self.on_floor(self.mouse.x, self.mouse.y).minus(before);
        for p in [&mut self.at, &mut self.target, &mut self.hold_at, &mut self.action.home] {
            p.shift(by);
        }
        if let Some(grab) = &mut self.grab {
            grab.at.shift(by);
        }
        if let Some(paw) = &mut self.paw {
            paw.at.shift(by);
        }
        for foot in self.feet.iter_mut().flatten() {
            foot.at.shift(by);
            if let Some(step) = &mut foot.step {
                step.from.shift(by);
                if let Some(to) = &mut step.to {
                    to.shift(by);
                }
            }
        }
    }

    // Changing what it does

    fn start_dash(&mut self) {
        let away = self.on_floor(self.mouse.x, self.mouse.y).minus(self.at).len() - REACH;
        self.dash = Some(Dash { speed: 0.0, max: (away / 0.3).clamp(500.0, 9000.0) });
    }

    fn start_blend(&mut self, seconds: f64) {
        self.blend =
            Some(Blend { seconds, elapsed: 0.0, fresh: true, offset: [0.0; CHANNELS], speed: [0.0; CHANNELS] });
    }

    fn start(&mut self, clip: Clip, fade: f64, t: f64) {
        if self.action.is_trick() || self.action.clip == Clip::LieDown {
            // These clips turn the body: carry on from where it faces
            let turned = std::mem::take(&mut self.shown[pose::ROOT_YAW]);
            self.shown_before[pose::ROOT_YAW] -= turned;
            self.yaw = wrap(self.yaw + turned);
            self.heading = wrap(self.heading + turned);
            self.turning = 0.0;
        }
        self.action = Action::new(clip, t);
        self.start_blend(fade);
    }

    fn stand(&mut self, fade: f64) {
        self.start(Clip::Idle, fade, 0.0);
        self.gait = Clip::Idle;
        self.idle_phase = 0.0;
    }

    /// The mouse counts as resting here from now on
    fn notice_mouse(&mut self) {
        self.still = 0.0;
        self.rest = (self.mouse.x, self.mouse.y);
    }

    /// Stops resting, quickly if there's a hurry
    fn get_going(&mut self, hurry: bool) {
        match self.action.clip {
            Clip::Sit | Clip::Loading | Clip::Roll => self.stand(0.17),
            Clip::LieDown if self.action.t < FACTS.sit_at + 0.12 => self.stand(0.17),
            Clip::Purr360 => self.stand(0.14),
            Clip::LieDown | Clip::Sleep => {
                self.start(Clip::Wake, if self.action.clip == Clip::Sleep { 0.05 } else { 0.12 }, 0.0);
                self.action.full = !hurry;
                if hurry && !self.reduced_motion {
                    self.hop = 1.0;
                }
            }
            Clip::Wake if hurry && self.action.full => {
                if self.action.t > FACTS.rise_at {
                    self.stand(0.16);
                } else {
                    self.action.full = false;
                }
            }
            _ => {}
        }
    }

    /// Mouse speed over the last 50 ms, in page pixels per second
    fn mouse_speed(&self) -> (f64, f64) {
        const WINDOW: f64 = 0.05;
        let Some(last) = self.history.back().filter(|_| self.history.len() > 1) else { return (0.0, 0.0) };
        let from = self.now.max(last.at) - WINDOW;
        let i = self.history.iter().rposition(|s| s.at <= from).unwrap_or(0);
        let mut start = self.history[i];
        if start.at < from
            && let Some(next) = self.history.get(i + 1)
        {
            let gap = next.at - start.at;
            let t = ((from - start.at) / gap.max(0.001)).clamp(0.0, 1.0);
            start = if gap > 0.12 {
                *next
            } else {
                Sample { x: mix(start.x, next.x, t), y: mix(start.y, next.y, t), at: from }
            };
        }
        ((last.x - start.x) / WINDOW, (last.y - start.y) / WINDOW)
    }

    /// The nearest direction that shows the cat's face and keeps it on screen
    fn resting_yaw(&self) -> f64 {
        const FROM: f64 = -1.35;
        const TO: f64 = -0.5;
        let now = wrap(self.yaw);
        let paws = self.on_floor(self.mouse.x, self.mouse.y);
        let off_screen = |yaw: f64| {
            let x = paws.x - REACH * yaw.sin();
            let y = (paws.z - REACH * yaw.cos()) * self.scale * SE;
            let edge = (20.0 - x).max(x - (self.width / self.scale - 20.0)).max(0.0);
            0.06 * edge + if y > 60.0 * self.scale && y < self.height { 0.0 } else { 50.0 }
        };
        if now > FROM && now < TO && off_screen(now) == 0.0 {
            return now;
        }
        best((-20..=20).map(|i| f64::from(i) * PI / 20.0), |yaw| {
            wrap(yaw - now).abs() + 3.0 * wrap(yaw - yaw.clamp(FROM + 0.25, TO - 0.25)).abs() + off_screen(yaw)
        })
    }

    // Each frame

    pub fn update(&mut self, dt: f64, now: f64) -> Placed {
        let dt = dt.clamp(1e-4, 0.05);
        self.now = now;
        let mouse_px = self.mouse_speed();
        let mouse_fast = mouse_px.0.hypot(mouse_px.1);
        let strayed = (self.mouse.x - self.rest.0).hypot(self.mouse.y - self.rest.1);
        self.still += dt;
        let ignore = self.ignore.max(match self.action.clip {
            Clip::Sleep | Clip::LieDown => 5.0,
            Clip::Sit => 3.5,
            _ => 2.5,
        });
        let moved = strayed > ignore;

        self.update_tricks();
        self.update_scroll(dt);
        self.advance(dt, moved, strayed, mouse_fast);
        if moved && self.action.clip != Clip::Wake {
            self.notice_mouse();
            self.ignore = 0.0;
            self.turn = None;
        }
        if self.paw.is_some() || self.dash.is_some() {
            self.still = self.still.min(0.05);
        }

        let mouse = self.on_floor(mouse_px.0, mouse_px.1);
        let (target, mouse, paws) = self.aim(dt, mouse);
        if self.petted.touched {
            // It may sit down, but doesn't slip away by lying down
            self.still = self.still.min(1.5);
        }
        let calm = self.action.clip == Clip::Idle
            && self.gait == Clip::Idle
            && self.grab.is_none()
            && self.paw.is_none()
            && self.dash.is_none()
            && self.hold == 0.0;
        if calm && self.turn.is_none() && !self.petted.touched && self.still > if self.loading { 0.2 } else { 0.5 } {
            let to = self.resting_yaw();
            if wrap(to - self.yaw).abs() > 0.25 {
                self.turn = Some(Turn { to, speed: 95.0 / REACH });
            }
        }
        if calm && self.turn.is_none() && self.yaw.cos() < 0.45 && self.meow.as_ref().is_some_and(|m| m.t < 0.5) {
            // Meow at the viewer
            self.turn = Some(Turn { to: self.resting_yaw(), speed: 330.0 / REACH });
        }
        if self.paw.is_some() || self.turn.as_ref().is_some_and(|t| wrap(t.to - self.yaw).abs() < 0.03) {
            self.turn = None;
        }
        self.travel(dt, target, mouse);

        let (s, c) = self.yaw.sin_cos();
        let v = self.velocity;
        let (along, across) = (v.x * s + v.z * c, v.x * c - v.z * s);
        self.speed += (along.hypot(0.45 * across) - self.speed) * ease(dt, 0.045);
        self.release_waiting(paws);
        self.choose_gait(dt, self.speed * s.hypot(c * 0.72));
        let longer = self.stride(dt, along, c);
        self.settle(calm, moved);

        let mut p = self.clip_pose(longer);
        self.apply_paw(&mut p, dt);
        self.apply_grab(&mut p, dt, paws);
        self.apply_meow(&mut p, dt);
        self.apply_meal(&mut p, dt);
        self.apply_petting(&mut p, dt);
        let held: &[usize] = match (&self.paw, &self.grab) {
            (Some(paw), _) => paw.side.legs(),
            (None, Some(grab)) if grab.strength > 0.02 => Side::Both.legs(),
            _ => &[],
        };
        self.apply_blend(&mut p, dt);
        self.run_clocks(&mut p, dt);
        self.apply_sway(&mut p, dt, mouse, paws);
        let lift = self.apply_hop(&mut p, dt);
        self.plant_feet(&mut p, dt, held, lift);
        p.root.yaw += self.yaw;

        let state = self.current_state();
        let previous = (state != self.state).then(|| std::mem::replace(&mut self.state, state));
        let (s, c) = self.yaw.sin_cos();
        let to_page = |p: Floor| (p.x * self.scale, p.z * self.scale * SE);
        let (x, y) = to_page(self.at);
        let paws = to_page(Floor { x: self.at.x + REACH * s, z: self.at.z + REACH * c });
        Placed {
            pose: p,
            x,
            y,
            scale: self.scale,
            state,
            previous,
            mouse: (self.mouse.x, self.mouse.y),
            away: (paws.0 - self.mouse.x).hypot(paws.1 - self.mouse.y),
            grip: self.grab.filter(|g| g.strength > 0.02).map(|g| {
                let (x, y) = to_page(g.at);
                Grip { x, y, strength: g.strength }
            }),
            hit: self.paw.as_mut().and_then(|p| std::mem::take(&mut p.now).then_some(p.side)),
        }
    }

    fn current_state(&self) -> State {
        State::Doing(match self.action.clip {
            Clip::SpinFall => Clip::SpinFall,
            clip => {
                if let Some(paw) = &self.paw {
                    paw.side.clip()
                } else if self.grab.is_some_and(|g| g.on) {
                    return State::Stretch;
                } else if self.meow.is_some() {
                    return State::Meow;
                } else if self.meal.on && clip == Clip::Idle && self.gait == Clip::Idle {
                    return State::Eat;
                } else if self.petted.on && self.can_enjoy() {
                    return State::Petted;
                } else if matches!(clip, Clip::Purr360 | Clip::Roll) {
                    clip
                } else if self.loading {
                    Clip::Loading
                } else if clip != Clip::Idle {
                    clip
                } else if self.turn.is_some() {
                    Clip::Walk
                } else {
                    self.gait
                }
            }
        })
    }

    fn update_tricks(&mut self) {
        const QUIET: f64 = 0.35;
        if self.now - self.shaken_at > QUIET {
            self.reading = Reading::default();
            if self.now > self.no_trick_until && !self.action.is_trick() {
                self.armed = true;
                self.tricked = false;
            }
        }
        if self.grab.is_some() {
            self.still = 0.0;
        }
        let Some(clip) = self.trick.take() else { return };
        if clip == Clip::Purr360 && self.action.clip == Clip::SpinFall {
            return;
        }
        self.paw = None;
        self.paw_queue.clear();
        self.waiting = None;
        self.turn = None;
        self.dash = None;
        self.start(clip, 0.1, 0.0);
        self.action.home = if self.hold > 0.0 { self.hold_at } else { self.target };
        let stroke = if self.reading.length > 0.0 { self.reading.length } else { 40.0 };
        self.action.stroke = stroke / self.scale;
        if clip == Clip::Purr360 {
            self.armed = true;
        }
        self.tricked = true;
    }

    fn update_scroll(&mut self, dt: f64) {
        let rate = std::mem::take(&mut self.scroll.pending).abs() / dt;
        self.scroll.rate += (rate - self.scroll.rate) * ease(dt, 0.14);
        if self.now < self.scroll.until
            && !matches!(self.action.clip, Clip::Roll | Clip::SpinFall)
            && self.paw.is_none()
            && self.waiting.is_none()
            && self.grab.is_none()
        {
            self.turn = None;
            self.start(Clip::Roll, 0.15, 0.0);
            if self.dash.is_none() && self.speed < WALK_ON {
                // Side-on, so the roll shows
                let to = 65f64.to_radians() * if self.yaw.sin() > 0.0 { 1.0 } else { -1.0 };
                self.turn = Some(Turn { to, speed: 260.0 / REACH });
            }
        }
    }

    /// Moves the current clip on, and ends it when it's time
    fn advance(&mut self, dt: f64, moved: bool, strayed: f64, mouse_fast: f64) {
        let clip = self.action.clip;
        let seconds = if self.reduced_motion && is_trick(clip) { 1.5 } else { clip.seconds() };
        let hurried = |limit: f64| strayed > limit || mouse_fast > 260.0;
        const RUN_WAKES: f64 = 26.0;
        match clip {
            Clip::SpinFall => {
                self.action.t += dt / seconds;
                self.notice_mouse();
                if self.action.t >= 1.0 {
                    self.stand(0.12);
                    self.no_trick_until = self.now + COOLDOWN;
                    self.armed = false;
                    let mouse = self.on_floor(self.mouse.x, self.mouse.y);
                    if mouse.minus(self.at).len() > REACH + 30.0 {
                        self.start_dash();
                    }
                }
            }
            Clip::Purr360 => {
                self.notice_mouse();
                let away = self.on_floor(self.mouse.x, self.mouse.y).minus(self.action.home).len();
                let a = &mut self.action;
                a.t += dt / seconds;
                a.far = if away > (a.stroke * 1.2).max(80.0) { a.far + dt } else { 0.0 };
                let left = a.far > 0.14;
                if a.t >= 1.0 || left {
                    self.stand(if left { 0.14 } else { 0.1 });
                    self.no_purr_until = self.now + COOLDOWN;
                }
            }
            Clip::Wake => {
                let quick = !self.action.full;
                self.action.t += dt / if quick { 0.26 / FACTS.rise_at } else { seconds };
                if !quick
                    && (strayed > self.ignore.max(RUN_WAKES) || (mouse_fast > 260.0 && strayed > self.ignore + 8.0))
                {
                    self.get_going(true);
                }
                // `quick` as it was: the frame that speeds up doesn't end it
                if self.action.t >= if quick { FACTS.rise_at } else { 1.0 } {
                    self.stand(if quick { 0.18 } else { 0.05 });
                    self.notice_mouse();
                    self.ignore = 0.0;
                }
            }
            Clip::Sit | Clip::LieDown | Clip::Sleep => {
                self.action.t += dt / seconds;
                if moved || (self.loading && self.paw.is_none()) {
                    self.get_going(hurried(RUN_WAKES) || self.loading);
                } else if clip == Clip::LieDown && self.action.t >= 1.0 {
                    self.start(Clip::Sleep, 0.05, 0.0);
                } else if clip == Clip::Sit && self.still > 2.2 && !self.keep_awake {
                    self.start(Clip::LieDown, 0.12, FACTS.sit_at);
                }
            }
            Clip::Loading => self.action.t += dt / seconds,
            Clip::Roll => self.advance_roll(dt),
            _ => {}
        }
    }

    fn advance_roll(&mut self, dt: f64) {
        /// Moment of the roll when the cat is upright
        const UPRIGHT: f64 = 0.9;
        let scrolling = self.now < self.scroll.until;
        self.still = 0.0;
        let a = &mut self.action;
        let rate = if scrolling {
            self.scroll.way * mix(1.15, 3.0, smooth(self.scroll.rate, 250.0, 4500.0))
        } else {
            (if a.rate == 0.0 { 1.0 } else { a.rate.signum() }) * a.rate.abs().max(3.3)
        };
        a.rate += (rate - a.rate) * ease(dt, 0.07);
        let before = (a.t - UPRIGHT).floor();
        a.t += a.rate * dt;
        a.turned += a.rate.abs() * dt;
        let upright = before != (a.t - UPRIGHT).floor();
        if !scrolling && (self.reduced_motion || (upright && a.turned > 0.6)) {
            if !self.reduced_motion {
                // Fade out from standing on its feet
                a.t = UPRIGHT;
            }
            self.stand(0.26);
            self.rest = (self.mouse.x, self.mouse.y);
            self.ignore = 0.0;
        }
    }

    /// Where the paws should go, how fast that point moves, and where the
    /// mouse is
    fn aim(&mut self, dt: f64, mouse: Floor) -> (Floor, Floor, Floor) {
        let shaking = self.grab.is_none() && self.reading.strokes >= 2 && !self.action.is_trick();
        if let Some(grab) = &mut self.grab {
            grab.lowered += (if grab.on { grab.lower } else { 0.0 } - grab.lowered) * ease(dt, 0.06);
        }
        let lowered = self.grab.map_or(0.0, |g| g.lowered);
        let paws = self.on_floor(self.mouse.x, self.mouse.y + lowered);
        if shaking {
            let middle = self.on_floor(self.reading.x, self.reading.y);
            if self.hold < 0.02 {
                self.hold_at = middle;
            }
            self.hold_at = self.hold_at.lerp(middle, ease(dt, 0.1));
            if paws.minus(self.hold_at).len() > self.reading.length / self.scale * 1.25 + 40.0 {
                self.reading = Reading::default();
            }
        }
        self.hold += (f64::from(u8::from(shaking)) - self.hold) * ease(dt, 0.05);
        if self.hold < 0.003 {
            self.hold = 0.0;
        }
        if self.action.clip == Clip::Purr360 {
            return (self.action.home, Floor::default(), paws);
        }
        (paws.lerp(self.hold_at, self.hold), mouse.lerp(Floor::default(), self.hold), paws)
    }

    fn travel(&mut self, dt: f64, target: Floor, mouse: Floor) {
        if self.action.clip == Clip::SpinFall && self.action.t > 0.05 && self.action.t < 0.4 {
            // Face the viewer for the fall
            let share = (dt / (0.4 - self.action.t) / Clip::SpinFall.seconds()).min(1.0);
            self.yaw = wrap(self.yaw + wrap(START_YAW - self.yaw) * share);
            self.heading = self.yaw;
        }
        let from = std::mem::replace(&mut self.target, target);
        if self.action.clip == Clip::SpinFall
            || self.action.is_resting()
            || (self.action.clip == Clip::Wake && self.action.full)
        {
            self.velocity = Floor::default();
            self.turning *= (-dt / 0.05).exp();
            return;
        }
        let steps = (dt / 0.006).ceil().max(1.0);
        let mut moved = Floor::default();
        for i in 1..=steps as usize {
            self.follow(dt / steps, from.lerp(target, i as f64 / steps), mouse);
            moved.x += self.velocity.x / steps;
            moved.z += self.velocity.z / steps;
        }
        self.velocity = moved;
    }

    /// One small step of the body towards `target`
    fn follow(&mut self, dt: f64, target: Floor, mouse: Floor) {
        let away = target.minus(self.at);
        let mouse_fast = mouse.seen();
        if !self.turning_round && self.backing > 7.0 && mouse_fast > 110.0 && self.hold == 0.0 && self.turn.is_none() {
            self.turning_round = true;
        }
        if self.turning_round
            && (mouse_fast < 70.0 || self.hold > 0.0 || away.x * mouse.x + away.z * mouse.z > 0.3 * REACH * mouse.len())
        {
            self.turning_round = false;
        }

        // Which way to face: at the mouse, a little ahead of it
        let quick = smooth(mouse_fast, 150.0, 420.0);
        let ahead = mix(0.045, 0.115, quick) * (1.0 - self.hold);
        let lead = Floor { x: mouse.x * ahead, z: mouse.z * ahead }.at_most(1.6 * REACH);
        let aim = Floor { x: away.x + lead.x, z: away.z + lead.z };
        if let Some(turn) = &self.turn {
            let by = wrap(turn.to - self.heading).clamp(-turn.speed * dt, turn.speed * dt);
            self.heading = wrap(self.heading + by);
        } else if self.turning_round {
            self.heading = mouse.x.atan2(mouse.z);
        } else if self.hold < 0.3 && aim.len() > mix(0.45, 0.2, quick) * REACH {
            self.heading = aim.x.atan2(aim.z);
        }

        // A stiff spring turns the body; it keeps its way round when facing back
        let mut off = wrap(self.heading - self.yaw);
        if off.abs() > 2.6 && self.turn_way == 0.0 {
            self.turn_way = if self.yaw.sin() > 0.0 { -1.0 } else { 1.0 };
        }
        if off.abs() > 2.4 && self.turn_way != 0.0 && sign(off) != self.turn_way {
            off += TAU * self.turn_way;
        } else {
            self.turn_way = if off.abs() > 0.6 { sign(off) } else { 0.0 };
        }
        const STIFF: f64 = 21.0;
        let push = STIFF * STIFF * off - 2.0 * STIFF * self.turning;
        self.turning = (self.turning + push * dt).clamp(-17.0, 17.0);
        self.yaw = wrap(self.yaw + self.turning * dt);

        let before = self.at;
        let distance = away.len().max(1e-6);
        let (s, c) = self.yaw.sin_cos();
        if self.turn.is_some() {
            // Turning on the spot keeps the paws where they are
            let to = Floor { x: target.x - REACH * s, z: target.z - REACH * c }.minus(self.at);
            let l = to.len();
            let k = (700.0 * dt / if l == 0.0 { 1.0 } else { l }).min(1.0);
            self.at.shift(Floor { x: to.x * k, z: to.z * k });
        } else if distance > REACH {
            let gap = distance - REACH;
            let left = if let Some(dash) = &mut self.dash {
                dash.max = dash.max.max(gap / 0.35);
                dash.speed = (dash.speed + dash.max / 0.07 * dt).min(dash.max).min(gap / 0.055 + 40.0);
                let left = (gap - dash.speed * dt).max(0.0);
                if left < 5.0 {
                    self.dash = None;
                }
                left
            } else {
                (gap * (-dt / 0.026).exp()).min(34.0)
            };
            self.at.x += away.x / distance * (gap - left);
            self.at.z += away.z / distance * (gap - left);
        } else {
            self.dash = None;
        }
        if self.turn.is_none() && self.dash.is_none() {
            self.back_off(dt, target, mouse, mouse_fast);
        }
        self.velocity = Floor { x: (self.at.x - before.x) / dt, z: (self.at.z - before.z) / dt };
    }

    /// Steps back when the mouse is too close
    fn back_off(&mut self, dt: f64, target: Floor, mouse: Floor, mouse_fast: f64) {
        let (s, c) = self.yaw.sin_cos();
        let away = target.minus(self.at);
        let distance = away.len().max(1e-6);
        let facing =
            if distance < 0.45 * REACH { 1.0 } else { smooth((away.x * s + away.z * c) / distance, -0.1, 0.7) };
        let to = Floor { x: away.x - REACH * s, z: away.z - REACH * c };
        let (l, seen) = (to.len(), to.seen());
        let speed = 200.0
            * (l / if seen == 0.0 { 1.0 } else { seen })
            * facing
            * (1.0 - 0.92 * smooth(mouse_fast, 260.0, 700.0))
            * if distance < REACH + 0.5 { 1.0 } else { 0.4 }
            * if self.turning_round { 0.15 } else { 1.0 };
        let sidestep = smooth(self.backing, 4.0, 13.0) * (1.0 - smooth(mouse_fast, 95.0, 125.0));
        let along = mouse.x * s + mouse.z * c;
        let by = (1.0 - 0.85 * sidestep * smooth(-along, 4.0, 25.0)) * (l * ease(dt, 0.06)).min(speed * dt);
        if l > 1e-6 {
            self.at.x += to.x / l * by;
            self.at.z += to.z / l * by;
        }
        if along < -4.0 {
            self.backing = (self.backing - along * dt * Floor { x: s, z: c }.seen()).min(60.0);
            let across = mouse.x * c - mouse.z * s;
            let sideways = across.abs() > 0.3 * mouse_fast;
            if if sideways { self.backing < 10.0 } else { self.swerve == 0.0 } {
                let away = if sideways { across < 0.0 } else { s > 0.0 };
                self.swerve = if away { 1.0 } else { -1.0 };
            }
            let by = (5.5 * sidestep * -along).min(430.0) * dt;
            self.at.x += c * by * self.swerve;
            self.at.z -= s * by * self.swerve;
        } else {
            self.backing = (self.backing - 40.0 * dt - along.max(0.0) * dt).max(0.0);
            if self.backing == 0.0 {
                self.swerve = 0.0;
            }
        }
    }

    /// Swats that waited for a dash start just before it arrives
    fn release_waiting(&mut self, paws: Floor) {
        let left = paws.minus(self.at).len() - REACH;
        if self.dash.as_ref().is_none_or(|d| left / d.speed.max(1.0) < 0.07) {
            for side in self.waiting.take().into_iter().flatten() {
                self.swat(side);
            }
        }
    }

    fn choose_gait(&mut self, dt: f64, pace: f64) {
        if self.action.clip != Clip::Idle {
            return;
        }
        const WALK_OFF: f64 = 9.0;
        const RUN_ON: f64 = 185.0;
        let before = self.gait;
        if self.grab.is_some() && self.gait == Clip::Run {
            self.gait = Clip::Walk;
        }
        self.slow_for = if pace < WALK_OFF { self.slow_for + dt } else { 0.0 };
        let slowed = self.slow_for > 0.05;
        if self.reduced_motion {
            if pace > WALK_ON {
                self.gait = Clip::Walk;
            } else if slowed {
                self.gait = Clip::Idle;
            }
        } else if self.gait == Clip::Run {
            if pace < 130.0 {
                self.gait = if pace < WALK_ON { Clip::Idle } else { Clip::Walk };
            }
        } else {
            let mut run = false;
            if pace > RUN_ON && self.grab.is_none() {
                self.fast_for += dt;
                run = self.fast_for > 0.07 * (1.0 - smooth(pace, 190.0, 290.0));
            }
            if run {
                self.gait = Clip::Run;
            } else if self.gait == Clip::Walk {
                if slowed {
                    self.gait = Clip::Idle;
                }
            } else if pace > WALK_ON && self.turn.is_none() {
                self.gait = Clip::Walk;
            }
        }
        if pace <= RUN_ON {
            self.fast_for = 0.0;
        }
        if self.gait != before {
            if self.gait == Clip::Idle {
                self.idle_phase = 0.0;
                self.start_blend(0.17);
            } else {
                self.walk_phase = self.matching_step(self.gait);
                self.start_blend(if before == Clip::Idle { 0.13 } else { 0.11 });
            }
        }
        if self.gait == Clip::Idle {
            self.idle_phase += dt / Clip::Idle.seconds();
        }
    }

    /// The point in the stride whose feet are closest to where they stand now
    fn matching_step(&self, gait: Clip) -> f64 {
        let Some(feet) = &self.feet else { return 0.0 };
        let (s, c) = self.yaw.sin_cos();
        best((0..24).map(|i| f64::from(i) / 24.0), |t| {
            let pose = gait.pose(t, 0.0);
            let one = |(foot, leg): (&Foot, &pose::Leg)| {
                let from = foot.at.minus(self.at);
                (from.x * s + from.z * c - leg.z).powi(2) + 2.0 * (foot.y - leg.y).powi(2)
            };
            feet.iter().zip(&pose.legs).map(one).sum()
        })
    }

    /// Moves the stride on; returns how much longer than normal the steps are
    fn stride(&mut self, dt: f64, along: f64, c: f64) -> f64 {
        self.slide = 0.0;
        let mut leap = 0.0;
        let mut longer = 1.0;
        if self.action.clip == Clip::Idle && self.gait != Clip::Idle {
            let running = self.gait == Clip::Run;
            let (facts, quickest, ease_in) = if running { (&FACTS.run, 4.6, 2.9) } else { (&FACTS.walk, 3.5, 2.4) };
            let quickest = quickest * 1.02;
            // Longer steps first, then faster ones
            longer = (self.speed / (facts.stride * ease_in)).clamp(1.0, mix(1.32, 1.8, c.powi(4)));
            let forward = if along.abs() > 0.4 * self.velocity.len() { along } else { 0.0 };
            let mut rate = forward / (facts.stride * longer);
            let need = rate.abs() / quickest;
            if running || self.reduced_motion {
                self.slide = smooth(need, 1.0, 1.25);
            }
            if running && self.slide > 0.0 {
                // Too fast for the legs: longer leaps instead
                let need = need.clamp(1.0, 4.0);
                let more = smooth(need, 1.0, 2.0);
                let air = facts.air[(fract(self.walk_phase) * 72.0) as usize % 72];
                rate =
                    sign(rate) * if air.is_some() { mix(quickest, 2.7, more) } else { quickest * mix(1.0, 1.45, more) };
                leap = air.map_or(0.0, |a| (PI * a).sin() * 9.0 * smooth(need, 1.0, 2.4));
            } else {
                rate = rate.clamp(-quickest, quickest);
            }
            if running && rate.abs() < 1.6 && rate >= -0.3 {
                rate = 1.6;
            }
            self.walk_phase = fract(self.walk_phase + rate * dt);
        }
        self.leap += (leap - self.leap) * ease(dt, 0.03);
        longer
    }

    /// Sits down after a while, and shows the spinner while loading
    fn settle(&mut self, calm: bool, moved: bool) {
        if self.action.clip == Clip::Idle
            && self.gait == Clip::Idle
            && self.paw.is_none()
            && self.waiting.is_none()
            && self.dash.is_none()
            && self.turn.is_none()
            && self.hold == 0.0
            && (calm || self.reduced_motion)
        {
            if self.loading {
                if self.still > 0.22 {
                    self.start(Clip::Loading, 0.3, 0.0);
                }
            } else if self.still > 1.0 {
                self.start(Clip::Sit, 0.34, 0.0);
            }
        }
        if self.action.clip == Clip::Loading {
            if moved {
                self.stand(0.16);
            } else if !self.loading {
                self.start(Clip::Sit, 0.2, self.action.t % 1.0);
                self.still = self.still.max(1.0);
            }
        }
    }

    fn clip_pose(&self, longer: f64) -> Pose {
        let clip = self.action.clip;
        if clip != Clip::Idle {
            if self.reduced_motion && (clip == Clip::Roll || is_trick(clip)) {
                // A still picture of the trick
                let t = match clip {
                    Clip::Roll => 0.86,
                    Clip::SpinFall => 0.74,
                    _ => 0.5,
                };
                let mut p = clip.pose(t, self.yaw);
                if clip == Clip::Purr360 {
                    p.root.yaw = 0.0;
                }
                return p;
            }
            let t = if clip.loops() { fract(self.action.t) } else { self.action.t.min(1.0) };
            return clip.pose(t, self.yaw);
        }
        if self.gait == Clip::Idle {
            return Clip::Idle.pose(if self.reduced_motion { 0.0 } else { fract(self.idle_phase) }, 0.0);
        }
        if self.reduced_motion && self.slide > 0.0 {
            return Clip::Idle.pose(0.0, 0.0);
        }
        let mut p = self.gait.pose(self.walk_phase, 0.0);
        let facts = if self.gait == Clip::Run { &FACTS.run } else { &FACTS.walk };
        for (leg, middle) in p.legs.iter_mut().zip(facts.middle) {
            leg.z = middle + (leg.z - middle) * longer;
        }
        p
    }

    /// Adds a swat on top of what the rest of the body does
    fn apply_paw(&mut self, p: &mut Pose, dt: f64) {
        let Some(paw) = &mut self.paw else { return };
        let clip = paw.side.clip();
        let hurry = if self.paw_queue.is_empty() { 1.0 } else { 1.7 };
        paw.t += dt / clip.seconds() * if paw.t < clips::HIT { hurry } else { hurry * 1.25 };
        if paw.t >= clips::HIT && !paw.hit {
            paw.hit = true;
            paw.now = true;
            paw.at = self.target;
        }
        if !self.paw_queue.is_empty() && paw.hit && !paw.now && paw.t > clips::HIT + 0.08 {
            *paw = Paw::new(self.paw_queue.remove(0), 0.1, true);
            self.start_blend(0.07);
        }
        let Some(paw) = self.paw.as_mut().filter(|p| p.t < 1.0) else {
            self.paw = None;
            self.still = 0.0;
            return;
        };
        let clip = paw.side.clip();
        let (now, start) = (clip.pose(paw.t, self.yaw).values(), clip.pose(0.0, self.yaw).values());
        let walking = if self.gait == Clip::Idle { 0.0 } else { 1.0 };
        let moving = paw.moving.map_or(walking, |m| m + (walking - m) * ease(dt, 0.05));
        paw.moving = Some(moving);
        let strength = if paw.chained { 1.0 } else { smooth(paw.t, 0.0, 0.1) } * (1.0 - smooth(paw.t, 0.76, 1.0));
        let mut values = p.values();
        for (i, v) in values.iter_mut().enumerate() {
            let weight = match i {
                0..8 => 1.0 - 0.6 * moving,   // root
                8..12 => 1.0 - 0.55 * moving, // pelvis
                12..16 => 1.0 - 0.3 * moving, // chest
                26..42 => {
                    if paw.side.legs().contains(&((i - 26) / 4)) {
                        *v = mix(*v, now[i], strength);
                        continue;
                    }
                    1.0 - moving
                }
                55..59 | 65.. => continue, // spinner, shadow, effects' clock, voice
                59..65 => 1.0,             // effects
                _ => 1.0 - 0.15 * moving,
            };
            *v += (now[i] - start[i]) * weight;
        }
        *p = Pose::from_values(&values);
    }

    /// Reaches out with both paws while holding something
    fn apply_grab(&mut self, p: &mut Pose, dt: f64, paws: Floor) {
        let near = self.dash.is_none() && paws.minus(self.at).len() < REACH + 34.0;
        let clip = self.action.clip;
        let Some(grab) = &mut self.grab else { return };
        grab.t += dt;
        let goal = if grab.on && near && clip == Clip::Idle { 1.0 } else { 0.0 };
        grab.strength += (goal - grab.strength) * ease(dt, 0.075);
        if clip == Clip::SpinFall || (!grab.on && grab.strength < 0.01) {
            self.grab = None;
            return;
        }
        let t = if self.reduced_motion { 0.0 } else { fract(grab.t / clips::STRETCH_SECONDS) };
        let reach = clips::stretch(t, grab.height).values();
        let mut values = p.values();
        for (i, v) in values.iter_mut().enumerate() {
            let k = match i {
                8..12 => 0.85,          // pelvis
                12..22 | 42..49 => 0.9, // chest, head, tail
                22..34 => 1.0,          // ears, front legs
                _ => continue,
            };
            *v = mix(*v, reach[i], grab.strength * k);
        }
        *p = Pose::from_values(&values);
        p.legs[BL].z -= 5.0 * grab.strength;
        p.legs[BR].z -= 5.0 * grab.strength;
    }

    fn apply_meow(&mut self, p: &mut Pose, dt: f64) {
        let Some(meow) = &mut self.meow else { return };
        meow.t += dt / clips::MEOW_SECONDS;
        meow.clock += dt;
        meow.loud += (meow.to - meow.loud) * ease(dt, 0.05);
        self.still = self.still.min(0.1);
        if meow.t >= 1.0 || self.action.clip == Clip::SpinFall {
            self.meow = None;
        } else {
            let clock = if self.reduced_motion { 0.0 } else { meow.clock };
            clips::meow(p, clips::meow_at(meow.t), meow.loud, clock);
        }
    }

    fn apply_meal(&mut self, p: &mut Pose, dt: f64) {
        let eats = self.meal.on && self.action.clip == Clip::Idle && self.gait == Clip::Idle;
        let meal = &mut self.meal;
        meal.strength += (f64::from(u8::from(eats)) - meal.strength) * ease(dt, 0.11);
        if meal.strength < 0.004 {
            (meal.strength, meal.clock) = (0.0, 0.0);
            return;
        }
        meal.clock += dt;
        if eats {
            // Neither sits down nor turns to the viewer
            self.still = self.still.min(0.05);
        }
        let eating = clips::eat(if self.reduced_motion { 0.0 } else { meal.clock }).values();
        let mut values = p.values();
        for (i, v) in values.iter_mut().enumerate() {
            if matches!(i, 8..26 | 42..49) {
                *v = mix(*v, eating[i], meal.strength);
            }
        }
        *p = Pose::from_values(&values);
        p.eyes.open = p.eyes.open.min(mix(1.0, 0.5, meal.strength));
    }

    /// Resting, so it can be stroked
    fn can_enjoy(&self) -> bool {
        self.action.is_resting() || (self.action.clip == Clip::Idle && self.gait == Clip::Idle)
    }

    fn apply_petting(&mut self, p: &mut Pose, dt: f64) {
        let enjoys = self.petted.on && self.can_enjoy();
        let (yaw, still) = (self.yaw, self.reduced_motion);
        let petted = &mut self.petted;
        petted.strength += (f64::from(u8::from(enjoys)) - petted.strength) * ease(dt, 0.16);
        if petted.strength < 0.004 {
            (petted.strength, petted.clock) = (0.0, 0.0);
            return;
        }
        petted.clock += dt;
        let up = if matches!(self.action.clip, Clip::LieDown | Clip::Sleep) { 0.0 } else { 1.0 };
        clips::petted(p, petted.strength, if still { 0.0 } else { petted.clock }, petted.side * yaw.cos(), up);
        if !still {
            p.fx.purr = p.fx.purr.max(petted.strength);
            p.fx.hearts = p.fx.hearts.max(petted.strength * smooth(petted.clock, 0.4, 1.2));
        }
    }

    /// Carries the difference to the pose shown before into the new clip
    fn apply_blend(&mut self, p: &mut Pose, dt: f64) {
        let mut values = p.values();
        if let Some(blend) = &mut self.blend {
            if std::mem::take(&mut blend.fresh) {
                for i in (0..CHANNELS).filter(|&i| pose::is_blended(i)) {
                    let around = |v: f64| if pose::is_angle(i) { wrap(v) } else { v };
                    let offset = around(self.shown[i] - values[i]);
                    let speed = around(self.shown[i] - self.shown_before[i]) / self.last_dt;
                    let limit = 3.0 * offset.abs() / blend.seconds * if speed * offset > 0.0 { 0.5 } else { 1.0 };
                    blend.offset[i] = offset;
                    blend.speed[i] = speed.clamp(-limit, limit);
                }
            }
            blend.elapsed += dt;
            // How much of the offset and of its speed is left
            let left = |seconds: f64| {
                let t = (blend.elapsed / seconds).min(1.0);
                let (t3, t4, t5) = (t.powi(3), t.powi(4), t.powi(5));
                (1.0 - 10.0 * t3 + 15.0 * t4 - 6.0 * t5, (t - 6.0 * t3 + 8.0 * t4 - 3.0 * t5) * seconds)
            };
            let (body, tail) = (left(blend.seconds), left(blend.seconds * 1.6));
            for i in (0..CHANNELS).filter(|&i| pose::is_blended(i)) {
                let k = if pose::TAIL.contains(&i) { tail } else { body };
                values[i] += blend.offset[i] * k.0 + blend.speed[i] * k.1;
            }
            *p = Pose::from_values(&values);
            // Strengths can't overshoot
            let (eyes, fx) = (&mut p.eyes, &mut p.fx);
            for strength in [
                &mut eyes.open,
                &mut eyes.happy,
                &mut eyes.dizzy,
                &mut fx.zzz,
                &mut fx.hearts,
                &mut fx.stars,
                &mut fx.impact_left,
                &mut fx.impact_right,
                &mut fx.purr,
                &mut p.voice.bubble,
                &mut p.voice.loud,
            ] {
                *strength = strength.clamp(0.0, 1.0);
            }
            for leg in &mut p.legs {
                leg.curl = leg.curl.clamp(0.0, 1.0);
                if p.root.roll == 0.0 {
                    leg.y = leg.y.max(0.0);
                }
            }
            if blend.elapsed >= blend.seconds * 1.6 {
                self.blend = None;
            }
        }
        self.shown_before = std::mem::replace(&mut self.shown, values);
        self.last_dt = dt;
    }

    /// Clocks that run on across clips
    fn run_clocks(&mut self, p: &mut Pose, dt: f64) {
        let clip = self.action.clip;
        self.fx_phase = if matches!(clip, Clip::Sleep | Clip::SpinFall | Clip::Purr360) {
            p.fx.phase
        } else {
            fract(self.fx_phase + dt * 0.35)
        };
        p.fx.phase = self.fx_phase;
        if clip == Clip::SpinFall {
            self.eye_phase = p.eyes.phase;
        }
        p.eyes.phase = self.eye_phase;
        self.spinner += (f64::from(u8::from(self.loading)) - self.spinner) * ease(dt, 0.06);
        if self.spinner < 0.004 {
            self.spinner = 0.0;
            self.spinner_clock = 0.0;
        } else {
            self.spinner_clock += dt * 1.25;
        }
        p.spinner.alpha = (self.spinner * 1.02).min(1.0);
        p.spinner.phase = fract(0.75 + self.spinner_clock);
    }

    /// Springs for the head, body and tail, and eyes that follow the mouse
    fn apply_sway(&mut self, p: &mut Pose, dt: f64, mouse: Floor, paws: Floor) {
        let lively = self.action.clip == Clip::Idle && !self.reduced_motion;
        let w = &mut self.sway;
        let strength = match self.action.clip {
            _ if lively => 1.0,
            Clip::Sit | Clip::Loading => 0.25,
            _ => 0.0,
        };
        w.strength += (strength - w.strength) * ease(dt, 0.09);
        let part = dt / 4.0;
        for _ in 0..4 {
            w.speed.x += (self.velocity.x - w.speed.x) * ease(part, 0.03);
            w.speed.z += (self.velocity.z - w.speed.z) * ease(part, 0.03);
            w.pull.x += ((w.speed.x - w.follow.x) * 300.0 - w.pull.x * 17.0) * part;
            w.pull.z += ((w.speed.z - w.follow.z) * 300.0 - w.pull.z * 17.0) * part;
            w.follow.x += w.pull.x * part;
            w.follow.z += w.pull.z * part;
            w.tail_speed += ((self.turning.clamp(-9.0, 9.0) * 0.075 - w.tail) * 210.0 - w.tail_speed * 13.0) * part;
            w.tail += w.tail_speed * part;
        }
        if self.reduced_motion {
            return;
        }
        let (s, c) = self.yaw.sin_cos();
        let (x, z) = (w.follow.x - w.speed.x, w.follow.z - w.speed.z);
        let ahead = soft_limit((x * s + z * c) * 0.02, 6.0) * w.strength;
        let aside = soft_limit((x * c - z * s) * 0.016, 4.0) * w.strength;
        p.pelvis.z += ahead * 0.4;
        p.chest.z += ahead * 0.8;
        p.head.z += ahead * 1.35;
        p.head.y -= ahead.abs() * 0.3;
        p.chest.y -= ahead.abs() * 0.15;
        p.head.pitch += ahead * 0.022;
        p.pelvis.x += aside * 0.3;
        p.chest.x += aside * 0.6;
        p.head.x += aside * 1.1;
        p.head.roll -= aside * 0.02;
        for ear in &mut p.ears {
            ear.pitch += (-ahead).max(0.0) * 0.02;
        }
        let tail = soft_limit(w.tail, 0.75) * w.strength;
        p.tail.side -= tail * 0.6;
        p.tail.curl_side -= tail * 1.5;
        p.tail.curl_up += soft_limit(ahead * 0.05, 0.3);

        let look = Floor { x: paws.x + mouse.x * 0.12, z: paws.z + mouse.z * 0.12 }.minus(self.at);
        let far = look.len();
        let (mut yaw, mut eye_x, mut eye_y) = (0.0, 0.0, 0.0);
        if lively && far > 0.5 * REACH {
            let off = wrap(look.x.atan2(look.z) - self.yaw);
            yaw = off.clamp(-0.85, 0.85) * if off.abs() > 2.6 { 0.3 } else { 1.0 };
            eye_x = (off * 1.4).clamp(-1.0, 1.0);
            eye_y = -((REACH - far) / REACH).clamp(0.0, 0.6) - if self.paw.is_some() { 0.35 } else { 0.0 };
        }
        let k = ease(dt, 0.055);
        w.head_yaw += (yaw * 0.8 - w.head_yaw) * k;
        w.look_x += (eye_x - w.look_x) * k;
        w.look_y += (eye_y - w.look_y) * k;
        p.head.yaw += w.head_yaw * w.strength;
        p.head.roll -= w.head_yaw * 0.12 * w.strength;
        p.eyes.look_x = (p.eyes.look_x + w.look_x * w.strength).clamp(-1.0, 1.0);
        p.eyes.look_y = (p.eyes.look_y + w.look_y * w.strength).clamp(-1.0, 1.0);
    }

    /// Lifts the cat for leaps, quick turns and a startled jump; returns how high
    fn apply_hop(&mut self, p: &mut Pose, dt: f64) -> f64 {
        self.hop = (self.hop - dt / 0.3).max(0.0);
        if self.reduced_motion {
            return 0.0;
        }
        let turn = if self.action.clip == Clip::Idle { 4.5 * smooth(self.turning.abs(), 9.0, 15.0) } else { 0.0 };
        let up = self.leap + 11.0 * (PI * self.hop).sin() + turn;
        if up > 0.0 {
            p.root.y += up;
            p.shadow.scale *= 1.0 - 0.012 * up;
            p.shadow.alpha *= 1.0 - 0.015 * up;
        }
        up
    }

    /// Feet on the ground stay put while the body moves, and take a step when
    /// they are left too far behind. `held` legs are busy.
    fn plant_feet(&mut self, p: &mut Pose, dt: f64, held: &[usize], up: f64) {
        let (s, c) = (self.yaw + p.root.yaw).sin_cos();
        let middle = Floor { x: self.at.x + p.root.x, z: self.at.z + p.root.z };
        let velocity = self.velocity;
        let wanted: [Floor; 4] =
            p.legs.map(|l| Floor { x: middle.x + l.x * c + l.z * s, z: middle.z - l.x * s + l.z * c });
        let feet = self.feet.get_or_insert_with(|| {
            std::array::from_fn(|i| Foot { at: wanted[i], y: p.legs[i].y, down: true, ..Default::default() })
        });
        let free = up > 1.2 || !matches!(self.action.clip, Clip::Idle | Clip::Sit | Clip::Loading);
        let slow = self.speed < 14.0 && self.turning.abs() < 0.6;
        let fast = velocity.seen() + self.turning.abs() * 20.0;
        let step_seconds = (0.17 - fast * 2e-4).clamp(0.09, 0.17);
        let mut stepping = feet.iter().filter(|f| f.step.is_some()).count();

        let mut standing: Vec<(f64, usize)> = Vec::with_capacity(4);
        for (i, foot) in feet.iter_mut().enumerate() {
            let leg = &p.legs[i];
            let want = wanted[i];
            foot.curl = leg.curl;
            let busy = held.contains(&i);
            if free || leg.y > 0.9 || busy {
                // In the air, the pose decides
                foot.step = None;
                foot.down = false;
                let k = (-dt
                    / if busy {
                        0.03
                    } else if free {
                        0.05
                    } else {
                        0.04
                    })
                .exp();
                foot.off.x *= k;
                foot.off.z *= k;
                foot.lift *= k;
            } else if let Some(step) = &mut foot.step {
                step.progress = (step.progress + dt / step.seconds).min(1.0);
                let t = smooth(step.progress, 0.0, 1.0);
                let ahead = |v: f64| (v * step.seconds * 0.6).clamp(-14.0, 14.0);
                let goal = Floor { x: want.x + ahead(velocity.x), z: want.z + ahead(velocity.z) };
                let to = step.to.map_or(goal, |old| old.lerp(goal, 1.0 - smooth(step.progress, 0.35, 0.7)));
                step.to = Some(to);
                foot.off = step.from.lerp(to, t).minus(want);
                let arc = (PI * step.progress).sin();
                foot.lift = step.height * arc;
                foot.curl = foot.curl.max(0.5 * arc);
                if step.progress >= 1.0 {
                    foot.step = None;
                    foot.down = true;
                    foot.lift = 0.0;
                }
            } else {
                if foot.down {
                    foot.off = foot.at.minus(want);
                }
                foot.down = true;
                foot.lift *= (-dt / 0.03).exp();
                if self.slide > 0.0 && self.gait != Clip::Idle {
                    let k = (-dt / 0.05 * self.slide).exp();
                    foot.off.x *= k;
                    foot.off.z *= k;
                }
                standing.push((foot.off.seen(), i));
            }
        }

        standing.sort_by(|a, b| b.0.total_cmp(&a.0));
        let step_at = if slow && self.gait == Clip::Idle { 2.2 } else { 9.0 };
        let too_far = 17.0 * if self.gait == Clip::Run { 1.4 } else { 1.0 };
        for (off, i) in standing {
            // Legs come in pairs: 0 and 1 in front, 2 and 3 behind
            if off > too_far || (off > step_at && stepping < 2 && feet[i ^ 1].step.is_none()) {
                feet[i].step = Some(Step {
                    from: feet[i].at,
                    to: None,
                    progress: 0.0,
                    seconds: if off > too_far { step_seconds * 0.75 } else { step_seconds },
                    height: (3.0 + off * 0.35).clamp(3.0, 9.0),
                });
                stepping += 1;
            }
        }
        for (i, foot) in feet.iter_mut().enumerate() {
            foot.at = Floor { x: wanted[i].x + foot.off.x, z: wanted[i].z + foot.off.z };
            if held.contains(&i) {
                let (s, c) = self.yaw.sin_cos();
                // Reach for the mouse, and lean the chest that way
                let (by, lean) = if let Some(paw) = &self.paw {
                    let hit = paw.side.clip().pose(clips::HIT, self.yaw).legs[i];
                    let x = if held.len() > 1 { 0.0 } else { hit.x };
                    let z = hit.z + 1.8;
                    let goal = if paw.hit { paw.at } else { self.target };
                    let lands = Floor { x: self.at.x + x * c + z * s, z: self.at.z - x * s + z * c };
                    let k = smooth(paw.t, 0.12, clips::HIT) * (1.0 - smooth(paw.t, 0.56, 0.86));
                    let by = goal.minus(lands).at_most(26.0);
                    (Floor { x: by.x * k, z: by.z * k }, 0.25 / held.len() as f64)
                } else if let Some(grab) = &mut self.grab {
                    let lands = Floor { x: self.at.x + REACH * s, z: self.at.z + REACH * c };
                    let by = self.target.minus(lands).at_most(26.0);
                    grab.at = Floor { x: lands.x + by.x, z: lands.z + by.z };
                    (Floor { x: by.x * grab.strength, z: by.z * grab.strength }, 0.15)
                } else {
                    (Floor::default(), 0.0)
                };
                foot.at.shift(by);
                p.chest.x += (by.x * c - by.z * s) * lean;
                p.chest.z += (by.x * s + by.z * c) * lean;
            }
            let leg = &mut p.legs[i];
            foot.y = leg.y + foot.lift;
            let from = foot.at.minus(middle);
            leg.x = from.x * c - from.z * s;
            leg.z = from.x * s + from.z * c;
            leg.y = foot.y;
            leg.curl = foot.curl;
        }
    }
}

impl Paw {
    fn new(side: Side, t: f64, chained: bool) -> Self {
        Self { side, t, hit: false, now: false, at: Floor::default(), chained, moving: None }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn name(state: State) -> String {
        match state {
            State::Stretch => "stretch".into(),
            State::Meow => "meow".into(),
            State::Eat => "eat".into(),
            State::Petted => "petted".into(),
            State::Doing(clip) => {
                let name = format!("{clip:?}");
                name[..1].to_lowercase() + &name[1..]
            }
        }
    }

    fn side(letter: &str) -> Side {
        match letter {
            "l" => Side::Left,
            "r" => Side::Right,
            _ => Side::Both,
        }
    }

    /// Plays one recorded session; everything must match the original
    fn play(session: &Value) {
        let mut now = 1.0;
        let mut cat = Cat::new(900.0, 600.0, 1.16, session["reduced"].as_bool().unwrap());
        cat.set_bounds(2048.0, 1000.0);
        let mut states = session["states"].as_array().unwrap().iter().peekable();
        let mut hits = session["hits"].as_array().unwrap().iter().peekable();
        let mut samples = session["samples"].as_array().unwrap().iter().peekable();
        let mut state = String::new();
        let mut mouse = (900.0, 600.0);
        for (i, frame) in session["frames"].as_array().unwrap().iter().enumerate() {
            let dt = frame[0].as_f64().unwrap();
            now += dt;
            for event in frame.get(1).and_then(Value::as_array).into_iter().flatten() {
                let n = |k: usize| event[k].as_f64().unwrap();
                match event[0].as_str().unwrap() {
                    "m" => {
                        mouse = (n(1), n(2));
                        cat.mouse_moved(mouse.0, mouse.1, now - 0.003);
                    }
                    "p" => cat.press(side(event[1].as_str().unwrap()), mouse.0, mouse.1, now - 0.002),
                    "w" => cat.scrolled(n(1), n(2), now - 0.002),
                    "g" => _ = cat.grab(n(1), n(2)),
                    "d" => cat.drop(),
                    "k" => _ = cat.meow(n(1)),
                    "l" => cat.set_loading(n(1) > 0.0),
                    "z" => cat.set_scale(n(1)),
                    "b" => {
                        cat.set_bounds(n(1), n(2));
                        mouse = (mouse.0.min(n(1)), mouse.1.min(n(2)));
                    }
                    other => panic!("unknown event {other}"),
                }
            }
            let placed = cat.update(dt, now);
            if name(placed.state) != state {
                state = name(placed.state);
                let expected = states.next();
                assert!(
                    expected.is_some_and(|e| e[0] == i && e[1] == state.as_str()),
                    "frame {i}: became {state}, expected {expected:?}"
                );
            }
            if let Some(hit) = placed.hit {
                let expected = hits.next().unwrap();
                assert_eq!((expected[0].as_u64().unwrap() as usize, side(expected[1].as_str().unwrap())), (i, hit));
            }
            if let Some(expected) = samples.next_if(|s| s[0] == i) {
                let number = |v: &Value| v.as_f64().unwrap();
                for (what, got, k) in [("x", placed.x, 1), ("y", placed.y, 2), ("away", placed.away, 3)] {
                    assert!(
                        (got - number(&expected[k])).abs() < 0.02,
                        "frame {i} {state} {what}: {got} {}",
                        expected[k]
                    );
                }
                for (channel, got) in placed.pose.values().into_iter().enumerate() {
                    let expected = number(&expected[4][channel]);
                    let off = if pose::is_angle(channel) { wrap(got - expected) } else { got - expected };
                    assert!(off.abs() < 0.01, "frame {i} {state} channel {channel}: {got} {expected}");
                }
            }
        }
        assert!(states.next().is_none() && hits.next().is_none() && samples.next().is_none());
    }

    fn sessions() -> Vec<Value> {
        serde_json::from_str(include_str!("../tests/cat.json")).unwrap()
    }

    #[test]
    fn behaves_like_the_original() {
        let sessions = sessions();
        std::thread::scope(|s| {
            for session in &sessions[..3] {
                s.spawn(move || play(session));
            }
        });
    }

    #[test]
    fn behaves_like_the_original_with_reduced_motion() {
        play(&sessions()[3]);
    }
}
