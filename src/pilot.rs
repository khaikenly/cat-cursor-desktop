//! Lets the cat live by itself on the island. The cat only knows how to follow
//! a mouse, so this plays the mouse: it decides what to do next and moves,
//! clicks and drags like someone playing with the cat would.

use std::{
    collections::VecDeque,
    f64::consts::TAU,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    cat::{REACH, Side, State},
    clips::Clip,
    daylight::Light,
    island::{Bed, IN_HOUSE_YAW, Island},
    math::{mix, smooth},
    rig::{CE, SE},
};

/// On the floor, in page pixels
type P = (f64, f64);

/// What the cat is told
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    /// The mouse goes here on the page
    Move(f64, f64),
    Press(Side),
    TakeYarn,
    DropYarn,
    /// Page pixels scrolled, which makes it roll
    Scroll(f64),
    Trick(Clip),
    Meow(f64),
    /// While on, it sits without falling asleep
    KeepAwake(bool),
    /// Puts its head into the bowl, or takes it out
    Eat(bool),
    /// Takes some food out of the bowl
    Bite,
    /// Looks this way
    Face(f64),
    /// Goes into the house from here on, or leaves it
    Visit(bool),
}

/// What the pilot looks at before it decides
pub struct Seen<'a> {
    pub island: &'a Island,
    pub state: State,
    /// Page pixels per cat unit
    pub cat: f64,
    /// The cat's middle on the floor
    pub body: P,
    pub yarn: P,
    pub yarn_radius: f64,
    pub yarn_speed: f64,
    /// How many bites are in the bowl
    pub food: u32,
    /// Where on the floor the butterfly is, or flies over, if there is one
    pub fly: Option<P>,
    /// It sits on a flower
    pub fly_rests: bool,
}

/// Something to do that takes a while
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Stroll,
    Hunt,
    Carry,
    Sit,
    Sleep,
    Trick,
    Scratch,
    Eat,
    /// Sneaks up to the butterfly and jumps at it
    Stalk,
}

const ACTS: [(Act, f64); 9] = [
    (Act::Stroll, 23.0),
    (Act::Hunt, 28.0),
    (Act::Carry, 10.0),
    (Act::Sit, 14.0),
    (Act::Sleep, 12.0),
    (Act::Trick, 7.0),
    (Act::Scratch, 6.0),
    (Act::Eat, 7.0),
    // Only when the butterfly sits where the cat can get to it
    (Act::Stalk, 140.0),
];

/// How far from the paws the butterfly may sit for the cat to jump at it, in
/// cat units
const PAW: f64 = 40.0;
/// How far from it the cat holds still first
const LURK: f64 = 58.0;
/// How far to each side the cat shifts before it jumps, in cat units, and how
/// often a second
const WIGGLE: f64 = 5.0;
const WIGGLES: f64 = 3.2;

/// How far its feet stay from the bowl where it can, in cat units
const CLEAR: f64 = 6.0;

/// Speeds are in cat units per second
#[derive(Debug, Clone, Copy)]
enum Step {
    /// To a place in a slight bow; `bend` is how far it goes aside, for a
    /// length of 1
    Go {
        to: P,
        speed: f64,
        bend: f64,
    },
    /// From anywhere on the page to the island
    Arrive {
        to: P,
    },
    /// Up to this far from the yarn, wherever it rolls
    Approach {
        gap: f64,
        speed: f64,
    },
    /// Up to this many cat units from the butterfly, wherever it flies
    Stalk {
        gap: f64,
        speed: f64,
    },
    /// Shifts from side to side before it jumps
    Wiggle(f64),
    Wait(f64),
    Scroll {
        seconds: f64,
        way: f64,
    },
    /// Wakes the cat gently and waits until it stands
    Rouse,
    Now(Do),
}

/// The curve and time of the step that's going on
#[derive(Clone, Copy, Default)]
struct Path {
    from: P,
    by: P,
    to: P,
    seconds: f64,
}

