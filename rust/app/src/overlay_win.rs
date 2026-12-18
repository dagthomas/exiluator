//! Direct control of the overlay window's styles, visibility and focus.
//!
//! The window is created by tao, but from then on its styles belong to this module: tao
//! re-applies its own set (with a caption, and hidden unless it was told otherwise) each
//! time one of its window flags changes, which drew a frame around the overlay.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput,
    VK_LMENU,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, HWND_TOPMOST, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_NCACTIVATE, WM_NCPAINT,
    WS_CLIPCHILDREN, WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

use crate::game_window::Bounds;

/// Makes the window a bare popup: no caption or border for Windows to draw.
pub fn strip_frame(window: HWND) {
    // SAFETY: changes the style of a window owned by the calling thread.
    unsafe {
        let visible = GetWindowLongPtrW(window, GWL_STYLE) & WS_VISIBLE.0 as isize;
        let style = (WS_POPUP | WS_CLIPCHILDREN).0 as isize | visible;
        SetWindowLongPtrW(window, GWL_STYLE, style);
        let _ = SetWindowPos(
            window,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}

pub fn set_bounds(window: HWND, bounds: Bounds) {
    if bounds.width <= 0 || bounds.height <= 0 {
        return;
    }
    // SAFETY: moves a window owned by the calling thread.
    let _ = unsafe {
        SetWindowPos(
            window,
            None,
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    };
}

/// Shows the window above all others without taking focus from the game.
pub fn show_inactive(window: HWND) {
    // SAFETY: shows and reorders a window owned by the calling thread.
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
    }
}

pub fn hide(window: HWND) {
    // SAFETY: hides a window owned by the calling thread.
    let _ = unsafe { ShowWindow(window, SW_HIDE) };
}

/// When ignoring, clicks pass through the overlay to the game beneath it.
pub fn set_ignore_mouse(window: HWND, ignore: bool) {
    let click_through = (WS_EX_TRANSPARENT | WS_EX_LAYERED).0 as isize;
    // SAFETY: changes the extended style of a window owned by the calling thread.
    unsafe {
        let current = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let wanted = if ignore {
            current | click_through
        } else {
            current & !click_through
        };
        if wanted != current {
            SetWindowLongPtrW(window, GWL_EXSTYLE, wanted);
        }
    }
}

/// Brings the window to the foreground.
pub fn focus(window: HWND) {
    // SAFETY: takes window handles by value; `inputs` is a valid slice of initialized values.
    unsafe {
        if GetForegroundWindow() == window || SetForegroundWindow(window).as_bool() {
            return;
        }
        // Windows refuses the foreground to a process that did not receive the last input.
        // A tap of Alt counts as input for this process, after which the call is allowed.
        let alt = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LMENU,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [
            alt(KEYEVENTF_EXTENDEDKEY),
            alt(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
        ];
        SendInput(&inputs, i32::try_from(size_of::<INPUT>()).unwrap_or(0));
        let _ = SetForegroundWindow(window);
    }
}

/// Stops Windows from painting a caption over the overlay.
///
/// A window without desktop-composition frame gets its caption drawn by the default
/// handling of these two messages, straight onto the transparent client area.
pub fn suppress_caption_painting(window: HWND) {
    // SAFETY: installs a subclass procedure that lives for the whole program on a window
    // owned by the calling thread.
    let _ = unsafe { SetWindowSubclass(window, Some(subclass_proc), 1, 0) };
}

unsafe extern "system" fn subclass_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match message {
        // Nothing to paint outside the client area.
        WM_NCPAINT => LRESULT(0),
        // -1 tells the default handler to change the active state without repainting.
        // SAFETY: forwards a message for this window to the next procedure in the chain.
        WM_NCACTIVATE => unsafe { DefSubclassProc(window, message, wparam, LPARAM(-1)) },
        // SAFETY: as above, with the arguments unchanged.
        _ => unsafe { DefSubclassProc(window, message, wparam, lparam) },
    }
}
