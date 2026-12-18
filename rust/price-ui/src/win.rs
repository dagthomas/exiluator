//! The Win32 side of the price window: it floats over the game without taking the keyboard
//! from it, and is placed and hidden by hand.

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GWL_EXSTYLE, GWLP_WNDPROC, MA_NOACTIVATE, WM_MOUSEACTIVATE, WNDPROC, GetCursorPos, GetForegroundWindow, SetForegroundWindow, GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, SW_HIDE,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub fn grown(&self, by: i32) -> Rect {
        Rect {
            left: self.left - by,
            top: self.top - by,
            right: self.right + by,
            bottom: self.bottom + by,
        }
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

/// GPUI's own window procedure, which ours hands every message on to.
static GPUI_PROC: AtomicIsize = AtomicIsize::new(0);
/// While a number is typed the window has the keyboard, and may be activated.
static KEYBOARD_TAKEN: AtomicBool = AtomicBool::new(false);

/// GPUI answers `WM_MOUSEACTIVATE` with `MA_ACTIVATE`, which overrides `WS_EX_NOACTIVATE`:
/// a click would take the focus from the game, and the app, seeing the game lose it,
/// hides this window before the click lands. So a click does not activate it here (unless
/// a number is being typed, when it has the keyboard on purpose).
unsafe extern "system" fn no_activate_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE && !KEYBOARD_TAKEN.load(Ordering::Relaxed) {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    let previous = GPUI_PROC.load(Ordering::Acquire);
    // SAFETY: `previous` is the window procedure `make_overlay` replaced, read from the
    // window itself, so it has the `WNDPROC` signature; it is stored before ours is set.
    unsafe {
        let previous: WNDPROC = std::mem::transmute::<isize, WNDPROC>(previous);
        CallWindowProcW(previous, hwnd, msg, wparam, lparam)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Hwnd(HWND);

/// The window that had the keyboard.
#[derive(Debug, Clone, Copy)]
pub struct Foreground(HWND);

pub fn hwnd_of(window: &Window) -> Option<Hwnd> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(Hwnd(HWND(handle.hwnd.get() as _))),
        _ => None,
    }
}

impl Hwnd {
    /// No taskbar button, always on top, and clicks do not activate it: the game keeps
    /// the keyboard while the mouse works in the window.
    pub fn make_overlay(self) {
        // SAFETY: plain calls on a window this process created. The new window procedure
        // hands every message on to the one it replaces, kept in `GPUI_PROC` first. Every
        // GPUI window (the price and craft windows) has the same procedure, so one is kept.
        unsafe {
            let style = GetWindowLongPtrW(self.0, GWL_EXSTYLE);
            let wanted = (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize;
            SetWindowLongPtrW(self.0, GWL_EXSTYLE, style | wanted);
            let ours = no_activate_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;
            let ours = ours as usize as isize;
            let current = GetWindowLongPtrW(self.0, GWLP_WNDPROC);
            if current != ours {
                if GPUI_PROC.load(Ordering::Acquire) == 0 {
                    GPUI_PROC.store(current, Ordering::Release);
                }
                SetWindowLongPtrW(self.0, GWLP_WNDPROC, ours);
            }
        }
    }

    /// The scale of the monitor the window is on (1.0 at 96 dpi).
    pub fn scale(self) -> f32 {
        // SAFETY: as above.
        let dpi = unsafe { GetDpiForWindow(self.0) };
        if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
    }

    /// Moves the window (its size stays what GPUI made it) and shows it on top.
    pub fn show_at(self, left: i32, top: i32) {
        // SAFETY: as above.
        unsafe {
            let _ = SetWindowPos(
                self.0,
                Some(HWND_TOPMOST),
                left,
                top,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
        }
    }

    /// Lets the window take the keyboard (for typing a number), and returns the window
    /// that had it. Allowed because the click that asks for it came to this window.
    pub fn take_keyboard(self) -> Option<Foreground> {
        // SAFETY: plain calls on a window this process created.
        KEYBOARD_TAKEN.store(true, Ordering::Relaxed);
        unsafe {
            let back = GetForegroundWindow();
            let style = GetWindowLongPtrW(self.0, GWL_EXSTYLE);
            SetWindowLongPtrW(self.0, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE.0 as isize));
            let _ = SetForegroundWindow(self.0);
            (!back.is_invalid() && back != self.0).then_some(Foreground(back))
        }
    }

    /// Hands the keyboard back and stops taking it on clicks again.
    pub fn give_keyboard_back(self, back: Foreground) {
        KEYBOARD_TAKEN.store(false, Ordering::Relaxed);
        // SAFETY: as above; `back` may be gone by now, which the call survives.
        unsafe {
            let style = GetWindowLongPtrW(self.0, GWL_EXSTYLE);
            SetWindowLongPtrW(self.0, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
            let _ = SetForegroundWindow(back.0);
        }
    }

    pub fn hide(self) {
        // SAFETY: as above.
        unsafe {
            let _ = ShowWindow(self.0, SW_HIDE);
        }
    }

    pub fn rect(self) -> Option<Rect> {
        let mut rect = RECT::default();
        // SAFETY: as above; `rect` outlives the call.
        unsafe { GetWindowRect(self.0, &mut rect) }.ok()?;
        Some(rect.into())
    }
}

pub fn cursor() -> (i32, i32) {
    let mut point = POINT::default();
    // SAFETY: `point` outlives the call.
    let _ = unsafe { GetCursorPos(&mut point) };
    (point.x, point.y)
}

/// The usable area of the monitor under the point.
pub fn work_area((x, y): (i32, i32)) -> Rect {
    // SAFETY: plain calls; `info` outlives them and carries its size.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork.into()
        } else {
            Rect { left: 0, top: 0, right: 1920, bottom: 1080 }
        }
    }
}

fn is_down(key: u16) -> bool {
    // SAFETY: reads the key state; no pointers.
    (unsafe { GetAsyncKeyState(i32::from(key)) } as u16 & 0x8000) != 0
}

pub fn mouse_button_down() -> bool {
    is_down(VK_LBUTTON.0) || is_down(VK_RBUTTON.0)
}

pub fn escape_down() -> bool {
    is_down(VK_ESCAPE.0)
}
