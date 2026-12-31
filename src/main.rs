//! Cat cursor for Windows: a cat follows the mouse
//! everywhere, plays with yarn, holds dragged files and naps.
#![cfg_attr(not(any(test, debug_assertions)), windows_subsystem = "windows")]

mod autostart;
mod badge;
mod butterfly;
mod cat;
mod clips;
mod coat;
mod daylight;
mod decor;
mod desktop;
mod display;
mod draw;
mod effects;
mod face;
mod fireworks;
mod games;
mod holiday;
mod island;
mod keys;
mod math;
mod mouse;
mod ops;
mod painter;
mod patches;
mod petting;
mod pilot;
mod pose;
mod probe;
mod recorder;
mod render;
mod rig;
mod settings;
mod shake;
mod shape;
mod sound;
mod speech;
mod stage;
mod tray;
mod volume;
mod window;
mod yarn;

use std::{
    cell::{Cell, OnceCell, RefCell},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook},
            Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
            Shell::NIN_SELECT,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_SYSTEM_FOREGROUND, FindWindowW,
                GetMessageW, HICON, IMAGE_ICON, KillTimer, LR_DEFAULTSIZE, LoadImageW, MSG, PostMessageW,
                PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SPI_GETCLIENTAREAANIMATION, SetTimer,
                SystemParametersInfoW, TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
                WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY, WM_SETTINGCHANGE, WM_TIMER,
                WNDCLASSW, WS_POPUP,
            },
        },
    },
    core::{BOOL, Error, PCWSTR, Result, w},
};

use crate::{
    render::Msg,
    settings::{Settings, Store},
    tray::Command,
};

const CLASS: PCWSTR = w!("CatNativeWindow");
/// Sent by a second copy of the app: show the cat
const SHOW: u32 = WM_APP + 2;
const HOTKEY_ID: i32 = 1;
const GAMES_TIMER: usize = 1;
/// Only a release build may register itself to start with Windows
const PACKAGED: bool = !cfg!(debug_assertions);

/// The app as the main thread sees it: tray icon, menu and hotkey
struct App {
    window: HWND,
    image: HICON,
    icon: tray::Icon,
    store: Arc<Store>,
    render: Sender<Msg>,
    sound: Sender<sound::Msg>,
    /// The user's choice
    visible: Cell<bool>,
    /// The cat is on the screen
    shown: Cell<bool>,
    games: RefCell<games::Watch>,
    /// The game or full-screen app the cat makes way for
    paused_for: RefCell<Option<String>>,
    /// The cat is on the screen and follows the mouse
    active: Arc<AtomicBool>,
    hooks: RefCell<Option<mouse::Hooks>>,
    hotkey_active: Cell<bool>,
    recorder: Cell<Option<HWND>>,
    /// Explorer sends this message after a restart, when the icon is gone
    taskbar_created: u32,
}

thread_local! {
    static APP: OnceCell<App> = const { OnceCell::new() };
}

/// Does nothing before the app has started
fn with_app(f: impl FnOnce(&App)) {
    APP.with(|app| {
        if let Some(app) = app.get() {
            f(app);
        }
    });
}

impl App {
    fn tell(&self, message: Msg) {
        let _ = self.render.send(message);
    }

    fn set_visible(&self, on: bool) {
        self.visible.set(on);
        self.apply();
    }

    fn toggle(&self) {
        self.set_visible(!self.visible.get());
    }

    fn is_home(&self) -> bool {
        self.store.get().on_island
    }

    /// Sends the cat to its island or back to the mouse. It's still there the
    /// next time the app starts.
    fn set_home(&self, on: bool) {
        if self.is_home() != on {
            self.store.change(|s| s.on_island = on);
        }
        let settings = self.store.get();
        self.tell(Msg::Home(on.then_some((settings.island, settings.island_size))));
        self.apply();
    }

    /// Shows the cat where it was when the app closed
    fn start(&self) {
        if self.is_home() { self.set_home(true) } else { self.apply() }
    }

    fn change_island(&self, change: impl FnOnce(&mut Settings)) {
        self.store.change(change);
        if self.is_home() {
            self.set_home(true);
        }
    }

    /// A hidden cat comes back first
    fn on_hotkey(&self) {
        if self.visible.get() { self.set_home(!self.is_home()) } else { self.set_visible(true) }
    }