pub struct Pilot {
    dice: Dice,
    /// Where the mouse it plays is
    at: P,
    /// While the cat holds the yarn, the mouse is at the yarn's middle instead
    /// of on the floor
    lift: f64,
    holding: bool,
    steps: VecDeque<Step>,
    /// For how long the first step has been going on
    t: f64,
    path: Path,
    /// The cat mustn't kick the yarn away
    careful: bool,
    /// The cat sneaks up to the butterfly
    stalking: bool,
    /// Where to stalk the butterfly from, if the cat can get to it
    prey: Option<P>,
    /// The cat has come to the island
    arrived: bool,
    last: [Option<Act>; 2],
    /// From 0 to 1; makes naps more likely
    tired: f64,
    /// From 0 to 1; makes meals more likely
    hungry: f64,
    /// The user has just filled the bowl
    called: bool,
    /// Cats are up at dusk and dawn, and sleep more at night
    light: Light,
}

impl Pilot {
    /// `mouse` is where the cat's paws are now, on the page
    pub fn new(mouse: P, seed: u64) -> Self {
        Self {
            dice: Dice(seed | 1),
            at: (mouse.0, mouse.1 / SE),
            lift: 0.0,
            holding: false,
            steps: VecDeque::new(),
            t: 0.0,
            path: Path::default(),
            careful: false,
            stalking: false,
            prey: None,
            arrived: false,
            last: [None; 2],
            tired: 0.3,
            hungry: 0.5,
            called: false,
            light: Light::DAY,
        }
    }

    pub fn is_careful(&self) -> bool {
        self.careful
    }

    /// Until it has jumped at the butterfly
    pub fn is_stalking(&self) -> bool {
        self.stalking
    }

    pub fn has_arrived(&self) -> bool {
        self.arrived
    }

    /// Comes to eat as soon as it's on the island
    pub fn call(&mut self) {
        self.called = true;
    }

    /// Forgets what it was doing; nothing is held any more
    pub fn reset(&mut self) {
        self.steps.clear();
        (self.t, self.lift) = (0.0, 0.0);
        (self.holding, self.careful, self.stalking) = (false, false, false);
    }

    /// Goes to the island from wherever it is
    pub fn arrive(&mut self, island: &Island) {
        self.reset();
        let to = island.for_paws((
            island.x + self.dice.within(-0.3, 0.1) * island.r,
            island.z + self.dice.within(0.0, 0.4) * island.r,
        ));
        self.steps.extend([Step::Arrive { to }, Step::Wait(0.5)]);
    }

    /// Plays on for one frame
    pub fn update(&mut self, dt: f64, seen: &Seen) -> Vec<Do> {
        let mut out = Vec::new();
        self.light = seen.island.light;
        self.tired = (self.tired + dt / 150.0).min(1.0);
        self.hungry = (self.hungry + dt / 300.0).min(1.0);
        if self.called && self.arrived {
            self.called = false;
            self.stop_for_food(seen);
        }
        let goal = if self.holding { seen.yarn_radius * CE } else { 0.0 };
        // As fast as the cat lowers its paws to the yarn
        let lift = self.lift + (goal - self.lift) * (1.0 - (-dt / 0.06).exp());
        let lifted = std::mem::replace(&mut self.lift, lift) != lift && (goal - lift).abs() > 0.01;
        let before = self.at;

        if self.steps.is_empty() {
            self.arrived = true;
            self.prey = stalk_from(seen, self.at);
            let act = if std::mem::take(&mut self.called) { Act::Eat } else { self.choose() };
            self.plan(act, seen);
        }
        // Steps that take no time are done at once
        while let Some(&step) = self.steps.front() {
            if self.t == 0.0 {
                self.begin(step, seen);
            }
            self.t += dt;
            if !self.go_on(step, dt, seen, &mut out) {
                break;
            }
            self.steps.pop_front();
            self.t = 0.0;
            if !matches!(step, Step::Now(_)) {
                break;
            }
        }
        if self.at != before || lifted {
            // First, so that what happens next happens there
            out.insert(0, Do::Move(self.at.0, self.at.1 * SE - self.lift));
        }
        out
    }

    /// Leaves what it was doing and goes to the bowl
    fn stop_for_food(&mut self, seen: &Seen) {
        self.steps.clear();
        self.t = 0.0;
        if self.holding {
            self.steps.extend([Step::Now(Do::DropYarn), Step::Wait(0.25)]);
        }
        self.steps.push_back(Step::Now(Do::Eat(false)));
        if lies(seen.state) {
            self.steps.push_back(Step::Rouse);
        }
        self.steps.push_back(Step::Now(Do::KeepAwake(true)));
        self.last = [Some(Act::Eat), self.last[0]];
        self.plan(Act::Eat, seen);
    }

