//! The app's logic, on one thread: overlay focus and visibility, shortcuts and what they do,
//! and the events exchanged with the web UI.
//!
//! Ports `main/src/main.ts`, `windowing/OverlayWindow.ts`, `windowing/OverlayVisibility.ts`,
//! `windowing/WidgetAreaTracker.ts`, `shortcuts/Shortcuts.ts` and `shortcuts/text-box.ts`,
//! together with the window handling of `electron-overlay-window`.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;

use crate::bus::{Bus, Target};
use crate::clipboard::{self, HostClipboard};
use crate::game_config::GameConfig;
use crate::game_window::{self, Bounds, GameEvent};
use crate::input::{self, Hotkey, Mods};
use crate::ipc_port;
use crate::keys;
use crate::server;

/// Everything the core thread reacts to.
#[derive(Debug)]
pub enum Msg {
    /// An event sent by a web client.
    Client {
        name: String,
        payload: Value,
    },
    Game(GameEvent),
    /// The overlay window became, or stopped being, the foreground window.
    OverlayFocus(bool),
    /// Escape, Ctrl + W or the overlay key was pressed while the overlay had focus.
    OverlayCommand {
        toggle: bool,
    },
    Key {
        code: u16,
        down: bool,
        mods: Mods,
    },
    MouseMove {
        x: i32,
        y: i32,
        mods: Mods,
    },
    MouseDown {
        x: i32,
        y: i32,
    },
    Wheel {
        x: i32,
        y: i32,
        delta: i32,
    },
    Hotkey(i32),
    HotkeyFailed(i32),
    /// Registers or releases the hotkeys if the game's state is still the given one.
    SyncHotkeys(bool),
    /// The clipboard poll ended, with the item text when one appeared.
    ClipboardPolled(Option<String>),
    /// Time to put the saved clipboard text back after a paste.
    ClipboardRestore(String),
    /// Releases the keys held down to copy an item's text.
    ReleaseKeys(Vec<u16>),
    HideOverlayTimer(u64),
    Log(String),
}

