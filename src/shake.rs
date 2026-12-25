//! Recognises the mouse being shaken: hard makes the cat dizzy, gently makes
//! it purr.

use std::collections::VecDeque;

/// One stroke in one direction; positions in page pixels, times in seconds
#[derive(Debug, Clone, Copy)]
struct Stroke {
    length: f64,
    seconds: f64,
    /// Distance really covered, longer than `length` when the stroke curves
    path: f64,
    way: (f64, f64),
    from: f64,
    to: f64,
    middle: (f64, f64),
}

/// The stroke being made: where it began and the farthest point so far
#[derive(Debug, Clone, Copy)]
struct Current {
    start: (f64, f64),
    start_at: f64,
    end: (f64, f64),
    end_at: f64,
    path: f64,
    path_to_end: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Hard,
    Gentle,
}

/// What the latest strokes add up to
#[derive(Debug, Clone, Copy, Default)]
pub struct Reading {
    pub strokes: usize,
    pub kind: Option<Kind>,
    /// Middle and length of the last strokes
    pub x: f64,
    pub y: f64,
    pub length: f64,
}

#[derive(Default)]
pub struct Shake {
    strokes: VecDeque<Stroke>,
    last: Option<(f64, f64)>,
    current: Option<Current>,
}

impl Shake {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Adds a mouse position; true when it completes a stroke
    pub fn add(&mut self, x: f64, y: f64, now: f64) -> bool {
        let here = (x, y);
        let (Some(last), Some(c)) = (self.last, &mut self.current) else {
            self.last = Some(here);
            self.current =
                Some(Current { start: here, start_at: now, end: here, end_at: now, path: 0.0, path_to_end: 0.0 });
            return false;
        };
        let moved = (x - last.0).hypot(y - last.1);
        let (dx, dy) = (c.end.0 - c.start.0, c.end.1 - c.start.1);
        let length = dx.hypot(dy);
        if moved < 2.5 {
            if length < 4.0 {
                c.start_at = now;
            }
            return false;
        }
        self.last = Some(here);
        c.path += moved;
        let onward = if length < 4.0 { 0.0 } else { ((x - c.end.0) * dx + (y - c.end.1) * dy) / length };
        if onward >= 0.0 {
            (c.end, c.end_at, c.path_to_end) = (here, now, c.path);
            return false;
        }
        if -onward < (0.1 * length).max(5.0) {
            return false;
        }
        self.strokes.push_back(Stroke {
            length,
            seconds: (c.end_at - c.start_at).max(0.004),
            path: c.path_to_end,
            way: (dx / length, dy / length),
            from: c.start_at,
            to: c.end_at,
            middle: ((c.end.0 + c.start.0) / 2.0, (c.end.1 + c.start.1) / 2.0),
        });
        if self.strokes.len() > 24 {
            self.strokes.pop_front();
        }
        let back = (x - c.end.0).hypot(y - c.end.1);
        *c = Current { start: c.end, start_at: c.end_at, end: here, end_at: now, path: back, path_to_end: back };
        true
    }

    /// The latest strokes, newest first, that go straight back and forth
    fn chain(&self) -> Vec<Stroke> {
        let mut out: Vec<Stroke> = Vec::new();
        for s in self.strokes.iter().rev() {
            let straight = 1.27 + if s.length < 32.0 { 4.5 } else { 1.5 } / s.length;
            let follows = out
                .last()
                .is_none_or(|next| s.way.0 * next.way.0 + s.way.1 * next.way.1 <= -0.78 && next.from - s.to <= 0.06);
            if s.length < 7.0 || s.seconds > 0.6 || s.path / s.length > straight || !follows {
                break;
            }
            out.push(*s);
        }
        out
    }

    pub fn read(&self, now: f64) -> Reading {
        let chain = self.chain();
        let Some(current) = self.current.filter(|_| chain.first().is_some_and(|s| now - s.to < 0.42)) else {
            return Reading::default();
        };
        let mut reading = Reading { strokes: chain.len(), ..Default::default() };
        let newest = &chain[..chain.len().min(2)];
        for s in newest {
            reading.x += s.middle.0 / newest.len() as f64;
            reading.y += s.middle.1 / newest.len() as f64;
            reading.length = reading.length.max(s.length);
        }
        reading.kind =
            if is_hard(&chain) { Some(Kind::Hard) } else { is_gentle(&chain, &current, now).then_some(Kind::Gentle) };
        reading
    }
}

fn length(strokes: &[Stroke]) -> f64 {
    strokes.iter().map(|s| s.length).sum()
}

fn seconds(strokes: &[Stroke]) -> f64 {
    strokes.iter().map(|s| s.seconds).sum()
}

fn speed(strokes: &[Stroke]) -> f64 {
    length(strokes) / seconds(strokes)
}

/// Shortest stroke compared with the longest
fn evenness(strokes: &[Stroke]) -> f64 {
    let lengths = || strokes.iter().map(|s| s.length);
    lengths().fold(f64::MAX, f64::min) / lengths().fold(0.0, f64::max)
}

fn is_hard(chain: &[Stroke]) -> bool {
    let Some(s) = chain.get(..4) else { return false };
    seconds(s) <= 1.0
        && length(s) / 4.0 >= 55.0
        && speed(s) >= 1100.0
        && s.iter().all(|s| s.length / s.seconds >= 420.0)
        && evenness(s) >= 0.25
}

fn is_gentle(chain: &[Stroke], current: &Current, now: f64) -> bool {
    const FASTEST: f64 = 1100.0;
    const GROWS: f64 = 1.5;
    let counts = |s: &Stroke| now - s.from < 2.6 && s.length <= 200.0 && s.seconds >= 0.06;
    let n = chain.iter().take_while(|s| counts(s)).count();
    // All strokes that count must be the newest ones, without a gap
    if n < 3 || chain[n..].iter().any(counts) {
        return false;
    }
    let s = &chain[..n];
    let average = length(s) / n as f64;
    let drift = (s[0].middle.0 - s[2].middle.0).hypot(s[0].middle.1 - s[2].middle.1);
    let now_long = (current.end.0 - current.start.0).hypot(current.end.1 - current.start.1);
    let now_speed = now_long / (current.end_at - current.start_at).max(0.03);
    // Getting faster: this may become a hard shake
    let speeding_up = speed(&s[..2]) > GROWS * speed(&s[2..])
        || (now_long > 0.6 * s[0].length && now_speed > GROWS * 1.25 * speed(s));
    now - s[n - 1].from >= 0.45
        && seconds(s) / n as f64 <= 0.36
        && (40.0..FASTEST).contains(&speed(s))
        && speed(&s[..2]) < FASTEST
        && evenness(&s[..3]) >= 0.3
        && drift < 1.1 * average
        && !speeding_up
}
