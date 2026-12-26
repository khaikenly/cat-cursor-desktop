//! What happens on the screen: the cat, the ball of yarn and the small marks
//! around them, driven by mouse events. Positions are in page pixels from the
//! display's corner, times in seconds.

use std::f64::consts::TAU;

use crate::{
    cat::{Cat, Placed, Side, State},
    clips::Clip,
    island::{CARD_LIGHT, Corner, Island},
    math::{mix, smooth},
    mouse::Button,
    ops::{Line, Ops},
    pilot::{Do, Pilot, Seen},
    pose::ROOT_YAW,
    rig::{CE, SE},
    volume::Volume,
    yarn::Yarn,
};

/// Room above and below that the yarn and the volume pill keep clear
const TOP: f64 = 74.0;
const BOTTOM: f64 = 160.0;
/// How far the mouse moves with a button down before it counts as dragging
const DRAG_START: f64 = 4.0;
/// and how long the button is down before the cat takes the yarn anyway
const DRAG_WAIT: f64 = 0.22;
const RIPPLE_SECONDS: f64 = 0.5;
/// How long the island takes to appear and to go away
const ISLAND_SECONDS: f64 = 0.35;
/// How long a bit of card stays that the cat scratched off
const SCRAP_SECONDS: f64 = 0.9;

/// Something to hear
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Hit(Side),
    /// A paw on the scratching board
    Scratch,
    Meow {
        loud: f64,
    },
    Changed {
        from: State,
        to: State,
    },
}

/// The cat starts large in the middle of the screen, then goes to the mouse
struct Intro {
    t: f64,
    /// 0 in the middle, 1 at the mouse
    k: f64,
    loading: bool,
}

const INTRO_LOADED: f64 = 1.6;
const INTRO_MOVES: f64 = 1.8;
const INTRO_ENDS: f64 = 2.55;

struct Press {
    x: f64,
    y: f64,
    since: f64,
    /// The cat holds it
    held: bool,
    /// For how long
    t: f64,
}

/// A press on a file: the cat holds it once it's dragged
struct FilePress {
    x: f64,
    y: f64,
    tried: bool,
    held: bool,
}

struct Ripple {
    x: f64,
    y: f64,
    t: f64,
    size: f64,
}

/// A bit of card that flies off the scratching board. Lengths are in cat
/// units.
struct Scrap {
    /// On the floor, in page pixels
    from: (f64, f64),
    /// Its speed there and upwards
    speed: (f64, f64, f64),
    turn: f64,
    t: f64,
}

impl Scrap {
    /// Relative to where it started: on the floor and up
    fn at(&self) -> (f64, f64, f64) {
        const GRAVITY: f64 = 330.0;
        let (x, z, up) = self.speed;
        // It stays where it lands
        let t = self.t.min(2.0 * up / GRAVITY);
        (x * t, z * t, (up - GRAVITY / 2.0 * t) * t)
    }
}

pub struct Stage {
    width: f64,
    height: f64,
    pub cat: Cat,
    pub yarn: Yarn,
    show_yarn: bool,
    reduced_motion: bool,
    /// Chosen by the user
    size: f64,
    intro: Option<Intro>,
    /// The cat follows the mouse
    attached: bool,
    mouse: Option<(f64, f64)>,
    over_menu: bool,
    /// 0 normally, 1 when shrunk over a menu
    shrink: f64,
    yarn_press: Option<Press>,
    file_press: Option<FilePress>,
    ripples: Vec<Ripple>,
    scraps: Vec<Scrap>,
    /// How many there were, which makes each fly differently
    scrap_count: u32,
    /// How visible the pointer dot is
    dot: f64,
    /// The cat has just held the yarn, so it's drawn over the cat's paws
    yarn_held: bool,
    /// Where the cat stood before, on the floor
    cat_before: Option<(f64, f64)>,
    pub volume: Volume,
    pub placed: Option<Placed>,
    events: Vec<Event>,
    /// Plays with the cat while it's on the island, instead of the mouse
    pilot: Option<Pilot>,
    /// Stays a moment after the cat left
    island: Option<Island>,
    /// How visible it is
    island_shown: f64,
    corner: Corner,
    island_size: f64,
}

impl Stage {
    pub fn new(width: f64, height: f64, size: f64, reduced_motion: bool) -> Self {
        let (x, y) = (width / 2.0 - 34.0, height * 0.54);
        let small = width.min(height) < 560.0;
        let mut stage = Self {
            width,
            height,
            cat: Cat::new(x, y, 1.0, reduced_motion),
            yarn: Yarn::new(width, top(small), height - BOTTOM, yarn_scale(small)),
            show_yarn: true,
            reduced_motion,
            size,
            intro: Some(Intro { t: 0.0, k: 0.0, loading: true }),
            attached: false,
            mouse: None,
            over_menu: false,
            shrink: 0.0,
            yarn_press: None,
            file_press: None,
            ripples: Vec::new(),
            scraps: Vec::new(),
            scrap_count: 0,
            dot: 0.0,
            yarn_held: false,
            cat_before: None,
            volume: Volume::default(),
            placed: None,
            events: Vec::new(),
            pilot: None,
            island: None,
            island_shown: 0.0,
            corner: Corner::default(),
            island_size: 1.0,
        };
        stage.cat = Cat::new(x, y, stage.intro_scale() * size, reduced_motion);
        stage.cat.set_bounds(width, height);
        stage.cat.set_loading(true);
        stage
    }