    fn choose(&mut self) -> Act {
        let Light { dusk, dark } = self.light;
        let weigh = |act: Act, weight: f64| {
            let again = self.last == [Some(act); 2]
                || (matches!(act, Act::Sleep | Act::Eat | Act::Stalk) && self.last[0] == Some(act));
            match act {
                _ if again => 0.0,
                Act::Stalk if self.prey.is_none() => 0.0,
                Act::Sleep => weight * (0.2 + 2.0 * self.tired) * (1.0 + 0.9 * dark) * (1.0 - 0.6 * dusk),
                Act::Eat => weight * 2.0 * self.hungry,
                // What cats like best after a nap
                Act::Scratch if self.last[0] == Some(Act::Sleep) => weight * 12.0,
                Act::Stroll | Act::Hunt | Act::Carry => weight * (1.0 + 0.8 * dusk) * (1.0 - 0.25 * dark),
                _ => weight,
            }
        };
        let weights = ACTS.map(|(act, weight)| weigh(act, weight));
        let mut left = self.dice.within(0.0, weights.iter().sum());
        let chosen = ACTS.iter().zip(weights).find(|(_, weight)| {
            left -= weight;
            left < 0.0
        });
        let act = chosen.map_or(Act::Stroll, |((act, _), _)| *act);
        self.last = [Some(act), self.last[0]];
        act
    }

