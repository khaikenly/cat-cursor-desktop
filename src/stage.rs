//! What happens on the screen: the cat, the ball of yarn and the small marks
//! around them, driven by mouse events. Positions are in page pixels from the
//! display's corner, times in seconds.

use std::f64::consts::TAU;

use crate::{
    butterfly::Butterfly,
    cat::{Cat, Placed, Side, State},
    clips::Clip,
    daylight::Light,
    fireworks::Show,
    holiday::{Fireworks, Party},
    island::{Bed, CARD_LIGHT, Corner, FULL, Island, KIBBLE},
    math::{mix, smooth},
    mouse::Button,
    ops::{Line, Op, Ops},
    petting::{Body, Petting},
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
/// How long the light takes to change when the user wants another
const LIGHT_SECONDS: f64 = 1.2;
/// How far around the yarn a paw still hits it. The yarn is small, so all of
/// these reach well past what's drawn.
const SWAT_REACH: f64 = 40.0;
/// and the walking cat pushes it
const PUSH_REACH: f64 = 6.0;
/// and the mouse takes hold of it
const GRAB_REACH: f64 = 24.0;
/// The same for its thread
const THREAD_REACH: f64 = 16.0;
/// Bites in a full bowl, enough for about four meals
const BITES: u32 = 48;
/// Kibbles that fall when the user fills it, and the time between them
const KIBBLES: u32 = 20;
const KIBBLE_EVERY: f64 = 0.05;

/// Something to hear
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Hit(Side),
    /// A paw on the scratching board
    Scratch,
    /// A kibble falls into the bowl or is eaten
    Crunch,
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

/// A kibble on its way into the bowl; lengths are in cat units
struct Kibble {
    /// From the bowl's middle, for a radius of 1
    at: (f64, f64),
    t: f64,
}

impl Kibble {
    const SECONDS: f64 = 0.42;

    fn height(&self) -> f64 {
        90.0 * (1.0 - (self.t / Self::SECONDS).powi(2))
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
    petting: Petting,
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
    /// Flies over it once the cat is there
    butterfly: Option<Butterfly>,
    /// How visible the island is
    island_shown: f64,
    corner: Corner,
    island_size: f64,
    bed: Bed,
    /// The cat goes into its cardboard house or sleeps there
    visiting: bool,
    /// The walls are in front of the cat
    indoors: bool,
    /// Changes slowly to the light it should be
    light: Light,
    light_goal: Light,
    party: Party,
    /// Behind the island
    fireworks: Option<Show>,
    /// Bites in the bowl
    food: u32,
    /// Kibbles that still have to fall, and for how long none has
    to_pour: u32,
    pour_clock: f64,
    kibbles: Vec<Kibble>,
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
            petting: Petting::default(),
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
            butterfly: None,
            island_shown: 0.0,
            corner: Corner::default(),
            island_size: 1.0,
            bed: Bed::default(),
            visiting: false,
            indoors: false,
            light: Light::DAY,
            light_goal: Light::DAY,
            party: Party::default(),
            fireworks: None,
            food: BITES,
            to_pour: 0,
            pour_clock: 0.0,
            kibbles: Vec::new(),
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
        if self.pilot.is_none() {
            self.food = BITES;
        }
        self.pilot.get_or_insert_with(|| Pilot::new(self.cat.mouse(), seed));
        self.place_island(new);
    }

    /// The cat follows the mouse again, from the next time it moves
    pub fn leave_home(&mut self) {
        self.let_go();
        if self.pilot.take().is_some() {
            self.butterfly = None;
            self.cat.keep_awake(false);
            self.yarn.set_circle(None);
            self.yarn.set_things(Vec::new());
            (self.visiting, self.indoors) = (false, false);
            self.to_pour = 0;
            self.kibbles.clear();
            self.cat_before = None;
        }
    }

    /// Puts the island where it belongs. A new one appears with new yarn.
    fn place_island(&mut self, new: bool) {
        if self.pilot.is_none() {
            return;
        }
        self.let_go();
        self.visiting = false;
        let page = (self.width, self.height);
        let mut island = Island::new(page, self.island_size, self.size, self.cat_scale(), self.corner);
        (island.food, island.light, island.bed) = (heap(self.food), self.light, self.bed);
        island.holiday = self.party.holiday;
        if new && self.island.as_ref() != Some(&island) {
            self.island_shown = 0.0;
        }
        self.butterfly = None;
        self.yarn.set_circle(Some(island.for_yarn(self.yarn.r)));
        self.yarn.set_things(island.things());
        if new {
            self.yarn.drop_at(island.x + 0.15 * island.r, island.z + 0.4 * island.r);
        }
        if let Some(pilot) = &mut self.pilot {
            pilot.arrive(&island);
        }
        self.island = Some(island);
    }

    /// What the cat sleeps on, or in. The cat gets up when it changes.
    pub fn set_bed(&mut self, bed: Bed) {
        if self.bed != bed {
            self.bed = bed;
            self.place_island(false);
        }
    }

    /// Day or night on the island
    pub fn set_light(&mut self, light: Light) {
        self.light_goal = light;
        if self.island.is_none() {
            self.light = light;
        }
    }

    /// What the island is decorated for, and whether there are fireworks
    pub fn set_party(&mut self, party: Party) {
        self.party = party;
    }

    fn update_fireworks(&mut self, dt: f64, now: f64) {
        let Some(island) = self.island.as_ref().filter(|_| self.pilot.is_some() && !self.reduced_motion) else {
            self.fireworks = None;
            return;
        };
        // Nobody would see them by day
        let how = if self.light.dark > 0.5 { self.party.fireworks } else { Fireworks::None };
        if how != Fireworks::None || self.fireworks.is_some() {
            let show = self.fireworks.get_or_insert_with(|| Show::new((now * 1e6) as u64));
            show.update(dt, island, self.width, how);
        }
    }

    pub fn draw_fireworks(&self) -> Ops {
        self.fireworks.as_ref().map(Show::draw).unwrap_or_default()
    }

    /// Fills the bowl on the island and calls the cat to it
    pub fn feed(&mut self) {
        if let Some(pilot) = &mut self.pilot {
            pilot.call();
            (self.to_pour, self.pour_clock) = (KIBBLES, 0.0);
        }
    }

    /// Food falls into the bowl once the island is there
    fn pour(&mut self, dt: f64) {
        if self.to_pour > 0 && self.island_shown == 1.0 {
            if self.reduced_motion {
                (self.to_pour, self.food) = (0, BITES);
            }
            self.pour_clock += dt;
            while self.to_pour > 0 && self.pour_clock >= KIBBLE_EVERY {
                self.pour_clock -= KIBBLE_EVERY;
                self.to_pour -= 1;
                let n = f64::from(self.to_pour);
                let (s, c) = (n * 2.4).sin_cos();
                let away = 0.55 * (n * 0.618).fract().sqrt();
                self.kibbles.push(Kibble { at: (away * c, away * s), t: 0.0 });
            }
        }
        let before = self.kibbles.len();
        for kibble in &mut self.kibbles {
            kibble.t += dt;
        }
        self.kibbles.retain(|k| k.t < Kibble::SECONDS);
        let fallen = (before - self.kibbles.len()) as u32;
        if fallen > 0 {
            self.food = (self.food + fallen * BITES.div_ceil(KIBBLES)).min(BITES);
            self.events.push(Event::Crunch);
        }
        self.light = self.light.towards(self.light_goal, dt / LIGHT_SECONDS);
        if let Some(island) = &mut self.island {
            (island.food, island.light, island.holiday) = (heap(self.food), self.light, self.party.holiday);
        }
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
        self.update_butterfly(dt, now);
        self.update_fireworks(dt, now);
        let petted = self.placed.as_ref().is_some_and(|p| p.state == State::Petted);
        if self.intro.is_some() || petted || self.petting.stops_it() {
            // It goes on with what it was doing after that
            return;
        }
        let cat = self.cat_scale();
        let (Some(pilot), Some(island)) = (&mut self.pilot, &self.island) else { return };
        let seen = Seen {
            island,
            state: self.placed.as_ref().map_or(State::Doing(Clip::Idle), |p| p.state),
            cat,
            body: self.placed.as_ref().map_or((island.x, island.z), |p| (p.x, p.y / SE)),
            yarn: (self.yarn.x, self.yarn.z),
            yarn_radius: self.yarn.r,
            yarn_speed: self.yarn.speed(),
            // What's still falling counts too
            food: if self.to_pour > 0 { BITES } else { self.food },
            fly: self.butterfly.as_ref().map(|b| (b.x, b.z)),
            fly_rests: self.butterfly.as_ref().is_some_and(Butterfly::rests),
        };
        for what in pilot.update(dt, &seen) {
            self.obey(what, now);
        }
    }

    fn update_butterfly(&mut self, dt: f64, now: f64) {
        let ((x, y), cat) = (self.cat.mouse(), self.cat_scale());
        let (Some(pilot), Some(island)) = (&self.pilot, &self.island) else { return };
        if self.reduced_motion || !pilot.has_arrived() {
            self.butterfly = None;
            return;
        }
        // The time makes it fly differently each time
        let fly = self.butterfly.get_or_insert_with(|| Butterfly::new(island, (now * 1e6) as u64));
        fly.update(dt, island, cat, (x, y / SE), pilot.is_stalking());
    }

    fn obey(&mut self, what: Do, now: f64) {
        let (x, y) = self.cat.mouse();
        match what {
            Do::Move(x, y) => self.cat.mouse_moved(x, y, now),
            Do::Press(side) => {
                self.cat.press(side, x, y, now);
                let (paws, reach) = ((x, y / SE), 2.0 * SWAT_REACH * self.cat_scale());
                let near = |fly: &&mut Butterfly| (fly.x - paws.0).hypot(fly.z - paws.1) < reach;
                if let (Some(fly), Some(island)) = (self.butterfly.as_mut().filter(near), &self.island) {
                    // It sees the paws coming
                    fly.startle(island, paws);
                }
            }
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
            Do::Eat(on) => self.cat.eat(on),
            Do::Face(yaw) => self.cat.face(yaw),
            Do::Visit(on) => self.visiting = on,
            Do::Bite if self.food > 0 => {
                self.food -= 1;
                self.events.push(Event::Crunch);
            }
            Do::Bite => {}
        }
    }

    // The mouse

    pub fn mouse_moved(&mut self, x: f64, y: f64, at: f64) {
        self.mouse = Some((x, y));
        let far = |from: (f64, f64)| (x - from.0).hypot(y - from.1) > DRAG_START;
        if self.yarn_press.as_ref().is_some_and(|p| !p.held && far((p.x, p.y))) {
            self.take_yarn();
        }
        if self.attached && !self.is_stroked(x, y, at) {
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

    /// The mouse is a hand on the cat, which holds still for it
    fn is_stroked(&mut self, x: f64, y: f64, at: f64) -> bool {
        let busy = self.yarn_press.is_some() || self.file_press.is_some() || self.over_menu || self.intro.is_some();
        let Some(cat) = self.placed.as_ref().filter(|_| !busy) else {
            self.petting.stop();
            return false;
        };
        use Clip::{Idle, LieDown, Sit, Sleep, Walk};
        if !matches!(cat.state, State::Doing(Idle | Walk | Sit | LieDown | Sleep) | State::Meow | State::Petted) {
            self.petting.stop();
            return false;
        }
        let near = |p: (f64, f64)| ((p.0 - cat.x) / cat.scale, (p.1 - cat.y) / cat.scale);
        // The cat that follows the mouse has to reach it first
        let calm = self.is_home() || cat.away < 6.0 * cat.scale;
        self.petting.moved(near((x, y)), at, cat.scale, &Body::new(&cat.pose, near(cat.mouse)), calm)
    }

    /// So near that it may touch the cat
    pub fn is_near_cat(&self, x: f64, y: f64) -> bool {
        self.placed.as_ref().is_some_and(|cat| (x - cat.x).hypot(y - cat.y) < 110.0 * cat.scale)
    }

    /// On the island the mouse can only stroke the cat; `None` when it's
    /// elsewhere
    pub fn hand_moved(&mut self, hand: Option<(f64, f64)>, at: f64) {
        match hand {
            Some((x, y)) => _ = self.is_stroked(x, y, at),
            None => _ = self.petting.stop(),
        }
    }

    /// The cat goes to the mouse again
    fn leave_hand(&mut self, at: f64) {
        if self.petting.stop()
            && let Some((x, y)) = self.mouse.filter(|_| self.attached && !self.is_home())
        {
            self.cat.mouse_moved(x, y, at);
        }
    }

    /// `on_file` is for a left press on a file or folder
    pub fn pressed(&mut self, button: Button, on_file: bool, x: f64, y: f64, at: f64) {
        if button == Button::Left && on_file {
            self.file_press = Some(FilePress { x, y, tried: false, held: false });
            return;
        }
        self.petting.stop();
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
        self.leave_hand(at);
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
                || away < self.yarn.r + GRAB_REACH
                || self.yarn.tail.iter().any(|t| (x - t.0).hypot(y - t.1 * SE) < THREAD_REACH))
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
        if self.petting.update(now)
            && let Some((x, y)) = self.mouse.filter(|_| self.attached && !self.is_home())
        {
            self.cat.mouse_moved(x, y, now);
        }
        self.cat.pet(self.petting.is_on(), self.petting.enjoys());
        self.update_island(dt, now);
        self.pour(dt);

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
        self.indoors = self.island.as_ref().is_some_and(|island| {
            let at = (placed.x, placed.y / SE);
            let mouse = (placed.mouse.0, placed.mouse.1 / SE);
            if self.visiting {
                self.indoors || island.enters_house(at, mouse)
            } else {
                self.indoors && island.leaves_house(at)
            }
        });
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
        if away > ball.r + SWAT_REACH * scale {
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
        self.mouse.is_some_and(|(x, y)| (x - center.0).hypot(y - center.1) < self.yarn.r + GRAB_REACH + 20.0)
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
        let reach = 13.0 * cat.scale + ball.r + PUSH_REACH;
        if away >= reach {
            return;
        }
        let (ux, uz) = (dx / away, dz / away);
        ball.shove(ux * (reach - away), uz * (reach - away));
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
        self.petting.stop();
        self.cat.eat(false);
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

    /// Takes away the parts of the cat that the walls and the roof hide while
    /// it's in its house. `body` is how many of the commands draw its body.
    pub fn hide_behind_house(&self, ops: &mut Vec<Op>, body: usize) {
        if let (true, Some(cat), Some(island)) = (self.indoors, &self.placed, &self.island) {
            let mut wall = Ops::default();
            wall.erase(island.hides((cat.x, cat.y), cat.scale));
            ops.splice(body..body, wall.list);
        }
    }

    pub fn yarn_in_front(&self) -> bool {
        // Yarn that isn't shown mustn't change the order of the windows
        self.shows_yarn() && !self.yarn_held && self.placed.as_ref().is_some_and(|cat| self.yarn.z * SE > cat.y)
    }

    /// The island always has yarn
    pub fn shows_yarn(&self) -> bool {
        self.show_yarn || self.is_home()
    }

    /// The butterfly is behind the cat, not in front of it
    pub fn is_butterfly_behind(&self) -> bool {
        self.butterfly.as_ref().zip(self.placed.as_ref()).is_some_and(|(fly, cat)| fly.z * SE < cat.y)
    }

    pub fn draw_butterfly(&self) -> Ops {
        let mut out = Ops::default();
        if let (Some(fly), Some(island)) = (&self.butterfly, &self.island) {
            fly.draw(&mut out, island, self.cat_scale());
        }
        out
    }

    /// The butterfly's shadow, rings where a paw hit, bits of card and the dot
    /// where the mouse is
    pub fn marks(&self) -> Ops {
        let mut out = Ops::default();
        if let (Some(fly), Some(island)) = (&self.butterfly, &self.island) {
            fly.draw_shadow(&mut out, island, self.cat_scale());
        }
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
            out.fill(line, self.light.on(CARD_LIGHT, 0.0), 1.0 - smooth(scrap.t, 0.6, SCRAP_SECONDS));
        }
        if let Some(island) = self.island.as_ref().filter(|_| !self.kibbles.is_empty()) {
            let ((x, z), (r, high)) = (island.bowl(), island.bowl_size());
            for kibble in &self.kibbles {
                let at = (x + kibble.at.0 * r, (z + kibble.at.1 * r) * SE - high - kibble.height() * cat);
                let mut line = Line::default();
                line.ellipse(at, r * 0.11, r * 0.09);
                out.fill(line, self.light.on(KIBBLE, 0.8), 1.0);
            }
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

/// How full the bowl looks with this many bites in it
fn heap(food: u32) -> u32 {
    (food * FULL).div_ceil(BITES)
}

fn top(small: bool) -> f64 {
    if small { 62.0 } else { TOP }
}

fn yarn_scale(small: bool) -> f64 {
    if small { 1.0 } else { 0.97 }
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
        let at = (ball.0 - 42.0, ball.1 + 10.0);
        assert!(!play.stage.is_on_yarn(at.0, at.1) && play.stage.is_on_yarn(ball.0 - 36.0, ball.1));
        play.drag((600.0, 600.0), at, 1.0);
        play.wait(0.3);
        let before = play.stage.yarn.x;
        play.stage.pressed(Button::Right, false, at.0, at.1, play.now);
        play.wait(1.0);
        assert!((play.stage.yarn.x - before).abs() > 40.0, "{before} {}", play.stage.yarn.x);
    }

    /// The yarn is small, so it has to be easier to touch than it looks
    #[test]
    fn the_yarn_feels_a_touch_well_outside_its_drawing() {
        for size in [0.6, 1.0, 3.0] {
            let mut stage = Stage::new(2048.0, 1151.0, size, false);
            stage.update(DT, 10.0);
            let (ball, r) = (stage.yarn.center(), stage.yarn.r);
            assert!(r < 17.0, "{r}");
            assert!(stage.is_on_yarn(ball.0, ball.1 - r - 23.0) && !stage.is_on_yarn(ball.0, ball.1 - r - 25.0));
            let mut moves = |away: f64| {
                let mut yarn = stage.yarn.clone();
                std::mem::swap(&mut stage.yarn, &mut yarn);
                stage.hit(Side::Right, (stage.yarn.x - away, stage.yarn.z * SE), false);
                std::mem::swap(&mut stage.yarn, &mut yarn);
                yarn.speed() > 100.0
            };
            assert!(moves(r + 39.0 * 1.16), "{size}");
            assert!(!moves(r + 41.0 * 1.16), "{size}");
        }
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

    /// Whether one of the cat's feet stands in the bowl
    fn in_bowl(stage: &Stage) -> bool {
        let (cat, island) = (stage.placed.as_ref().unwrap(), stage.island().unwrap().0);
        let (bowl, (r, _)) = (island.bowl(), island.bowl_size());
        let (s, c) = cat.pose.root.yaw.sin_cos();
        cat.pose.legs.iter().any(|l| {
            let (x, z) = ((l.x * c + l.z * s) * cat.scale, (l.z * c - l.x * s) * cat.scale);
            l.y < 1.0 && (cat.x + x - bowl.0).hypot(cat.y / SE + z - bowl.1) < r + 3.0 * cat.scale
        })
    }

    /// On the island for `seconds` in `corner`, looking at every frame once
    /// the cat has arrived
    fn live(corner: Corner, sizes: (f64, f64), seed: u64, seconds: f64, mut look: impl FnMut(&Stage)) -> Play {
        let mut play = Play::ready(900.0, 500.0);
        play.stage.set_size(sizes.0);
        play.stage.set_show_yarn(false);
        // Some of them at night
        play.stage.set_light(if seed % 3 == 0 { Light::NIGHT } else { Light::DAY });
        play.stage.set_bed(if seed % 2 == 0 { Bed::House } else { Bed::Cushion });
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
                    let (mut hits, mut swats, mut widest, mut scraps, mut trodden) = (0, 0, 0.0_f64, 0, 0);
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
                        let at_yarn = stage.pilot.as_ref().unwrap().is_careful();
                        swats += usize::from(cat.hit.is_some() && at_yarn);
                        hits += usize::from(cat.hit.is_some() && at_yarn && stage.yarn.speed() > 100.0);
                        scraps = scraps.max(stage.scraps.len());
                        trodden += usize::from(in_bowl(stage));
                    });
                    // Less than 3% of the time, however little room there is
                    let trodden = trodden as f64 * DT / 7200.0;
                    assert!(trodden < 0.03, "sizes {sizes:?}: in the bowl for {trodden} of the time");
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
                    // Nobody fills the bowl
                    assert!(play.went_through(State::Eat) && play.stage.food == 0, "{}", play.stage.food);
                    assert!(hits * 10 > swats * 7, "sizes {sizes:?}: {hits} of {swats} swats moved the yarn");
                });
            }
        });
    }

    #[test]
    fn stalks_the_butterfly_and_never_gets_it() {
        let homes = [((0.6, 0.8), 1), ((0.6, 1.0), 2), ((1.0, 1.0), 3), ((0.4, 0.6), 4), ((1.75, 1.0), 6)];
        std::thread::scope(|s| {
            for (sizes, seed) in homes {
                s.spawn(move || {
                    let (mut jumps, mut stalked, mut before) = (0, 0, false);
                    live(Corner::BottomRight, sizes, seed, 3600.0, |stage| {
                        let (cat, fly) = (stage.placed.as_ref().unwrap(), stage.butterfly.as_ref().unwrap());
                        let (away, r) = ((fly.x - cat.mouse.0).hypot(fly.z - cat.mouse.1 / SE), stage.cat_scale());
                        let stalks = stage.pilot.as_ref().unwrap().is_stalking();
                        stalked += usize::from(stalks && !before);
                        assert!(!stalks || fly.rests(), "sizes {sizes:?}: it left too early");
                        if before && !stalks {
                            // It's just taking off as the cat jumps
                            assert!(away < 45.0 * r && fly.up < 12.0 * r, "sizes {sizes:?}: {away} {}", fly.up);
                            jumps += 1;
                        }
                        before = stalks;
                        if cat.hit.is_some() {
                            assert!(!fly.rests() || away > 20.0 * r, "sizes {sizes:?}: got it");
                            assert!(away.hypot(fly.up) > 14.0 * r, "sizes {sizes:?}: {away} {}", fly.up);
                        }
                    });
                    assert!(jumps >= 10 && stalked - jumps <= 1, "sizes {sizes:?}: {jumps} of {stalked}");
                });
            }
        });
    }

    #[test]
    fn the_butterfly_lives_on_the_island() {
        let mut play = Play::ready(300.0, 300.0);
        play.wait(2.0);
        assert!(play.stage.butterfly.is_none() && play.stage.draw_butterfly().list.is_empty());
        play.stage.go_home(Corner::BottomRight, 1.0, 1, play.now);
        assert!(play.stage.butterfly.is_none(), "not before the cat is there");
        play.wait(5.0);
        assert!(!play.stage.draw_butterfly().list.is_empty() && !play.stage.marks().list.is_empty());
        play.stage.leave_home();
        assert!(play.stage.draw_butterfly().list.is_empty());
        play.stage.set_reduced_motion(true);
        play.stage.go_home(Corner::BottomRight, 1.0, 1, play.now);
        play.wait(5.0);
        assert!(play.stage.has_arrived() && play.stage.butterfly.is_none());
    }

    #[test]
    fn comes_to_eat_whatever_it_does_when_the_bowl_is_filled() {
        for seed in 1..25 {
            // Also in the middle of a nap, a trick or with the yarn in its paws
            let sizes = [(0.6, 1.0), (1.0, 1.0), (3.0, 1.0), (0.4, 0.8)][seed as usize % 4];
            let mut play = live(Corner::BottomRight, sizes, seed, f64::from(seed as u32) * 9.0, |_| {});
            play.stage.food = 0;
            play.events.clear();
            play.stage.feed();
            play.wait(1.6);
            assert_eq!((play.stage.food, play.stage.island().unwrap().0.food), (BITES, FULL));
            for _ in 0..1400 {
                play.wait(DT * 1.01);
                if play.state() == State::Eat {
                    break;
                }
            }
            assert_eq!(play.state(), State::Eat, "seed {seed}");
            play.wait(1.5);
            let yaw = crate::math::wrap(play.stage.placed.as_ref().unwrap().pose.root.yaw);
            assert!((-1.3..=-0.35).contains(&yaw), "seed {seed}: its face can't be seen, {yaw}");
            let (at, mouse) = (play.stage.island().unwrap().0.at_bowl(), play.stage.cat.mouse());
            assert!((mouse.0 - at.0).hypot(mouse.1 / SE - at.1) < 1.0 && play.stage.yarn_press.is_none());
            assert!(!in_bowl(&play.stage), "seed {seed}");
            play.wait(12.0);
            assert_ne!(play.state(), State::Eat);
            assert!((BITES - 14..=BITES - 9).contains(&play.stage.food), "{}", play.stage.food);
        }
    }

    #[test]
    fn food_only_falls_on_the_island_and_a_new_one_has_a_full_bowl() {
        let mut play = Play::ready(300.0, 300.0);
        play.stage.feed();
        play.wait(1.0);
        assert!(play.stage.kibbles.is_empty() && play.stage.to_pour == 0);
        play.stage.go_home(Corner::BottomRight, 1.0, 1, play.now);
        play.stage.feed();
        play.stage.leave_home();
        assert_eq!(play.stage.to_pour, 0);
        play.stage.food = 0;
        play.stage.go_home(Corner::BottomRight, 1.0, 1, play.now);
        assert_eq!((play.stage.food, play.stage.island().unwrap().0.food), (BITES, FULL));
        assert!(heap(0) == 0 && heap(1) == 1 && heap(BITES) == FULL);
    }

    #[test]
    fn sleeps_in_the_house_and_only_uses_its_door() {
        std::thread::scope(|s| {
            for (sizes, seed) in [((0.6, 0.8), 1), ((1.0, 1.0), 2), ((3.0, 1.0), 4), ((0.4, 2.0), 5)] {
                s.spawn(move || {
                    let mut play = live(Corner::BottomRight, sizes, seed, 1.0, |_| {});
                    play.stage.set_bed(Bed::House);
                    play.wait(3.0);
                    let (mut naps, mut visits, mut through_walls, mut before) = (0, 0, 0, false);
                    for _ in 0..(5400.0 / DT) as usize {
                        play.wait(DT * 1.01);
                        let (stage, cat) = (&play.stage, play.stage.placed.as_ref().unwrap());
                        let island = stage.island().unwrap().0;
                        if cat.state == State::Doing(Clip::Sleep) {
                            naps += 1;
                            assert!(stage.indoors, "sizes {sizes:?}: sleeps outside");
                        }
                        if stage.indoors != before {
                            // Beside the door
                            let off = (cat.x - island.in_house().0).abs() / cat.scale;
                            through_walls += usize::from(off > 30.0);
                            visits += 1;
                        }
                        before = stage.indoors;
                    }
                    assert!(naps > 1000 && visits > 10, "sizes {sizes:?}: {naps} {visits}");
                    // A huge cat has little room to walk in straight
                    assert!(through_walls * 50 <= visits, "sizes {sizes:?}: {through_walls} of {visits}");
                    play.stage.set_bed(Bed::Cushion);
                    play.wait(2.0);
                    assert!(!play.stage.indoors);
                });
            }
        });
    }

    #[test]
    fn the_walls_hide_the_cat_except_in_the_door() {
        use crate::draw::{Place, paint};
        let mut play = live(Corner::BottomRight, (1.0, 1.0), 2, 1.0, |_| {});
        play.stage.set_bed(Bed::House);
        for _ in 0..200_000 {
            play.wait(DT * 1.01);
            if play.state() == State::Doing(Clip::Sleep) {
                break;
            }
        }
        let cat = play.stage.placed.as_ref().unwrap();
        // A big spot in place of the cat, and one above it that stays
        let spot = |x: f64, y: f64, r: f64| {
            let mut spot = Ops::default();
            let mut line = Line::default();
            line.ellipse((x, y), r, r);
            spot.fill(line, 0xFF0000, 1.0);
            spot.list
        };
        let mut ops = spot(0.0, 0.0, 140.0);
        ops.extend(spot(0.0, -90.0, 5.0));
        play.stage.hide_behind_house(&mut ops, 1);
        let mut map = tiny_skia::Pixmap::new(300, 300).unwrap();
        paint(&mut map.as_mut(), &ops, Place { x: 150.0, y: 150.0, scale: 1.0 });
        let step = play.stage.island().unwrap().0.before_house();
        let seen = |x: i32, y: i32| map.pixel((150 + x) as u32, (150 + y) as u32).unwrap().alpha() > 200;
        let door = ((step.0 - cat.x) / cat.scale) as i32;
        assert!(seen(door, -10) && seen(door - 25, -10) && seen(door + 25, -10), "in the door");
        assert!(!seen(door - 45, -10) && !seen(door + 45, -10) && !seen(door, -75), "behind the walls");
        assert!(seen(0, -90) && seen(door, 60), "above the cat, and in front of the house");
    }

    #[test]
    fn night_falls_slowly_and_a_new_island_is_dark_at_once() {
        let mut play = Play::ready(300.0, 300.0);
        play.stage.set_light(Light::NIGHT);
        play.stage.go_home(Corner::BottomRight, 1.0, 1, play.now);
        play.wait(2.0);
        let light = |play: &Play| play.stage.island().unwrap().0.light;
        assert_eq!(light(&play), Light::NIGHT);
        play.stage.set_light(Light::DAY);
        play.wait(0.6);
        assert!((0.2..0.8).contains(&light(&play).dark), "{:?}", light(&play));
        play.wait(1.0);
        assert_eq!(light(&play), Light::DAY);
    }

    #[test]
    fn celebrates_on_the_island_at_night() {
        use crate::holiday::Holiday;
        let party = Party { holiday: Some(Holiday::NewYear), fireworks: Fireworks::Many };
        let mut play = Play::ready(300.0, 300.0);
        play.stage.set_party(party);
        play.stage.set_light(Light::NIGHT);
        play.wait(3.0);
        assert!(play.stage.draw_fireworks().list.is_empty(), "only over the island");
        play.stage.go_home(Corner::BottomRight, 1.0, 1, play.now);
        assert_eq!(play.stage.island().unwrap().0.holiday, party.holiday);
        play.wait(3.0);
        assert!(!play.stage.draw_fireworks().list.is_empty());
        // The last ones burn out by day
        play.stage.set_light(Light::DAY);
        play.wait(5.0);
        assert!(play.stage.draw_fireworks().list.is_empty());
        play.stage.set_light(Light::NIGHT);
        play.stage.set_party(Party::default());
        play.wait(5.0);
        assert!(play.stage.draw_fireworks().list.is_empty() && play.stage.island().unwrap().0.holiday.is_none());
        play.stage.set_party(party);
        play.stage.set_reduced_motion(true);
        play.wait(5.0);
        assert!(play.stage.draw_fireworks().list.is_empty() && play.stage.island().unwrap().0.holiday.is_some());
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

    /// Where the middle of the cat is on the page
    fn on_cat(stage: &Stage) -> (f64, f64) {
        let cat = stage.placed.as_ref().unwrap();
        let middle = Body::new(&cat.pose, (0.0, 0.0)).middle();
        (cat.x + middle.0 * cat.scale, cat.y + middle.1 * cat.scale)
    }

    #[test]
    fn enjoys_being_stroked_and_follows_the_mouse_again() {
        for (size, rests) in [(0.4, 2.0), (0.6, 0.3), (1.0, 8.0), (3.0, 2.0)] {
            let mut play = Play::ready(900.0, 700.0);
            play.stage.set_size(size);
            play.drag((800.0, 700.0), (905.0, 700.0), 0.5);
            play.wait(rests);
            let slept = play.state() == State::Doing(Clip::Sleep);
            assert_eq!(slept, rests == 8.0);
            let (cat, middle) = (play.stage.placed.as_ref().unwrap(), on_cat(&play.stage));
            let (stood, wide) = ((cat.x, cat.y), 13.0 * cat.scale);
            play.drag((905.0, 700.0), middle, 0.4);
            play.events.clear();
            for n in 0..6 {
                let way = if n % 2 == 0 { wide } else { -wide };
                play.drag((middle.0 - way, middle.1), (middle.0 + way, middle.1), 0.25);
            }
            assert_eq!(play.state(), State::Petted, "size {size}");
            let cat = play.stage.placed.as_ref().unwrap();
            let moved = (cat.x - stood.0).hypot(cat.y - stood.1) / cat.scale;
            assert!(moved < 0.5, "size {size}: {moved}");
            assert!(cat.pose.eyes.happy > 0.9 && cat.pose.fx.purr > 0.9 && cat.pose.fx.hearts > 0.3);
            assert!(!play.went_through(State::Doing(Clip::Wake)), "it needn't wake up");
            play.drag(middle, (300.0, 400.0), 0.6);
            play.wait(1.0);
            assert_ne!(play.state(), State::Petted);
            let cat = play.stage.placed.as_ref().unwrap();
            assert!(cat.away < 5.0 && cat.pose.fx.hearts < 0.01, "size {size}: {}", cat.away);
        }
    }

    #[test]
    fn a_mouse_that_only_passes_or_rests_is_no_hand() {
        // Slowly across the cat, and a quick flick over it
        for seconds in [0.8, 0.12] {
            let mut play = Play::ready(900.0, 700.0);
            play.wait(1.5);
            let middle = on_cat(&play.stage);
            let to = (900.0 + 5.0 * (middle.0 - 900.0), 700.0 + 5.0 * (middle.1 - 700.0));
            play.drag((900.0, 700.0), to, seconds);
            play.wait(1.0);
            assert!(!play.went_through(State::Petted) && play.stage.placed.as_ref().unwrap().away < 5.0);
        }
        // On the cat, which makes way after a moment
        let mut play = Play::ready(900.0, 700.0);
        play.wait(1.5);
        let middle = on_cat(&play.stage);
        play.drag((900.0, 700.0), middle, 0.4);
        let off = |stage: &Stage| {
            let mouse = stage.placed.as_ref().unwrap().mouse;
            (mouse.0 - middle.0).hypot(mouse.1 - middle.1)
        };
        assert!(off(&play.stage) > 20.0);
        play.wait(2.0);
        assert!(!play.went_through(State::Petted) && off(&play.stage) == 0.0);
        assert!(play.stage.placed.as_ref().unwrap().away < 5.0);
    }

    #[test]
    fn rubbing_the_floor_in_front_of_it_still_makes_it_turn_and_purr() {
        let mut play = Play::ready(900.0, 700.0);
        for _ in 0..8 {
            play.drag((900.0, 700.0), (945.0, 700.0), 0.13);
            play.drag((945.0, 700.0), (900.0, 700.0), 0.13);
        }
        assert!(play.went_through(State::Doing(Clip::Purr360)) && !play.went_through(State::Petted));
    }

    #[test]
    fn lets_itself_be_stroked_on_the_island_and_then_lives_on() {
        for seed in 1..7 {
            let mut play = live(Corner::BottomRight, (0.6, 0.8), seed, 40.0, |_| {});
            let mut strokes = 0;
            // Tries until it holds still for a moment, like people do
            for n in 0..4000 {
                let hand = on_cat(&play.stage);
                let aside = 9.0 * (f64::from(n) * DT * 14.0).sin();
                play.stage.hand_moved(Some((hand.0 + aside, hand.1)), play.now);
                play.wait(DT * 1.01);
                strokes += usize::from(play.state() == State::Petted);
                if strokes > 200 {
                    break;
                }
            }
            assert!(strokes > 200, "seed {seed}: {strokes}");
            let stood = play.stage.placed.as_ref().map(|c| (c.x, c.y)).unwrap();
            play.stage.hand_moved(None, play.now);
            play.events.clear();
            play.wait(120.0);
            let cat = play.stage.placed.as_ref().unwrap();
            assert!(play.events.len() > 3 && (cat.x, cat.y) != stood, "seed {seed}");
            assert!(!play.went_through(State::Petted));
        }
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