    fn is_small(&self) -> bool {
        self.width.min(self.height) < 560.0
    }

    /// Page pixels per cat unit at size 100%
    fn scale(&self) -> f64 {
        if self.is_small() { 1.3 } else { 1.16 }
    }

    fn intro_scale(&self) -> f64 {
        (self.width / 185.0).min((self.height - 220.0) / 138.0).min(3.9)
    }

    /// The part between the clear rooms
    fn middle(&self) -> f64 {
        (top(self.is_small()) + self.height - BOTTOM) / 2.0
    }

    // What the user changes

    pub fn resize(&mut self, width: f64, height: f64) {
        (self.width, self.height) = (width, height);
        self.cat.set_bounds(width, height);
        self.shrink = 0.0;
        if self.intro.is_none() {
            self.apply_scale();
        }
        let small = self.is_small();
        self.yarn.set_bounds(width, top(small), height - BOTTOM, yarn_scale(small));
        self.cat_before = None;
        self.place_island(true);
    }

    /// Page pixels per cat unit at the size the user chose
    fn cat_scale(&self) -> f64 {
        self.scale() * self.size
    }

    fn apply_scale(&mut self) {
        self.cat.set_scale(self.scale() * (1.0 - 0.42 * self.shrink) * self.size);
    }

    pub fn set_size(&mut self, size: f64) {
        self.size = size;
        if self.intro.is_none() {
            self.apply_scale();
        }
        self.place_island(false);
    }

    pub fn set_show_yarn(&mut self, on: bool) {
        self.show_yarn = on;
        self.cat_before = None;
        if !self.shows_yarn() && self.yarn_press.take().is_some_and(|p| p.held) {
            self.cat.drop();
        }
    }

    pub fn set_reduced_motion(&mut self, on: bool) {
        self.reduced_motion = on;
        self.cat.set_reduced_motion(on);
    }

    pub fn set_over_menu(&mut self, on: bool) {
        self.over_menu = on && !self.is_home();
    }

    // The island

    pub fn is_home(&self) -> bool {
        self.pilot.is_some()
    }

    /// The cat is on the island, no longer on its way there
    pub fn has_arrived(&self) -> bool {
        self.pilot.as_ref().is_some_and(Pilot::has_arrived)
    }

    /// The cat leaves the mouse and lives on an island in this corner, where
    /// `seed` decides what it does. Also changes the island it's on.
    pub fn go_home(&mut self, corner: Corner, size: f64, seed: u64, at: f64) {
        let new = !self.is_home() || corner != self.corner;
        self.volume.released(at);
        (self.corner, self.island_size) = (corner, size);
        self.mouse = None;
        self.pilot.get_or_insert_with(|| Pilot::new(self.cat.mouse(), seed));
        self.place_island(new);
    }

    /// The cat follows the mouse again, from the next time it moves
    pub fn leave_home(&mut self) {
        self.let_go();
        if self.pilot.take().is_some() {
            self.cat.keep_awake(false);
            self.yarn.set_circle(None);
            self.cat_before = None;
        }
    }

    /// Puts the island where it belongs. A new one appears with new yarn.
    fn place_island(&mut self, new: bool) {
        if self.pilot.is_none() {
            return;
        }
        self.let_go();
        let page = (self.width, self.height);
        let island = Island::new(page, self.island_size, self.size, self.cat_scale(), self.corner);
        if new && self.island.as_ref() != Some(&island) {
            self.island_shown = 0.0;
        }
        self.yarn.set_circle(Some(island.for_yarn(self.yarn.r)));
        if new {
            self.yarn.drop_at(island.x + 0.15 * island.r, island.z + 0.4 * island.r);
        }
        if let Some(pilot) = &mut self.pilot {
            pilot.arrive(&island);
        }
        self.island = Some(island);
    }

    /// The island and how visible it is, from 0 to 1
    pub fn island(&self) -> Option<(&Island, f64)> {
        self.island.as_ref().map(|island| (island, self.island_shown))
    }

    fn update_island(&mut self, dt: f64, now: f64) {
        let by = dt / ISLAND_SECONDS;
        self.island_shown = (self.island_shown + if self.is_home() { by } else { -by }).clamp(0.0, 1.0);
        if !self.is_home() && self.island_shown == 0.0 {
            self.island = None;
        }
        if self.intro.is_some() {
            return;
        }
        let cat = self.cat_scale();
        let (Some(pilot), Some(island)) = (&mut self.pilot, &self.island) else { return };
        let seen = Seen {
            island,
            state: self.placed.as_ref().map_or(State::Doing(Clip::Idle), |p| p.state),
            cat,
            yarn: (self.yarn.x, self.yarn.z),
            yarn_radius: self.yarn.r,
            yarn_speed: self.yarn.speed(),
        };
        for what in pilot.update(dt, &seen) {
            self.obey(what, now);
        }
    }

