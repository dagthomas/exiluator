//! How the price window looks. Cool near-black; lime for prices, its complement violet for
//! everything that can be clicked, off-white for reading, rarity and currency colours where
//! the game has them. A heavy uppercase grotesk for what matters, a thin italic serif for
//! names and amounts, small mono labels for the rest. Three numbered sections, packed so
//! the first view holds the price and the modifiers it was searched with; the listings
//! follow below. Everything arrives with a short rise, numbers count up, bars grow.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Context, Div, FontWeight, Hsla, IntoElement, Rgba, SharedString,
    Stateful, Window, div, ease_in_out, ease_out_quint, prelude::*, px, relative, rgba,
};

use crate::logic::{Api, Bound, Checked, StatRow};
use crate::appraise::{Appraisal, Fate};
use crate::trade::Listing;
use crate::view::Typing;
use std::sync::atomic::Ordering;

use crate::view::{
    AMBER, BG, BoundEdit, DIM, GROTESK, HOVER, INK, LIME, LINE, MONO, MUTED, OPACITIES, OPACITY, PANEL, PriceWindow, SERIF,
    Search, TEXT, VIOLET, WARN, WIDTH, c, fill,
};

pub(crate) const PAD: f32 = 16.;

// ---- small pieces ---------------------------------------------------------------------

pub(crate) fn mono(text: impl Into<SharedString>) -> Div {
    div()
        .font_family(MONO)
        .text_size(px(10.))
        .line_height(px(14.))
        .text_color(c(DIM))
        .child(text.into())
}

pub(crate) fn grotesk(text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .font_family(GROTESK)
        .font_weight(FontWeight::BLACK)
        .text_size(px(size))
        .line_height(px(size * 0.98))
        .text_color(c(LIME))
        .child(text.into())
}

pub(crate) fn serif(text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .font_family(SERIF)
        .italic()
        .text_size(px(size))
        .line_height(px(size))
        .text_color(c(LIME))
        .child(text.into())
}

/// A small tag: filled in `color` when active, outlined when not.
pub(crate) fn pill(label: &str, active: bool, color: u32) -> Div {
    let pill = div()
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(7.))
        .py(px(1.))
        .rounded(px(2.))
        .font_family(MONO)
        .text_size(px(9.5))
        .border_1();
    if active {
        pill.bg(c(color))
            .border_color(c(color))
            .text_color(c(INK))
            .font_weight(FontWeight::BOLD)
            .child(label.to_owned())
    } else {
        pill.border_color(c(LINE)).text_color(c(MUTED)).child(label.to_owned())
    }
}

/// `t` from 0 to 1 over an element's own slot in a staggered group.
fn stagger(d: f32, total: f32, delay: f32, run: f32) -> f32 {
    let local = ((d * total - delay) / run).clamp(0., 1.);
    1. - (1. - local).powi(4)
}

/// Fades and lifts an element in, `delay` ms after the start of its group.
pub(crate) fn rise<E: IntoElement + Styled + 'static>(element: E, id: (&'static str, usize), delay: u64) -> impl IntoElement {
    const RUN: f32 = 420.;
    let total = RUN + delay as f32;
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(total as u64)).with_easing(gpui::linear),
        move |el, d| {
            let t = stagger(d, total, delay as f32, RUN);
            el.opacity(t).mt(px((1. - t) * 8.))
        },
    )
}

/// `01 APPRAISAL ——————— note`: the hairline draws itself in.
pub(crate) fn section(number: &str, title: &str, note: String, id: usize) -> impl IntoElement {
    section_in(number, title, note, id, TEXT)
}

/// A section whose title is in a colour of its own.
pub(crate) fn section_in(number: &str, title: &str, note: String, id: usize, color: u32) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(PAD))
        .pt(px(14.))
        .pb(px(8.))
        .child(mono(number.to_owned()).text_color(c(VIOLET)).font_weight(FontWeight::BOLD))
        .child(mono(title.to_owned()).text_color(c(color)).font_weight(FontWeight::BOLD))
        .child(
            div().flex_1().h(px(1.)).child(
                div().h(px(1.)).bg(c(LINE)).with_animation(
                    ("rule", id),
                    Animation::new(Duration::from_millis(700)).with_easing(ease_out_quint()),
                    |el, d| el.w(relative(d)),
                ),
            ),
        )
        .child(mono(note))
}

/// `x.pipe(f)` is `f(x)`, to keep a builder chain going.
trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> Pipe for T {}