    fn plan(&mut self, act: Act, seen: &Seen) {
        self.careful = matches!(act, Act::Hunt | Act::Carry);
        self.stalking = act == Act::Stalk;
        if seen.island.is_in_house(seen.body) {
            // Through the door, not through the wall
            let to = seen.island.before_house();
            self.steps.extend([Step::Now(Do::Visit(false)), Step::Go { to, speed: 70.0, bend: 0.0 }]);
        }
        match act {
            Act::Stroll => {
                for _ in 0..self.dice.count(2, 4) {
                    let speed = self.dice.within(55.0, 120.0);
                    self.go_somewhere(seen, speed, 1.0);
                    let pause = self.dice.within(0.1, 0.9);
                    self.steps.push_back(Step::Wait(pause));
                }
            }
            Act::Hunt => {
                self.tired = (self.tired + 0.12).min(1.0);
                // Sneaks up, holds still, then jumps at it and runs after it
                let gap = self.dice.within(30.0, 55.0) * seen.cat;
                self.steps.extend([
                    Step::Approach { gap, speed: self.dice.within(50.0, 85.0) },
                    Step::Wait(self.dice.within(0.3, 0.8)),
                ]);
                for _ in 0..self.dice.count(2, 5) {
                    let side = match self.dice.within(0.0, 1.0) {
                        ..0.4 => Side::Left,
                        0.4..0.8 => Side::Right,
                        _ => Side::Both,
                    };
                    self.steps.extend([
                        Step::Approach { gap: 4.0, speed: self.dice.within(170.0, 300.0) },
                        Step::Now(Do::Press(side)),
                        Step::Wait(self.dice.within(0.35, 0.75)),
                    ]);
                }
            }
            Act::Carry => {
                self.steps.extend([
                    Step::Approach { gap: 0.0, speed: self.dice.within(70.0, 110.0) },
                    Step::Now(Do::TakeYarn),
                    Step::Wait(0.4),
                ]);
                for _ in 0..self.dice.count(1, 2) {
                    let speed = self.dice.within(50.0, 80.0);
                    // The yarn is in front of the paws, so not to the edge
                    self.go_somewhere(seen, speed, 0.7);
                }
                self.steps.extend([Step::Wait(0.3), Step::Now(Do::DropYarn), Step::Wait(0.6)]);
            }
            Act::Sit => {
                let speed = self.dice.within(50.0, 90.0);
                self.go_somewhere(seen, speed, 1.0);
                self.steps.push_back(Step::Wait(self.dice.within(4.0, 9.0)));
                if self.dice.within(0.0, 1.0) < 0.25 {
                    let loud = self.dice.within(0.1, 0.5);
                    self.steps.extend([Step::Now(Do::Meow(loud)), Step::Wait(1.5)]);
                }
            }
            Act::Sleep => {
                self.tired = 0.0;
                let speed = self.dice.within(50.0, 75.0);
                if seen.island.bed == Bed::House {
                    // In at the door, and round to look out of it
                    self.steps.extend([
                        Step::Go { to: seen.island.before_house(), speed, bend: 0.0 },
                        Step::Now(Do::Visit(true)),
                        Step::Go { to: seen.island.in_house(), speed: 42.0, bend: 0.0 },
                        Step::Wait(0.2),
                        Step::Go { to: seen.island.bed(), speed: 45.0, bend: 0.0 },
                        Step::Now(Do::Face(IN_HOUSE_YAW)),
                        Step::Wait(0.6),
                    ]);
                } else {
                    self.steps.push_back(Step::Go { to: seen.island.bed(), speed, bend: 0.0 });
                }
                self.steps.extend([
                    Step::Now(Do::KeepAwake(false)),
                    // It takes about 5 seconds to lie down and fall asleep
                    Step::Wait(5.0 + self.dice.within(20.0, 60.0) * (1.0 + 0.3 * self.light.dark)),
                    Step::Rouse,
                    Step::Now(Do::KeepAwake(true)),
                    Step::Wait(0.4),
                ]);
            }
            Act::Trick => {
                let steps = match self.dice.within(0.0, 1.0) {
                    ..0.45 => [
                        Step::Scroll {
                            seconds: self.dice.within(0.5, 1.4),
                            way: if self.dice.within(0.0, 1.0) < 0.5 { -1.0 } else { 1.0 },
                        },
                        Step::Wait(0.9),
                    ],
                    0.45..0.7 => trick(Clip::Purr360),
                    0.7..0.85 => trick(Clip::SpinFall),
                    _ => [Step::Now(Do::Meow(self.dice.within(0.1, 0.7))), Step::Wait(1.3)],
                };
                self.steps.extend(steps);
            }
            Act::Eat => self.plan_meal(seen),
            Act::Stalk => self.plan_stalk(),
            Act::Scratch => {
                let speed = self.dice.within(60.0, 95.0);
                self.steps.extend([
                    Step::Go { to: seen.island.before_board(), speed, bend: 0.0 },
                    Step::Go { to: seen.island.board(), speed: 60.0, bend: 0.0 },
                    Step::Wait(self.dice.within(0.2, 0.5)),
                ]);
                for _ in 0..self.dice.count(2, 3) {
                    // One paw after the other, just before the last one is done
                    for i in 0..self.dice.count(6, 11) {
                        let side = if i % 2 == 0 { Side::Left } else { Side::Right };
                        let pause = self.dice.within(0.15, 0.19);
                        self.steps.extend([Step::Now(Do::Press(side)), Step::Wait(pause)]);
                    }
                    let pause = self.dice.within(0.6, 1.3);
                    self.steps.push_back(Step::Wait(pause));
                }
            }
        }
    }

    /// Slower and slower, then a jump that comes too late
    fn plan_stalk(&mut self) {
        let Some(to) = self.prey else { return };
        self.tired = (self.tired + 0.08).min(1.0);
        self.steps.extend([
            Step::Go { to, speed: self.dice.within(45.0, 65.0), bend: 0.0 },
            Step::Wait(self.dice.within(0.5, 1.2)),
            Step::Stalk { gap: self.dice.within(26.0, 34.0), speed: 26.0 },
            Step::Wait(self.dice.within(0.3, 0.8)),
            Step::Wiggle(self.dice.within(0.7, 1.1)),
            Step::Wait(0.12),
            Step::Stalk { gap: 3.0, speed: 330.0 },
            Step::Now(Do::Press(Side::Both)),
            Step::Wait(self.dice.within(0.6, 0.9)),
        ]);
        // Sometimes it runs after it
        for _ in 0..self.dice.count(0, 2) {
            let side = if self.dice.within(0.0, 1.0) < 0.5 { Side::Left } else { Side::Right };
            self.steps.extend([
                Step::Stalk { gap: 6.0, speed: self.dice.within(130.0, 190.0) },
                Step::Now(Do::Press(side)),
                Step::Wait(self.dice.within(0.4, 0.7)),
            ]);
        }
        self.steps.push_back(Step::Wait(self.dice.within(0.8, 2.0)));
        if self.dice.within(0.0, 1.0) < 0.35 {
            let loud = self.dice.within(0.1, 0.4);
            self.steps.extend([Step::Now(Do::Meow(loud)), Step::Wait(1.3)]);
        }
    }

