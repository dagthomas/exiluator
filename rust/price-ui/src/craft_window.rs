//! The craft window: the item's modifiers and tiers, what each ticked currency (at its grade,
//! with its omens) can add or remove, and the chance of each modifier. Opened by the
//! craft-check hotkey; it behaves like the price window (beside the item, gone when the mouse
//! leaves, kept where it is dragged or pinned).

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use craft::currency::{Currency, Grade};
use craft::{Analysis, Selection, Shown};
use gpui::Context;

use crate::bus::Incoming;
use crate::trade::{self, Rates};
use crate::view::{OPACITIES, OPACITY};
use crate::win::{self, Hwnd};

/// Width of the window, in logical pixels.
pub const WIDTH: f32 = 1100.;
/// Height of the window, in logical pixels.
pub const HEIGHT: f32 = 860.;

/// Where the craft window stays when pinned, kept between runs in
/// `%APPDATA%\poepricecheck\craft-ui.txt` as `left top`. The opacity is the price window's.
fn prefs_path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("poepricecheck").join("craft-ui.txt"))
}

fn load_pinned() -> Option<(i32, i32)> {
    let text = std::fs::read_to_string(prefs_path()?).ok()?;
    let mut parts = text.split_whitespace();
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn save_pinned(pinned: Option<(i32, i32)>) {
    let Some(path) = prefs_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = pinned.map(|(left, top)| format!("{left} {top}\n")).unwrap_or_default();
    if let Err(error) = std::fs::write(&path, text) {
        crate::log(&format!("saving {}: {error}", path.display()));
    }
}

pub struct CraftWindow {
    pub(crate) hwnd: Option<Hwnd>,
    pub(crate) analysis: Option<Analysis>,
    pub(crate) error: Option<String>,
    pub(crate) selection: Selection,
    pub(crate) shown: Option<Shown>,
    /// Rows opened to show every tier, by key.
    pub(crate) open: HashSet<String>,
    /// Counts items shown: each restarts the entrance animations.
    pub(crate) shows: usize,
    pub(crate) visible: bool,
    entered: bool,
    opened: Instant,
    pub(crate) pinned: Option<(i32, i32)>,
    placed: Option<(i32, i32)>,
    /// The left column (the item) and the right (what can roll) scroll apart.
    pub(crate) scroll: gpui::ScrollHandle,
    pub(crate) scroll_right: gpui::ScrollHandle,
    /// `icons::ARRIVED` when last drawn.
    icons_seen: u64,
    /// The kind of socketable listed ("Rune", "Soul Core"…).
    pub(crate) augment_kind: String,
    /// The modifiers wanted: the window works out the odds of getting them.
    pub(crate) targets: Vec<craft::pool::FamilyKey>,
    client: trade::Client,
    /// What each currency and omen costs, from the exchange, and when it was fetched.
    pub(crate) rates: Option<Arc<Rates>>,
    rates_at: Option<Instant>,
    rates_loading: bool,
}

/// How long exchange prices are trusted before they are fetched again.
const RATES_FOR: Duration = Duration::from_secs(20 * 60);

/// What one use of a currency costs, in divines.
pub(crate) struct TryCost {
    /// The orb, bone or material, when its price is known.
    pub(crate) item: Option<f64>,
    /// The ticked omens it uses up, with the price of each (none when unknown).
    pub(crate) omens: Vec<(String, Option<f64>)>,
}

impl TryCost {
    /// The whole use, when every part of it has a price.
    pub(crate) fn total(&self) -> Option<f64> {
        let omens: Option<f64> = self.omens.iter().map(|(_, p)| *p).sum();
        Some(self.item? + omens?)
    }
}

impl CraftWindow {
    pub fn new(
        hwnd: Option<Hwnd>,
        client: trade::Client,
        rx: async_channel::Receiver<Incoming>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Read the game data now, so the first check is quick.
        cx.background_executor()
            .spawn(async {
                if let Err(error) = craft::data::Data::get() {
                    crate::log(&format!("craft data: {error}"));
                }
            })
            .detach();

        cx.spawn(async move |this, cx| {
            while let Ok(incoming) = rx.recv().await {
                let gone = matches!(incoming, Incoming::Closed);
                let _ = this.update(cx, |this, cx| match incoming {
                    Incoming::CraftCheck(text) => this.check(&text, cx),
                    Incoming::Hide => this.hide(cx),
                    Incoming::Closed => cx.quit(),
                    Incoming::PriceCheck(_) => {}
                });
                if gone {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                if this.update(cx, |this, cx| this.watch(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        CraftWindow {
            hwnd,
            analysis: None,
            error: None,
            selection: Selection::default(),
            shown: None,
            open: HashSet::new(),
            shows: 0,
            visible: false,
            entered: false,
            opened: Instant::now(),
            pinned: load_pinned(),
            placed: None,
            scroll: gpui::ScrollHandle::new(),
            scroll_right: gpui::ScrollHandle::new(),
            icons_seen: 0,
            augment_kind: "Rune".into(),
            targets: Vec::new(),
            client,
            rates: None,
            rates_at: None,
            rates_loading: false,
        }
    }

    /// Fetches the exchange prices for the league when there are none or they are stale.
    fn refresh_rates(&mut self, cx: &mut Context<Self>) {
        if self.rates_loading || self.rates_at.is_some_and(|at| at.elapsed() < RATES_FOR) {
            return;
        }
        self.rates_loading = true;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let rates = cx
                .background_executor()
                .spawn(async move {
                    let league = client.league().unwrap_or_else(|| "Standard".into());
                    client.rates(&league)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.rates_loading = false;
                match rates {
                    Ok(rates) => {
                        this.rates = Some(Arc::new(rates));
                        this.rates_at = Some(Instant::now());
                    }
                    // Try again in a minute; keep any older prices.
                    Err(error) => {
                        crate::log(&format!("craft rates: {error:#}"));
                        this.rates_at = Instant::now().checked_sub(RATES_FOR - Duration::from_secs(60));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// An item's price in divines, when the exchange lists it.
    pub(crate) fn price_of(&self, name: &str) -> Option<f64> {
        self.rates.as_ref()?.named(name)
    }

    /// What one use of `currency` at `grade` costs with the omens ticked for it. `None`
    /// before the prices came, or for a currency with no one item to price (essences).
    pub(crate) fn try_cost(&self, currency: Currency, grade: Grade) -> Option<TryCost> {
        self.rates.as_ref()?;
        let class = self.analysis.as_ref().and_then(|a| a.class.clone());
        let items = currency.grade_items(grade, class.as_deref());
        if items.is_empty() {
            return None;
        }
        // Of several materials, the cheapest known.
        let item = items.iter().filter_map(|i| self.price_of(i)).min_by(f64::total_cmp);
        let omens = self
            .selection
            .omens
            .iter()
            .filter(|o| currency.omens().contains(&o.as_str()))
            .map(|o| (o.clone(), self.price_of(o)))
            .collect();
        Some(TryCost { item, omens })
    }

    pub(crate) fn check(&mut self, text: &str, cx: &mut Context<Self>) {
        self.show();
        self.refresh_rates(cx);
        self.shows += 1;
        self.open.clear();
        self.targets.clear();
        self.scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        self.scroll_right.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        match Analysis::new(text) {
            Ok(analysis) => {
                if !analysis.augments.iter().any(|u| u.augment.kind == self.augment_kind) {
                    self.augment_kind = analysis.augments.first().map_or_else(|| "Rune".into(), |u| u.augment.kind.clone());
                }
                self.selection = analysis.default_selection();
                self.shown = Some(analysis.show(&self.selection));
                self.analysis = Some(analysis);
                self.error = None;
            }
            Err(error) => {
                self.analysis = None;
                self.shown = None;
                self.error = Some(error);
            }
        }
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(analysis) = &self.analysis {
            // Omens only count while a currency they belong to is ticked.
            let ticked: Vec<Currency> = self.selection.currencies.iter().map(|(c, _)| *c).collect();
            self.selection.omens.retain(|o| ticked.iter().any(|c| c.omens().contains(&o.as_str())));
            self.shown = Some(analysis.show(&self.selection));
        }
        cx.notify();
    }

    pub(crate) fn toggle_currency(&mut self, currency: Currency, cx: &mut Context<Self>) {
        if self.selection.has(currency) {
            self.selection.currencies.retain(|(c, _)| *c != currency);
        } else {
            self.selection.currencies.push((currency, currency.default_grade()));
        }
        self.refresh(cx);
    }

    pub(crate) fn set_grade(&mut self, currency: Currency, grade: Grade, cx: &mut Context<Self>) {
        match self.selection.currencies.iter_mut().find(|(c, _)| *c == currency) {
            Some(entry) => entry.1 = grade,
            None => self.selection.currencies.push((currency, grade)),
        }
        self.refresh(cx);
    }

    pub(crate) fn toggle_omen(&mut self, omen: &str, cx: &mut Context<Self>) {
        if self.selection.omens.iter().any(|o| o == omen) {
            self.selection.omens.retain(|o| o != omen);
        } else {
            self.selection.omens.push(omen.to_owned());
        }
        self.refresh(cx);
    }

    pub(crate) fn toggle_target(&mut self, key: craft::pool::FamilyKey, cx: &mut Context<Self>) {
        if let Some(at) = self.targets.iter().position(|k| *k == key) {
            self.targets.remove(at);
        } else {
            self.targets.push(key);
        }
        cx.notify();
    }

    pub(crate) fn set_augment_kind(&mut self, kind: String, cx: &mut Context<Self>) {
        self.augment_kind = kind;
        cx.notify();
    }

    /// Ticks only the basic orbs that work here again, and no omen.
    pub(crate) fn reset(&mut self, cx: &mut Context<Self>) {
        if let Some(analysis) = &self.analysis {
            self.selection = analysis.default_selection();
        }
        self.refresh(cx);
    }

    /// Ticks nothing: every modifier that can roll, with Exalted and Chaos odds.
    pub(crate) fn clear(&mut self, cx: &mut Context<Self>) {
        self.selection = Selection::default();
        self.refresh(cx);
    }

    pub(crate) fn toggle_open(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.open.remove(&key) {
            self.open.insert(key);
        }
        cx.notify();
    }

    fn show(&mut self) {
        let Some(hwnd) = self.hwnd else { return };
        let Some(now) = hwnd.rect() else { return };
        let (width, height) = (now.right - now.left, now.bottom - now.top);
        let (left, top) = match self.pinned {
            Some((left, top)) => {
                let area = win::work_area((left + width / 2, top + height / 2));
                (left.clamp(area.left, (area.right - width).max(area.left)), top.clamp(area.top, (area.bottom - height).max(area.top)))
            }
            None => {
                let cursor = win::cursor();
                let area = win::work_area(cursor);
                let gap = (28. * hwnd.scale()) as i32;
                // Beside the item, on the side with more room.
                let left = if cursor.0 > (area.left + area.right) / 2 { cursor.0 - gap - width } else { cursor.0 + gap };
                (
                    left.clamp(area.left, (area.right - width).max(area.left)),
                    (cursor.1 - height / 3).clamp(area.top, (area.bottom - height).max(area.top)),
                )
            }
        };
        hwnd.show_at(left, top);
        self.placed = Some((left, top));
        self.visible = true;
        self.entered = false;
        self.opened = Instant::now();
    }

    pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
        if let Some(hwnd) = self.hwnd {
            hwnd.hide();
        }
        self.visible = false;
        cx.notify();
    }

    pub(crate) fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        self.pinned = match self.pinned {
            Some(_) => None,
            None => self.hwnd.and_then(Hwnd::rect).map(|r| (r.left, r.top)),
        };
        self.entered = false;
        save_pinned(self.pinned);
        cx.notify();
    }

    pub(crate) fn set_opacity(&mut self, opacity: u8, cx: &mut Context<Self>) {
        if OPACITIES.contains(&opacity) {
            OPACITY.store(opacity, Ordering::Relaxed);
        }
        cx.notify();
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        let arrived = crate::icons::ARRIVED.load(std::sync::atomic::Ordering::Relaxed);
        if arrived != self.icons_seen {
            self.icons_seen = arrived;
            cx.notify();
        }
        if !self.visible || std::env::var_os("POEPRICECHECK_UI_PIN").is_some() {
            return;
        }
        let Some(hwnd) = self.hwnd else { return };
        let Some(rect) = hwnd.rect() else { return };
        // Dragged somewhere by its header: it stays there from now on.
        let at = (rect.left, rect.top);
        if self.placed.is_some_and(|placed| placed != at) && !win::mouse_button_down() {
            self.placed = Some(at);
            self.pinned = Some(at);
            save_pinned(self.pinned);
            cx.notify();
        }
        // Sticky: crafting takes a while, so leaving it, clicking elsewhere or Escape
        // doesn't close it; only its close button does.
    }
}