    /// Brings the cat, the mouse hook, the hotkey and the watch for games in line with
    /// what the user chose and what's in front. While the cat is hidden,
    /// paused or on its island, nothing hooks the mouse.
    fn apply(&self) {
        if self.visible.get() && self.store.get().pause_in_games {
            unsafe { SetTimer(Some(self.window), GAMES_TIMER, 1000, None) };
        } else {
            let _ = unsafe { KillTimer(Some(self.window), GAMES_TIMER) };
            self.paused_for.take();
        }
        let shown = self.visible.get() && self.paused_for.borrow().is_none();
        let active = shown && !self.is_home();
        if self.active.swap(active, Ordering::Relaxed) != active {
            self.hooks.replace(active.then(mouse::Hooks::new));
        }
        if self.shown.replace(shown) != shown {
            self.tell(Msg::Visible(shown));
        }
        self.yield_hotkey();
        self.icon.set_tooltip(&self.tooltip());
    }

    fn check_games(&self) {
        let mut games = self.games.borrow_mut();
        let Some(reason) = games.check() else { return };
        if reason != self.paused_for.borrow().as_deref() {
            self.paused_for.replace(reason.map(String::from));
            self.apply();
        }
    }

    fn tooltip(&self) -> String {
        if let Some(name) = &*self.paused_for.borrow() {
            return format!("Cat cursor (paused: {name})");
        }
        match self.store.get().hotkey.filter(|_| self.hotkey_active.get()) {
            Some(hotkey) => format!("Cat cursor ({} for the island)", keys::display(&hotkey)),
            None => "Cat cursor".into(),
        }
    }

    /// A game may use the same key, so it gets it while it's in front
    fn yield_hotkey(&self) {
        let paused = self.paused_for.borrow().is_some();
        if paused {
            self.release_hotkey();
        } else if !self.hotkey_active.get() && self.recorder.get().is_none() {
            self.register_hotkey();
        }
    }

    /// Registers the saved hotkey; false if Windows or another app already
    /// owns it
    fn register_hotkey(&self) -> bool {
        self.release_hotkey();
        let Some(hotkey) = self.store.get().hotkey else { return true };
        let active = keys::parse(&hotkey).is_some_and(|(modifiers, key)| {
            unsafe { RegisterHotKey(Some(self.window), HOTKEY_ID, modifiers | MOD_NOREPEAT, key) }.is_ok()
        });
        self.hotkey_active.set(active);
        self.icon.set_tooltip(&self.tooltip());
        active
    }

    fn release_hotkey(&self) {
        if self.hotkey_active.replace(false) {
            let _ = unsafe { UnregisterHotKey(Some(self.window), HOTKEY_ID) };
        }
        self.icon.set_tooltip(&self.tooltip());
    }

    fn open_recorder(&self) {
        if let Some(window) = self.recorder.get() {
            return recorder::focus(window);
        }
        // Release the current hotkey so pressing it again reaches the recorder
        self.release_hotkey();
        let current = self.store.get().hotkey;
        let display = display::cursor().and_then(|(x, y)| display::Display::nearest(x, y));
        let opened = display
            .ok_or_else(Error::empty)
            .and_then(|display| recorder::open(Box::new(RecorderOwner), current.as_deref(), self.image, &display));
        match opened {
            Ok(window) => self.recorder.set(Some(window)),
            Err(err) => {
                eprintln!("Couldn't open the hotkey window. {err}");
                self.register_hotkey();
            }
        }
    }

    fn show_menu(&self) {
        let settings = self.store.get();
        let paused_for = self.paused_for.borrow().clone();
        let view = tray::View {
            settings: &settings,
            visible: self.visible.get(),
            paused_for: paused_for.as_deref(),
            // Only given up for now
            hotkey_active: self.hotkey_active.get() || paused_for.is_some(),
            recording: self.recorder.get().is_some(),
            autostart: PACKAGED.then(autostart::is_on),
        };
        match tray::show_menu(self.window, &view) {
            Ok(Some(command)) => self.run(command),
            Ok(None) => {}
            Err(err) => eprintln!("Couldn't show the menu. {err}"),
        }
    }