    fn obey(&mut self, what: Do, now: f64) {
        let (x, y) = self.cat.mouse();
        match what {
            Do::Move(x, y) => self.cat.mouse_moved(x, y, now),
            Do::Press(side) => self.cat.press(side, x, y, now),
            Do::TakeYarn => {
                self.yarn_press = Some(Press { x, y, since: now, held: false, t: 0.0 });
                self.take_yarn();
            }
            Do::DropYarn => {
                if self.yarn_press.take().is_some_and(|p| p.held) {
                    self.cat.drop();
                    self.yarn.release();
                }
            }
            Do::Scroll(by) => self.cat.scrolled(0.0, by, now),
            Do::Trick(clip) => self.cat.do_trick(clip),
            Do::Meow(loud) => self.meow(loud),
            Do::KeepAwake(on) => self.cat.keep_awake(on),
        }
    }

    // The mouse

    pub fn mouse_moved(&mut self, x: f64, y: f64, at: f64) {
        self.mouse = Some((x, y));
        let far = |from: (f64, f64)| (x - from.0).hypot(y - from.1) > DRAG_START;
        if self.yarn_press.as_ref().is_some_and(|p| !p.held && far((p.x, p.y))) {
            self.take_yarn();
        }
        if self.attached {
            self.cat.mouse_moved(x, y, at);
        }
        if let Some(loud) = self.volume.mouse_moved(x, y, self.height, at) {
            self.meow(loud);
        }
        if let Some(press) = self.file_press.as_mut().filter(|p| !p.tried && far((p.x, p.y))) {
            press.tried = true;
            press.held = self.cat.grab(2.0, 0.0);
        }
    }

    /// `on_file` is for a left press on a file or folder
    pub fn pressed(&mut self, button: Button, on_file: bool, x: f64, y: f64, at: f64) {
        if button == Button::Left && on_file {
            self.file_press = Some(FilePress { x, y, tried: false, held: false });
            return;
        }
        self.mouse = Some((x, y));
        if let Some(intro) = &mut self.intro {
            intro.t = intro.t.max(INTRO_LOADED);
        }
        if button == Button::Left && self.yarn_press.is_none() && self.is_on_yarn(x, y) {
            self.yarn_press = Some(Press { x, y, since: at, held: false, t: 0.0 });
            return;
        }
        if button == Button::Left
            && let Some(change) = self.volume.pressed(x, y, self.height, at)
        {
            if let Some(loud) = change {
                self.meow(loud);
            }
            return;
        }
        if self.attached {
            let side = match button {
                Button::Left => Side::Left,
                Button::Right => Side::Right,
                Button::Middle => Side::Both,
            };
            self.cat.press(side, x, y, at);
        }
    }

    pub fn released(&mut self, button: Button, x: f64, y: f64, at: f64) {
        if button == Button::Left {
            if let Some(press) = self.file_press.take() {
                if press.held {
                    self.cat.drop();
                } else {
                    self.cat.press(Side::Left, x, y, at);
                }
                return;
            }
            self.volume.released(at);
        }
        if let Some(press) = self.yarn_press.take() {
            if press.held {
                self.cat.drop();
                self.yarn.release();
            } else if self.attached {
                self.cat.press(Side::Left, press.x, press.y, at);
            }
        }
    }

    /// Lines, positive is right and down
    pub fn scrolled(&mut self, dx: i32, dy: i32, at: f64) {
        const LINE: f64 = 16.0;
        if self.attached {
            self.cat.scrolled(f64::from(dx) * LINE, f64::from(dy) * LINE, at);
        }
    }

    pub fn volume_key(&mut self, key: crate::volume::Key, repeated: bool, at: f64) {
        self.volume.key(key, repeated, at);
        if self.attached {
            self.meow(if key == crate::volume::Key::Up { 1.0 } else { 0.0 });
        }
    }

    fn meow(&mut self, loud: f64) {
        if self.cat.meow(loud) {
            self.events.push(Event::Meow { loud });
        }
    }

    fn is_on_yarn(&self, x: f64, y: f64) -> bool {
        let center = self.yarn.center();
        let away = (x - center.0).hypot(y - center.1);
        self.show_yarn
            // Rolling yarn is easier to catch
            && ((self.yarn.speed() > 25.0 && away < self.yarn.r + 130.0)
                || away < self.yarn.r + 14.0
                || self.yarn.tail.iter().any(|t| (x - t.0).hypot(y - t.1 * SE) < 12.0))
    }

    fn take_yarn(&mut self) {
        if !self.attached || self.intro.is_some() {
            return; // tried again each frame
        }
        let r = self.yarn.r;
        if self.cat.grab(r * 1.45 / self.scale(), r * CE) {
            if let Some(press) = &mut self.yarn_press {
                press.held = true;
            }
        } else {
            self.yarn_press = None;
        }
    }

    // Each frame

