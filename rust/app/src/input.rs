//! Global keyboard and mouse input: low-level hooks, system-wide hotkeys and synthesized
//! key presses. Stands in for `uiohook-napi` and Electron's `globalShortcut`.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOD_ALT, MOD_CONTROL, MOD_SHIFT,
    MapVirtualKeyW, RegisterHotKey, SendInput, UnregisterHotKey, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, KBDLLHOOKSTRUCT, MSG,
    MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW, TranslateMessage, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_APP, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
};

use crate::core::Msg;
use crate::keys;

const WM_SYNC_HOTKEYS: u32 = WM_APP + 1;

const BIT_LSHIFT: u8 = 1;
const BIT_RSHIFT: u8 = 2;
const BIT_LCTRL: u8 = 4;
const BIT_RCTRL: u8 = 8;
const BIT_LALT: u8 = 16;
const BIT_RALT: u8 = 32;

/// Which modifier keys are held, as tracked by the keyboard hook.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// A system-wide hotkey to register; `id` comes back in [`Msg::Hotkey`].
#[derive(Debug, Clone, Copy)]
pub struct Hotkey {
    pub id: i32,
    pub shortcut: keys::ParsedShortcut,
    /// Register and release at once: only tests whether the hotkey is free.
    pub test_only: bool,
}

static CORE: OnceLock<Sender<Msg>> = OnceLock::new();
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
static MOD_BITS: AtomicU8 = AtomicU8::new(0);
static WANT_MOUSE: AtomicBool = AtomicBool::new(false);
static OVERLAY_FOCUSED: AtomicBool = AtomicBool::new(false);
static OVERLAY_KEY: Mutex<String> = Mutex::new(String::new());
static HOTKEYS: Mutex<Vec<Hotkey>> = Mutex::new(Vec::new());

fn send(msg: Msg) {
    if let Some(core) = CORE.get() {
        // The core thread ends only when the app is quitting.
        let _ = core.send(msg);
    }
}

pub fn mods() -> Mods {
    let bits = MOD_BITS.load(Ordering::Relaxed);
    Mods {
        ctrl: bits & (BIT_LCTRL | BIT_RCTRL) != 0,
        shift: bits & (BIT_LSHIFT | BIT_RSHIFT) != 0,
        alt: bits & (BIT_LALT | BIT_RALT) != 0,
    }
}

/// Whether mouse moves and button presses are forwarded to the core. They arrive at a high
/// rate, so the core asks for them only while something depends on them.
pub fn set_want_mouse(want: bool) {
    WANT_MOUSE.store(want, Ordering::Relaxed);
}

/// While the overlay has keyboard focus, the hook takes Escape, Ctrl + W and the overlay key.
pub fn set_overlay_focused(focused: bool) {
    OVERLAY_FOCUSED.store(focused, Ordering::Relaxed);
}

pub fn set_overlay_key(key: &str) {
    *OVERLAY_KEY.lock().unwrap_or_else(PoisonError::into_inner) = key.to_owned();
}

pub fn overlay_key() -> String {
    OVERLAY_KEY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Replaces the registered hotkeys; an empty list releases them all.
pub fn set_hotkeys(hotkeys: Vec<Hotkey>) {
    *HOTKEYS.lock().unwrap_or_else(PoisonError::into_inner) = hotkeys;
    let thread = THREAD_ID.load(Ordering::Relaxed);
    if thread != 0 {
        // SAFETY: posts a message with no pointers to a thread id; a stale id only fails.
        let _ = unsafe { PostThreadMessageW(thread, WM_SYNC_HOTKEYS, WPARAM(0), LPARAM(0)) };
    }
}

pub fn cursor_position() -> (i32, i32) {
    let mut point = POINT::default();
    // SAFETY: `point` is a valid out-pointer for the duration of the call.
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return (0, 0);
    }
    (point.x, point.y)
}

