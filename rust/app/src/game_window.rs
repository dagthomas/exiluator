//! Tracks the game window: whether it is in the foreground, where it is, and when it goes
//! away. Follows the Windows part of `electron-overlay-window`, with a poll in place of
//! window event hooks.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_SUCCESS, GetLastError, HWND, LPARAM, POINT, RECT, SetLastError,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetForegroundWindow, GetWindowTextW, IsHungAppWindow, IsWindow, PostMessageW,
    RegisterWindowMessageW, SetForegroundWindow,
};
use windows::core::w;

use crate::core::Msg;
use crate::input;

const POLL: Duration = Duration::from_millis(30);

/// Position and size of the game's client area, in physical screen pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy)]
pub enum GameEvent {
    Attach { has_access: bool, bounds: Bounds },
    Focus,
    Blur,
    Detach,
    MoveResize(Bounds),
}

static STARTED: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static BOUNDS: Mutex<Bounds> = Mutex::new(Bounds {
    x: 0,
    y: 0,
    width: 0,
    height: 0,
});

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

/// The game window's last known bounds.
pub fn bounds() -> Bounds {
    *BOUNDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Brings the game window to the foreground.
pub fn focus_target() {
    let target = TARGET.load(Ordering::Relaxed);
    if target != 0 {
        // SAFETY: takes a window handle by value; a stale handle only makes the call fail.
        let _ = unsafe { SetForegroundWindow(hwnd(target)) };
    }
}

/// Starts tracking the window with this exact title. Only the first call has an effect, as in
/// the original, where the title is fixed until restart.
pub fn start(title: String, overlay: isize, core: Sender<Msg>) {
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("game-window".to_owned())
        .spawn(move || Tracker::new(title, overlay, core).run());
    if spawned.is_err() {
        STARTED.store(false, Ordering::Relaxed);
    }
}

struct Tracker {
    title: String,
    overlay: isize,
    core: Sender<Msg>,
    uipi_test_message: u32,
    foreground: isize,
    target: isize,
    is_focused: bool,
    is_destroyed: bool,
    overlay_focused: bool,
    last_bounds: Bounds,
}

impl Tracker {
    fn new(title: String, overlay: isize, core: Sender<Msg>) -> Self {
        // SAFETY: registers a message name given as a static, NUL-terminated wide string.
        let uipi_test_message = unsafe { RegisterWindowMessageW(w!("POEPRICECHECK_UIPI_TEST")) };
        Self {
            title,
            overlay,
            core,
            uipi_test_message,
            foreground: 0,
            target: 0,
            is_focused: false,
            is_destroyed: false,
            overlay_focused: false,
            last_bounds: Bounds::default(),
        }
    }

    fn emit(&self, event: GameEvent) {
        // The core thread ends only when the app is quitting.
        let _ = self.core.send(Msg::Game(event));
    }

    fn run(mut self) {
        loop {
            // SAFETY: no arguments; returns a handle or null.
            let foreground = unsafe { GetForegroundWindow() }.0 as isize;

            let overlay_focused = self.overlay != 0 && foreground == self.overlay;
            if overlay_focused != self.overlay_focused {
                self.overlay_focused = overlay_focused;
                input::set_overlay_focused(overlay_focused);
                let _ = self.core.send(Msg::OverlayFocus(overlay_focused));
            }

            // SAFETY: takes a window handle by value; a stale handle gives false.
            if self.target != 0 && !unsafe { IsWindow(Some(hwnd(self.target))) }.as_bool() {
                self.is_destroyed = true;
                self.check_window(0);
            }

            if foreground != self.foreground {
                if std::env::var_os("POEPRICECHECK_TRACE").is_some() {
                    eprintln!(
                        "foreground {foreground:#x} title={:?} target={:#x}",
                        window_title(foreground),
                        self.target
                    );
                }
                self.foreground = foreground;
                self.check_window(foreground);
            } else if foreground != 0 && foreground != self.target {
                // The foreground window may have changed its title to the one we look for.
                self.check_window(foreground);
            }

            if self.target != 0
                && let Some(bounds) = content_bounds(self.target)
                && bounds != self.last_bounds
            {
                self.set_bounds(bounds);
                self.emit(GameEvent::MoveResize(bounds));
            }

            std::thread::sleep(POLL);
        }
    }

    fn set_bounds(&mut self, bounds: Bounds) {
        self.last_bounds = bounds;
        *BOUNDS.lock().unwrap_or_else(PoisonError::into_inner) = bounds;
    }

    /// `check_and_handle_window` of `electron-overlay-window`'s `windows.c`.
    fn check_window(&mut self, window: isize) {
        // SAFETY: takes a window handle by value.
        if window != 0 && unsafe { IsHungAppWindow(hwnd(window)) }.as_bool() {
            return;
        }

        if self.target != 0 {
            if self.target == window {
                if !self.is_focused {
                    self.is_focused = true;
                    self.emit(GameEvent::Focus);
                }
                return;
            }
            if self.is_focused {
                self.is_focused = false;
                self.emit(GameEvent::Blur);
            }
            if self.is_destroyed {
                self.target = 0;
                TARGET.store(0, Ordering::Relaxed);
                self.is_destroyed = false;
                self.emit(GameEvent::Detach);
            }
        }

        if window == 0 || window_title(window).as_deref() != Some(self.title.as_str()) {
            return;
        }

        let Some(bounds) = content_bounds(window) else {
            // The window went away right after it became active.
            return;
        };
        self.target = window;
        TARGET.store(window, Ordering::Relaxed);
        self.set_bounds(bounds);
        self.emit(GameEvent::Attach {
            has_access: self.has_uipi_access(window),
            bounds,
        });
        self.is_focused = true;
        self.emit(GameEvent::Focus);
    }

    /// False when the game runs with higher privileges than this process, in which case
    /// Windows drops the input we send to it.
    fn has_uipi_access(&self, window: isize) -> bool {
        // SAFETY: posts a registered message with no pointers; the error code is read on
        // the same thread right after the call.
        unsafe {
            SetLastError(ERROR_SUCCESS);
            let _ = PostMessageW(
                Some(hwnd(window)),
                self.uipi_test_message,
                WPARAM(0),
                LPARAM(0),
            );
            GetLastError() != ERROR_ACCESS_DENIED
        }
    }
}

fn window_title(window: isize) -> Option<String> {
    let mut buffer = [0u16; 512];
    // SAFETY: `buffer` is a valid, writable slice for the duration of the call.
    let length = unsafe { GetWindowTextW(hwnd(window), &mut buffer) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(String::from_utf16_lossy(buffer.get(..length)?))
}

fn content_bounds(window: isize) -> Option<Bounds> {
    let mut rect = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: `rect` and `origin` are valid out-pointers for the duration of the calls.
    unsafe {
        GetClientRect(hwnd(window), &mut rect).ok()?;
        if !ClientToScreen(hwnd(window), &mut origin).as_bool() {
            return None;
        }
    }
    Some(Bounds {
        x: origin.x,
        y: origin.y,
        width: rect.right,
        height: rect.bottom,
    })
}
