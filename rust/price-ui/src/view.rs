//! What the price window shows, and how it reacts. The look: cool near-black, lime for
//! prices, violet for what can be clicked, heavy uppercase grotesk for what matters, a thin
//! serif for names, and small mono labels for everything else.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use gpui::{Context, Rgba, Window, rgb};

use crate::bus::Incoming;
use crate::logic::{Api, Bound, Checked, Logic};
use crate::trade::{self, Rates, Results};
use crate::win::{self, Hwnd};

/// Width of the window, in logical pixels.
pub const WIDTH: f32 = 480.;
/// Height of the window, in logical pixels.
pub const HEIGHT: f32 = 860.;

// A cool near-black, lime for prices, its complement violet for everything clickable,
// off-white for reading, and a few warm signal colours.
pub(crate) const BG: u32 = 0x0c0d12;
pub(crate) const PANEL: u32 = 0x15171f;
pub(crate) const HOVER: u32 = 0x1e1b30;
pub(crate) const LINE: u32 = 0x272a36;
pub(crate) const LIME: u32 = 0xd8f08f;
pub(crate) const VIOLET: u32 = 0xb7a2ff;
pub(crate) const TEXT: u32 = 0xe7e8ee;
pub(crate) const DIM: u32 = 0x8d92a3;
pub(crate) const MUTED: u32 = 0x4d5262;
pub(crate) const INK: u32 = 0x0c0d12;
pub(crate) const AMBER: u32 = 0xf4c262;
pub(crate) const WARN: u32 = 0xff8a6a;

pub(crate) const GROTESK: &str = "Archivo";
pub(crate) const SERIF: &str = "Instrument Serif";
pub(crate) const MONO: &str = "Space Mono";

pub(crate) fn c(hex: u32) -> Rgba {
    rgb(hex)
}

/// How opaque the window's backgrounds are, in percent; text stays solid.
pub(crate) static OPACITY: AtomicU8 = AtomicU8::new(100);
/// The opacities the header offers; never fully see-through.
pub(crate) const OPACITIES: [u8; 3] = [25, 50, 100];

/// A background colour at the window's opacity.
pub(crate) fn fill(hex: u32) -> Rgba {
    let mut color = rgb(hex);
    color.a = f32::from(OPACITY.load(Ordering::Relaxed)) / 100.;
    color
}

/// Where the window stays when pinned, and how opaque it is, kept between runs in
/// `%APPDATA%\poepricecheck\price-ui.txt` as `opacity [left top]`.
fn prefs_path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("poepricecheck").join("price-ui.txt"))
}

fn load_prefs() -> (u8, Option<(i32, i32)>) {
    let text = prefs_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let mut parts = text.split_whitespace();
    let opacity = parts.next().and_then(|s| s.parse().ok()).filter(|o| OPACITIES.contains(o)).unwrap_or(100);
    let pinned = match (parts.next().and_then(|s| s.parse().ok()), parts.next().and_then(|s| s.parse().ok())) {
        (Some(left), Some(top)) => Some((left, top)),
        _ => None,
    };
    (opacity, pinned)
}