    pub fn update(&mut self, dt: f64, now: f64) -> Vec<Event> {
        let dt = dt.clamp(1e-4, 0.05);
        self.update_intro(dt, now);
        let carrying = self.yarn_press.as_ref().is_some_and(|p| p.held);
        if self.intro.is_none() && !carrying {
            let goal = f64::from(u8::from(self.over_menu));
            if self.shrink != goal {
                let left = goal - self.shrink;
                self.shrink = if left.abs() < 0.01 { goal } else { self.shrink + left * (1.0 - (-dt / 0.07).exp()) };
                self.apply_scale();
            }
        }
        if self.yarn_press.as_ref().is_some_and(|p| !p.held && now - p.since >= DRAG_WAIT) {
            self.take_yarn();
        }
        self.update_island(dt, now);

        let mut placed = self.cat.update(dt, now);
        if let Some(from) = placed.previous {
            self.events.push(Event::Changed { from, to: placed.state });
        }
        if let Some(side) = placed.hit {
            let (x, y) = placed.mouse;
            let scratches = self.is_home() && self.island.as_ref().is_some_and(|i| i.is_on_board((x, y / SE)));
            self.events.push(if scratches { Event::Scratch } else { Event::Hit(side) });
            self.hit(side, (x, y), scratches);
        }
        if let Some(intro) = &self.intro {
            let scale = self.intro_scale();
            let k = intro.k;
            placed.x = mix(self.width / 2.0 - 14.0 * scale, placed.x, k);
            placed.y = mix(self.middle() + 48.0 * scale, placed.y, k);
        }
        if self.shows_yarn() {
            self.update_yarn(dt, &placed);
        }
        for ripple in &mut self.ripples {
            ripple.t += dt;
        }
        self.ripples.retain(|r| r.t < RIPPLE_SECONDS);
        for scrap in &mut self.scraps {
            scrap.t += dt;
        }
        self.scraps.retain(|s| s.t < SCRAP_SECONDS);

        let tricks = matches!(placed.state, State::Doing(Clip::SpinFall | Clip::Purr360));
        let lost = self.mouse.is_some() && self.intro.is_none() && placed.away > if tricks { 16.0 } else { 70.0 };
        let (goal, time) = if lost { (1.0, 0.1) } else { (0.0, 0.06) };
        self.dot += (goal - self.dot) * (1.0 - f64::exp(-dt / time));
        if self.dot < 0.02 {
            self.dot = 0.0;
        }
        self.volume.update(dt, now);
        self.placed = Some(placed);
        std::mem::take(&mut self.events)
    }

    fn update_intro(&mut self, dt: f64, now: f64) {
        let (big, normal) = (self.intro_scale(), self.scale());
        let Some(intro) = &mut self.intro else { return };
        intro.t += dt;
        if intro.t > INTRO_LOADED && std::mem::take(&mut intro.loading) {
            self.cat.set_loading(false);
        }
        let k = smooth(intro.t, INTRO_MOVES, INTRO_ENDS);
        intro.k = if self.reduced_motion { f64::from(u8::from(k > 0.5)) } else { k };
        self.cat.set_scale(mix(big, normal, intro.k) * self.size);
        if intro.t > INTRO_MOVES && !self.attached {
            self.attached = true;
            if let Some((x, y)) = self.mouse {
                self.cat.mouse_moved(x, y, now);
            }
        }
        if intro.t > INTRO_ENDS {
            self.intro = None;
            self.apply_scale();
        }
    }

    /// Bits of card fly away from a paw on the scratching board
    fn scratch(&mut self, (x, y): (f64, f64)) {
        for _ in 0..2 {
            self.scrap_count += 1;
            // Spreads them evenly without looking regular
            let spread = |by: f64| (f64::from(self.scrap_count) * by).fract();
            let (s, c) = (TAU * (0.875 + 0.4 * (spread(0.618) - 0.5))).sin_cos();
            let speed = 26.0 + 44.0 * spread(0.755);
            self.scraps.push(Scrap {
                from: (x, y / SE),
                speed: (s * speed, c * speed, 60.0 + 55.0 * spread(0.57)),
                turn: TAU * spread(0.324),
                t: 0.0,
            });
        }
    }

    /// A paw hit the floor: rings spread, and the yarn flies when it's near
    fn hit(&mut self, side: Side, (x, y): (f64, f64), scratches: bool) {
        if !self.shows_yarn() {
            return;
        }
        let scale = self.scale();
        let strong = if side == Side::Both { 1.4 } else { 1.0 };
        if !self.reduced_motion {
            if scratches {
                self.scratch((x, y));
            } else {
                self.ripples.push(Ripple { x, y, t: 0.0, size: scale * strong });
            }
        }
        let ball = &mut self.yarn;
        let (dx, dz) = (ball.x - x, ball.z - y / SE);
        let away = dx.hypot(dz);
        if away > ball.r + 26.0 * scale {
            return;
        }
        let aside = match side {
            Side::Both => 0.0,
            Side::Left => -0.22,
            Side::Right => 0.22,
        };
        let yaw = self.placed.as_ref().map_or(-std::f64::consts::FRAC_PI_4, |p| p.pose.values()[ROOT_YAW]);
        let (s, c) = (yaw + aside).sin_cos();
        let outwards = if away > 4.0 { 0.45 / away } else { 0.0 };
        let (x, z) = (s + dx * outwards, c + dz * outwards);
        let l = x.hypot(z);
        // On the island it shouldn't fly from one edge to the other
        let (far, up) = match &self.island {
            Some(island) if self.pilot.is_some() => (1.5 * island.r, 130.0),
            _ => (760.0 + 160.0 * scale, 210.0),
        };
        let speed = far * strong / if l == 0.0 { 1.0 } else { l };
        ball.vx *= 0.2;
        ball.vz *= 0.2;
        ball.push(x * speed, z * speed, up);
    }