fn key_input(code: u16, down: bool) -> INPUT {
    // SAFETY: a pure lookup in the keyboard layout.
    let scan = unsafe { MapVirtualKeyW(u32::from(code), MAPVK_VK_TO_VSC) };
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if keys::is_extended(code) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                wScan: u16::try_from(scan).unwrap_or(0),
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send_inputs(inputs: &[INPUT]) {
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(0);
    // SAFETY: `inputs` is a valid slice of initialized `INPUT` values of the given size.
    unsafe { SendInput(inputs, size) };
}

/// Presses or releases one key.
pub fn key_toggle(code: u16, down: bool) {
    send_inputs(&[key_input(code, down)]);
}

/// Presses and releases a key while holding the given modifier keys.
pub fn key_tap(code: u16, modifiers: &[u16]) {
    let mut inputs = Vec::with_capacity(2 + 2 * modifiers.len());
    inputs.extend(modifiers.iter().map(|m| key_input(*m, true)));
    inputs.push(key_input(code, true));
    inputs.push(key_input(code, false));
    inputs.extend(modifiers.iter().rev().map(|m| key_input(*m, false)));
    send_inputs(&inputs);
}

/// Starts the input thread: installs the hooks and runs their message loop.
pub fn spawn(core: Sender<Msg>) {
    // Called once at startup; a second call keeps the first sender.
    let _ = CORE.set(core);
    std::thread::Builder::new()
        .name("input".to_owned())
        .spawn(run)
        .map(drop)
        .unwrap_or_else(|error| send(Msg::Log(format!("error [Input] {error}"))));
}

fn run() {
    // SAFETY: plain Win32 calls on this thread. The hook procedures are `extern "system"`
    // functions that live for the whole program, and `msg` is a valid out-pointer.
    unsafe {
        THREAD_ID.store(
            windows::Win32::System::Threading::GetCurrentThreadId(),
            Ordering::Relaxed,
        );
        if SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0).is_err() {
            send(Msg::Log(
                "error [Input] Failed to install the keyboard hook.".to_owned(),
            ));
        }
        if SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0).is_err() {
            send(Msg::Log(
                "error [Input] Failed to install the mouse hook.".to_owned(),
            ));
        }

        let mut registered: Vec<i32> = Vec::new();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY {
                if let Ok(id) = i32::try_from(msg.wParam.0) {
                    send(Msg::Hotkey(id));
                }
            } else if msg.message == WM_SYNC_HOTKEYS {
                sync_hotkeys(&mut registered);
            } else {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

/// Releases every hotkey of this thread and registers the wanted ones.
fn sync_hotkeys(registered: &mut Vec<i32>) {
    for id in registered.drain(..) {
        // SAFETY: releases a hotkey this thread registered.
        let _ = unsafe { UnregisterHotKey(None, id) };
    }
    let wanted = HOTKEYS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    for hotkey in wanted {
        let mut modifiers = HOT_KEY_MODIFIERS(0);
        if hotkey.shortcut.ctrl {
            modifiers |= MOD_CONTROL;
        }
        if hotkey.shortcut.shift {
            modifiers |= MOD_SHIFT;
        }
        if hotkey.shortcut.alt {
            modifiers |= MOD_ALT;
        }
        // SAFETY: registers a hotkey for this thread's message queue.
        let result =
            unsafe { RegisterHotKey(None, hotkey.id, modifiers, u32::from(hotkey.shortcut.code)) };
        match result {
            Ok(()) if hotkey.test_only => {
                // SAFETY: releases the hotkey registered just above.
                let _ = unsafe { UnregisterHotKey(None, hotkey.id) };
            }
            Ok(()) => registered.push(hotkey.id),
            Err(_) => send(Msg::HotkeyFailed(hotkey.id)),
        }
    }
}

fn mod_bit(code: u16) -> u8 {
    match code {
        160 => BIT_LSHIFT,
        161 => BIT_RSHIFT,
        162 => BIT_LCTRL,
        163 => BIT_RCTRL,
        164 => BIT_LALT,
        165 => BIT_RALT,
        _ => 0,
    }
}

/// The key combination as the overlay window names it (`handleExtraCommands` in
/// `main/src/windowing/OverlayWindow.ts`), or `None` for a lone modifier or unknown key.
fn overlay_combo(code: u16, held: Mods) -> Option<String> {
    if mod_bit(code) != 0 {
        return None;
    }
    let key = keys::name_of(code)?;
    Some(if held.shift && held.alt {
        format!("Shift + Alt + {key}")
    } else if held.ctrl && held.shift {
        format!("Ctrl + Shift + {key}")
    } else if held.ctrl && held.alt {
        format!("Ctrl + Alt + {key}")
    } else if held.alt {
        format!("Alt + {key}")
    } else if held.ctrl {
        format!("Ctrl + {key}")
    } else if held.shift {
        format!("Shift + {key}")
    } else {
        key.to_owned()
    })
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for a non-negative code of a low-level keyboard hook, `lparam` points to a
        // `KBDLLHOOKSTRUCT` that is valid for the duration of this call.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let message = u32::try_from(wparam.0).unwrap_or(0);
        let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
        let key = u16::try_from(info.vkCode).unwrap_or(0);

        let bit = mod_bit(key);
        if bit != 0 {
            if down {
                MOD_BITS.fetch_or(bit, Ordering::Relaxed);
            } else {
                MOD_BITS.fetch_and(!bit, Ordering::Relaxed);
            }
        }
        let held = mods();

        if down
            && OVERLAY_FOCUSED.load(Ordering::Relaxed)
            && let Some(combo) = overlay_combo(key, held)
        {
            if combo == "Escape" || combo == "Ctrl + W" {
                send(Msg::OverlayCommand { toggle: false });
                return LRESULT(1);
            }
            if combo == overlay_key() {
                send(Msg::OverlayCommand { toggle: true });
                return LRESULT(1);
            }
        }

        send(Msg::Key {
            code: key,
            down,
            mods: held,
        });
    }
    // SAFETY: passes the unchanged arguments on to the next hook.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for a non-negative code of a low-level mouse hook, `lparam` points to a
        // `MSLLHOOKSTRUCT` that is valid for the duration of this call.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let message = u32::try_from(wparam.0).unwrap_or(0);
        let (x, y) = (info.pt.x, info.pt.y);
        match message {
            WM_MOUSEMOVE if WANT_MOUSE.load(Ordering::Relaxed) => {
                send(Msg::MouseMove { x, y, mods: mods() });
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
                if WANT_MOUSE.load(Ordering::Relaxed) =>
            {
                send(Msg::MouseDown { x, y });
            }
            WM_MOUSEWHEEL if mods().ctrl => {
                // The wheel delta is the signed high word of `mouseData`.
                let delta = i32::from((info.mouseData >> 16) as u16 as i16);
                send(Msg::Wheel { x, y, delta });
            }
            _ => {}
        }
    }
    // SAFETY: passes the unchanged arguments on to the next hook.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_combos_like_the_overlay_window() {
        let none = Mods::default();
        assert_eq!(overlay_combo(27, none).as_deref(), Some("Escape"));
        let ctrl = Mods { ctrl: true, ..none };
        assert_eq!(overlay_combo(87, ctrl).as_deref(), Some("Ctrl + W"));
        let shift = Mods {
            shift: true,
            ..none
        };
        assert_eq!(overlay_combo(32, shift).as_deref(), Some("Shift + Space"));
        // A lone modifier key is not a combination.
        assert_eq!(overlay_combo(160, shift), None);
    }
}