    fn plan_meal(&mut self, seen: &Seen) {
        let (to, before) = (seen.island.at_bowl(), seen.island.before_bowl());
        let speed = self.dice.within(70.0, 110.0);
        self.steps.push_back(Step::Go { to: before, speed, bend: 0.0 });
        if seen.food == 0 {
            // Sits down in front of the empty bowl and asks for more
            self.hungry = 0.4;
            self.steps.extend([
                Step::Go { to, speed: 45.0, bend: 0.0 },
                Step::Wait(self.dice.within(1.4, 2.2)),
                Step::Now(Do::Meow(self.dice.within(0.2, 0.5))),
                Step::Wait(self.dice.within(2.0, 4.0)),
            ]);
            return;
        }
        self.hungry = 0.0;
        self.steps.extend([
            Step::Go { to, speed: 60.0, bend: 0.0 },
            Step::Wait(0.15),
            Step::Now(Do::Eat(true)),
            Step::Wait(0.45),
        ]);
        for _ in 0..self.dice.count(9, 14).min(seen.food) {
            let pause = self.dice.within(0.36, 0.62);
            self.steps.extend([Step::Now(Do::Bite), Step::Wait(pause)]);
        }
        self.steps.extend([Step::Now(Do::Eat(false)), Step::Wait(self.dice.within(0.6, 1.4))]);
    }

    /// `spread` is the part of the island to choose from
    fn go_somewhere(&mut self, seen: &Seen, speed: f64, spread: f64) {
        let island = seen.island;
        let mut to = (island.x, island.z);
        for _ in 0..12 {
            let (s, c) = self.dice.within(0.0, TAU).sin_cos();
            // The root spreads the places evenly over the floor
            let r = spread * island.r * self.dice.within(0.0, 1.0).sqrt();
            to = island.for_paws((island.x + r * c, island.z + r * s));
            if island.rests_clear(to, false) >= CLEAR {
                break;
            }
        }
        self.steps.push_back(Step::Go { to, speed, bend: spread * self.dice.within(-0.3, 0.3) });
    }

    fn begin(&mut self, step: Step, seen: &Seen) {
        let from = self.at;
        let far = |a: P, b: P| (a.0 - b.0).hypot(a.1 - b.1);
        match step {
            Step::Go { to, speed, bend } => {
                let aside = (from.1 - to.1, to.0 - from.0);
                let by = |bend: f64| {
                    let middle = ((from.0 + to.0) / 2.0 + aside.0 * bend, (from.1 + to.1) / 2.0 + aside.1 * bend);
                    seen.island.for_paws(middle)
                };
                // Round the bowl and the house if they're in the way
                let good = |by: P, more: f64| walks_clear(seen, [from, by, to]).min(CLEAR) - 3.0 * more.abs();
                let mut best = (good(by(bend), 0.0), by(bend));
                for more in [0.2, -0.2, 0.4, -0.4, 0.7, -0.7, 1.0, -1.0, 1.4, -1.4] {
                    let by = by(bend + more);
                    let good = good(by, more);
                    if good > best.0 {
                        best = (good, by);
                    }
                }
                let by = best.1;
                let length = (far(from, by) + far(by, to) + far(from, to)) / 2.0;
                // Starts and ends slowly, so its top speed is a little higher
                self.path = Path { from, by, to, seconds: (length / (speed * seen.cat) * 1.25).max(0.2) };
            }
            Step::Arrive { to } => {
                let by = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
                // Up and down looks shorter than it is on the floor
                let length = (from.0 - to.0).hypot((from.1 - to.1) * SE);
                self.path = Path { from, by, to, seconds: (length / 850.0).clamp(0.5, 2.4) };
            }
            _ => {}
        }
    }