    fn update_yarn(&mut self, dt: f64, cat: &Placed) {
        let yaw = cat.pose.root.yaw;
        let carried = self.yarn_press.as_mut().filter(|p| p.held);
        let carrying = carried.is_some();
        if let Some(press) = carried {
            press.t += dt;
            // From the mouse into the paws
            let ball = &mut self.yarn;
            let mouse = (cat.mouse.0, cat.mouse.1 + ball.r * CE);
            let (x, y) = cat.grip.map_or(mouse, |grip| {
                let (px, py) = (grip.x + yaw.sin() * ball.r * 0.85, grip.y + yaw.cos() * ball.r * 0.85 * SE);
                (mix(mouse.0, px, grip.strength), mix(mouse.1, py, grip.strength))
            });
            let k = (1.0 - (-dt / 0.035).exp()).max((press.t / 0.3).min(1.0));
            ball.carry(mix(ball.x, x, k), mix(ball.z, y / SE, k), dt);
            self.cat_before = None;
        } else if self.intro.is_none() && !self.is_yarn_wanted() {
            self.nudge_yarn(dt, cat);
        } else {
            self.cat_before = None;
        }
        let ball = &self.yarn;
        let near = (ball.x - cat.x).hypot(ball.z - cat.y / SE) < 30.0 * cat.scale + ball.r;
        self.yarn_held = (cat.grip.is_some() && (carrying || self.yarn_held)) || (self.yarn_held && near);
        self.yarn.step(dt, carrying);
    }

    /// The mouse is about to press the yarn, so the cat shouldn't kick it away
    fn is_yarn_wanted(&self) -> bool {
        if let Some(pilot) = &self.pilot {
            return pilot.is_careful();
        }
        let center = self.yarn.center();
        self.mouse.is_some_and(|(x, y)| (x - center.0).hypot(y - center.1) < self.yarn.r + 34.0)
    }

    /// The walking cat pushes the yarn out of its way
    fn nudge_yarn(&mut self, dt: f64, cat: &Placed) {
        let here = (cat.x, cat.y / SE);
        let before = self.cat_before.replace(here).unwrap_or(here);
        let speed = ((here.0 - before.0) / dt, (here.1 - before.1) / dt);
        let ball = &mut self.yarn;
        if ball.y > ball.r * 1.5 {
            return;
        }
        let (s, c) = cat.pose.root.yaw.sin_cos();
        let (dx, dz) = (ball.x - here.0 - s * 6.0 * cat.scale, ball.z - here.1 - c * 6.0 * cat.scale);
        let away = dx.hypot(dz);
        let away = if away == 0.0 { 1.0 } else { away };
        let reach = 13.0 * cat.scale + ball.r;
        if away >= reach {
            return;
        }
        let (ux, uz) = (dx / away, dz / away);
        ball.x += ux * (reach - away);
        ball.z += uz * (reach - away);
        let push = (speed.0 - ball.vx) * ux + (speed.1 - ball.vz) * uz;
        if push > 0.0 {
            ball.push(ux * push * 1.12, uz * push * 1.12, if push > 500.0 { 90.0 } else { 0.0 });
        }
    }

    /// The mouse is no longer watched, so nothing can stay held
    pub fn let_go(&mut self) {
        let held = self.yarn_press.take().is_some_and(|p| p.held) | self.file_press.take().is_some_and(|p| p.held);
        if held {
            self.cat.drop();
        }
        self.over_menu = false;
        if let Some(pilot) = &mut self.pilot {
            pilot.reset();
            self.cat.keep_awake(true);
            // It was still running
            if let Some(island) = self.island.as_ref().filter(|_| !pilot.has_arrived()) {
                pilot.arrive(island);
            }
        }
    }

    // What to show

    pub fn yarn_in_front(&self) -> bool {
        // Yarn that isn't shown mustn't change the order of the windows
        self.shows_yarn() && !self.yarn_held && self.placed.as_ref().is_some_and(|cat| self.yarn.z * SE > cat.y)
    }

    /// The island always has yarn
    pub fn shows_yarn(&self) -> bool {
        self.show_yarn || self.is_home()
    }

