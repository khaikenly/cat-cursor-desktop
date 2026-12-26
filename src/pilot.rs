//! Lets the cat live by itself on the island. The cat only knows how to follow
//! a mouse, so this plays the mouse: it decides what to do next and moves,
//! clicks and drags like someone playing with the cat would.

use std::{
    collections::VecDeque,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    cat::{Side, State},
    clips::Clip,
    island::Island,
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
}

/// What the pilot looks at before it decides
pub struct Seen<'a> {
    pub island: &'a Island,
    pub state: State,
    /// Page pixels per cat unit
    pub cat: f64,
    pub yarn: P,
    pub yarn_radius: f64,
    pub yarn_speed: f64,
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
}

const ACTS: [(Act, f64); 7] = [
    (Act::Stroll, 23.0),
    (Act::Hunt, 28.0),
    (Act::Carry, 10.0),
    (Act::Sit, 14.0),
    (Act::Sleep, 12.0),
    (Act::Trick, 7.0),
    (Act::Scratch, 6.0),
];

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
    /// The cat has come to the island
    arrived: bool,
    last: [Option<Act>; 2],
    /// From 0 to 1; makes naps more likely
    tired: f64,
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
            arrived: false,
            last: [None; 2],
            tired: 0.3,
        }
    }

    pub fn is_careful(&self) -> bool {
        self.careful
    }

    pub fn has_arrived(&self) -> bool {
        self.arrived
    }

    /// Forgets what it was doing; nothing is held any more
    pub fn reset(&mut self) {
        self.steps.clear();
        (self.t, self.lift) = (0.0, 0.0);
        (self.holding, self.careful) = (false, false);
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
        self.tired = (self.tired + dt / 150.0).min(1.0);
        let goal = if self.holding { seen.yarn_radius * CE } else { 0.0 };
        // As fast as the cat lowers its paws to the yarn
        let lift = self.lift + (goal - self.lift) * (1.0 - (-dt / 0.06).exp());
        let lifted = std::mem::replace(&mut self.lift, lift) != lift && (goal - lift).abs() > 0.01;
        let before = self.at;

        if self.steps.is_empty() {
            self.arrived = true;
            let act = self.choose();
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

    fn choose(&mut self) -> Act {
        let weigh = |act: Act, weight: f64| {
            let again = self.last == [Some(act); 2] || (act == Act::Sleep && self.last[0] == Some(act));
            match act {
                _ if again => 0.0,
                Act::Sleep => weight * (0.2 + 2.0 * self.tired),
                // What cats like best after a nap
                Act::Scratch if self.last[0] == Some(Act::Sleep) => weight * 12.0,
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
                self.steps.extend([
                    Step::Go { to: seen.island.bed(), speed: self.dice.within(50.0, 75.0), bend: 0.0 },
                    Step::Now(Do::KeepAwake(false)),
                    // It takes about 5 seconds to lie down and fall asleep
                    Step::Wait(5.0 + self.dice.within(20.0, 60.0)),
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

    /// `spread` is the part of the island to choose from
    fn go_somewhere(&mut self, seen: &Seen, speed: f64, spread: f64) {
        let island = seen.island;
        let (s, c) = self.dice.within(0.0, std::f64::consts::TAU).sin_cos();
        // The root spreads the places evenly over the floor
        let r = spread * island.r * self.dice.within(0.0, 1.0).sqrt();
        let to = island.for_paws((island.x + r * c, island.z + r * s));
        self.steps.push_back(Step::Go { to, speed, bend: spread * self.dice.within(-0.3, 0.3) });
    }

    fn begin(&mut self, step: Step, seen: &Seen) {
        let from = self.at;
        let far = |a: P, b: P| (a.0 - b.0).hypot(a.1 - b.1);
        match step {
            Step::Go { to, speed, bend } => {
                let aside = (from.1 - to.1, to.0 - from.0);
                let middle = ((from.0 + to.0) / 2.0 + aside.0 * bend, (from.1 + to.1) / 2.0 + aside.1 * bend);
                let by = seen.island.for_paws(middle);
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
                let on_curve = |a: f64, b: f64, c: f64| mix(mix(a, b, k), mix(b, c, k), k);
                self.at = (on_curve(from.0, by.0, to.0), on_curve(from.1, by.1, to.1));
                self.t >= seconds
            }
            Step::Approach { gap, speed } => {
                const LONGEST: f64 = 3.5;
                let (dx, dz) = (self.at.0 - seen.yarn.0, self.at.1 - seen.yarn.1);
                let away = dx.hypot(dz);
                let gap = if gap == 0.0 { 0.0 } else { gap + seen.yarn_radius };
                let k = if away < 1.0 { 0.0 } else { (gap / away).min(1.0) };
                let goal = seen.island.for_paws((seen.yarn.0 + dx * k, seen.yarn.1 + dz * k));
                let (dx, dz) = (goal.0 - self.at.0, goal.1 - self.at.1);
                let left = dx.hypot(dz);
                if left > 1e-6 {
                    let by = (speed * seen.cat).min(left * 7.0 + 12.0) * smooth(self.t, -0.05, 0.25) * dt;
                    let k = (by / left).min(1.0);
                    self.at = (self.at.0 + dx * k, self.at.1 + dz * k);
                }
                (left < 3.0 && seen.yarn_speed < 110.0) || self.t >= LONGEST
            }
            Step::Wait(seconds) => self.t >= seconds,
            Step::Scroll { seconds, way } => {
                out.push(Do::Scroll(way * 900.0 * dt));
                self.t >= seconds
            }
            Step::Rouse => {
                let lies = |s| matches!(s, State::Doing(Clip::LieDown | Clip::Sleep | Clip::Wake));
                if self.t <= dt {
                    // Far enough to notice, but not to startle it
                    self.at.0 -= 6.5;
                }
                self.t >= 0.2 && !lies(seen.state) || self.t >= 6.0
            }
            Step::Now(what) => {
                match what {
                    Do::TakeYarn => self.holding = true,
                    Do::DropYarn => self.holding = false,
                    _ => {}
                }
                out.push(what);
                true
            }
        }
    }
}

fn trick(clip: Clip) -> [Step; 2] {
    [Step::Now(Do::Trick(clip)), Step::Wait(clip.seconds() + 0.5)]
}

/// Random numbers (xorshift); good enough to decide what a cat does
struct Dice(u64);

impl Dice {
    fn within(&mut self, from: f64, to: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        // The high bits are the most random; 53 of them fill an f64
        let share = (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64;
        from + (to - from) * share
    }

    /// `to` is included
    fn count(&mut self, from: u32, to: u32) -> u32 {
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
            pilot.tired = 0.5;
            acts.push(pilot.choose());
        }
        assert!(acts.windows(3).all(|a| a[0] != a[1] || a[1] != a[2]));
        assert!(!acts.windows(2).any(|a| a == [Act::Sleep; 2]));
        for (act, weight) in ACTS {
            let share = acts.iter().filter(|a| **a == act).count() as f64 / 30.0;
            assert!((share - weight).abs() < 8.0, "{act:?}: {share}%");
        }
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