pub(crate) fn amount(value: f64) -> String {
    if value >= 100. || (value - value.round()).abs() < 0.005 {
        format!("{value:.0}")
    } else if value >= 10. {
        format!("{value:.1}")
    } else {
        let text = format!("{value:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

fn currency_name(id: &str) -> String {
    match id {
        "exalted" => "exalted".into(),
        "divine" => "divine".into(),
        "chaos" => "chaos".into(),
        "aug" => "augmentation".into(),
        "transmute" => "transmutation".into(),
        "regal" => "regal".into(),
        "alch" => "alchemy".into(),
        "annul" => "annulment".into(),
        other => other.replace('-', " "),
    }
}

fn currency_short(id: &str) -> String {
    match id {
        "exalted" => "EX".into(),
        "divine" => "DIV".into(),
        "chaos" => "C".into(),
        other => other.chars().take(4).collect::<String>().to_uppercase(),
    }
}

/// The colour a currency is known by.
fn currency_color(id: &str) -> u32 {
    match id {
        "divine" => 0xf6d77c,
        "exalted" => 0x9fc4ff,
        "chaos" => 0xf0a868,
        _ => 0xc9c3b0,
    }
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "NOW".into(),
        60..3600 => format!("{}M AGO", seconds / 60),
        3600..86_400 => format!("{}H AGO", seconds / 3600),
        _ => format!("{}D AGO", seconds / 86_400),
    }
}

/// The colour the game gives each rarity.
pub(crate) fn rarity_color(rarity: &str) -> u32 {
    match rarity {
        "Unique" => 0xe9955a,
        "Rare" => 0xf3dc72,
        "Magic" => 0x8fb2ff,
        "Normal" => 0xd5d6dc,
        _ => 0x6fd6c8,
    }
}

fn confidence_color(confidence: &str) -> u32 {
    match confidence {
        "HIGH" => LIME,
        "FAIR" => AMBER,
        _ => WARN,
    }
}

fn stat_text(text: &str, value: Option<f64>) -> String {
    match (text.matches('#').count(), value) {
        (1, Some(value)) => text.replacen('#', &amount(value), 1),
        _ => text.to_owned(),
    }
}

fn hsla(hex: u32) -> Hsla {
    Hsla::from(c(hex))
}

// ---- the sections ---------------------------------------------------------------------

impl PriceWindow {
    /// The top bar: drag it to move the window (which pins it there); the buttons on the
    /// right set the opacity, pin or unpin, and close.
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let api = self.checked.as_ref().map(Checked::api);
        let pinned = self.pinned.is_some();
        let opacity = OPACITY.load(Ordering::Relaxed);
        let button = |id: &'static str, lit: bool| {
            div()
                .id(id)
                .h(px(18.))
                .px(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .rounded(px(2.))
                .border_1()
                .font_family(MONO)
                .text_size(px(9.5))
                .cursor_pointer()
                .when(lit, |b| b.bg(c(VIOLET)).border_color(c(VIOLET)).text_color(c(INK)))
                .when(!lit, |b| {
                    b.border_color(c(LINE)).text_color(c(DIM)).hover(|s| s.border_color(c(VIOLET)).text_color(c(TEXT)))
                })
                .active(|s| s.opacity(0.7))
        };
        let drag = div()
            .id("drag")
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor(gpui::CursorStyle::OpenHand)
            .window_control_area(gpui::WindowControlArea::Drag)
            .child(mono("⠿").text_size(px(12.)).text_color(c(MUTED)))
            .child(div().size(px(7.)).rounded(px(1.)).bg(c(LIME)))
            .child(mono("EXILUATOR").text_color(c(TEXT)).font_weight(FontWeight::BOLD))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .ml(px(4.))
                    .child(pill("TRADE", api == Some(Api::Trade), LIME))
                    .child(pill("BULK", api == Some(Api::Bulk), LIME)),
            );
        let controls = div()
            .flex()
            .items_center()
            .gap(px(4.))
            // Opacity: one click on 25, 50 or 100 sets it.
            .child(mono("◐").text_size(px(12.)).text_color(c(MUTED)).mr(px(1.)))
            .children(OPACITIES.into_iter().zip(["op-25", "op-50", "op-100"]).map(|(level, id)| {
                button(id, opacity == level)
                    .w(px(30.))
                    .px(px(0.))
                    .child(level.to_string())
                    .on_click(cx.listener(move |this, _, _, cx| this.set_opacity(level, cx)))
            }))
            .child(div().w(px(4.)))
            .child(
                button("pin", pinned)
                    .child(if pinned { "PINNED" } else { "PIN" })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_pin(cx))),
            )
            .child(
                // Its own styles: GPUI allows one hover style per element, and `button` sets one.
                div()
                    .id("close")
                    .w(px(20.))
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(2.))
                    .border_1()
                    .border_color(c(LINE))
                    .font_family(MONO)
                    .text_size(px(9.5))
                    .text_color(c(DIM))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(WARN)).border_color(c(WARN)).text_color(c(INK)))
                    .active(|s| s.opacity(0.7))
                    .child("✕")
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            );
        div()
            .flex()
            .items_center()
            .h(px(34.))
            .pl(px(PAD - 4.))
            .pr(px(8.))
            .bg(fill(PANEL))
            .border_b_1()
            .border_color(c(LINE))
            .child(drag)
            .child(controls)
    }

    fn hero(&self) -> impl IntoElement {
        let mut hero = div().flex().flex_col().px(px(PAD)).pt(px(12.)).gap(px(4.));
        if let Some(checked) = &self.checked {
            let (name, base) = checked.names();
            let rarity = checked.rarity();
            let tint = rarity_color(rarity);
            let mut label = format!("{} · {}", rarity.to_uppercase(), checked.category().to_uppercase());
            if let Some(level) = checked.item_level() {
                label.push_str(&format!(" · ILVL {level}"));
            }
            hero = hero
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().size(px(6.)).rounded(px(1.)).bg(c(tint)))
                        .child(mono(label).text_color(c(tint))),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_end()
                        .gap_x(px(10.))
                        .gap_y(px(2.))
                        .child(grotesk(name.to_uppercase(), 26.).text_color(c(TEXT)))
                        .children(base.map(|base| serif(base, 21.).text_color(c(tint)).pb(px(1.)))),
                );
        } else if let Some(error) = &self.error {
            hero = hero
                .child(mono("NOT AN ITEM").text_color(c(WARN)))
                .child(grotesk("UNKNOWN", 26.).text_color(c(TEXT)))
                .child(mono(error.clone()).text_color(c(WARN)));
        } else if let Some(error) = &self.load_error {
            hero = hero
                .child(mono("THE GAME DATA DID NOT LOAD").text_color(c(WARN)))
                .child(mono(error.clone()).text_color(c(WARN)));
        } else {
            hero = hero.child(mono("LOADING THE GAME DATA")).child(grotesk("ONE MOMENT", 26.).text_color(c(TEXT)));
        }
        rise(hero, ("hero", self.shown), 0)
    }

    fn appraisal(&self) -> impl IntoElement {
        let mut block = div().flex().flex_col().px(px(PAD)).gap(px(6.));
        let note = match &self.search {
            Search::Done(results) => format!("{} MATCHED", results.total),
            Search::Running(_) => "ASKING THE MARKET".into(),
            Search::Failed(_) => "FAILED".into(),
            Search::Idle => String::new(),
        };
        let note = if self.dirty { "FILTERS CHANGED · PRESS SEARCH".into() } else { note };
        let head = section("01", "APPRAISAL", note, self.shown);
        block = match &self.search {
            Search::Idle if self.dirty => block.child(mono("FILTERS CHANGED · PRESS SEARCH BELOW").text_color(c(LIME))),
            Search::Idle => block.child(mono("NO SEARCH YET")),
            Search::Running(Some(previous)) => {
                let block = block.child(scanner(self.search_seq as usize));
                match Appraisal::of(previous, self.rates.as_deref()) {
                    Some(appraisal) => self
                        .estimate(div().flex().flex_col().gap(px(6.)).opacity(0.4), &appraisal)
                        .into_any_element(),
                    None => div().into_any_element(),
                }
                .pipe(|old| block.child(old))
            }
            Search::Running(None) => block
                .child(
                    grotesk("· · ·", 56.).text_color(c(VIOLET)).with_animation(
                        ("pulse", self.search_seq as usize),
                        Animation::new(Duration::from_millis(900)).repeat().with_easing(ease_in_out),
                        |el, d| el.opacity(0.2 + 0.8 * (1. - (2. * d - 1.).abs())),
                    ),
                )
                .child(scanner(self.search_seq as usize)),
            Search::Failed(message) => block
                .child(grotesk("NO PRICE", 40.).text_color(c(WARN)))
                .child(mono(message.to_uppercase()).text_color(c(WARN))),
            Search::Done(results) => match Appraisal::of(results, self.rates.as_deref()) {
                None => block
                    .child(grotesk("UNLISTED", 40.).text_color(c(AMBER)))
                    .child(mono("NOBODY SELLS ONE LIKE IT — UNTICK A MODIFIER OR TWO BELOW")),
                Some(appraisal) => self.estimate(block, &appraisal).children(guide(results.total)),
            },
        };
        // Answers to the old filters, dimmed until SEARCH.
        let block = match &self.search {
            Search::Done(_) if self.dirty => block.opacity(0.45),
            _ => block,
        };
        div().child(head).child(block)
    }

    fn estimate(&self, block: Div, a: &Appraisal) -> Div {
        let answer = self.answers;
        let target = a.estimate;
        let money = currency_color(&a.unit);
        let short = currency_short(&a.unit);
        // What went into the figure: every listing, and a warning when some look like bait.
        let basis = format!("MIDDLE OF ALL {}", a.kept);
        let suspect = a.fixers + a.outliers;
        let fixers = (suspect > 0).then(|| {
            let what = if suspect == 1 { "1 LOOKS".to_owned() } else { format!("{suspect} LOOK") };
            mono(format!("CAREFUL: {what} LIKE PRICE-FIXING BAIT, CHECK THE CHEAPEST BEFORE YOU TRUST IT"))
                .text_color(c(WARN))
        });

        // The big number, its currency, and what it is.
        let figure = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .font_family(GROTESK)
                            .font_weight(FontWeight::BLACK)
                            .text_size(px(60.))
                            .line_height(px(56.))
                            .text_color(c(LIME))
                            .with_animation(
                                ("count", answer),
                                Animation::new(Duration::from_millis(900)).with_easing(ease_out_quint()),
                                move |el, d| el.child(amount(target * f64::from(d))),
                            ),
                    )
                    .child(serif(currency_name(&a.unit), 28.).text_color(c(money)).pb(px(6.))),
            )
            .child(div().flex().flex_col().gap(px(2.)).child(mono(basis)).children(fixers));

        // Lowest, median, highest, and how far to trust them.
        let line = |label: &str, value: f64, color: u32| {
            div()
                .flex()
                .items_end()
                .justify_between()
                .gap(px(10.))
                .child(mono(label.to_owned()))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(4.))
                        .child(grotesk(amount(value), 14.).text_color(c(color)))
                        .child(mono(short.clone()).text_size(px(9.)).text_color(c(money))),
                )
        };
        let side = div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .min_w(px(132.))
            .pl(px(12.))
            .border_l_1()
            .border_color(c(LINE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb(px(3.))
                    .child(mono("TRUST"))
                    .child(pill(a.confidence, true, confidence_color(a.confidence))),
            )
            .child(line("SELL AT", a.sell, VIOLET))
            .child(line("LOW", a.low, LIME))
            .child(line("HIGH", a.high, TEXT));

        block
            .child(div().flex().items_end().justify_between().child(figure).child(side))
            .child(ladder(a, answer))
    }

    fn market(&self) -> impl IntoElement {
        let (results, stale) = match &self.search {
            Search::Done(results) => (results, false),
            Search::Running(Some(previous)) => (previous, true),
            _ => return div(),
        };
        if results.listings.is_empty() {
            return div();
        }
        let bulk = self.checked.as_ref().map(Checked::api) == Some(Api::Bulk);
        let appraisal = Appraisal::of(results, self.rates.as_deref());
        // Each listing's price against the dearest, in one currency.
        let top = appraisal
            .as_ref()
            .and_then(|a| a.samples.last().map(|s| s.value))
            .unwrap_or(1.)
            .max(f64::MIN_POSITIVE);
        let judged = |i: usize| -> (Fate, f32) {
            appraisal.as_ref().map_or((Fate::Unpriced, 0.), |a| {
                let value = a.samples.iter().find(|s| s.index == i).map_or(0., |s| s.value);
                (a.fate(i), (value / top) as f32)
            })
        };
        let mut table = div().flex().flex_col().px(px(PAD)).child(
            div()
                .flex()
                .px(px(6.))
                .pb(px(4.))
                .border_b_1()
                .border_color(c(LINE))
                .child(mono("#").w(px(22.)))
                .child(mono("ASKING").flex_1())
                .child(mono(if bulk { "STOCK" } else { "ILVL" }).w(px(44.)))
                .child(mono("LISTED").w(px(64.)))
                .child(mono("SELLER").w(px(108.))),
        );
        for (i, listing) in results.listings.iter().enumerate() {
            let (fate, share) = judged(i);
            table = table.child(rise(
                row(i, listing, bulk, fate, share, self.answers, results.web.clone()),
                ("row", self.answers * 100 + i),
                150 + i as u64 * 40,
            ));
        }
        let open = results.web.clone().map(|url| {
            div()
                .id("open-web")
                .mx(px(PAD))
                .mt(px(8.))
                .py(px(7.))
                .flex()
                .justify_center()
                .gap(px(8.))
                .rounded(px(2.))
                .border_1()
                .border_color(c(VIOLET))
                .font_family(MONO)
                .text_size(px(10.))
                .text_color(c(VIOLET))
                .cursor_pointer()
                .hover(|s| s.bg(c(VIOLET)).text_color(c(INK)))
                .active(|s| s.opacity(0.7))
                .child("OPEN ON TRADE SITE")
                .child(
                    div().child("↗").with_animation(
                        "nudge",
                        Animation::new(Duration::from_millis(1600)).repeat().with_easing(ease_in_out),
                        |el, d| el.ml(px(3. * (1. - (2. * d - 1.).abs()))),
                    ),
                )
                .on_click(move |_, _, _| crate::trade::open_in_browser(&url))
        });
        div()
            .child(section(
                "03",
                "MARKET",
                format!("{} SHOWN · CLICK TO OPEN", results.listings.len()),
                self.shown * 7 + self.answers,
            ))
            .child(table.opacity(if stale || self.dirty { 0.4 } else { 1. }))
            .children(open)
    }

    fn modifiers(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(checked) = &self.checked else { return div() };
        let rows = checked.stat_rows();
        if rows.is_empty() {
            return div();
        }
        let total = rows.len();
        let on = rows.iter().filter(|(_, r)| r.enabled).count();
        let mut list = div().flex().flex_col().px(px(PAD));
        for (n, (index, stat)) in rows.into_iter().enumerate() {
            let flips = self.flips.get(index).copied().unwrap_or(0);
            let line = modifier(index, &stat, flips, self.typing.as_ref(), cx);
            list = list.child(rise(line, ("mod", self.shown * 1000 + n), 80 + n as u64 * 35));
        }
        let typing = self.typing.is_some();
        let hint = mono(if typing {
            "TYPE A NUMBER · ENTER KEEPS · ESC DROPS · ↑↓ STEP"
        } else {
            "CLICK A ROW TO TOGGLE · CLICK MIN/MAX TO TYPE · WHEEL ± · RIGHT-CLICK CLEARS · THEN SEARCH"
        })
        .text_size(px(8.5))
        .text_color(c(if typing { VIOLET } else { MUTED }))
        .px(px(PAD + 6.))
        .pt(px(6.));
        div()
            .child(section("02", "MODIFIERS", format!("{on} OF {total} SEARCHED"), self.shown * 13))
            .child(self.actions(checked, cx))
            .child(list)
            .child(hint)
    }

    /// SEARCH (lit once the filters changed), RESET, and the rarity searched for.
    fn actions(&self, checked: &Checked, cx: &mut Context<Self>) -> impl IntoElement {
        let action = |id: &'static str, lit: bool, color: u32| {
            div()
                .id(id)
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .rounded(px(2.))
                .border_1()
                .font_family(MONO)
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .when(lit, |b| b.bg(c(color)).border_color(c(color)).text_color(c(INK)))
                .when(!lit, |b| b.border_color(c(LINE)).text_color(c(DIM)).hover(|s| s.border_color(c(color)).text_color(c(TEXT))))
                .active(|s| s.opacity(0.7))
        };
        let dirty = self.dirty;
        let search = action("search", dirty, LIME)
            .flex_1()
            .child(if dirty { "SEARCH ↵" } else { "SEARCH AGAIN" })
            .on_click(cx.listener(|this, _, _, cx| this.search_now(cx)));
        let search = if dirty {
            search
                .with_animation(
                    "search-glow",
                    Animation::new(Duration::from_millis(1400)).repeat().with_easing(ease_in_out),
                    |el, d| el.opacity(0.75 + 0.25 * (1. - (2. * d - 1.).abs())),
                )
                .into_any_element()
        } else {
            search.into_any_element()
        };
        let reset = action("reset", false, VIOLET)
            .child("RESET")
            .on_click(cx.listener(|this, _, _, cx| this.reset_filters(cx)));
        let rarity = checked.rarity_filter().map(|(value, on)| {
            let label = if on { format!("ONLY {}", value.to_uppercase()) } else { "ANY RARITY".to_owned() };
            action("rarity", on, rarity_color(checked.rarity()))
                .child(label)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_rarity(cx)))
        });
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(PAD))
            .pb(px(6.))
            .children(rarity)
            .child(search)
            .child(reset)
    }

    fn footer(&self) -> impl IntoElement {
        // What a divine is worth now: the figures every price above is converted with.
        let rate = |id: &str| self.rates.as_ref().and_then(|r| r.per_divine(id));
        let divine = match (rate("exalted"), rate("chaos")) {
            (Some(ex), Some(chaos)) => format!("1 DIV = {} EX · {} C", amount(ex), amount(chaos)),
            (Some(ex), None) => format!("1 DIV = {} EX", amount(ex)),
            _ => "NO RATES YET".into(),
        };
        // When those figures were fetched, so a stale rate shows.
        let fetched = (!self.rates_clock.is_empty()).then(|| mono(format!("· {}", self.rates_clock)));
        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(PAD))
            .py(px(7.))
            .bg(fill(PANEL))
            .border_t_1()
            .border_color(c(LINE))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(mono(self.league.to_uppercase()).text_color(c(TEXT)))
                    .child(mono(self.clock.clone())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(div().size(px(6.)).rounded(px(1.)).bg(c(currency_color("divine"))))
                    .child(mono(divine).text_color(c(currency_color("divine"))))
                    .children(fetched),
            )
    }
}