    /// Rings where a paw hit, bits of card and the dot where the mouse is
    pub fn marks(&self) -> Ops {
        let mut out = Ops::default();
        for ripple in &self.ripples {
            let t = ripple.t / RIPPLE_SECONDS;
            let r = ripple.size * (8.0 + 34.0 * (1.0 - (1.0 - t).powi(3)));
            let shape = || {
                let mut line = Line::default();
                line.ellipse((ripple.x, ripple.y), r, r * SE);
                line
            };
            out.fill(shape(), 0, 0.07 * (1.0 - t));
            out.stroke(shape(), 0xF6F6F3, 1.0 - t, 2.5 * (1.0 - t) + 0.5);
        }
        let cat = self.cat_scale();
        for scrap in &self.scraps {
            let (x, z, up) = scrap.at();
            let (x, y) = (scrap.from.0 + x * cat, (scrap.from.1 + z * cat) * SE - up * cat);
            let (s, c) = (scrap.turn + 9.0 * scrap.t.min(0.6)).sin_cos();
            let corner = |a: f64, b: f64| (x + (a * c - b * s) * cat, y + (a * s + b * c) * 0.7 * cat);
            let mut line = Line::default();
            line.polygon([corner(-3.6, -1.8), corner(3.2, -2.3), corner(3.8, 1.7), corner(-2.8, 2.2)]);
            out.fill(line, CARD_LIGHT, 1.0 - smooth(scrap.t, 0.6, SCRAP_SECONDS));
        }
        if let Some(cat) = self.placed.as_ref().filter(|_| self.dot > 0.0) {
            for (r, alpha) in [(7.5, 0.1), (6.0, 0.18), (4.5, 0.32)] {
                let mut line = Line::default();
                line.arc(cat.mouse, r, 0.0, TAU);
                out.fill(line, 0x3C3C3A, alpha * self.dot);
            }
        }
        out
    }
}

fn top(small: bool) -> f64 {
    if small { 62.0 } else { TOP }
}