/// What the core asks the window thread to do.
#[derive(Debug, Clone)]
pub enum UiCmd {
    SetBounds(Bounds),
    ShowInactive,
    Hide,
    IgnoreMouse(bool),
    FocusOverlay,
    ErrorBox { title: String, message: String },
    Tray(String),
    Quit,
    /// An update of this build number is in place of the exe: offer a restart.
    UpdateReady(u32),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShortcutAction {
    shortcut: String,
    #[serde(default)]
    keep_mod_keys: bool,
    action: Action,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum Action {
    #[serde(rename_all = "camelCase")]
    CopyItem {
        #[serde(default)]
        focus_overlay: bool,
        target: String,
    },
    OcrText {},
    TriggerEvent {
        target: String,
    },
    StashSearch {
        text: String,
    },
    ToggleOverlay,
    PasteInChat {
        text: String,
        send: bool,
    },
    TestOnly,
}

impl Action {
    fn type_name(&self) -> &'static str {
        match self {
            Action::CopyItem { .. } => "copy-item",
            Action::OcrText { .. } => "ocr-text",
            Action::TriggerEvent { .. } => "trigger-event",
            Action::StashSearch { .. } => "stash-search",
            Action::ToggleOverlay => "toggle-overlay",
            Action::PasteInChat { .. } => "paste-in-chat",
            Action::TestOnly => "test-only",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostConfig {
    #[serde(default)]
    shortcuts: Vec<Value>,
    #[serde(default)]
    restore_clipboard: bool,
    #[serde(default)]
    game_config: Option<String>,
    #[serde(default)]
    stash_scroll: bool,
    overlay_key: String,
    #[serde(default)]
    log_keys: bool,
    window_title: String,
    #[serde(default)]
    initial_delay: Option<u32>,
    #[serde(default)]
    hide_overlay_on_blur: bool,
}

/// `OVERLAY->MAIN::track-area`. It also carries `holdKey` and `from`, for closing the
/// window when the mouse moves away from where the item was; this build does not close it
/// that way (see `on_mouse_move`).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrackArea {
    area: Rect,
    /// In CSS pixels: how far the mouse may stray before the window closes.
    close_threshold: f64,
    dpr: f64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Rect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x > self.x && x < self.x + self.width && y > self.y && y < self.y + self.height
    }

    /// The rectangle with `margin` added on every side.
    fn grown(&self, margin: f64) -> Rect {
        Rect {
            x: self.x - margin,
            y: self.y - margin,
            width: self.width + 2.0 * margin,
            height: self.height + 2.0 * margin,
        }
    }
}

/// A widget the mouse is tracked for, in physical screen pixels.
#[derive(Debug)]
struct Tracker {
    area: Rect,
    /// How far outside `area` the mouse may go, once on the widget, before it closes.
    margin: f64,
}

/// The `copy-item` target of the craft-check hotkey, answered by the native craft window.
const CRAFT_CHECK: &str = "craft-check";

/// The `copy-item` target of the web craft-check hotkey: opens the item on the craft page.
const WEB_CRAFT: &str = "web-craft";

/// The web craft page. `POEPRICECHECK_WEB_CRAFT` points it elsewhere (a local copy).
fn web_craft_page() -> String {
    std::env::var("POEPRICECHECK_WEB_CRAFT").unwrap_or_else(|_| "https://poe.dagthom.as/".to_owned())
}

/// The craft page's link for an item: its text deflated and base64url-encoded after `#i=`.
/// Browsers don't send what follows `#`, so the item never reaches the server.
fn web_craft_link(page: &str, text: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let bytes = miniz_oxide::deflate::compress_to_vec(text.replace('\r', "").as_bytes(), 9);
    let mut code = String::with_capacity(bytes.len() * 4 / 3 + 3);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            code.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    format!("{page}#i={code}")
}

/// A `copy-item` action waiting for the clipboard.
#[derive(Debug)]
struct PendingCopy {
    target: String,
    position: (f64, f64),
    focus_overlay: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusNext {
    Overlay,
    Target,
}

pub struct Core {
    bus: Arc<Bus>,
    ui: EventLoopProxy<UiCmd>,
    tx: Sender<Msg>,
    data_dir: PathBuf,
    /// Handle of the overlay window; zero when running without an overlay.
    overlay: isize,
    /// Display scale of the overlay window, to turn physical pixels into the web UI's units.
    scale: f64,

    // OverlayWindow
    is_interactable: bool,
    was_used_recently: bool,
    is_overlay_key_used: bool,
    should_show_overlay: bool,
    hide_overlay_on_blur: bool,
    // The window itself, as electron-overlay-window sees it
    window_visible: bool,
    window_focused: bool,
    target_has_focus: bool,
    focus_next: Option<FocusNext>,
    // GameWindow
    game_active: bool,
    // Shortcuts
    actions: Vec<ShortcutAction>,
    stash_scroll: bool,
    log_keys: bool,
    clipboard: HostClipboard,
    pending_copies: Vec<PendingCopy>,
    is_config_tmp: bool,
    game_config: GameConfig,
    // OverlayVisibility
    overlay_shown: bool,
    hide_timer: Option<u64>,
    next_timer: u64,
    // WidgetAreaTracker
    tracker: Option<Tracker>,
    /// Logs window and hotkey events; set with the POEPRICECHECK_TRACE environment variable.
    trace: bool,
}

impl Core {
    pub fn new(
        bus: Arc<Bus>,
        ui: EventLoopProxy<UiCmd>,
        tx: Sender<Msg>,
        data_dir: PathBuf,
        overlay: isize,
        scale: f64,
    ) -> Self {
        Self {
            clipboard: HostClipboard::new(tx.clone()),
            bus,
            ui,
            tx,
            data_dir,
            overlay,
            scale,
            is_interactable: false,
            was_used_recently: true,
            is_overlay_key_used: false,
            should_show_overlay: true,
            hide_overlay_on_blur: false,
            window_visible: false,
            window_focused: false,
            target_has_focus: false,
            focus_next: None,
            game_active: false,
            actions: Vec::new(),
            stash_scroll: false,
            log_keys: false,
            pending_copies: Vec::new(),
            is_config_tmp: false,
            game_config: GameConfig::default(),
            overlay_shown: true,
            hide_timer: None,
            next_timer: 0,
            tracker: None,
            trace: std::env::var_os("POEPRICECHECK_TRACE").is_some(),
        }
    }

    pub fn run(mut self, rx: Receiver<Msg>) {
        for msg in rx {
            self.handle(msg);
            input::set_want_mouse(
                self.tracker.is_some() || !self.overlay_shown || self.hide_timer.is_some(),
            );
        }
    }

    fn ui(&self, cmd: UiCmd) {
        // The window thread ends only when the app is quitting.
        let _ = self.ui.send_event(cmd);
    }

    fn later(&self, delay: Duration, msg: Msg) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            let _ = tx.send(msg);
        });
    }

    fn broadcast(&self, name: &str, payload: &Value) {
        self.bus.send(Target::Broadcast, name, payload);
    }