/// While a search matches very many or very few, how to get a truer price (the trade
/// guides' way: start with the few modifiers that matter, then add or loosen one at a time).
fn guide(total: u64) -> Option<Div> {
    let text = match total {
        0..5 => "FEW MATCHES — UNTICK A MODIFIER OR LOWER A MIN",
        200.. => "MANY MATCHES — TICK ANOTHER VALUABLE MODIFIER TO NARROW IT",
        _ => return None,
    };
    Some(mono(text).text_size(px(9.)).text_color(c(AMBER)).pt(px(2.)))
}

/// One bar per asking price, in one currency: what counts muted, its cheapest lime, the
/// one nearest the estimate violet, likely bait in warning red or amber (counted all the same).
fn ladder(a: &Appraisal, answer: usize) -> impl IntoElement {
    const HEIGHT: f32 = 30.;
    let top = a.samples.last().map_or(1., |s| s.value).max(f64::MIN_POSITIVE);
    let first_kept = a.samples.iter().position(|s| s.fate == Fate::Kept);
    let counted = |f: Fate| f != Fate::Unpriced;
    let nearest = a
        .samples
        .iter()
        .enumerate()
        .filter(|(_, s)| counted(s.fate))
        .min_by(|x, y| (x.1.value - a.estimate).abs().total_cmp(&(y.1.value - a.estimate).abs()))
        .map(|(i, _)| i);
    let mut bars = div().flex().items_end().gap(px(3.)).h(px(HEIGHT)).mt(px(8.));
    for (i, sample) in a.samples.iter().enumerate() {
        let height = 4. + (HEIGHT - 4.) * (sample.value / top) as f32;
        let color = match sample.fate {
            Fate::Unpriced => LINE,
            _ if Some(i) == nearest => VIOLET,
            Fate::Fixer => WARN,
            Fate::Outlier => AMBER,
            Fate::Kept if Some(i) == first_kept => LIME,
            Fate::Kept => MUTED,
        };
        let delay = 200. + i as f32 * 40.;
        let total = delay + 500.;
        bars = bars.child(
            div()
                .id(("bar", answer * 100 + i))
                .flex_1()
                .max_w(px(36.))
                .rounded_t(px(1.))
                .bg(c(color))
                .hover(|s| s.bg(c(TEXT)))
                .with_animation(
                    ("bar-grow", answer * 100 + i),
                    Animation::new(Duration::from_millis(total as u64)).with_easing(gpui::linear),
                    move |el, d| el.h(px(height * stagger(d, total, delay, 500.))),
                ),
        );
    }
    let short = currency_short(&a.unit);
    let ends = |s: Option<&crate::appraise::Sample>| s.map(|s| format!("{} {short}", amount(s.value))).unwrap_or_default();
    div().flex().flex_col().child(bars).child(
        div()
            .flex()
            .justify_between()
            .pt(px(4.))
            .child(mono(ends(a.samples.first())))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(legend(LIME, "COUNTED"))
                    .child(legend(AMBER, "OUTLIER"))
                    .child(legend(WARN, "FIXER?")),
            )
            .child(mono(ends(a.samples.last()))),
    )
}