fn yarn_scale(small: bool) -> f64 {
    if small { 1.2 } else { 1.15 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 75.0;

    struct Play {
        stage: Stage,
        now: f64,
        events: Vec<Event>,
    }

    impl Play {
        fn new() -> Self {
            Self { stage: Stage::new(2048.0, 1151.0, 1.0, false), now: 10.0, events: Vec::new() }
        }

        /// After the intro, with the mouse at `x`, `y`
        fn ready(x: f64, y: f64) -> Self {
            let mut play = Self::new();
            play.stage.mouse_moved(x, y, play.now);
            play.wait(4.0);
            play
        }

        fn wait(&mut self, seconds: f64) {
            for _ in 0..(seconds / DT) as usize {
                self.now += DT;
                let events = self.stage.update(DT, self.now);
                self.events.extend(events);
            }
        }

        /// Moves in a straight line
        fn drag(&mut self, from: (f64, f64), to: (f64, f64), seconds: f64) {
            let n = (seconds / DT) as usize;
            for i in 1..=n {
                let t = i as f64 / n as f64;
                self.stage.mouse_moved(mix(from.0, to.0, t), mix(from.1, to.1, t), self.now);
                self.wait(DT * 1.01);
            }
        }

        fn state(&self) -> State {
            self.stage.placed.as_ref().unwrap().state
        }

        fn went_through(&self, state: State) -> bool {
            self.events.iter().any(|e| matches!(e, Event::Changed { to, .. } if *to == state))
        }
    }

    #[test]
    fn starts_large_in_the_middle_then_goes_to_the_mouse() {
        let mut play = Play::new();
        play.stage.mouse_moved(400.0, 700.0, play.now);
        play.wait(1.0);
        let cat = play.stage.placed.as_ref().unwrap();
        assert!((cat.x - (1024.0 - 14.0 * 3.9)).abs() < 1.0 && cat.scale == 3.9, "{} {}", cat.x, cat.scale);
        assert_eq!(cat.state, State::Doing(Clip::Loading));
        play.wait(3.0);
        let cat = play.stage.placed.as_ref().unwrap();
        assert_eq!(cat.scale, 1.16);
        assert!(cat.away < 5.0, "{}", cat.away);
    }

    #[test]
    fn a_press_ends_the_loading_part_of_the_intro() {
        let mut play = Play::new();
        play.wait(0.2);
        play.stage.pressed(Button::Left, false, 300.0, 300.0, play.now);
        play.wait(0.3);
        assert!(play.stage.attached);
    }

    #[test]
    fn hidden_yarn_never_changes_the_order_of_the_windows() {
        let mut play = Play::ready(600.0, 600.0);
        // Up and down past the yarn
        let in_front = |play: &mut Play| {
            [(200.0, 100.0), (200.0, 1000.0)].map(|to| {
                play.stage.mouse_moved(to.0, to.1, play.now);
                play.wait(4.0);
                play.stage.yarn_in_front()
            })
        };
        assert_eq!(in_front(&mut play), [true, false]);
        play.stage.set_show_yarn(false);
        assert_eq!(in_front(&mut play), [false, false]);
    }

    #[test]
    fn shrinks_over_menus_and_keeps_the_users_size() {
        let mut play = Play::ready(600.0, 600.0);
        play.stage.set_size(1.5);
        play.stage.set_over_menu(true);
        play.wait(1.0);
        let scale = |p: &Play| p.stage.placed.as_ref().unwrap().scale;
        assert!((scale(&play) - 1.16 * 0.58 * 1.5).abs() < 1e-9);
        play.stage.set_over_menu(false);
        play.wait(1.0);
        assert!((scale(&play) - 1.16 * 1.5).abs() < 1e-9);
    }

    #[test]
    fn holds_a_dragged_file_and_swats_a_clicked_one() {
        let mut play = Play::ready(600.0, 600.0);
        play.stage.pressed(Button::Left, true, 600.0, 600.0, play.now);
        play.drag((600.0, 600.0), (640.0, 600.0), 0.3);
        assert_eq!(play.state(), State::Stretch);
        play.stage.released(Button::Left, 640.0, 600.0, play.now);
        play.wait(1.0);
        assert_ne!(play.state(), State::Stretch);
        assert!(!play.went_through(State::Doing(Clip::PawLeft)));

        play.stage.pressed(Button::Left, true, 640.0, 600.0, play.now);
        play.stage.released(Button::Left, 640.0, 600.0, play.now);
        play.wait(0.5);
        assert!(play.went_through(State::Doing(Clip::PawLeft)));
        assert!(play.events.contains(&Event::Hit(Side::Left)));
    }

    #[test]
    fn carries_the_yarn_and_drops_it() {
        let mut play = Play::ready(600.0, 600.0);
        let ball = play.stage.yarn.center();
        play.drag((600.0, 600.0), ball, 1.0);
        play.wait(0.5);
        let ball = play.stage.yarn.center();
        play.stage.mouse_moved(ball.0, ball.1, play.now);
        play.stage.pressed(Button::Left, false, ball.0, ball.1, play.now);
        play.drag(ball, (900.0, 500.0), 1.0);
        play.wait(0.6);
        let carried = play.stage.yarn.center();
        assert!((carried.0 - 900.0).hypot(carried.1 - 500.0) < 60.0, "{carried:?}");
        play.stage.released(Button::Left, 900.0, 500.0, play.now);
        play.wait(0.5);
        assert!(play.stage.yarn_press.is_none());
        assert_ne!(play.state(), State::Stretch);
    }

    #[test]
    fn a_swat_next_to_the_yarn_sends_it_flying() {
        let mut play = Play::ready(600.0, 600.0);
        let ball = play.stage.yarn.center();
        // Just outside the part that would start a drag
        let at = (ball.0 - 38.0, ball.1 + 10.0);
        play.drag((600.0, 600.0), at, 1.0);
        play.wait(0.3);
        let before = play.stage.yarn.x;
        play.stage.pressed(Button::Right, false, at.0, at.1, play.now);
        play.wait(1.0);
        assert!((play.stage.yarn.x - before).abs() > 40.0, "{before} {}", play.stage.yarn.x);
    }

    #[test]
    fn hidden_yarn_is_left_alone() {
        let mut play = Play::ready(600.0, 600.0);
        play.stage.set_show_yarn(false);
        let ball = play.stage.yarn.center();
        play.stage.pressed(Button::Left, false, ball.0, ball.1, play.now);
        play.wait(0.5);
        assert!(play.stage.yarn_press.is_none() && play.stage.ripples.is_empty());
        assert!(play.went_through(State::Doing(Clip::PawLeft)));
    }

    #[test]
    fn stands_at_the_bottom_when_the_mouse_is_below_the_page() {
        let mut play = Play::ready(600.0, 600.0);
        play.drag((600.0, 600.0), (700.0, 1190.0), 1.0);
        play.wait(1.5);
        let cat = play.stage.placed.as_ref().unwrap();
        // The middle of its body is a little behind the paws
        assert!((1120.0..=1151.0).contains(&cat.y), "{}", cat.y);
    }

    /// On the island for `seconds` in `corner`, looking at every frame once
    /// the cat has arrived
    fn live(corner: Corner, sizes: (f64, f64), seed: u64, seconds: f64, mut look: impl FnMut(&Stage)) -> Play {
        let mut play = Play::ready(900.0, 500.0);
        play.stage.set_size(sizes.0);
        play.stage.set_show_yarn(false);
        play.stage.go_home(corner, sizes.1, seed, play.now);
        assert!(!play.stage.has_arrived());
        play.wait(4.0);
        assert!(play.stage.has_arrived());
        for _ in 0..(seconds / DT) as usize {
            play.wait(DT * 1.01);
            look(&play.stage);
        }
        play
    }

    #[test]
    fn lives_on_the_island_without_leaving_it() {
        let homes = [
            (Corner::BottomRight, (0.6, 1.0), 1),
            (Corner::BottomLeft, (1.0, 1.0), 2),
            (Corner::TopRight, (0.4, 0.6), 3),
            (Corner::TopLeft, (3.0, 1.0), 4),
            (Corner::BottomRight, (1.75, 0.6), 5),
            (Corner::BottomRight, (0.6, 2.0), 6),
        ];
        std::thread::scope(|s| {
            for (corner, sizes, seed) in homes {
                s.spawn(move || {
                    let (mut hits, mut widest, mut scraps) = (0, 0.0_f64, 0);
                    let play = live(corner, sizes, seed, 7200.0, |stage| {
                        let (island, shown) = stage.island().unwrap();
                        assert_eq!(shown, 1.0);
                        let away = |x: f64, z: f64| (x - island.x).hypot(z - island.z) / island.r;
                        let cat = stage.placed.as_ref().unwrap();
                        widest = widest.max(away(cat.x, cat.y / SE));
                        assert!(widest < 1.0, "cat, sizes {sizes:?}: {widest}");
                        let yarn = away(stage.yarn.x, stage.yarn.z);
                        assert!(yarn < 1.0, "yarn, sizes {sizes:?}: {yarn}");
                        assert!(stage.shows_yarn() && stage.dot == 0.0);
                        let scratches = island.is_on_board((cat.mouse.0, cat.mouse.1 / SE));
                        hits += usize::from(cat.hit.is_some() && !scratches && stage.yarn.speed() > 100.0);
                        scraps = scraps.max(stage.scraps.len());
                    });
                    let scratches = play.events.iter().filter(|e| **e == Event::Scratch).count();
                    assert!(scratches > 100, "sizes {sizes:?}: {scratches} scratches in two hours");
                    assert!((4..=20).contains(&scraps), "{scraps}");
                    // Everything the cat can do
                    for clip in [
                        Clip::Idle,
                        Clip::Walk,
                        Clip::Sit,
                        Clip::LieDown,
                        Clip::Sleep,
                        Clip::Wake,
                        Clip::PawLeft,
                        Clip::PawRight,
                        Clip::PawBoth,
                        Clip::Roll,
                        Clip::Purr360,
                        Clip::SpinFall,
                    ] {
                        assert!(play.went_through(State::Doing(clip)), "{clip:?}, sizes {sizes:?}");
                    }
                    assert!(play.went_through(State::Stretch) && play.went_through(State::Meow));
                    let swats = play.events.iter().filter(|e| matches!(e, Event::Hit(_))).count();
                    assert!(hits * 10 > swats * 7, "sizes {sizes:?}: {hits} of {swats} swats moved the yarn");
                });
            }
        });
    }

    #[test]
    fn runs_to_the_island_and_back_to_the_mouse() {
        let mut play = Play::ready(300.0, 300.0);
        play.stage.set_show_yarn(false);
        play.stage.go_home(Corner::BottomRight, 1.0, 1, play.now);
        assert!(play.stage.island().unwrap().1 == 0.0 && play.stage.shows_yarn());
        play.wait(1.0);
        assert!(play.went_through(State::Doing(Clip::Run)));
        assert_eq!(play.stage.island().unwrap().1, 1.0);
        play.wait(2.0);
        play.stage.leave_home();
        play.stage.mouse_moved(300.0, 300.0, play.now);
        assert!(!play.stage.shows_yarn());
        play.wait(1.5);
        let cat = play.stage.placed.as_ref().unwrap();
        assert!(cat.away < 5.0 && play.stage.island().is_none(), "{}", cat.away);
        // It naps again by itself
        play.wait(8.0);
        assert_eq!(play.state(), State::Doing(Clip::Sleep));
    }

    #[test]
    fn keeps_running_to_the_island_after_a_pause() {
        let mut play = Play::ready(300.0, 300.0);
        play.stage.go_home(Corner::BottomRight, 1.0, 1, play.now);
        play.wait(0.5);
        play.stage.let_go();
        assert!(!play.stage.has_arrived());
        play.wait(3.5);
        let (island, cat) = (play.stage.island().unwrap().0, play.stage.placed.as_ref().unwrap());
        assert!(play.stage.has_arrived() && (cat.x - island.x).hypot(cat.y / SE - island.z) < island.r);
    }

    #[test]
    fn the_island_waits_for_the_intro_and_follows_the_size_and_the_page() {
        let mut play = Play::new();
        play.stage.go_home(Corner::BottomRight, 1.0, 1, play.now);
        play.wait(8.0);
        let on_island = |play: &Play| {
            let (island, cat) = (play.stage.island().unwrap().0, play.stage.placed.as_ref().unwrap());
            (cat.x - island.x).hypot(cat.y / SE - island.z) < island.r
        };
        assert!(on_island(&play));
        play.stage.set_size(2.0);
        play.wait(4.0);
        assert!(on_island(&play) && play.stage.island().unwrap().0.r > 330.0);
        // A smaller island doesn't fade in again
        play.stage.go_home(Corner::BottomRight, 0.7, 1, play.now);
        assert!(play.stage.island().unwrap().1 == 1.0 && play.stage.island().unwrap().0.r < 250.0);
        play.wait(4.0);
        assert!(on_island(&play));
        play.stage.resize(1280.0, 680.0);
        play.wait(4.0);
        assert!(on_island(&play) && play.stage.island().unwrap().0.x < 1280.0);
        play.stage.go_home(Corner::TopLeft, 1.0, 1, play.now);
        play.wait(4.0);
        assert!(on_island(&play) && play.stage.island().unwrap().0.x < 640.0);
    }

    #[test]
    fn volume_keys_make_it_meow() {
        let mut play = Play::ready(600.0, 600.0);
        play.stage.volume_key(crate::volume::Key::Up, false, play.now);
        play.wait(0.3);
        assert_eq!(play.state(), State::Meow);
        assert!(play.events.contains(&Event::Meow { loud: 1.0 }));
    }
}