    fn handle(&mut self, msg: Msg) {
        if self.trace
            && matches!(
                msg,
                Msg::Game(_)
                    | Msg::OverlayFocus(_)
                    | Msg::OverlayCommand { .. }
                    | Msg::Hotkey(_)
                    | Msg::SyncHotkeys(_)
            )
        {
            self.bus.log(&format!(
                "debug [Trace] {msg:?} (visible={} focused={} interactable={} next={:?})",
                self.window_visible, self.window_focused, self.is_interactable, self.focus_next
            ));
        }
        if self.trace
            && let Msg::Client { name, .. } = &msg
            && name != "CLIENT->MAIN::save-config"
        {
            self.bus.log(&format!(
                "debug [Trace] client {name} (visible={} focused={} interactable={})",
                self.window_visible, self.window_focused, self.is_interactable
            ));
        }
        match msg {
            Msg::Client { name, payload } => self.on_client_event(&name, payload),
            Msg::Game(event) => self.on_game_event(event),
            Msg::OverlayFocus(focused) => self.on_overlay_focus(focused),
            Msg::OverlayCommand { toggle } => {
                if toggle {
                    self.toggle_active_state();
                } else {
                    self.assert_game_active();
                }
            }
            Msg::Key { code, down, mods } => self.on_key(code, down, mods),
            Msg::MouseMove { x, y, mods } => self.on_mouse_move(x, y, mods),
            Msg::MouseDown { x, y } => self.on_mouse_down(x, y),
            Msg::Wheel { x, y, delta } => self.on_wheel(x, y, delta),
            Msg::Hotkey(id) => self.on_hotkey(id),
            Msg::HotkeyFailed(id) => {
                if let Some(entry) = usize::try_from(id).ok().and_then(|i| self.actions.get(i)) {
                    self.bus.log(&format!(
                        "error [Shortcuts] Failed to register a shortcut \"{}\". It is already registered by another application.",
                        entry.shortcut
                    ));
                }
            }
            Msg::SyncHotkeys(is_active) => {
                if is_active == self.game_active {
                    if is_active {
                        self.register_hotkeys();
                    } else {
                        input::set_hotkeys(Vec::new());
                    }
                }
            }
            Msg::ClipboardPolled(result) => self.on_clipboard_polled(result),
            Msg::ClipboardRestore(saved) => {
                if self.clipboard.should_restore {
                    clipboard::write_text(&saved);
                }
                self.clipboard.is_restored = true;
            }
            Msg::ReleaseKeys(codes) => {
                for code in codes {
                    input::key_toggle(code, false);
                }
            }
            Msg::HideOverlayTimer(id) => {
                if self.hide_timer == Some(id) {
                    self.hide_timer = None;
                    self.overlay_shown = false;
                    self.broadcast("MAIN->OVERLAY::visibility", &json!({ "isVisible": false }));
                }
            }
            Msg::Log(message) => self.bus.log(&message),
        }
    }

    // ---- events from web clients -------------------------------------------------------

    fn on_client_event(&mut self, name: &str, payload: Value) {
        match name {
            "CLIENT->MAIN::update-host-config" => {
                match serde_json::from_value::<HostConfig>(payload) {
                    Ok(config) => self.update_host_config(config),
                    Err(error) => self
                        .bus
                        .log(&format!("error [Config] Unreadable host config: {error}")),
                }
            }
            "CLIENT->MAIN::save-config" => self.save_config(&payload),
            "CLIENT->MAIN::used-recently" => {
                self.was_used_recently = payload
                    .get("isOverlay")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            }
            "OVERLAY->MAIN::focus-game" => self.assert_game_active(),
            "OVERLAY->MAIN::render-state" => {
                if self.overlay != 0 {
                    self.should_show_overlay = payload
                        .get("shouldShow")
                        .and_then(Value::as_bool)
                        .unwrap_or(true);
                    self.sync_window_visibility();
                }
            }
            "OVERLAY->MAIN::track-area" => {
                if let Ok(opts) = serde_json::from_value::<TrackArea>(payload) {
                    self.track_area(&opts);
                }
            }
            "CLIENT->MAIN::user-action" => {
                match payload.get("action").and_then(Value::as_str) {
                    Some("quit") => self.ui(UiCmd::Quit),
                    Some("stash-search") => {
                        let text = payload
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        self.stash_search(&text);
                    }
                    // Updating is not part of this build.
                    _ => {}
                }
            }
            // Writing session files and reading the game's log are not part of this build.
            _ => {}
        }
    }

    fn update_host_config(&mut self, config: HostConfig) {
        // overlay.updateOpts
        input::set_overlay_key(&config.overlay_key);
        self.ui(UiCmd::Tray(config.overlay_key.clone()));
        game_window::start(config.window_title, self.overlay, self.tx.clone());
        self.hide_overlay_on_blur = config.hide_overlay_on_blur;

        // shortcuts.updateActions; an entry this build cannot read is skipped, not fatal.
        let actions = config
            .shortcuts
            .into_iter()
            .filter_map(|value| serde_json::from_value::<ShortcutAction>(value).ok())
            .collect();
        self.update_actions(actions, config.stash_scroll, config.log_keys);
        self.clipboard.should_restore = config.restore_clipboard;
        if let Some(delay) = config.initial_delay {
            self.clipboard.initial_delay = delay;
        }

        self.game_config
            .read_config(config.game_config.as_deref().unwrap_or(""), &self.bus);
    }