fn legend(color: u32, label: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(div().size(px(6.)).rounded(px(1.)).bg(c(color)))
        .child(mono(label.to_owned()).text_size(px(9.)).text_color(c(MUTED)))
}

#[allow(clippy::too_many_arguments)]
fn row(
    i: usize,
    listing: &Listing,
    bulk: bool,
    fate: Fate,
    share: f32,
    answer: usize,
    web: Option<String>,
) -> Stateful<Div> {
    let (price, money) = match &listing.price {
        Some(p) => (amount(p.amount), Some(p.currency.clone())),
        None => ("—".into(), None),
    };
    let second = if bulk {
        listing.stock.map(|s| s.to_string()).unwrap_or_default()
    } else {
        listing.item_level.map(|l| l.to_string()).unwrap_or_default()
    };
    // Why a listing did not count, beside its price.
    let mark = match fate {
        Fate::Fixer => Some(mono("FIXER?").text_size(px(8.5)).text_color(c(WARN))),
        Fate::Outlier => Some(mono("OUTLIER").text_size(px(8.5)).text_color(c(AMBER))),
        Fate::Unpriced if money.is_some() => Some(mono("NO RATE").text_size(px(8.5)).text_color(c(MUTED))),
        _ => None,
    };
    let counted = fate != Fate::Unpriced;
    let dim = |text: String| mono(text).group_hover("listing", |s| s.text_color(hsla(TEXT)));
    div()
        .id(("listing", i))
        .group("listing")
        .relative()
        .flex()
        .items_center()
        .px(px(6.))
        .py(px(5.))
        .border_b_1()
        .border_color(c(LINE))
        .when(i % 2 == 1, |el| el.bg(fill(PANEL)))
        .hover(|s| s.bg(fill(HOVER)))
        .cursor_pointer()
        .on_click(move |_, _, _| {
            if let Some(url) = &web {
                crate::trade::open_in_browser(url);
            }
        })
        .child(dim(format!("{:02}", i + 1)).w(px(22.)))
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(4.))
                        .min_w(px(52.))
                        .child(grotesk(price, 14.).when(!counted, |el| el.text_color(c(DIM))))
                        .children(money.map(|m| {
                            mono(currency_short(&m)).text_size(px(9.)).text_color(c(currency_color(&m)))
                        })),
                )
                // Its price against the dearest shown, in one currency.
                .child(
                    div().h(px(2.)).w(px(48.)).bg(c(LINE)).child(
                        div()
                            .h(px(2.))
                            .bg(c(match fate {
                                Fate::Fixer => WARN,
                                Fate::Outlier => AMBER,
                                _ => MUTED,
                            }))
                            .group_hover("listing", |s| s.bg(c(VIOLET)))
                            .with_animation(
                                ("share", answer * 100 + i),
                                Animation::new(Duration::from_millis(700 + i as u64 * 40))
                                    .with_easing(ease_out_quint()),
                                move |el, d| el.w(relative(share * d)),
                            ),
                    ),
                )
                .children(mark),
        )
        .child(dim(second).w(px(44.)))
        .child(dim(listing.age.map(ago).unwrap_or_default()).w(px(64.)))
        .child(dim(listing.account.clone()).w(px(108.)).overflow_hidden().whitespace_nowrap())
}