    /// Whether the step is done
    fn go_on(&mut self, step: Step, dt: f64, seen: &Seen, out: &mut Vec<Do>) -> bool {
        match step {
            Step::Go { .. } | Step::Arrive { .. } => {
                let Path { from, by, to, seconds } = self.path;
                let k = smooth(self.t, 0.0, seconds);
                self.at = on_curve([from, by, to], k);
                self.t >= seconds
            }
            Step::Approach { gap, speed } => {
                const LONGEST: f64 = 3.5;
                let gap = if gap == 0.0 { 0.0 } else { gap + seen.yarn_radius };
                let there = self.approach(seen.yarn, gap, speed, dt, seen);
                (there && seen.yarn_speed < 110.0) || self.t >= LONGEST
            }
            Step::Stalk { gap, speed } => {
                // Once it's in the air, the cat soon gives up
                let longest = if self.stalking { 3.5 } else { 0.9 };
                let there = seen.fly.is_none_or(|fly| self.approach(fly, gap * seen.cat, speed, dt, seen));
                there || self.t >= longest
            }
            Step::Wiggle(seconds) => {
                if let Some(fly) = seen.fly {
                    let (dx, dz) = (fly.0 - self.at.0, fly.1 - self.at.1);
                    let turns = TAU * WIGGLES;
                    let by = WIGGLE * seen.cat * turns * (self.t * turns).cos() * dt;
                    let k = by / dx.hypot(dz).max(1e-6);
                    self.at = (self.at.0 - dz * k, self.at.1 + dx * k);
                }
                self.t >= seconds
            }
            Step::Wait(seconds) => self.t >= seconds,
            Step::Scroll { seconds, way } => {
                out.push(Do::Scroll(way * 900.0 * dt));
                self.t >= seconds
            }
            Step::Rouse => {
                if self.t <= dt {
                    // Far enough to notice, but not to startle it
                    self.at.0 -= 6.5;
                }
                self.t >= 0.2 && !lies(seen.state) || self.t >= 6.0
            }
            Step::Now(what) => {
                match what {
                    Do::Press(_) => self.stalking = false,
                    Do::TakeYarn => self.holding = true,
                    Do::DropYarn => self.holding = false,
                    _ => {}
                }
                out.push(what);
                true
            }
        }
    }

    /// A bit nearer to what's there, up to this gap; returns whether it's as
    /// near as it can get
    fn approach(&mut self, what: P, gap: f64, speed: f64, dt: f64, seen: &Seen) -> bool {
        let (dx, dz) = (self.at.0 - what.0, self.at.1 - what.1);
        let away = dx.hypot(dz);
        let k = if away < 1.0 { 0.0 } else { (gap / away).min(1.0) };
        let goal = beside(seen, what, (dx * k, dz * k));
        let left = (goal.0 - self.at.0).hypot(goal.1 - self.at.1);
        if left > 1e-6 {
            let next = round_things(seen, self.at, goal);
            let (dx, dz) = (next.0 - self.at.0, next.1 - self.at.1);
            let by = (speed * seen.cat).min(left * 7.0 + 12.0) * smooth(self.t, -0.05, 0.25) * dt;
            let k = (by / dx.hypot(dz).max(1e-6)).min(1.0);
            self.at = (self.at.0 + dx * k, self.at.1 + dz * k);
        }
        left < 3.0
    }
}

fn on_curve([from, by, to]: [P; 3], k: f64) -> P {
    let on = |a: f64, b: f64, c: f64| mix(mix(a, b, k), mix(b, c, k), k);
    (on(from.0, by.0, to.0), on(from.1, by.1, to.1))
}

/// How close the cat's feet come to the bowl or the house on this way, in cat
/// units. The body is drawn along behind the paws.
fn walks_clear(seen: &Seen, way: [P; 3]) -> f64 {
    // Not the house if it goes in or out
    let visits =
        seen.island.is_in_house(way[0]) || seen.island.is_in_house(way[2]) || seen.island.is_in_house(seen.body);
    walk(seen, seen.body, way, visits).0.min(seen.island.rests_clear(way[2], visits))
}