    fn save_config(&mut self, payload: &Value) {
        let Some(contents) = payload.get("contents").and_then(Value::as_str) else {
            return;
        };
        let is_temporary = payload
            .get("isTemporary")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if is_temporary {
            self.is_config_tmp = true;
        }
        let mut path = server::config_path(&self.data_dir);
        if self.is_config_tmp {
            path.set_extension("json.tmp");
        }
        let written =
            std::fs::create_dir_all(&self.data_dir).and_then(|()| std::fs::write(&path, contents));
        if written.is_err() {
            // The original exits when it cannot save; settings would be lost silently.
            self.ui(UiCmd::ErrorBox {
                title: "Exiluator".to_owned(),
                message: format!("Failed to save the configuration to {}.", path.display()),
            });
            self.ui(UiCmd::Quit);
            return;
        }
        self.broadcast(
            "MAIN->CLIENT::config-changed",
            &json!({ "contents": contents }),
        );
    }

    // ---- the game window and the overlay window ----------------------------------------

    fn show_window(&mut self) {
        self.ui(UiCmd::ShowInactive);
        self.window_visible = true;
    }

    fn hide_window(&mut self) {
        self.ui(UiCmd::Hide);
        self.window_visible = false;
    }

    fn on_game_event(&mut self, event: GameEvent) {
        match event {
            GameEvent::Attach { has_access, bounds } => {
                self.target_has_focus = true;
                if self.overlay != 0 {
                    self.ui(UiCmd::IgnoreMouse(true));
                    self.ui(UiCmd::SetBounds(bounds));
                    self.show_window();
                }
                self.handle_overlay_attached(has_access);
            }
            GameEvent::MoveResize(bounds) => {
                if self.overlay != 0 {
                    self.ui(UiCmd::SetBounds(bounds));
                }
            }
            GameEvent::Detach => {
                self.target_has_focus = false;
                if self.overlay != 0 {
                    self.hide_window();
                }
            }
            GameEvent::Blur => {
                self.target_has_focus = false;
                // The native window never takes focus, so the game losing it means the
                // player went elsewhere.
                self.bus.send_native("MAIN->NATIVE::hide", &json!(null));
                if self.overlay != 0
                    && self.focus_next != Some(FocusNext::Overlay)
                    && !self.window_focused
                {
                    self.hide_window();
                }
                self.set_game_active(false);
            }
            GameEvent::Focus => {
                self.focus_next = None;
                self.target_has_focus = true;
                if self.overlay != 0 {
                    self.ui(UiCmd::IgnoreMouse(true));
                    if !self.window_visible {
                        self.show_window();
                    }
                }
                self.set_game_active(true);
            }
        }
    }

    fn on_overlay_focus(&mut self, focused: bool) {
        self.window_focused = focused;
        if focused {
            self.focus_next = None;
        } else if !self.target_has_focus && self.focus_next != Some(FocusNext::Target) {
            self.hide_window();
        }
    }

    fn set_game_active(&mut self, active: bool) {
        if self.game_active == active {
            return;
        }
        self.game_active = active;
        self.handle_poe_window_active_change(active);
        // The original registers hotkeys one tick later, and only if the state held.
        let _ = self.tx.send(Msg::SyncHotkeys(active));
    }

    fn handle_overlay_attached(&mut self, has_access: bool) {
        if has_access {
            self.broadcast("MAIN->OVERLAY::overlay-attached", &Value::Null);
        } else {
            self.bus
                .log("error [Overlay] PoE2 is running with administrator rights");
            self.ui(UiCmd::ErrorBox {
                title: "PoE2 window - No access".to_owned(),
                message: "Path of Exile 2 is running with administrator rights.\n\n\
                          You need to restart Exiluator with administrator rights."
                    .to_owned(),
            });
        }
        self.sync_window_visibility();
    }

    fn handle_poe_window_active_change(&mut self, is_active: bool) {
        if is_active && self.is_interactable {
            self.is_interactable = false;
        }
        self.broadcast(
            "MAIN->OVERLAY::focus-change",
            &json!({
                "game": is_active,
                "overlay": self.is_interactable,
                "usingHotkey": self.is_overlay_key_used,
            }),
        );
        self.is_overlay_key_used = false;
        self.sync_window_visibility();
    }

    fn assert_overlay_active(&mut self) {
        if self.is_interactable || self.overlay == 0 {
            return;
        }
        self.is_interactable = true;
        self.show_overlay();

        self.focus_next = Some(FocusNext::Overlay);
        self.ui(UiCmd::IgnoreMouse(false));
        self.ui(UiCmd::FocusOverlay);
        self.set_game_active(false);
    }

    fn assert_game_active(&mut self) {
        if !self.is_interactable {
            return;
        }
        self.is_interactable = false;

        self.focus_next = Some(FocusNext::Target);
        self.ui(UiCmd::IgnoreMouse(true));
        game_window::focus_target();
        self.set_game_active(true);

        self.sync_window_visibility();
    }

    fn toggle_active_state(&mut self) {
        self.is_overlay_key_used = true;
        if self.is_interactable {
            self.assert_game_active();
        } else {
            self.assert_overlay_active();
        }
    }

    fn sync_window_visibility(&mut self) {
        if self.overlay == 0 || !self.hide_overlay_on_blur {
            return;
        }
        if self.is_interactable || (self.should_show_overlay && self.game_active) {
            self.show_overlay();
        } else if self.window_visible {
            self.hide_window();
        }
    }

