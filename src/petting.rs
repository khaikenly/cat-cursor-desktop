//! Notices when the mouse strokes the cat. The cat normally runs to the mouse,
//! so nobody could ever touch it: it holds still while the mouse comes over
//! its body slowly. Positions are on the screen, in cat units from the cat's
//! place on the floor; times are in seconds.

use crate::{
    pose::Pose,
    rig::{project, solve},
};

type P = (f64, f64);

/// How far from its spine and from its head the cat feels a hand
const BODY: f64 = 17.0;
const HEAD: f64 = 20.0;
/// How wide the way from its paws, where the mouse rests, to its body is
const WAY: f64 = 9.0;
/// A hand this much faster, in page pixels per second, only passes by
const FAST: f64 = 1500.0;
const MEASURE: f64 = 0.04;
/// How much rubbing makes the cat stop on the island, and purr
const STOPS: f64 = 20.0;
const PURRS: f64 = 55.0;
/// How far the hand comes back before that counts as another stroke
const BACK: f64 = 5.0;
/// How long the cat waits for a hand that rests on it, before and after it
/// purrs
const WAITS: f64 = 0.7;
const ENJOYS: f64 = 1.5;
/// Long strokes may leave the cat this far for this long
const BEYOND: f64 = 30.0;
const GONE: f64 = 0.45;

/// Where the cat can be touched
pub struct Body {
    hips: P,
    chest: P,
    head: P,
    paws: P,
}

impl Body {
    /// `paws` is where the cat keeps its front paws: at the mouse it follows
    pub fn new(pose: &Pose, paws: P) -> Self {
        let s = solve(pose);
        Self { hips: project(s.pelvis), chest: project(s.chest), head: project(s.head), paws }
    }

    /// Negative on the cat, otherwise the distance to it
    fn off(&self, p: P) -> f64 {
        (from_line(p, self.hips, self.chest) - BODY).min(from_line(p, self.chest, self.head) - HEAD)
    }

    /// On its way from the paws to the body
    fn is_on_way(&self, p: P) -> bool {
        let (way, by) = (minus(self.chest, self.paws), minus(p, self.paws));
        let l = len(way).max(1e-6);
        let along = (by.0 * way.0 + by.1 * way.1) / l;
        let across = (by.0 * way.1 - by.1 * way.0).abs() / l;
        along > 1.0 && along < l && across < WAY.min(along)
    }

    /// Over the middle of the cat
    #[cfg(test)]
    pub fn middle(&self) -> P {
        self.chest
    }
}

fn minus(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}

fn len(a: P) -> f64 {
    a.0.hypot(a.1)
}

/// The distance to the line between two points
fn from_line(p: P, a: P, b: P) -> f64 {
    let (line, to) = (minus(b, a), minus(p, a));
    let t = (to.0 * line.0 + to.1 * line.1) / (line.0 * line.0 + line.1 * line.1).max(1e-6);
    let t = t.clamp(0.0, 1.0);
    len(minus(to, (line.0 * t, line.1 * t)))
}

struct Hand {
    at: P,
    moved_at: f64,
    /// Where and when its speed was measured last
    from: (P, f64),
    /// Where this stroke started and the farthest it went
    start: P,
    tip: P,
    strokes: u32,
    /// How far it has moved on the cat
    rubbed: f64,
    /// When it left the cat
    left_at: Option<f64>,
    /// How far to the right of the head it is, from -1 to 1
    side: f64,
}

#[derive(Default)]
pub struct Petting(Option<Hand>);

impl Petting {
    /// The mouse is at `p`. `scale` is page pixels per cat unit; `calm` says
    /// that the cat could start to wait for a hand now. Returns whether there's
    /// a hand on the cat.
    pub fn moved(&mut self, p: P, at: f64, scale: f64, body: &Body, calm: bool) -> bool {
        let off = body.off(p);
        let Some(hand) = &mut self.0 else {
            if calm && (off <= 0.0 || body.is_on_way(p)) {
                self.0 = Some(Hand {
                    at: p,
                    moved_at: at,
                    from: (p, at),
                    start: p,
                    tip: p,
                    strokes: 0,
                    rubbed: 0.0,
                    left_at: None,
                    side: 0.0,
                });
            }
            return self.0.is_some();
        };
        let step = len(minus(p, hand.at));
        if step == 0.0 {
            return true;
        }
        let purrs = hand.purrs();
        if at - hand.from.1 >= MEASURE {
            let speed = len(minus(p, hand.from.0)) * scale / (at - hand.from.1);
            hand.from = (p, at);
            if speed > if purrs { 2.0 * FAST } else { FAST } {
                self.0 = None;
                return false;
            }
        }
        (hand.at, hand.moved_at) = (p, at);
        // A little more than it takes to start, so the edge isn't jumpy
        if off > 4.0 && !body.is_on_way(p) {
            let since = *hand.left_at.get_or_insert(at);
            if !purrs || off > BEYOND || at - since > GONE {
                self.0 = None;
                return false;
            }
        } else {
            hand.left_at = None;
        }
        if off <= 4.0 {
            hand.rubbed += step;
            hand.side = ((p.0 - body.head.0) / HEAD).clamp(-1.0, 1.0);
        }
        let (stroke, back) = (minus(hand.tip, hand.start), minus(p, hand.tip));
        if len(back) > BACK && stroke.0 * back.0 + stroke.1 * back.1 < 0.0 {
            hand.strokes += 1;
            (hand.start, hand.tip) = (hand.tip, p);
        } else if len(minus(p, hand.start)) > len(stroke) {
            hand.tip = p;
        }
        true
    }

    /// Takes away a hand that rests or is gone; returns whether it did
    pub fn update(&mut self, now: f64) -> bool {
        let over = self.0.as_ref().is_some_and(|hand| {
            now - hand.moved_at > if hand.purrs() { ENJOYS } else { WAITS }
                || hand.left_at.is_some_and(|at| now - at > GONE)
        });
        if over {
            self.0 = None;
        }
        over
    }

    /// Returns whether there was a hand
    pub fn stop(&mut self) -> bool {
        self.0.take().is_some()
    }

    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }

    /// The hand moves on the cat, not only past it
    pub fn stops_it(&self) -> bool {
        self.0.as_ref().is_some_and(|hand| hand.rubbed > STOPS)
    }

    /// On which side of its head the hand is, from -1 to 1, while it purrs
    pub fn enjoys(&self) -> Option<f64> {
        self.0.as_ref().filter(|hand| hand.purrs()).map(|hand| hand.side)
    }
}

impl Hand {
    /// To and fro, not once across
    fn purrs(&self) -> bool {
        self.strokes > 0 && self.rubbed > PURRS
    }
}