/// The same, but without looking how the cat stands in the end; also returns
/// where its body is then
fn walk(seen: &Seen, mut body: P, way: [P; 3], visits: bool) -> (f64, P) {
    const PARTS: u32 = 30;
    let mut nearest = f64::MAX;
    for i in 1..=PARTS {
        let mouse = on_curve(way, f64::from(i) / f64::from(PARTS));
        let (dx, dz) = (body.0 - mouse.0, body.1 - mouse.1);
        let k = (REACH * seen.cat / dx.hypot(dz).max(1e-6)).min(1.0);
        body = (mouse.0 + dx * k, mouse.1 + dz * k);
        nearest = nearest.min(seen.island.clear(body, mouse, visits));
    }
    (nearest, body)
}

/// Where the cat can sneak up to the butterfly from, while that sits on a
/// flower, without standing in the bowl or the house then or after its jump
fn stalk_from(seen: &Seen, at: P) -> Option<P> {
    let fly = seen.fly.filter(|_| seen.fly_rests)?;
    let end = seen.island.for_paws(fly);
    if (end.0 - fly.0).hypot(end.1 - fly.1) > PAW * seen.cat || seen.island.rests_clear(end, false) < CLEAR {
        return None;
    }
    // From the side where the cat is, if it can
    let near = (seen.body.0 - fly.0).atan2(seen.body.1 - fly.1);
    let sides = [0.0, 0.4, -0.4, 0.8, -0.8, 1.2, -1.2, 1.7, -1.7, 2.3, -2.3, 3.1];
    let straight = |a: P, b: P| [a, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), b];
    sides.into_iter().find_map(|side| {
        let (s, c) = (near + side).sin_cos();
        let from = seen.island.for_paws((fly.0 + LURK * seen.cat * s, fly.1 + LURK * seen.cat * c));
        let far = (from.0 - end.0).hypot(from.1 - end.1);
        // It may walk round things on its way there
        let (_, body) = walk(seen, seen.body, straight(at, from), false);
        let (clear, _) = walk(seen, body, straight(from, end), false);
        (far > 0.6 * LURK * seen.cat && clear >= CLEAR && seen.island.rests_clear(from, false) >= CLEAR).then_some(from)
    })
}

/// Where the mouse goes to be this far from something, on another side of it if
/// the cat would stand in the bowl or in a wall
fn beside(seen: &Seen, what: P, (x, z): P) -> P {
    let behind = 1.0 + REACH * seen.cat / x.hypot(z).max(1e-6);
    let sides = [0.0, 0.4, -0.4, 0.8, -0.8, 1.2, -1.2, 1.7, -1.7, 2.3, -2.3].map(|a: f64| {
        let (s, c) = a.sin_cos();
        let (x, z) = (x * c - z * s, x * s + z * c);
        let mouse = seen.island.for_paws((what.0 + x, what.1 + z));
        (mouse, (what.0 + x * behind, what.1 + z * behind))
    });
    let free = sides.iter().find(|(mouse, body)| seen.island.clear(*body, *mouse, false) >= CLEAR);
    free.unwrap_or(&sides[0]).0
}

/// Where to go first to get to `goal` without the body being drawn through the
/// bowl or the house
fn round_things(seen: &Seen, at: P, goal: P) -> P {
    seen.island.things().into_iter().fold(goal, |goal, thing| round(seen, at, goal, thing))
}

fn round(seen: &Seen, at: P, goal: P, [x, z, r]: [f64; 3]) -> P {
    let bowl = (x, z);
    let keep = r + 26.0 * seen.cat;
    let (dx, dz) = (goal.0 - at.0, goal.1 - at.1);
    let part = ((bowl.0 - at.0) * dx + (bowl.1 - at.1) * dz) / (dx * dx + dz * dz).max(1e-6);
    let off = (at.0 + part * dx - bowl.0, at.1 + part * dz - bowl.1);
    let near = off.0.hypot(off.1);
    if !(0.0..1.0).contains(&part) || near >= keep {
        return goal;
    }
    let k = if near < 1e-3 { 0.0 } else { 1.05 * keep / near };
    seen.island.for_paws((bowl.0 + off.0 * k, bowl.1 + off.1 * k))
}

fn lies(state: State) -> bool {
    matches!(state, State::Doing(Clip::LieDown | Clip::Sleep | Clip::Wake))
}