fn modifier(
    index: usize,
    stat: &StatRow,
    flips: usize,
    typing: Option<&Typing>,
    cx: &mut Context<PriceWindow>,
) -> Div {
    let on = stat.enabled;
    let tick = div()
        .size(px(20.))
        .flex_none()
        .rounded(px(3.))
        .border_2()
        .border_color(if on { c(VIOLET) } else { c(MUTED) })
        .flex()
        .items_center()
        .justify_center()
        .child(if on {
            div()
                .rounded(px(1.))
                .bg(c(VIOLET))
                .with_animation(
                    ("tick", index * 1000 + flips),
                    Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()),
                    |el, d| el.size(px(12. * d)),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        });

    // Where the roll sits in its tier, as a track with a filled part.
    let roll = match stat.goodness {
        Some(g) => {
            let g = g.clamp(0., 1.) as f32;
            let fill = if g >= 0.8 { LIME } else if g >= 0.4 { AMBER } else { WARN };
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div().relative().w(px(44.)).h(px(3.)).rounded(px(1.)).bg(c(LINE)).child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h(px(3.))
                            .rounded(px(1.))
                            .bg(if on { c(fill) } else { c(MUTED) })
                            .with_animation(
                                ("roll", index * 1000 + flips),
                                Animation::new(Duration::from_millis(800)).with_easing(ease_out_quint()),
                                move |el, d| el.w(relative(g * d)),
                            ),
                    ),
                )
                .child(mono(match stat.range {
                    Some((lo, hi)) if hi > lo => format!("{}–{}", amount(lo), amount(hi)),
                    _ => format!("{}%", (g * 100.).round()),
                }))
        }
        None => div(),
    };

    // The item's own value: clicking it makes it the minimum.
    let own = stat.value;
    let value = div()
        .id(("own", index))
        .flex_none()
        .min_w(px(40.))
        .flex()
        .justify_end()
        .cursor_pointer()
        .child(serif(stat.value.map(amount).unwrap_or_default(), 20.).text_color(if on { c(LIME) } else { c(MUTED) }))
        .hover(|s| s.opacity(0.7))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.edit_bound(index, Bound::Min, BoundEdit::Set(own), cx);
        }));

    // First line: what the stat is; clicking it adds or drops it.
    let head = div()
        .id(("stat", index))
        .flex_1()
        .flex()
        .items_center()
        .gap(px(10.))
        .cursor_pointer()
        .child(tick)
        .child(
            div()
                .flex_1()
                .text_size(px(13.))
                .line_height(px(16.))
                .text_color(if on { c(TEXT) } else { c(DIM) })
                .child(stat_text(&stat.text, stat.value)),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_stat(index, cx)));

    // Second line: its kind and roll on the left, the bounds searched with on the right.
    let mut detail = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .pl(px(30.))
        .child(mono(stat.tag.to_uppercase()).text_size(px(9.)).text_color(c(MUTED)))
        .child(roll)
        .child(div().flex_1());
    if stat.value.is_some() || stat.min.is_some() {
        detail = detail
            .child(stepper(index, Bound::Min, stat.min, on, flips, typed(typing, index, Bound::Min), cx))
            .child(stepper(index, Bound::Max, stat.max, on, flips, typed(typing, index, Bound::Max), cx));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .px(px(6.))
        .py(px(5.))
        .border_b_1()
        .border_color(c(LINE))
        .hover(|s| s.bg(fill(PANEL)))
        .child(div().flex().items_center().gap(px(10.)).child(head).child(value))
        .child(detail)
}

