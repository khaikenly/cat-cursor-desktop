//! Shows the cat: one thread that takes in everything that happens and draws
//! a frame for every screen refresh.

use std::{
    sync::{
        Arc, LazyLock,
        mpsc::{Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use windows::Win32::{
    Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo},
    System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
};

use crate::{
    badge::Badge,
    coat::Fur,
    display::{self, Display},
    draw::Place,
    mouse::{Event, Kind},
    painter::Painter,
    settings::Store,
    shape::Shaper,
    sound,
    stage::Stage,
    window::{self, Layer},
};

pub enum Msg {
    Input(Event),
    /// A left press; `on_file` when it's on a file or folder
    LeftDown {
        event: Event,
        on_file: bool,
    },
    OverMenu(bool),
    Fur(Fur),
    Size(f64),
    Yarn(bool),
    ReducedMotion(bool),
    /// Monitors or their scaling changed
    Displays,
    Visible(bool),
}

/// Menus open above the cat a little after the click, so it moves back on top
/// at these times
const RAISE_AFTER: [f64; 3] = [0.12, 0.35, 0.8];

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn seconds(at: Instant) -> f64 {
    at.saturating_duration_since(*START).as_secs_f64()
}

/// The screen refresh this frame belongs to; it may be just ahead. Frames
/// start a varying moment after it, so measuring from one refresh to the next
/// makes movement more even.
fn refresh_near(now: Instant) -> Option<Instant> {
    let mut timing = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let (mut count, mut per_second) = (0, 0);
    unsafe {
        DwmGetCompositionTimingInfo(Default::default(), &mut timing).ok()?;
        QueryPerformanceCounter(&mut count).ok()?;
        QueryPerformanceFrequency(&mut per_second).ok()?;
    }
    let ahead = (timing.qpcVBlank as i64 - count) as f64 / per_second as f64;
    let away = Duration::from_secs_f64(ahead.abs());
    // Far away when nothing refreshes, for example while the screen is off
    if away > Duration::from_millis(50) {
        return None;
    }
    if ahead > 0.0 { now.checked_add(away) } else { now.checked_sub(away) }
}

/// From the lowest to the highest, except that the yarn may be behind the cat
struct Layers {
    marks: Layer,
    yarn: Layer,
    cat: Layer,
    volume: Layer,
    badge: Layer,
    yarn_in_front: bool,
    /// The yarn on screen is up to date as long as it lies still
    yarn_still: bool,
    yarn_painter: Painter,
}

impl Layers {
    fn new() -> windows::core::Result<Self> {
        let layers = Self {
            marks: Layer::new()?,
            yarn: Layer::new()?,
            cat: Layer::new()?,
            volume: Layer::new()?,
            badge: Layer::new()?,
            yarn_in_front: false,
            yarn_still: false,
            yarn_painter: Painter::new(),
        };
        layers.raise();
        Ok(layers)
    }

    fn raise(&self) {
        let (low, high) = if self.yarn_in_front { (&self.cat, &self.yarn) } else { (&self.yarn, &self.cat) };
        window::raise([&self.marks, low, high, &self.volume, &self.badge]);
    }
}

struct Renderer {
    stage: Stage,
    display: Display,
    shaper: Shaper,
    fur: Fur,
    /// Only exist while the cat is visible
    layers: Option<Layers>,
    badge: Option<Badge>,
    raise_at: Vec<f64>,
    store: Arc<Store>,
    saved_volume: f64,
    sound: Sender<sound::Msg>,
}

/// Returns when every sender is gone. The cat is hidden until it's told to
/// show.
pub fn run(messages: &Receiver<Msg>, store: Arc<Store>, sound: Sender<sound::Msg>, reduced_motion: bool) {
    let settings = store.get();
    let (x, y) = display::cursor().unwrap_or_default();
    let Some(display) = Display::nearest(x, y) else {
        eprintln!("No display to show the cat on.");
        return;
    };
    let (width, height) = page(&display);
    let mut stage = Stage::new(width, height, settings.size, reduced_motion);
    stage.set_show_yarn(settings.yarn);
    stage.volume.level = settings.volume;
    let now = seconds(Instant::now());
    let mouse = display.to_page(x, y);
    stage.mouse_moved(mouse.0, mouse.1, now);
    let mut renderer = Renderer {
        stage,
        display,
        shaper: Shaper::default(),
        fur: settings.cat,
        layers: None,
        badge: None,
        raise_at: Vec::new(),
        store,
        saved_volume: settings.volume,
        sound,
    };
    renderer.run(messages);
}

fn page(display: &Display) -> (f64, f64) {
    (f64::from(display.width) / display.scale, f64::from(display.height) / display.scale)
}

impl Renderer {
    fn run(&mut self, messages: &Receiver<Msg>) {
        let mut before = Instant::now();
        loop {
            if self.layers.is_none() {
                let Ok(message) = messages.recv() else { return };
                self.on_message(message);
                before = Instant::now();
                continue;
            }
            // Waits for the next screen refresh
            let start = Instant::now();
            let waited = unsafe { DwmFlush() }.is_ok() && start.elapsed() > Duration::from_micros(50);
            if !waited && before.elapsed() < Duration::from_millis(4) {
                thread::sleep(self.display.frame());
            }
            loop {
                match messages.try_recv() {
                    Ok(message) => self.on_message(message),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
                }
            }
            window::pump_messages();
            let now = Instant::now();
            let refresh = refresh_near(now).unwrap_or(now);
            let dt = refresh.saturating_duration_since(before);
            before = before.max(refresh);
            if self.layers.is_some() {
                self.frame(dt.as_secs_f64(), seconds(now));
            }
        }
    }

    fn on_message(&mut self, message: Msg) {
        match message {
            Msg::Input(event) => self.on_input(event, false),
            Msg::LeftDown { event, on_file } => self.on_input(event, on_file),
            Msg::OverMenu(on) => self.stage.set_over_menu(on),
            Msg::Fur(fur) => {
                self.fur = fur;
                self.tell(sound::Msg::Fur(fur));
            }
            Msg::Size(size) => {
                self.stage.set_size(size);
                let (x, y) = display::cursor().unwrap_or_default();
                let now = seconds(Instant::now());
                self.badge = Some(Badge::new(size, self.display.to_page(x, y), page(&self.display), now));
            }
            Msg::Yarn(on) => {
                self.stage.set_show_yarn(on);
                if let Some(layers) = &mut self.layers {
                    layers.yarn_still = false;
                }
            }
            Msg::ReducedMotion(on) => self.stage.set_reduced_motion(on),
            Msg::Displays => {
                if let Some(display) =
                    display::cursor().and_then(|(x, y)| Display::nearest(x, y)).filter(|d| *d != self.display)
                {
                    self.move_to(display);
                }
            }
            Msg::Visible(on) => self.set_visible(on),
        }
    }

    fn tell(&self, message: sound::Msg) {
        let _ = self.sound.send(message);
    }

    fn set_visible(&mut self, on: bool) {
        if on == self.layers.is_some() {
            return;
        }
        self.tell(sound::Msg::Visible(on));
        if on {
            match Layers::new() {
                Ok(layers) => self.layers = Some(layers),
                Err(err) => eprintln!("Couldn't show the cat. {err}"),
            }
            if let Some((x, y)) = display::cursor() {
                self.on_input(Event { kind: Kind::Move, x, y, at: Instant::now() }, false);
            }
        } else {
            self.stage.let_go();
            self.badge = None;
            self.layers = None;
        }
    }

    fn move_to(&mut self, display: Display) {
        self.display = display;
        let (width, height) = page(&display);
        self.stage.resize(width, height);
        self.badge = None;
        if let Some(layers) = &mut self.layers {
            layers.yarn_still = false;
        }
    }

    fn on_input(&mut self, event: Event, on_file: bool) {
        if self.layers.is_none() {
            return;
        }
        let Event { kind, x, y, at } = event;
        if !self.display.contains(x, y)
            && let Some(display) = Display::nearest(x, y).filter(|d| *d != self.display)
        {
            self.move_to(display);
        }
        let ((x, y), now) = (self.display.to_page(x, y), seconds(at));
        match kind {
            Kind::Move => self.stage.mouse_moved(x, y, now),
            Kind::Down(button) => self.stage.pressed(button, on_file, x, y, now),
            Kind::Up(button) => {
                self.stage.released(button, x, y, now);
                self.raise_at = RAISE_AFTER.map(|after| now + after).into();
            }
            Kind::Wheel { dx, dy } => self.stage.scrolled(dx, dy, now),
            Kind::Volume { key, repeated } => self.stage.volume_key(key, repeated, now),
        }
    }

    fn frame(&mut self, dt: f64, now: f64) {
        for event in self.stage.update(dt, now) {
            self.tell(sound::Msg::Event(event));
        }
        let level = self.stage.volume.level;
        if level != self.saved_volume && !self.stage.volume.is_showing() {
            self.saved_volume = level;
            self.store.change(|s| s.volume = level);
        }
        if self.badge.as_ref().is_some_and(|b| b.is_over(now)) {
            self.badge = None;
        }
        if let Err(err) = self.draw(now) {
            eprintln!("Couldn't draw. {err}");
        }
        let due = self.raise_at.len();
        self.raise_at.retain(|at| *at > now);
        if let Some(layers) = self.layers.as_ref().filter(|_| self.raise_at.len() < due) {
            layers.raise();
        }
    }

    fn draw(&mut self, now: f64) -> windows::core::Result<()> {
        let (Some(layers), Some(cat)) = (&mut self.layers, &self.stage.placed) else { return Ok(()) };
        let display = &self.display;
        let zoom = display.scale;
        let on_page = Place { x: 0.0, y: 0.0, scale: zoom };

        layers.marks.show(&self.stage.marks().list, on_page, display)?;

        let still = self.stage.yarn.is_still();
        let paint_yarn = self.stage.shows_yarn() && !(still && layers.yarn_still);
        if paint_yarn {
            layers.yarn_painter.start(&self.stage.yarn, display);
        }
        let in_front = self.stage.yarn_in_front();
        if in_front != layers.yarn_in_front {
            layers.yarn_in_front = in_front;
            layers.raise();
        }

        // The edges of the page as the cat sees them, for its speech bubble
        let (width, height) = page(display);
        let view = [-cat.x, -cat.y, width - cat.x, height - cat.y].map(|v| v / cat.scale);
        let ops = self.shaper.draw(&cat.pose, cat.scale, self.fur.coat(), Some(view));
        let shown = layers.cat.show(&ops, Place { x: cat.x * zoom, y: cat.y * zoom, scale: cat.scale * zoom }, display);
        // Shown right after the cat, so that they move together
        if paint_yarn {
            layers.yarn.show_picture(layers.yarn_painter.finish(), display)?;
            layers.yarn_still = still;
        } else if !self.stage.shows_yarn() {
            layers.yarn.hide();
        }
        shown?;

        layers.volume.show(&self.stage.volume.draw(height).list, on_page, display)?;
        match &self.badge {
            Some(badge) => layers.badge.show(&badge.draw(now).list, on_page, display)?,
            None => layers.badge.hide(),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use windows::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };

    use super::*;
    use crate::volume::Key;

    /// Seconds of processor time used so far
    fn busy() -> f64 {
        let mut times = [FILETIME::default(); 4];
        let [created, ended, kernel, user] = &mut times;
        unsafe { GetProcessTimes(GetCurrentProcess(), created, ended, kernel, user) }.unwrap();
        let total = |t: &FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) as f64 / 1e7;
        total(kernel) + total(user)
    }

    /// Shows a silent cat that follows a circle instead of the mouse, then
    /// naps, and prints the processor time that takes. Run with
    /// `cargo test --release -- --ignored --nocapture frame_cost`
    #[test]
    #[ignore = "a measurement, and it shows on the screen"]
    fn frame_cost() {
        let folder = std::env::temp_dir().join(format!("cat-native-cost-{}", std::process::id()));
        let store = Arc::new(Store::load(folder.join("settings.json"), &folder.join("none")));
        let (sound, _silent) = mpsc::channel();
        let (send, messages) = mpsc::channel();
        send.send(Msg::Visible(true)).unwrap();
        let renderer = thread::spawn(move || run(&messages, store, sound, false));
        let screen = Display::nearest(0, 0).unwrap();
        let input = |kind, x: f64, y: f64| {
            let (x, y) = (screen.x + x as i32, screen.y + y as i32);
            send.send(Msg::Input(Event { kind, x, y, at: Instant::now() })).unwrap();
        };
        let (cx, cy) = (f64::from(screen.width) / 2.0, f64::from(screen.height) / 2.0);
        let phase = |name: &str, seconds: f64, speed: f64| {
            let (start, before) = (Instant::now(), busy());
            let (mut x, mut y) = (cx + 300.0, cy);
            while start.elapsed().as_secs_f64() < seconds {
                if speed > 0.0 {
                    let angle = start.elapsed().as_secs_f64() * speed / 300.0;
                    (x, y) = (cx + 300.0 * angle.cos(), cy + 300.0 * angle.sin());
                    input(Kind::Move, x, y);
                }
                thread::sleep(Duration::from_millis(8));
            }
            println!("{name}: {:.1}% of one core", (busy() - before) / start.elapsed().as_secs_f64() * 100.0);
            (x, y)
        };
        phase("intro", 3.0, 100.0);
        phase("walking", 8.0, 137.0);
        let (x, y) = phase("running", 6.0, 900.0);
        input(Kind::Volume { key: Key::Up, repeated: false }, x, y);
        phase("meowing", 1.5, 0.0);
        phase("falling asleep", 6.0, 0.0);
        phase("sleeping", 8.0, 0.0);
        send.send(Msg::Visible(false)).unwrap();
        phase("hidden", 2.0, 0.0);
        drop(send);
        renderer.join().unwrap();
        let _ = std::fs::remove_dir_all(folder);
    }
}
