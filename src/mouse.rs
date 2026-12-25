//! Global mouse input and the volume keys: low-level Windows hooks that only
//! queue events, so the user's input never waits for this app.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicI32, AtomicU32, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST},
    },
    UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW,
        PostThreadMessageW, SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_ACTION,
        SetWindowsHookExW, SystemParametersInfoW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
    },
};

use crate::{display, volume::Key};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Move,
    Down(Button),
    Up(Button),
    /// Lines to scroll, positive = right/down
    Wheel {
        dx: i32,
        dy: i32,
    },
    /// A volume key, at the cursor's position
    Volume {
        key: Key,
        repeated: bool,
    },
}

/// Position in physical screen pixels
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event {
    pub kind: Kind,
    pub x: i32,
    pub y: i32,
    pub at: Instant,
}

type Listener = Box<dyn Fn(Event) + Send + Sync>;
static LISTENER: OnceLock<Listener> = OnceLock::new();

/// Tells `listener` about every event while there are `Hooks`; it must return
/// quickly.
pub fn listen(listener: impl Fn(Event) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

/// Watches the mouse and the volume keys as long as it exists
pub struct Hooks {
    /// Ends when this is dropped
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Hooks {
    /// Without the mouse hook, falls back to polling the cursor, which loses
    /// clicks and scrolling
    pub fn new() -> Self {
        let (ready, id) = mpsc::channel();
        let thread = thread::spawn(move || {
            // Other programs wait for these hooks, so don't keep them waiting
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
            let mut msg = MSG::default();
            // Makes this thread able to receive messages
            let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE) };
            let _ = ready.send(unsafe { GetCurrentThreadId() });
            let hook = |id, function| unsafe {
                GetModuleHandleW(None).and_then(|module| SetWindowsHookExW(id, Some(function), Some(module.into()), 0))
            };
            let keys = hook(WH_KEYBOARD_LL, on_key).inspect_err(|err| {
                eprintln!("Global keyboard hook unavailable; the volume keys will be ignored. {err}")
            });
            let mouse = hook(WH_MOUSE_LL, on_mouse).inspect_err(|err| {
                eprintln!("Global mouse hook unavailable; clicks and scrolling will be ignored. {err}")
            });
            if mouse.is_err() {
                poll();
            }
            // Windows calls the hooks from this thread's message loop
            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {}
            for hook in [keys, mouse].into_iter().flatten() {
                let _ = unsafe { UnhookWindowsHookEx(hook) };
            }
        });
        Self { thread: Some(thread), id: id.recv().unwrap_or_default() }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn tell(kind: Kind, x: i32, y: i32) {
    if let Some(listener) = LISTENER.get() {
        listener(Event { kind, x, y, at: Instant::now() });
    }
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL, Windows passes a valid MSLLHOOKSTRUCT
        let info = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
        if let Some(kind) = kind(message.0 as u32, info.mouseData) {
            tell(kind, info.pt.x, info.pt.y);
        }
    }
    unsafe { CallNextHookEx(None, code, message, data) }
}

/// Only looks at the three volume keys. Every other key is ignored, and
/// Windows still gets them all.
unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, Windows passes a valid KBDLLHOOKSTRUCT
        let info = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        let key = match info.vkCode {
            0xAF => Some(Key::Up),
            0xAE => Some(Key::Down),
            0xAD => Some(Key::Mute),
            _ => None,
        };
        if let Some(key) = key {
            let down = matches!(message.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let repeated = HELD[key as usize].press(down, info.time);
            if let (true, Some((x, y))) = (down, display::cursor()) {
                tell(Kind::Volume { key, repeated }, x, y);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, message, data) }
}

/// When a key was last pressed, or 0 when it isn't held. Holding a key repeats
/// it; it counts as released after a second, in case the release got lost.
struct Held(AtomicU32);

static HELD: [Held; 3] = [const { Held(AtomicU32::new(0)) }; 3];

impl Held {
    /// Whether this press repeats an earlier one
    fn press(&self, down: bool, time: u32) -> bool {
        let before = self.0.swap(if down { time.max(1) } else { 0 }, Ordering::Relaxed);
        down && before != 0 && time.wrapping_sub(before) < 1000
    }
}

fn kind(message: u32, data: u32) -> Option<Kind> {
    Some(match message {
        WM_MOUSEMOVE => Kind::Move,
        WM_LBUTTONDOWN => Kind::Down(Button::Left),
        WM_LBUTTONUP => Kind::Up(Button::Left),
        WM_RBUTTONDOWN => Kind::Down(Button::Right),
        WM_RBUTTONUP => Kind::Up(Button::Right),
        WM_MBUTTONDOWN => Kind::Down(Button::Middle),
        WM_MBUTTONUP => Kind::Up(Button::Middle),
        WM_MOUSEWHEEL => Kind::Wheel { dx: 0, dy: -VERTICAL.turn(data) * per_notch(SPI_GETWHEELSCROLLLINES) },
        WM_MOUSEHWHEEL => Kind::Wheel { dx: HORIZONTAL.turn(data) * per_notch(SPI_GETWHEELSCROLLCHARS), dy: 0 },
        _ => return None,
    })
}

/// Adds up the small steps of touchpads and smooth wheels until they make a
/// whole notch
struct Wheel(AtomicI32);

static VERTICAL: Wheel = Wheel(AtomicI32::new(0));
static HORIZONTAL: Wheel = Wheel(AtomicI32::new(0));

impl Wheel {
    /// Whole notches completed by this event. The delta is the signed high
    /// word, 120 per notch. Only the hook thread calls this.
    fn turn(&self, data: u32) -> i32 {
        let delta = i32::from((data >> 16) as u16 as i16);
        let total = self.0.load(Ordering::Relaxed) + delta;
        self.0.store(total % 120, Ordering::Relaxed);
        total / 120
    }
}

fn per_notch(setting: SYSTEM_PARAMETERS_INFO_ACTION) -> i32 {
    let mut amount = 3u32;
    let _ = unsafe { SystemParametersInfoW(setting, 0, Some((&raw mut amount).cast()), Default::default()) };
    // u32::MAX means "one page per notch"
    if amount == u32::MAX { 1 } else { amount as i32 }
}

/// Until the thread is asked to end
fn poll() {
    let mut last = None;
    let mut msg = MSG::default();
    while !unsafe { PeekMessageW(&mut msg, None, WM_QUIT, WM_QUIT, PM_NOREMOVE) }.as_bool() {
        let now = display::cursor();
        if let (Some((x, y)), true) = (now, now != last) {
            tell(Kind::Move, x, y);
        }
        last = now;
        thread::sleep(Duration::from_millis(8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_buttons() {
        assert_eq!(kind(WM_RBUTTONDOWN, 0), Some(Kind::Down(Button::Right)));
        assert_eq!(kind(0x020B, 0), None); // side buttons are ignored
    }

    #[test]
    fn notices_held_keys() {
        let key = Held(AtomicU32::new(0));
        assert!(!key.press(true, 100));
        assert!(key.press(true, 600));
        assert!(!key.press(false, 700));
        assert!(!key.press(true, 800));
        assert!(!key.press(true, 2000)); // the release got lost
    }

    #[test]
    fn adds_up_signed_wheel_steps() {
        let wheel = Wheel(AtomicI32::new(0));
        let data = |delta: i16| u32::from(delta as u16) << 16;
        assert_eq!([120, -240, 60, 60, -30, -90].map(|d| wheel.turn(data(d))), [1, -2, 0, 1, 0, -1]);
    }

    #[test]
    fn wheel_up_scrolls_towards_negative() {
        let Some(Kind::Wheel { dx: 0, dy }) = kind(WM_MOUSEWHEEL, 120 << 16) else { panic!() };
        assert!(dy <= 0);
    }
}