/// The text being typed into this bound, if it is the one being typed into.
fn typed(typing: Option<&Typing>, index: usize, bound: Bound) -> Option<&str> {
    typing.filter(|t| t.index == index && t.bound == bound).map(|t| t.text.as_str())
}

/// `MIN − 374 +`: a click on the number types it; the buttons and the mouse wheel move
/// it; a right-click opens it.
fn stepper(
    index: usize,
    bound: Bound,
    value: Option<f64>,
    on: bool,
    flips: usize,
    typing: Option<&str>,
    cx: &mut Context<PriceWindow>,
) -> impl IntoElement {
    let slot = index * 2 + usize::from(bound == Bound::Max);
    let button = |id: (&'static str, usize), label: &'static str, steps: f64, cx: &mut Context<PriceWindow>| {
        div()
            .id(id)
            .size(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(2.))
            .font_family(MONO)
            .text_size(px(11.))
            .text_color(c(DIM))
            .cursor_pointer()
            .hover(|s| s.bg(c(VIOLET)).text_color(c(INK)))
            .active(|s| s.opacity(0.6))
            .child(label)
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                let steps = if event.modifiers().shift { steps * 10. } else { steps };
                this.edit_bound(index, bound, BoundEdit::Nudge(steps), cx);
            }))
    };
    let shown = match typing {
        Some(text) => text.to_owned(),
        None => value.map(amount).unwrap_or_else(|| "—".into()),
    };
    let mut figure = div()
        .id(("bound", slot))
        .min_w(px(34.))
        .h(px(16.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(2.))
        .border_1()
        .font_family(GROTESK)
        .font_weight(FontWeight::BLACK)
        .text_size(px(12.))
        .cursor(gpui::CursorStyle::IBeam)
        .child(shown);
    figure = if typing.is_some() {
        // Being typed into: lit frame and a blinking caret.
        figure.border_color(c(VIOLET)).bg(fill(HOVER)).text_color(c(TEXT)).child(
            div().ml(px(2.)).w(px(2.)).h(px(11.)).bg(c(VIOLET)).with_animation(
                ("caret", slot),
                Animation::new(Duration::from_millis(1000)).repeat().with_easing(gpui::linear),
                |el, d| el.opacity(if d < 0.55 { 1. } else { 0. }),
            ),
        )
    } else {
        figure
            .border_color(c(LINE))
            .hover(|s| s.border_color(c(VIOLET)))
            .text_color(if on && value.is_some() { c(TEXT) } else { c(MUTED) })
    };
    let figure = figure
        .on_click(cx.listener(move |this, _, window, cx| this.begin_typing(index, bound, window, cx)))
        .on_scroll(cx.listener(move |this, event: &gpui::ScrollEvent, _, cx| {
            let dy = f32::from(event.delta.pixel_delta(px(20.)).y);
            if dy.abs() < 0.5 {
                return;
            }
            let steps = if dy > 0. { 1. } else { -1. } * if event.modifiers.shift { 10. } else { 1. };
            this.edit_bound(index, bound, BoundEdit::Nudge(steps), cx);
            cx.stop_propagation();
        }))
        .on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener(move |this, _, _, cx| this.edit_bound(index, bound, BoundEdit::Set(None), cx)),
        )
        // A short violet flash each time it changes.
        .with_animation(
            ("bound-flash", slot * 1000 + flips),
            Animation::new(Duration::from_millis(350)).with_easing(ease_out_quint()),
            |el, d| el.bg(flash(VIOLET, (1. - d) * 0.35)),
        );
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .child(mono(if bound == Bound::Min { "MIN" } else { "MAX" }).text_size(px(9.)).text_color(c(MUTED)).mr(px(2.)))
        .child(button(("minus", slot), "−", -1., cx))
        .child(figure)
        .child(button(("plus", slot), "+", 1., cx))
}

/// `hex` at `alpha` (0 to 1).
fn flash(hex: u32, alpha: f32) -> Rgba {
    rgba((hex << 8) | (alpha.clamp(0., 1.) * 255.) as u32)
}

/// A violet bar sweeping across while the search runs.
fn scanner(seq: usize) -> impl IntoElement {
    div().mt(px(4.)).h(px(2.)).w_full().bg(c(LINE)).relative().overflow_hidden().child(
        div().absolute().top_0().h_full().w(px(110.)).bg(c(VIOLET)).with_animation(
            ("scan", seq),
            Animation::new(Duration::from_millis(1100)).repeat().with_easing(ease_in_out),
            |el, d| el.left(px(-110. + d * (WIDTH - 2. * PAD + 110.))),
        ),
    )
}

impl Render for PriceWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| this.key(event, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(fill(BG))
            .border_1()
            .border_color(c(LINE))
            .text_color(c(TEXT))
            .font_family(GROTESK)
            .child(self.header(cx))
            .child(
                div()
                    .id("body")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(self.hero())
                    .child(self.appraisal())
                    .child(self.modifiers(cx))
                    .child(self.market())
                    .child(div().h(px(16.))),
            )
            .child(self.footer())
    }
}