    fn run(&self, command: Command) {
        match command {
            Command::Cat(fur) => {
                self.store.change(|s| s.cat = fur);
                self.tell(Msg::Fur(fur));
            }
            Command::Sound => {
                self.store.change(|s| s.sound = !s.sound);
                let _ = self.sound.send(sound::Msg::On(self.store.get().sound));
            }
            Command::Yarn => {
                self.store.change(|s| s.yarn = !s.yarn);
                self.tell(Msg::Yarn(self.store.get().yarn));
            }
            Command::Bigger | Command::Smaller => {
                self.set_size(self.store.get().next_size(command == Command::Bigger));
            }
            Command::ResetSize => self.set_size(Some(1.0)),
            Command::Island => {
                self.set_home(!self.is_home());
                // Otherwise nothing would seem to happen
                self.set_visible(true);
            }
            Command::Feed => {
                if !self.is_home() {
                    self.set_home(true);
                }
                self.set_visible(true);
                self.tell(Msg::Feed);
            }
            Command::IslandCorner(corner) => self.change_island(|s| s.island = corner),
            Command::IslandBigger | Command::IslandSmaller => self.change_island(|s| {
                s.island_size = s.next_island_size(command == Command::IslandBigger).unwrap_or(s.island_size);
            }),
            Command::Holidays(holidays) => {
                self.store.change(|s| s.holidays = holidays);
                self.tell(Msg::Holidays(holidays));
            }
            Command::Daylight(daylight) => {
                self.store.change(|s| s.daylight = daylight);
                self.tell(Msg::Daylight(daylight));
            }
            Command::Bed(bed) => {
                self.store.change(|s| s.bed = bed);
                self.tell(Msg::Bed(bed));
            }
            Command::ResetIslandSize => self.change_island(|s| s.island_size = 1.0),
            Command::Show => self.toggle(),
            Command::PauseInGames => {
                self.store.change(|s| s.pause_in_games = !s.pause_in_games);
                self.apply();
            }
            Command::Hotkey => self.open_recorder(),
            Command::Autostart => {
                if let Err(err) = autostart::set(!autostart::is_on()) {
                    eprintln!("Couldn't change starting with Windows. {err}");
                }
            }
            Command::Quit => {
                let _ = unsafe { DestroyWindow(self.window) };
            }
        }
    }

    fn set_size(&self, size: Option<f64>) {
        if let Some(size) = size {
            self.store.change(|s| s.size = size);
            self.tell(Msg::Size(size));
        }
    }
}

struct RecorderOwner;

impl recorder::Owner for RecorderOwner {
    fn save(&self, hotkey: Option<&str>) -> std::result::Result<(), String> {
        let mut result = Ok(());
        with_app(|app| {
            let before = app.store.get().hotkey;
            app.store.change(|s| s.hotkey = hotkey.map(String::from));
            if !app.register_hotkey() {
                app.store.change(|s| s.hotkey = before);
                app.register_hotkey();
                let hotkey = keys::display(hotkey.unwrap_or_default());
                result = Err(format!("{hotkey} is taken by Windows or another app. Try another."));
            }
        });
        result
    }

    fn closed(&self) {
        with_app(|app| {
            app.recorder.set(None);
            app.register_hotkey();
        });
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        tray::CLICKED => match l.0 as u32 & 0xFFFF {
            NIN_SELECT => with_app(App::toggle),
            WM_CONTEXTMENU => with_app(App::show_menu),
            _ => {}
        },
        WM_TIMER if w.0 == GAMES_TIMER => with_app(App::check_games),
        WM_HOTKEY => with_app(App::on_hotkey),
        SHOW => with_app(|app| app.set_visible(true)),
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => with_app(|app| {
            app.tell(Msg::Displays);
            app.tell(Msg::ReducedMotion(reduced_motion()));
        }),
        WM_DESTROY => {
            with_app(|app| {
                app.icon.remove();
                // This joins a thread, which is too late once the process exits
                app.hooks.take();
            });
            unsafe { PostQuitMessage(0) };
        }
        _ => {
            with_app(|app| {
                if message == app.taskbar_created {
                    app.icon.add(&app.tooltip());
                }
            });
            return unsafe { DefWindowProcW(window, message, w, l) };
        }
    }
    LRESULT(0)
}