fn trick(clip: Clip) -> [Step; 2] {
    [Step::Now(Do::Trick(clip)), Step::Wait(clip.seconds() + 0.5)]
}

/// Random numbers (xorshift); good enough to decide what a cat or a butterfly
/// does
pub struct Dice(pub u64);

impl Dice {
    pub fn within(&mut self, from: f64, to: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        // The high bits are the most random; 53 of them fill an f64
        let share = (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64;
        from + (to - from) * share
    }

    /// `to` is included
    pub fn count(&mut self, from: u32, to: u32) -> u32 {
        self.within(f64::from(from), f64::from(to) + 1.0) as u32
    }
}

/// Different each time
pub fn seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_are_even_and_reach_both_ends() {
        let mut dice = Dice(7);
        let mut seen = [0; 4];
        for _ in 0..4000 {
            seen[dice.count(0, 3) as usize] += 1;
        }
        assert!(seen.iter().all(|n| (850..1150).contains(n)), "{seen:?}");
    }

    #[test]
    fn does_everything_but_nothing_three_times_in_a_row() {
        let mut pilot = Pilot::new((0.0, 0.0), 5);
        let mut acts = Vec::new();
        for _ in 0..3000 {
            (pilot.tired, pilot.hungry) = (0.5, 0.5);
            acts.push(pilot.choose());
        }
        assert!(acts.windows(3).all(|a| a[0] != a[1] || a[1] != a[2]));
        assert!(!acts.windows(2).any(|a| a == [Act::Sleep; 2]));
        for (act, weight) in ACTS {
            let share = acts.iter().filter(|a| **a == act).count() as f64 / 30.0;
            let weight = if act == Act::Stalk { 0.0 } else { weight };
            assert!((share - weight).abs() < 8.0, "{act:?}: {share}%");
        }
        pilot.prey = Some((0.0, 0.0));
        let stalks = (0..1000).filter(|_| pilot.choose() == Act::Stalk).count();
        assert!((300..480).contains(&stalks), "{stalks}");
    }

    #[test]
    fn scratches_most_after_a_nap() {
        let after = |last: Act| {
            let mut pilot = Pilot::new((0.0, 0.0), 3);
            let choose = |_: &i32| {
                (pilot.tired, pilot.last) = (0.1, [Some(last), None]);
                pilot.choose() == Act::Scratch
            };
            (0..2000).filter(choose).count()
        };
        assert!(after(Act::Sleep) > 700 && after(Act::Stroll) < 250);
    }

    #[test]
    fn a_hungry_cat_eats_more() {
        let meals = |hungry: f64| {
            let mut pilot = Pilot::new((0.0, 0.0), 9);
            let choose = |_: &i32| {
                pilot.hungry = hungry;
                pilot.choose() == Act::Eat
            };
            (0..2000).filter(choose).count()
        };
        assert!(meals(0.0) == 0 && meals(1.0) > 150);
    }

    #[test]
    fn sleeps_at_night_and_plays_at_dusk() {
        let share = |light: Light, acts: &[Act]| {
            let mut pilot = Pilot::new((0.0, 0.0), 9);
            pilot.light = light;
            let choose = |_: &i32| {
                (pilot.tired, pilot.hungry) = (0.5, 0.5);
                acts.contains(&pilot.choose())
            };
            (0..3000).filter(choose).count()
        };
        let dusk = Light { dusk: 1.0, dark: 0.0 };
        let naps = [dusk, Light::DAY, Light::NIGHT].map(|light| share(light, &[Act::Sleep]));
        assert!(naps[0] * 3 < naps[1] * 2 && naps[1] * 3 < naps[2] * 2, "{naps:?}");
        let play = [Light::NIGHT, Light::DAY, dusk].map(|light| share(light, &[Act::Hunt, Act::Stroll]));
        assert!(play.is_sorted(), "{play:?}");
    }

    #[test]
    fn a_tired_cat_sleeps_more() {
        let naps = |tired: f64| {
            let mut pilot = Pilot::new((0.0, 0.0), 9);
            let choose = |_: &i32| {
                pilot.tired = tired;
                pilot.choose() == Act::Sleep
            };
            (0..2000).filter(choose).count()
        };
        assert!(naps(1.0) > 3 * naps(0.0));
    }
}