    fn show_overlay(&mut self) {
        if self.overlay == 0 || self.window_visible || !self.hide_overlay_on_blur {
            return;
        }
        self.show_window();
    }

    // ---- hiding the overlay while Alt is held ------------------------------------------

    fn make_visible(&mut self) {
        if self.hide_timer.take().is_some() || self.overlay_shown {
            return;
        }
        self.overlay_shown = true;
        self.broadcast("MAIN->OVERLAY::visibility", &json!({ "isVisible": true }));
    }

    fn make_invisible(&mut self) {
        if !self.overlay_shown || self.hide_timer.is_some() {
            return;
        }
        let id = self.next_timer;
        self.next_timer += 1;
        self.hide_timer = Some(id);
        let delay = if self.is_interactable { 85 } else { 275 };
        self.later(Duration::from_millis(delay), Msg::HideOverlayTimer(id));
    }

    fn on_key(&mut self, code: u16, down: bool, mods: Mods) {
        if down {
            // Left Alt alone, as in the original (`UiohookKey.Alt`).
            if mods.alt && !mods.shift && !mods.ctrl && code == 164 {
                self.make_invisible();
            } else {
                self.make_visible();
            }
        } else if !mods.alt {
            self.make_visible();
        }

        if self.log_keys {
            if down {
                self.bus.log(&format!(
                    "debug [Shortcuts] Keydown {}",
                    event_to_string(code, mods)
                ));
            } else {
                self.bus.log(&format!(
                    "debug [Shortcuts] Keyup {}",
                    keys::hook_name_of(code).unwrap_or("not_supported_key")
                ));
            }
        }
    }

    // ---- following the mouse around an opened widget -----------------------------------

    fn track_area(&mut self, opts: &TrackArea) {
        if self.trace {
            self.bus.log(&format!(
                "debug [Trace] track-area {opts:?} (window scale {})",
                self.scale
            ));
        }
        self.tracker = Some(Tracker {
            area: Rect {
                x: opts.area.x.round() * opts.dpr,
                y: opts.area.y.round() * opts.dpr,
                width: opts.area.width.round() * opts.dpr,
                height: opts.area.height.round() * opts.dpr,
            },
            margin: opts.close_threshold * opts.dpr,
        });
    }

    fn on_mouse_move(&mut self, x: i32, y: i32, mods: Mods) {
        if !mods.alt {
            self.make_visible();
        }

        let Some(tracker) = &self.tracker else {
            return;
        };
        let (x, y) = (f64::from(x), f64::from(y));
        // Unlike the original, moving the mouse does not close the window, with or without
        // the hold key: moving onto it makes it usable, and moving off it again closes it.
        // A click in the game while the mouse has not been on it closes it too. Leaving
        // counts only past a margin, so running along an edge does not close it.
        if self.is_interactable {
            if !tracker.area.grown(tracker.margin).contains(x, y) {
                if self.trace {
                    self.bus.log(&format!(
                        "debug [Trace] mouse {x},{y} left {:?} by more than {:.0}",
                        tracker.area, tracker.margin
                    ));
                }
                self.tracker = None;
                self.assert_game_active();
            }
        } else if tracker.area.contains(x, y) {
            if self.trace {
                self.bus.log(&format!(
                    "debug [Trace] mouse {x},{y} entered {:?}",
                    tracker.area
                ));
            }
            self.assert_overlay_active();
        }
    }

    fn on_mouse_down(&mut self, x: i32, y: i32) {
        let inside = self
            .tracker
            .as_ref()
            .is_some_and(|tracker| tracker.area.contains(f64::from(x), f64::from(y)));
        if inside {
            self.tracker = None;
            self.assert_overlay_active();
        } else if self.tracker.is_some() && !self.is_interactable {
            if self.trace {
                self.bus.log(&format!(
                    "debug [Trace] click at {x},{y} outside the window"
                ));
            }
            self.broadcast("MAIN->OVERLAY::hide-exclusive-widget", &Value::Null);
            self.tracker = None;
        }
    }

    fn on_wheel(&mut self, x: i32, y: i32, delta: i32) {
        if !self.game_active || !self.stash_scroll {
            return;
        }
        if !is_stash_area(x, y, game_window::bounds()) {
            // Scrolling down moves to the next stash tab.
            if delta < 0 {
                input::key_tap(keys::VK_ARROW_RIGHT, &[]);
            } else if delta > 0 {
                input::key_tap(keys::VK_ARROW_LEFT, &[]);
            }
        }
    }

    // ---- shortcuts ---------------------------------------------------------------------