/// "Show desktop" puts the desktop above the island, which then goes back up
unsafe extern "system" fn on_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    with_app(|app| {
        if app.is_home() && app.shown.get() {
            app.tell(Msg::Front);
        }
    });
}

/// The user turned Windows' animations off
fn reduced_motion() -> bool {
    let mut animations = BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut animations).cast()), Default::default())
    };
    read.is_ok() && !animations.as_bool()
}

/// Passes the mouse on to the cat
fn connect_input(render: &Sender<Msg>, active: &Arc<AtomicBool>) {
    let probe = probe::Probe::start();

    // Left presses wait for the probe, so presses and releases take turns on
    // a thread of their own to stay in order
    let (clicks, waiting) = mpsc::channel::<mouse::Event>();
    thread::spawn({
        let (render, probe) = (render.clone(), probe.clone());
        move || {
            for event in waiting {
                let message = if event.kind == mouse::Kind::Down(mouse::Button::Left) {
                    Msg::LeftDown { event, on_file: probe.is_item(event.x, event.y) }
                } else {
                    Msg::Input(event)
                };
                if render.send(message).is_err() {
                    return;
                }
            }
        }
    });

    // Tells the cat whether the mouse is over an open menu, where it shrinks
    thread::spawn({
        let (render, active) = (render.clone(), active.clone());
        move || {
            let (mut checked, mut on) = (None, false);
            loop {
                thread::sleep(Duration::from_millis(80));
                let here = display::cursor();
                // Over a menu, keep checking even if the mouse is still, to
                // notice the menu closing
                let (true, Some((x, y))) = (active.load(Ordering::Relaxed), here) else {
                    (checked, on) = (None, false);
                    continue;
                };
                if here == checked && !on {
                    continue;
                }
                checked = here;
                let now = probe.is_menu(x, y);
                if now != on {
                    on = now;
                    if render.send(Msg::OverMenu(on)).is_err() {
                        return;
                    }
                }
            }
        }
    });

    let render = render.clone();
    mouse::listen(move |event| {
        let _ = match event.kind {
            mouse::Kind::Down(_) | mouse::Kind::Up(_) => clicks.send(event).is_ok(),
            _ => render.send(Msg::Input(event)).is_ok(),
        };
    });
}

fn data_folder() -> PathBuf {
    std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from)
}

fn main() -> Result<()> {
    // Held until the app ends
    let _only_copy = unsafe { CreateMutexW(None, false, w!("CatNativeSingleInstance"))? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return unsafe { PostMessageW(Some(FindWindowW(CLASS, None)?), SHOW, WPARAM(0), LPARAM(0)) };
    }

    let store = Arc::new(Store::load(data_folder().join("cat-native").join("settings.json")));
    let settings = store.get();
    let sound = sound::start(settings.sound, settings.cat);
    let active = Arc::new(AtomicBool::new(false));
    let (render, messages) = mpsc::channel();
    thread::spawn({
        let (store, sound) = (store.clone(), sound.clone());
        move || render::run(&messages, store, sound, reduced_motion())
    });

    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread());
        }
        // Never shown; it only receives messages
        let window = CreateWindowExW(
            Default::default(),
            CLASS,
            w!("Cat Cursor"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        let first_resource = PCWSTR(std::ptr::without_provenance(1));
        let image = HICON(LoadImageW(Some(instance), first_resource, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE)?.0);
        let app = App {
            window,
            image,
            icon: tray::Icon::new(window, image),
            store,
            render: render.clone(),
            sound,
            visible: Cell::new(true),
            shown: Cell::new(false),
            games: RefCell::default(),
            paused_for: RefCell::default(),
            active: active.clone(),
            hooks: RefCell::default(),
            hotkey_active: Cell::new(false),
            recorder: Cell::new(None),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        app.icon.add("Cat cursor");
        app.register_hotkey();
        APP.with(|cell| cell.set(app).unwrap_or_else(|_| unreachable!("set only here")));
        connect_input(&render, &active);
        with_app(App::start);
        // Without it, the island comes back a moment later
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_front), 0, 0, flags);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let recorder = APP.with(|app| app.get().and_then(|app| app.recorder.get()));
            if recorder.is_some_and(|window| recorder::take_key(window, &msg)) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