fn save_prefs(opacity: u8, pinned: Option<(i32, i32)>) {
    let Some(path) = prefs_path() else { return };
    let text = match pinned {
        Some((left, top)) => format!("{opacity} {left} {top}\n"),
        None => format!("{opacity}\n"),
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(error) = std::fs::write(&path, text) {
        crate::log(&format!("saving {}: {error}", path.display()));
    }
}

pub(crate) enum Search {
    Idle,
    /// A search is out; the answer before it stays on show, dimmed, meanwhile.
    Running(Option<Results>),
    Done(Results),
    Failed(String),
}

pub(crate) enum BoundEdit {
    Nudge(f64),
    Set(Option<f64>),
}

/// A bound being typed into.
pub(crate) struct Typing {
    pub(crate) index: usize,
    pub(crate) bound: Bound,
    pub(crate) text: String,
    /// Until the first key, typing replaces the number instead of adding to it.
    pub(crate) fresh: bool,
}

pub struct PriceWindow {
    pub(crate) hwnd: Option<Hwnd>,
    pub(crate) client: trade::Client,
    pub(crate) logic: Option<Arc<Logic>>,
    pub(crate) load_error: Option<String>,
    /// Item text that came before the data was loaded.
    pub(crate) waiting: Option<String>,
    pub(crate) league: String,
    pub(crate) checked: Option<Checked>,
    /// The check as it first came, for RESET.
    pub(crate) initial: Option<Checked>,
    /// The filters changed since the last search: SEARCH asks again. Changes don't search
    /// by themselves, so several can be made without a search after each.
    pub(crate) dirty: bool,
    pub(crate) error: Option<String>,
    pub(crate) search: Search,
    /// Counts searches: a late answer to an older one is dropped.
    pub(crate) search_seq: u64,
    /// Counts checks and answers: each restarts the entrance animations.
    pub(crate) shown: usize,
    pub(crate) answers: usize,
    pub(crate) flips: Vec<usize>,
    pub(crate) visible: bool,
    pub(crate) entered: bool,
    pub(crate) opened: Instant,
    pub(crate) clock: String,
    pub(crate) scroll: gpui::ScrollHandle,
    pub(crate) typing: Option<Typing>,
    pub(crate) focus: gpui::FocusHandle,
    /// The window that had the keyboard before typing took it.
    given_back: Option<win::Foreground>,
    /// Where the window stays, when pinned: it then opens there and stays open until
    /// closed, instead of following the cursor and closing when the mouse leaves.
    pub(crate) pinned: Option<(i32, i32)>,
    /// Where the window was last put, to notice it being dragged elsewhere.
    placed: Option<(i32, i32)>,
    /// What each currency is worth in divines, for the league, and when it was fetched:
    /// the figures change hourly, so they are fetched again when older than `RATES_FOR`.
    pub(crate) rates: Option<Arc<Rates>>,
    rates_at: Option<(Instant, String)>,
    rates_loading: bool,
    /// The local time the rates were fetched, `HH:MM`.
    pub(crate) rates_clock: String,
}

/// How long exchange rates are trusted before they are fetched again.
const RATES_FOR: Duration = Duration::from_secs(20 * 60);

impl PriceWindow {
    pub fn new(
        hwnd: Option<Hwnd>,
        client: trade::Client,
        rx: async_channel::Receiver<Incoming>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Load the data in the background, with the trade site's own lists of stats and
        // items.
        let loader = client.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let stats = loader.trade_data("stats")?;
                    let items = loader.trade_data("items")?;
                    let league = loader.league();
                    anyhow::Ok((Logic::load(&stats, &items)?, league))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match loaded {
                    Ok((logic, league)) => {
                        this.logic = Some(Arc::new(logic));
                        if let Some(league) = league {
                            this.league = league;
                        }
                        if let Some(text) = this.waiting.take() {
                            this.price_check(text, cx);
                        }
                    }
                    Err(error) => this.load_error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();

        cx.spawn(async move |this, cx| {
            while let Ok(incoming) = rx.recv().await {
                let gone = matches!(incoming, Incoming::Closed);
                let _ = this.update(cx, |this, cx| match incoming {
                    Incoming::PriceCheck(text) => this.price_check(text, cx),
                    // The craft window's own.
                    Incoming::CraftCheck(_) => {}
                    // While a number is typed, the window has taken the keyboard from the game
                    // itself: the app sees the game lose focus, and that is no reason to go.
                    Incoming::Hide if this.typing.is_some() => {}
                    Incoming::Hide => this.hide(cx),
                    Incoming::Closed => cx.quit(),
                });
                if gone {
                    break;
                }
            }
        })
        .detach();

        // Follows the mouse while the window shows: moving onto it makes it usable, moving
        // off it again closes it, as do a click elsewhere before that and Escape.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                if this.update(cx, |this, cx| this.watch(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let (opacity, pinned) = load_prefs();
        OPACITY.store(opacity, Ordering::Relaxed);
        PriceWindow {
            pinned,
            placed: None,
            rates: None,
            rates_at: None,
            rates_loading: false,
            rates_clock: String::new(),
            hwnd,
            client,
            logic: None,
            load_error: None,
            waiting: None,
            league: "Standard".into(),
            checked: None,
            initial: None,
            dirty: false,
            error: None,
            search: Search::Idle,
            search_seq: 0,
            shown: 0,
            answers: 0,
            flips: Vec::new(),
            visible: false,
            entered: false,
            opened: Instant::now(),
            clock: String::new(),
            scroll: gpui::ScrollHandle::new(),
            typing: None,
            focus: cx.focus_handle(),
            given_back: None,
        }
    }

    fn price_check(&mut self, text: String, cx: &mut Context<Self>) {
        self.end_typing(false, cx);
        self.show();
        self.shown += 1;
        self.scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        let Some(logic) = self.logic.clone() else {
            self.waiting = Some(text);
            cx.notify();
            return;
        };
        // The league can change in the settings at any time.
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let league = cx.background_executor().spawn(async move { client.league() }).await;
            if let Some(league) = league {
                let _ = this.update(cx, |this, cx| {
                    if this.league != league {
                        this.league = league;
                        this.run_search(Duration::ZERO, cx);
                    }
                });
            }
        })
        .detach();

        self.refresh_rates(cx);
        match logic.check(&text, &self.league) {
            Ok(checked) => {
                self.flips = vec![0; checked.presets[checked.active]["stats"].as_array().map_or(0, Vec::len)];
                self.initial = Some(checked.clone());
                self.checked = Some(checked);
                self.error = None;
                self.run_search(Duration::ZERO, cx);
            }
            Err(error) => {
                self.checked = None;
                self.initial = None;
                self.dirty = false;
                self.error = Some(error.to_string());
                self.search = Search::Idle;
            }
        }
        cx.notify();
    }

    /// Fetches the exchange rates when there are none for the league or they are stale.
    fn refresh_rates(&mut self, cx: &mut Context<Self>) {
        let fresh = self
            .rates_at
            .as_ref()
            .is_some_and(|(at, league)| *league == self.league && at.elapsed() < RATES_FOR);
        if fresh || self.rates_loading {
            return;
        }
        self.rates_loading = true;
        let (client, league) = (self.client.clone(), self.league.clone());
        cx.spawn(async move |this, cx| {
            let wanted = league.clone();
            let rates = cx.background_executor().spawn(async move { client.rates(&wanted) }).await;
            let _ = this.update(cx, |this, cx| {
                this.rates_loading = false;
                match rates {
                    Ok(rates) => {
                        crate::log(&format!("rates: 1 div = {:?} ex", rates.per_divine("exalted")));
                        this.rates = Some(Arc::new(rates));
                        this.rates_clock = local_clock().get(..5).unwrap_or_default().to_owned();
                        this.rates_at = Some((Instant::now(), league));
                    }
                    // Try again on the next check, not at once; keep any older rates.
                    Err(error) => {
                        crate::log(&format!("rates: {error:#}"));
                        let retry = Instant::now().checked_sub(RATES_FOR - Duration::from_secs(60));
                        this.rates_at = Some((retry.unwrap_or_else(Instant::now), league));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn toggle_stat(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(checked) = &mut self.checked {
            checked.toggle_stat(index);
            if let Some(flips) = self.flips.get_mut(index) {
                *flips += 1;
            }
            self.changed(cx);
        }
    }

    /// Searches with the item's own rarity, or with any rarity but unique.
    pub(crate) fn toggle_rarity(&mut self, cx: &mut Context<Self>) {
        if let Some(checked) = &mut self.checked {
            checked.toggle_rarity();
            self.changed(cx);
        }
    }

    /// The filters changed: wait for SEARCH.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        // An answer still out is for the old filters.
        if matches!(self.search, Search::Running(_)) {
            self.search_seq += 1;
            self.search = Search::Idle;
        }
        cx.notify();
    }

    /// The SEARCH button: asks the market with the filters as they stand.
    pub(crate) fn search_now(&mut self, cx: &mut Context<Self>) {
        self.end_typing(true, cx);
        self.run_search(Duration::ZERO, cx);
        cx.notify();
    }

    /// The RESET button: the filters the check started with, searched again if they were
    /// changed since.
    pub(crate) fn reset_filters(&mut self, cx: &mut Context<Self>) {
        self.end_typing(false, cx);
        let Some(initial) = self.initial.clone() else { return };
        self.checked = Some(initial);
        self.flips.iter_mut().for_each(|f| *f += 1);
        if self.dirty {
            self.run_search(Duration::ZERO, cx);
        }
        cx.notify();
    }

    /// Changes a bound of a stat from the window (`None` steps nudge, `Some` sets).
    pub(crate) fn edit_bound(
        &mut self,
        index: usize,
        bound: crate::logic::Bound,
        change: BoundEdit,
        cx: &mut Context<Self>,
    ) {
        let Some(checked) = &mut self.checked else { return };
        match change {
            BoundEdit::Nudge(steps) => checked.nudge(index, bound, steps),
            BoundEdit::Set(value) => checked.set_bound(index, bound, value),
        }
        if let Some(flips) = self.flips.get_mut(index) {
            *flips += 1;
        }
        self.changed(cx);
    }

    fn run_search(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let (Some(logic), Some(checked)) = (self.logic.clone(), self.checked.clone()) else {
            return;
        };
        self.search_seq += 1;
        self.dirty = false;
        let seq = self.search_seq;
        if delay.is_zero() {
            self.start_running();
        }
        let client = self.client.clone();
        let league = self.league.clone();
        cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
                let stale = this
                    .update(cx, |this, cx| {
                        let stale = this.search_seq != seq;
                        if !stale {
                            this.start_running();
                            cx.notify();
                        }
                        stale
                    })
                    .unwrap_or(true);
                if stale {
                    return;
                }
            }
            let answer = cx
                .background_executor()
                .spawn(async move {
                    crate::log(&format!("search {:?} in {league}", checked.api()));
                    match checked.api() {
                        Api::Trade => client.search(&league, &logic.trade_body(&checked)?),
                        Api::Bulk => {
                            let have = if checked.trade_tag() == Some("exalted") { "divine" } else { "exalted" };
                            let body = logic.bulk_body(&checked, &[have.to_owned()])?;
                            crate::log(&format!("bulk body {body}"));
                            client.exchange(&league, &body)
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.search_seq == seq {
                    this.answers += 1;
                    this.search = match answer {
                        Ok(results) => Search::Done(results),
                        Err(error) => Search::Failed(format!("{error:#}")),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn start_running(&mut self) {
        let previous = match std::mem::replace(&mut self.search, Search::Idle) {
            Search::Done(results) => Some(results),
            Search::Running(previous) => previous,
            _ => None,
        };
        self.search = Search::Running(previous);
    }

    /// Lets a MIN or MAX be typed: the window takes the keyboard until Enter, Escape or
    /// the mouse leaving, then gives it back to the game.
    pub(crate) fn begin_typing(&mut self, index: usize, bound: Bound, window: &mut Window, cx: &mut Context<Self>) {
        self.end_typing(true, cx);
        let current = self.checked.as_ref().and_then(|c| c.bound(index, bound));
        self.typing = Some(Typing {
            index,
            bound,
            text: current.map(crate::ui::amount).unwrap_or_default(),
            fresh: true,
        });
        if let Some(hwnd) = self.hwnd {
            self.given_back = hwnd.take_keyboard();
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn key(&mut self, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        let Some(typing) = &mut self.typing else { return };
        match event.keystroke.key.as_str() {
            "enter" | "tab" => self.end_typing(true, cx),
            "escape" => self.end_typing(false, cx),
            "backspace" => {
                if typing.fresh {
                    typing.text.clear();
                } else {
                    typing.text.pop();
                }
                typing.fresh = false;
            }
            "up" | "down" => {
                let (index, bound) = (typing.index, typing.bound);
                let steps = if event.keystroke.key == "up" { 1. } else { -1. };
                let steps = if event.keystroke.modifiers.shift { steps * 10. } else { steps };
                if let Some(checked) = &mut self.checked {
                    checked.nudge(index, bound, steps);
                    let now = checked.bound(index, bound);
                    if let Some(typing) = &mut self.typing {
                        typing.text = now.map(crate::ui::amount).unwrap_or_default();
                        typing.fresh = false;
                    }
                }
            }
            _ => {
                let typed = event.keystroke.key_char.as_deref().unwrap_or_default();
                let typed: String = typed.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-')).collect();
                if !typed.is_empty() {
                    if typing.fresh {
                        typing.text.clear();
                        typing.fresh = false;
                    }
                    typing.text.push_str(&typed.replace(',', "."));
                }
            }
        }
        cx.notify();
    }

    /// Ends typing, keeping the typed number (an empty one opens the bound) or not.
    pub(crate) fn end_typing(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(typing) = self.typing.take() else { return };
        if let (Some(hwnd), Some(back)) = (self.hwnd, self.given_back.take()) {
            hwnd.give_keyboard_back(back);
        }
        if keep && !typing.fresh {
            let value = typing.text.trim().parse::<f64>().ok().filter(|v| v.is_finite());
            self.edit_bound(typing.index, typing.bound, BoundEdit::Set(value), cx);
        }
        cx.notify();
    }

    fn show(&mut self) {
        let Some(hwnd) = self.hwnd else { return };
        let cursor = win::cursor();
        let area = win::work_area(cursor);
        let Some(now) = hwnd.rect() else { return };
        let (width, height) = (now.right - now.left, now.bottom - now.top);
        if let Some((left, top)) = self.pinned {
            // Where it was pinned, kept on the screen it was pinned on.
            let area = win::work_area((left + width / 2, top + height / 2));
            let left = left.clamp(area.left, (area.right - width).max(area.left));
            let top = top.clamp(area.top, (area.bottom - height).max(area.top));
            hwnd.show_at(left, top);
            crate::log(&format!("show pinned at {left},{top}"));
            self.placed = Some((left, top));
            self.visible = true;
            self.entered = false;
            self.opened = Instant::now();
            return;
        }
        let gap = (28. * hwnd.scale()) as i32;
        // Beside the item, on the side with more room.
        let left = if cursor.0 > (area.left + area.right) / 2 {
            cursor.0 - gap - width
        } else {
            cursor.0 + gap
        }
        .clamp(area.left, (area.right - width).max(area.left));
        let top = (cursor.1 - height / 3).clamp(area.top, (area.bottom - height).max(area.top));
        hwnd.show_at(left, top);
        crate::log(&format!("show at {left},{top} size {width}x{height} cursor {cursor:?}"));
        self.placed = Some((left, top));
        self.visible = true;
        self.entered = false;
        self.opened = Instant::now();
    }

    /// The close button.
    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.hide(cx);
    }

    /// Pins the window where it is, or lets it follow the cursor again.
    pub(crate) fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        self.pinned = match self.pinned {
            Some(_) => None,
            None => self.hwnd.and_then(Hwnd::rect).map(|r| (r.left, r.top)),
        };
        // Unpinned with the mouse outside, it should not vanish at once.
        self.entered = false;
        save_prefs(OPACITY.load(Ordering::Relaxed), self.pinned);
        cx.notify();
    }

    /// Sets the background opacity, in percent (one of `OPACITIES`).
    pub(crate) fn set_opacity(&mut self, opacity: u8, cx: &mut Context<Self>) {
        OPACITY.store(opacity, Ordering::Relaxed);
        save_prefs(opacity, self.pinned);
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.end_typing(true, cx);
        crate::log(&format!("hide (entered {})", self.entered));
        if let Some(hwnd) = self.hwnd {
            hwnd.hide();
        }
        self.visible = false;
        // Nothing is shown: no need to keep searching.
        self.search_seq += 1;
        cx.notify();
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let clock = local_clock();
        if clock != self.clock {
            self.clock = clock;
            cx.notify();
        }
        // While it shows, the rates follow the hourly figures (and a league change).
        self.refresh_rates(cx);
        // For screenshots: `POEPRICECHECK_UI_PIN` keeps the window up.
        if std::env::var_os("POEPRICECHECK_UI_PIN").is_some() {
            return;
        }
        let (Some(hwnd), cursor) = (self.hwnd, win::cursor()) else { return };
        let Some(rect) = hwnd.rect() else { return };
        // Dragged somewhere by its header: it stays there from now on.
        let at = (rect.left, rect.top);
        if self.placed.is_some_and(|placed| placed != at) && !win::mouse_button_down() {
            self.placed = Some(at);
            self.pinned = Some(at);
            save_prefs(OPACITY.load(Ordering::Relaxed), self.pinned);
            crate::log(&format!("dragged to {at:?}: pinned"));
            cx.notify();
        }
        // Pinned, it stays until closed.
        if self.pinned.is_some() {
            return;
        }
        // While typing, Escape belongs to the number.
        if self.typing.is_none() && win::escape_down() {
            self.hide(cx);
        } else if rect.contains(cursor) {
            self.entered = true;
        } else if self.entered {
            if !rect.grown((20. * hwnd.scale()) as i32).contains(cursor) {
                self.hide(cx);
            }
        } else if win::mouse_button_down() && self.opened.elapsed() > Duration::from_millis(250) {
            self.hide(cx);
        }
    }
}

pub(crate) fn local_clock() -> String {
    // SAFETY: no arguments; returns the time by value.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