    fn update_actions(&mut self, actions: Vec<ShortcutAction>, stash_scroll: bool, log_keys: bool) {
        self.stash_scroll = stash_scroll;
        self.log_keys = log_keys;

        let mut all_shortcuts: HashSet<String> = [
            "Ctrl + C",
            "Ctrl + V",
            "Ctrl + A",
            "Ctrl + F",
            "Ctrl + Enter",
            "Home",
            "Delete",
            "Enter",
            "ArrowUp",
            "ArrowRight",
            "ArrowLeft",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();

        for action in &actions {
            if all_shortcuts.contains(&action.shortcut)
                && !matches!(action.action, Action::TestOnly)
            {
                self.bus.log(&format!(
                    "error [Shortcuts] Hotkey \"{}\" reserved by the game will not be registered.",
                    action.shortcut
                ));
            }
        }
        let actions: Vec<ShortcutAction> = actions
            .into_iter()
            .filter(|action| !all_shortcuts.contains(&action.shortcut))
            .collect();

        let mut duplicates = HashSet::new();
        for action in &actions {
            if all_shortcuts.contains(&action.shortcut) {
                self.bus.log(&format!(
                    "error [Shortcuts] It is not possible to use the same hotkey \"{}\" for multiple actions.",
                    action.shortcut
                ));
                duplicates.insert(action.shortcut.clone());
            } else {
                all_shortcuts.insert(action.shortcut.clone());
            }
        }
        self.actions = actions
            .into_iter()
            .filter(|action| {
                !duplicates.contains(&action.shortcut)
                    || matches!(action.action, Action::ToggleOverlay)
            })
            .collect();
    }

    fn register_hotkeys(&mut self) {
        let mut hotkeys = Vec::new();
        for (index, entry) in self.actions.iter().enumerate() {
            let Ok(id) = i32::try_from(index) else {
                continue;
            };
            match keys::parse_shortcut(&entry.shortcut) {
                Some(shortcut) => hotkeys.push(Hotkey {
                    id,
                    shortcut,
                    test_only: matches!(entry.action, Action::TestOnly),
                }),
                None => self.bus.log(&format!(
                    "error [Shortcuts] Failed to register a shortcut \"{}\". It is not a key this build knows.",
                    entry.shortcut
                )),
            }
        }
        input::set_hotkeys(hotkeys);
    }

    fn on_hotkey(&mut self, id: i32) {
        let Some(entry) = usize::try_from(id)
            .ok()
            .and_then(|index| self.actions.get(index))
            .cloned()
        else {
            return;
        };
        if self.log_keys {
            self.bus.log(&format!(
                "debug [Shortcuts] Action type: {}",
                entry.action.type_name()
            ));
        }

        // Release the keys of the shortcut, so they do not combine with the keys sent next.
        let shortcut_keys: Vec<&str> = entry.shortcut.split(" + ").collect();
        if entry.keep_mod_keys {
            if let Some(code) = shortcut_keys
                .iter()
                .find(|key| !is_mod_key(key))
                .and_then(|key| keys::code_of(key))
            {
                input::key_toggle(code, false);
            }
        } else {
            for code in shortcut_keys
                .iter()
                .rev()
                .filter_map(|key| keys::code_of(key))
            {
                input::key_toggle(code, false);
            }
        }

        match entry.action {
            Action::ToggleOverlay => {
                self.tracker = None;
                self.toggle_active_state();
            }
            Action::PasteInChat { text, send } => self.type_in_chat(&text, send),
            Action::TriggerEvent { target } => {
                self.broadcast("MAIN->CLIENT::widget-action", &json!({ "target": target }));
            }
            Action::StashSearch { text } => self.stash_search(&text),
            Action::CopyItem {
                focus_overlay,
                target,
            } => {
                // The craft check needs each modifier's kind and tier: the advanced copy. The
                // price check too: it starts on every prefix and one suffix, which only the
                // advanced copy tells apart.
                let advanced = target == CRAFT_CHECK || target == WEB_CRAFT || target == "price-check";
                let (x, y) = input::cursor_position();
                self.pending_copies.push(PendingCopy {
                    target,
                    position: (f64::from(x) / self.scale, f64::from(y) / self.scale),
                    focus_overlay,
                });
                self.clipboard.read_item_text();

                let pressed_mod_keys: Vec<&str> = if entry.keep_mod_keys {
                    shortcut_keys
                        .iter()
                        .copied()
                        .filter(|key| is_mod_key(key))
                        .collect()
                } else {
                    Vec::new()
                };
                self.press_keys_to_copy_item_text(&pressed_mod_keys, advanced);
            }
            Action::OcrText {} => {
                self.bus.log(
                    "warn [Shortcuts] Reading text from the screen is not available in this build.",
                );
            }
            Action::TestOnly => {}
        }
    }

    fn on_clipboard_polled(&mut self, result: Option<String>) {
        self.clipboard.poll_finished();
        let pending = std::mem::take(&mut self.pending_copies);
        let Some(text) = result else {
            self.bus.log("warn [ClipboardPoller] No item text found.");
            return;
        };
        if self.trace {
            self.bus.log(&format!(
                "debug [Trace] item text, {} lines, for {:?}",
                text.lines().count(),
                pending
                    .iter()
                    .map(|copy| (&copy.target, copy.focus_overlay, copy.position))
                    .collect::<Vec<_>>()
            ));
        }
        for copy in pending {
            self.tracker = None;
            if copy.target == WEB_CRAFT {
                crate::open_in_shell(&web_craft_link(&web_craft_page(), &text));
                continue;
            }
            // The craft check lives in the native window only.
            if copy.target == CRAFT_CHECK {
                if self.bus.has_native() {
                    self.bus.send_native("MAIN->NATIVE::craft-check", &json!({ "clipboard": text }));
                } else {
                    self.bus.log("warn [Shortcuts] The craft check needs the native window, which is not running.");
                }
                continue;
            }
            // The native price window, when it runs, prices items in place of the web one.
            if copy.target == "price-check" && self.bus.has_native() {
                self.bus.send_native(
                    "MAIN->NATIVE::price-check",
                    &json!({ "clipboard": text, "focusOverlay": copy.focus_overlay }),
                );
                continue;
            }
            self.bus.send(
                Target::LastActive,
                "MAIN->CLIENT::item-text",
                &json!({
                    "target": copy.target,
                    "clipboard": text,
                    "position": { "x": copy.position.0, "y": copy.position.1 },
                    "focusOverlay": copy.focus_overlay,
                }),
            );
            if copy.focus_overlay && self.was_used_recently {
                self.assert_overlay_active();
            }
        }
    }

    /// Copies the hovered item. `advanced` holds Alt too, the game's default key for its
    /// advanced descriptions (each modifier's kind, affix name and tier).
    fn press_keys_to_copy_item_text(&mut self, pressed_mod_keys: &[&str], advanced: bool) {
        // The original fixes the "show advanced descriptions" key to Ctrl here.
        let held = if advanced { "Ctrl + Alt" } else { "Ctrl" };
        let merged = ipc_port::merge_two_hotkeys("Ctrl + C".to_owned(), held.to_owned())
            .unwrap_or_else(|_| "Ctrl + C".to_owned());
        let codes: Vec<u16> = merged
            .split(" + ")
            .filter(|key| *key != "C" && !pressed_mod_keys.contains(key))
            .filter_map(keys::code_of)
            .collect();

        for code in &codes {
            input::key_toggle(*code, true);
        }
        input::key_tap(keys::VK_C, &[]);

        // The game was dropping the releases when they came at once.
        let release: Vec<u16> = codes.into_iter().rev().collect();
        self.later(Duration::from_millis(10), Msg::ReleaseKeys(release));
    }

    /// Runs `paste` with the clipboard free to overwrite, then puts the old text back
    /// shortly after. While that is pending, further calls do nothing, which also keeps the
    /// game from disconnecting the player for "too many actions".
    fn restore_shortly(&mut self, paste: impl FnOnce(&mut Self)) {
        if !self.clipboard.is_restored {
            return;
        }
        self.clipboard.is_restored = false;
        let saved = clipboard::read_text();
        paste(self);
        self.later(clipboard::RESTORE_AFTER, Msg::ClipboardRestore(saved));
    }

    fn type_in_chat(&mut self, text: &str, send: bool) {
        const PLACEHOLDER_LAST: &str = "@last";
        const AUTO_CLEAR: [char; 6] = ['#', '%', '@', '$', '&', '/'];
        let ctrl = [keys::VK_CONTROL];

        self.restore_shortly(|_| {
            if let Some(rest) = text.strip_prefix(PLACEHOLDER_LAST) {
                // Skips the space after the placeholder, as the original does.
                let rest: String = rest.chars().skip(1).collect();
                clipboard::write_text(&rest);
                input::key_tap(keys::VK_ENTER, &ctrl);
            } else if let Some(rest) = text.strip_suffix(PLACEHOLDER_LAST) {
                clipboard::write_text(rest);
                input::key_tap(keys::VK_ENTER, &ctrl);
                input::key_tap(keys::VK_HOME, &[]);
                // Twice, to focus the input when a controller is in use.
                input::key_tap(keys::VK_HOME, &[]);
                input::key_tap(keys::VK_DELETE, &[]);
            } else {
                clipboard::write_text(text);
                input::key_tap(keys::VK_ENTER, &[]);
                if !text.starts_with(AUTO_CLEAR) {
                    input::key_tap(keys::VK_A, &ctrl);
                }
            }

            input::key_tap(keys::VK_V, &ctrl);

            if send {
                input::key_tap(keys::VK_ENTER, &[]);
                // Restore the last chat.
                input::key_tap(keys::VK_ENTER, &[]);
                input::key_tap(keys::VK_ARROW_UP, &[]);
                input::key_tap(keys::VK_ARROW_UP, &[]);
                input::key_tap(keys::VK_ESCAPE, &[]);
            }
        });
    }

    fn stash_search(&mut self, text: &str) {
        let ctrl = [keys::VK_CONTROL];
        self.restore_shortly(|core| {
            core.assert_game_active();
            clipboard::write_text(text);
            input::key_tap(keys::VK_F, &ctrl);
            input::key_tap(keys::VK_V, &ctrl);
            input::key_tap(keys::VK_ENTER, &[]);
        });
    }
}

fn is_mod_key(key: &str) -> bool {
    ipc_port::is_mod_key(key.to_owned()).ok() == Some(Value::Bool(true))
}

/// Whether the mouse is over the stash, where the wheel must keep scrolling the stash.
fn is_stash_area(x: i32, y: i32, bounds: Bounds) -> bool {
    if bounds.width == 0 || bounds.height == 0 {
        return false;
    }
    let height = f64::from(bounds.height);
    // The game's side panel is 370 pixels wide at 800x600.
    let sidebar_width = (height * 370.0 / 600.0).round();
    let (x, y) = (f64::from(x), f64::from(y));
    if x > f64::from(bounds.x) + sidebar_width {
        return false;
    }
    let top = f64::from(bounds.y);
    y > top + height * 154.0 / 1600.0 && y < top + height * 1192.0 / 1600.0
}

fn event_to_string(code: u16, mods: Mods) -> String {
    let Some(name) = keys::hook_name_of(code) else {
        return "not_supported_key".to_owned();
    };
    if matches!(name, "Shift" | "Alt" | "Ctrl") {
        return name.to_owned();
    }
    let prefix = match (mods.ctrl, mods.shift, mods.alt) {
        (true, true, true) => "Ctrl + Shift + Alt + ",
        (false, true, true) => "Shift + Alt + ",
        (true, true, false) => "Ctrl + Shift + ",
        (true, false, true) => "Ctrl + Alt + ",
        (false, false, true) => "Alt + ",
        (true, false, false) => "Ctrl + ",
        (false, true, false) => "Shift + ",
        (false, false, false) => "",
    };
    format!("{prefix}{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_craft_link_holds_the_deflated_item() {
        let link = web_craft_link("https://poe.dagthom.as/", "Item Class: Rings\r\nRarity: Normal\r\nGold Ring");
        let code = link.strip_prefix("https://poe.dagthom.as/#i=").unwrap();
        assert!(code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        let mut bits = 0u32;
        let mut have = 0;
        let mut bytes = Vec::new();
        for ch in code.bytes() {
            let v = match ch {
                b'A'..=b'Z' => ch - b'A',
                b'a'..=b'z' => ch - b'a' + 26,
                b'0'..=b'9' => ch - b'0' + 52,
                b'-' => 62,
                _ => 63,
            };
            bits = bits << 6 | u32::from(v);
            have += 6;
            if have >= 8 {
                have -= 8;
                bytes.push((bits >> have) as u8);
            }
        }
        let text = miniz_oxide::inflate::decompress_to_vec(&bytes).unwrap();
        assert_eq!(text, b"Item Class: Rings\nRarity: Normal\nGold Ring");
    }

    #[test]
    fn reads_shortcut_actions() {
        let actions: Vec<ShortcutAction> = serde_json::from_value(json!([
            { "shortcut": "Ctrl + D", "action": { "type": "copy-item", "target": "price-check", "focusOverlay": true } },
            { "shortcut": "Alt + D", "keepModKeys": true, "action": { "type": "copy-item", "target": "price-check" } },
            { "shortcut": "Shift + Space", "action": { "type": "toggle-overlay" } },
            { "shortcut": "F5", "action": { "type": "paste-in-chat", "text": "/hideout", "send": true } },
            { "shortcut": "F6", "action": { "type": "ocr-text", "target": "heist-gems" } },
            { "shortcut": "F7", "action": { "type": "test-only" } },
        ]))
        .unwrap();
        assert!(matches!(
            &actions[0].action,
            Action::CopyItem { focus_overlay: true, target } if target == "price-check"
        ));
        assert!(actions[1].keep_mod_keys);
        assert!(matches!(actions[2].action, Action::ToggleOverlay));
        assert!(matches!(
            &actions[3].action,
            Action::PasteInChat { send: true, .. }
        ));
        assert_eq!(actions[4].action.type_name(), "ocr-text");
        assert!(matches!(actions[5].action, Action::TestOnly));
    }

    #[test]
    fn stash_area_is_the_left_panel_between_its_top_and_bottom() {
        let bounds = Bounds {
            x: 0,
            y: 0,
            width: 2560,
            height: 1600,
        };
        assert!(is_stash_area(300, 600, bounds));
        // Right of the side panel.
        assert!(!is_stash_area(1200, 600, bounds));
        // Above the stash grid.
        assert!(!is_stash_area(300, 100, bounds));
    }

    #[test]
    fn names_key_events_like_the_original() {
        let ctrl = Mods {
            ctrl: true,
            shift: false,
            alt: false,
        };
        assert_eq!(event_to_string(68, ctrl), "Ctrl + D");
        assert_eq!(event_to_string(162, ctrl), "Ctrl");
        assert_eq!(event_to_string(1, Mods::default()), "not_supported_key");
    }
}
