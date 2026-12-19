//! How the craft window looks: the price window's near-black, lime for chances, violet for
//! what can be clicked, warning red for what a currency may destroy. Two columns: on the left
//! the item, its own modifiers (with what may remove them) and the currencies to try; on the
//! right what can be added, with the chance of each. Click a row for every tier.

use std::sync::atomic::Ordering;

use craft::chance::{self, Chance};
use craft::currency::{Currency, Grade, Outcome};
use craft::data::{EssenceTier, Kind};
use craft::item::Rarity;
use craft::other::Fit;
use craft::pool::{Family, Tier};
use craft::{Current, Group, Possible};
use gpui::{Context, Div, FontWeight, IntoElement, ObjectFit, SharedString, Window, div, img, prelude::*, px};

use crate::craft_window::CraftWindow;
use crate::stat_colors::{SOFT, tinted};
use crate::ui::{PAD, amount, grotesk, mono, pill, rarity_color, rise, section, section_in, serif};
use crate::view::{AMBER, BG, DIM, GROTESK, INK, LIME, LINE, MONO, MUTED, OPACITIES, OPACITY, PANEL, TEXT, VIOLET, WARN, c, fill};

/// Width of the left column: the item, its modifiers and the currencies.
const LEFT: f32 = 480.;
/// Width of a currency button: four to a row.
const CHIP: f32 = (LEFT - 2. * PAD - 3. * 4.) / 4.;

/// The game's icon of the item named so, contained in a `w` × `h` slot; empty until fetched.
fn game_icon(name: &str, w: f32, h: f32) -> Div {
    let slot = div().w(px(w)).h(px(h)).flex_none().flex().items_center().justify_center();
    match crate::icons::icon(name) {
        Some(path) => slot.child(img(path).size_full().object_fit(ObjectFit::Contain)),
        None => slot,
    }
}

/// The item whose icon stands for a currency: its grade's orb, or the bone or material the
/// item needs when known.
fn currency_icon(currency: Currency, grade: Grade, outcome: Option<&Outcome>) -> String {
    match currency {
        Currency::Essence => "Essence of the Body".into(),
        Currency::Desecrate => outcome.and_then(|o| o.bone.clone()).unwrap_or_else(|| "Preserved Jawbone".into()),
        Currency::Reforge => outcome.and_then(|o| o.materials.first().cloned()).unwrap_or_else(|| "Bloodvial of Komaki".into()),
        _ => match grade {
            Grade::Greater => format!("Greater {}", currency.name()),
            Grade::Perfect => format!("Perfect {}", currency.name()),
            _ => currency.name().to_owned(),
        },
    }
}

/// A price in divines as the window shows it: `4.3 EX`, `1.2 DIV`.
fn cost(window: &CraftWindow, divines: f64) -> Option<String> {
    let (value, unit) = window.rates.as_ref()?.price(divines)?;
    Some(format!("{} {}", amount(value), unit.to_uppercase()))
}

/// A small outlined button: violet when lit.
fn button(id: (&'static str, usize), lit: bool) -> gpui::Stateful<Div> {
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
        .when(lit, |b| b.bg(c(VIOLET)).border_color(c(VIOLET)).text_color(c(INK)).font_weight(FontWeight::BOLD))
        .when(!lit, |b| b.border_color(c(LINE)).text_color(c(DIM)).hover(|s| s.border_color(c(VIOLET)).text_color(c(TEXT))))
        .active(|s| s.opacity(0.7))
}

/// `12 %`, `≥ 12 %` when some tiers' weights are unknown, `?` when none is known.
fn chance_label(chance: Option<Chance>) -> Option<String> {
    let chance = chance?;
    Some(match chance.chance {
        Some(value) => format!("{}{}", if chance.partial { "≥ " } else { "" }, chance::format(value)),
        None => "?".into(),
    })
}

/// A modifier's text on one line.
/// The game's text on one line: its line breaks fall mid-sentence, or between sentences
/// without a full stop.
fn prose(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !out.is_empty() {
            const GOES_ON: [&str; 14] = ["a", "an", "the", "to", "of", "on", "in", "with", "and", "or", "by", "for", "from", "your"];
            let last = out.rsplit(' ').next().unwrap_or_default().to_lowercase();
            let ends = out.ends_with(['.', '!', '?', ':', ',']) || GOES_ON.contains(&last.as_str());
            let starts_sentence = line.chars().next().is_some_and(char::is_uppercase);
            out.push_str(if starts_sentence && !ends { ". " } else { " " });
        }
        out.push_str(line);
    }
    out
}

/// Prefixes in violet, suffixes in teal: the two sides read apart at a glance.
const PREFIX: u32 = 0xa58cff;
const SUFFIX: u32 = 0x4fd6c0;

fn side_color(kind: Kind) -> u32 {
    if kind == Kind::Prefix { PREFIX } else { SUFFIX }
}

fn one_line(text: &str) -> String {
    text.replace('\n', " / ")
}

/// Lime for the best tiers, amber for the middle, red for the bottom.
fn tier_color(tier: u32, of: usize) -> u32 {
    let of = of.max(1) as f32;
    let rank = (tier as f32 - 1.) / of;
    if tier <= 2 || rank < 0.25 {
        LIME
    } else if rank < 0.6 {
        AMBER
    } else {
        WARN
    }
}

fn short(currency: Currency) -> &'static str {
    match currency {
        Currency::Transmute => "TRA",
        Currency::Aug => "AUG",
        Currency::Regal => "REG",
        Currency::Alch => "ALC",
        Currency::Exalted => "EX",
        Currency::Chaos => "CH",
        Currency::Chance => "CHN",
        Currency::Essence => "ESS",
        Currency::Desecrate => "BONE",
        Currency::Reforge => "REF",
        other => other.short(),
    }
}

/// The chance of one tier: the family's chance with a currency, split by the weights of the
/// tiers that currency can roll. `None` when a weight is unknown.
fn tier_chance(tier: &Tier, family: Chance, rollable: &[Tier]) -> Option<(f64, bool)> {
    let of = family.chance?;
    let weight = rollable.iter().find(|t| t.tier == tier.tier)?.weight?;
    let total: f64 = rollable.iter().filter_map(|t| t.weight).sum();
    (total > 0.).then(|| (of * weight / total, family.partial || rollable.iter().any(|t| t.weight.is_none())))
}

/// Every tier of a family: tier, level, text, and its chance with each currency when known
/// (`odds`: the currency, when several add, its chance for the family, and the tiers it rolls).
fn tier_list(tiers: &[Tier], current: Option<&str>, odds: &[(Option<Currency>, Chance, &[Tier])], can_roll: Option<&[Tier]>) -> Div {
    let mut list = div().flex().flex_col().gap(px(1.)).pl(px(30.)).pr(px(6.)).pt(px(4.)).pb(px(2.));
    for tier in tiers {
        let this = current.is_some_and(|name| name == tier.name);
        let rolls = can_roll.is_none_or(|list| list.iter().any(|t| t.tier == tier.tier));
        let chances: Vec<String> = odds
            .iter()
            .filter_map(|(currency, family, rollable)| {
                let (value, partial) = tier_chance(tier, *family, rollable)?;
                let label = format!("{}{}", if partial { "≥ " } else { "" }, chance::format(value));
                Some(match currency {
                    Some(c) => format!("{} {label}", short(*c)),
                    None => label,
                })
            })
            .collect();
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(4.))
                .when(this, |row| row.bg(fill(PANEL)).border_l_2().border_color(c(VIOLET)))
                .child(mono(format!("T{}", tier.tier)).w(px(22.)).text_color(c(if rolls { tier_color(tier.tier, tiers.len()) } else { MUTED })))
                .child(mono(format!("LV {}", tier.level)).w(px(40.)))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.))
                        .line_height(px(15.))
                        .text_color(c(if rolls { TEXT } else { MUTED }))
                        .child(one_line(&tier.text)),
                )
                .children(chances.into_iter().map(|s| mono(s).text_color(c(LIME)).font_weight(FontWeight::BOLD)))
                .children(this.then(|| mono("◀ YOURS").text_color(c(VIOLET)))),
        );
    }
    list
}

impl CraftWindow {
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pinned = self.pinned.is_some();
        let opacity = OPACITY.load(Ordering::Relaxed);
        let drag = div()
            .id("craft-drag")
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor(gpui::CursorStyle::OpenHand)
            .window_control_area(gpui::WindowControlArea::Drag)
            .child(mono("⠿").text_size(px(12.)).text_color(c(MUTED)))
            .child(div().size(px(7.)).rounded(px(1.)).bg(c(VIOLET)))
            .child(mono("EXILUATOR").text_color(c(TEXT)).font_weight(FontWeight::BOLD))
            .child(div().ml(px(4.)).child(pill("CRAFT", true, VIOLET)));
        let controls = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(mono("◐").text_size(px(12.)).text_color(c(MUTED)).mr(px(1.)))
            .children(OPACITIES.into_iter().enumerate().map(|(n, level)| {
                button(("craft-op", n), opacity == level)
                    .w(px(30.))
                    .px(px(0.))
                    .child(level.to_string())
                    .on_click(cx.listener(move |this, _, _, cx| this.set_opacity(level, cx)))
            }))
            .child(div().w(px(4.)))
            .child(
                button(("craft-pin", 0), pinned)
                    .child(if pinned { "PINNED" } else { "PIN" })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_pin(cx))),
            )
            .child(
                // Its own styles: GPUI allows one hover style per element, and `button` sets one.
                div()
                    .id("craft-close")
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
                    .on_click(cx.listener(|this, _, _, cx| this.hide(cx))),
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

    fn hero(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut hero = div().flex().flex_col().px(px(PAD)).pt(px(14.)).gap(px(4.));
        let Some(a) = &self.analysis else {
            hero = match &self.error {
                Some(error) => hero
                    .child(mono("NOT AN ITEM").text_color(c(WARN)))
                    .child(grotesk("UNKNOWN", 28.).text_color(c(TEXT)))
                    .child(mono(error.clone()).text_color(c(WARN))),
                None => hero.child(mono("HOVER AN ITEM IN GAME")).child(grotesk("PRESS THE CRAFT KEY", 28.).text_color(c(TEXT))),
            };
            return rise(hero, ("craft-hero", self.shows), 0).into_any_element();
        };
        let item = &a.item;
        let rarity = item.rarity.label();
        let tint = rarity_color(rarity);
        let mut label = format!("{} · {}", rarity.to_uppercase(), item.class.to_uppercase());
        if let Some(level) = item.item_level {
            label.push_str(&format!(" · ILVL {level}"));
        }
        let base_name = a.base_name.clone().unwrap_or_else(|| item.base_type.clone());
        let (title, base) = match &item.name {
            Some(name) => (name.clone(), Some(base_name.clone())),
            None => (base_name.clone(), None),
        };
        hero = hero
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().size(px(6.)).rounded(px(1.)).bg(c(tint)))
                    .child(mono(label).text_color(c(tint))),
            )
            .child(grotesk(title.to_uppercase(), 28.).text_color(c(TEXT)))
            .children(base.map(|base| serif(base, 22.).text_color(c(tint))));

        // The base: its defence type and the other bases of its kind.
        let mut facts: Vec<String> = Vec::new();
        if let Some(defence) = &a.defence {
            facts.push(defence.to_uppercase());
        }
        if let Some(this) = a.ladder.iter().find(|b| b.this) {
            facts.push(format!("BASE LV {}", this.level));
        }
        let ladder_open = self.open.contains("ladder");
        if !facts.is_empty() || a.ladder.len() > 1 {
            let mut row = div().flex().flex_wrap().items_center().gap(px(8.)).pt(px(2.)).child(mono(facts.join(" · ")));
            if a.ladder.len() > 1 {
                row = row.child(
                    button(("craft-ladder", 0), ladder_open)
                        .child(format!("{} BASES {}", a.ladder.len(), if ladder_open { "▾" } else { "▸" }))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_open("ladder".into(), cx))),
                );
            }
            hero = hero.child(row);
        }

        // A weapon's damage per second.
        if let Some(dps) = &a.dps {
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_end()
                .gap(px(10.))
                .pt(px(4.))
                .child(serif(amount(dps.total), 26.))
                .child(mono("DPS").pb(px(3.)));
            let parts = [("PHYS", dps.physical), ("ELE", dps.elemental), ("CHAOS", dps.chaos)];
            for (label, value) in parts.into_iter().filter(|(_, v)| *v > 0.) {
                row = row.child(mono(format!("{label} {}", amount(value))).pb(px(3.)).text_color(c(TEXT)));
            }
            if let Some(q20) = dps.physical_at_q20 {
                row = row.child(mono(format!("PHYS AT Q20 {}", amount(q20))).pb(px(3.)).text_color(c(AMBER)));
            }
            hero = hero.child(row);
        }

        let warn = |text: &str| mono(text.to_owned()).text_color(c(AMBER)).pt(px(2.));
        if item.is_simple_copy() {
            hero = hero.child(warn("COPIED WITHOUT ADVANCED DESCRIPTIONS: AFFIX KINDS AND TIERS ARE UNKNOWN"));
        }
        if a.base_name.is_none() && item.rarity != Rarity::Other {
            hero = hero.child(warn("THIS BASE ISN'T IN THE CRAFT DATA"));
        }
        if let Some(locked) = item.locked() {
            hero = hero.child(mono(locked.to_uppercase()).text_color(c(WARN)).pt(px(2.)));
        }

        // The item's icon in a stash-like slot beside its name.
        let slot = div()
            .ml(px(PAD))
            .mt(px(14.))
            .p(px(6.))
            .flex_none()
            .bg(fill(PANEL))
            .border_1()
            .border_color(c(LINE))
            .rounded(px(2.))
            .child(game_icon(&base_name, 76., 112.));
        let mut out = div().flex().flex_col().child(div().flex().items_start().child(slot).child(hero.flex_1().pl(px(16.))));
        if ladder_open {
            let mut list = div().flex().flex_col().gap(px(1.)).px(px(PAD)).pt(px(8.));
            for b in &a.ladder {
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(4.))
                        .when(b.this, |r| r.bg(fill(PANEL)).border_l_2().border_color(c(VIOLET)))
                        .child(game_icon(&b.name, 20., 20.))
                        .child(mono(format!("LV {}", b.level)).w(px(40.)))
                        .child(div().text_size(px(12.)).text_color(c(if b.this { TEXT } else { DIM })).w(px(170.)).child(b.name.clone()))
                        .child(mono(b.stats.clone())),
                );
            }
            out = out.child(list);
        }
        rise(out, ("craft-hero", self.shows), 0).into_any_element()
    }

    /// The currencies to try, each with its grade and omens, and what it does here.
    fn currencies(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (Some(a), Some(shown)) = (&self.analysis, &self.shown) else { return div() };
        if a.base_name.is_none() {
            return div();
        }
        let errors = a.errors();
        let mut bar = div().flex().flex_wrap().gap(px(4.)).px(px(PAD));
        for (n, (currency, error)) in errors.iter().enumerate() {
            let currency = *currency;
            let ticked = self.selection.has(currency);
            let usable = error.is_none();
            let grade = self.selection.currencies.iter().find(|(c, _)| *c == currency).map_or(Grade::Normal, |(_, g)| *g);
            let outcome = shown.picked.iter().find(|p| p.currency == currency).map(|p| &p.outcome);
            let chip = button(("craft-cur", n), ticked && usable)
                .w(px(CHIP))
                .h(px(30.))
                .justify_start()
                .gap(px(6.))
                .pl(px(4.))
                .pr(px(4.))
                .child(game_icon(&currency_icon(currency, grade, outcome), 22., 22.).when(!usable, |i| i.opacity(0.35)))
                .child(currency.short())
                .when(ticked && !usable, |b| b.border_color(c(WARN)).text_color(c(WARN)))
                .when(!ticked && !usable, |b| b.text_color(c(MUTED)))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_currency(currency, cx)));
            bar = bar.child(chip);
        }
        let actions = div()
            .flex()
            .gap(px(4.))
            .px(px(PAD))
            .pt(px(6.))
            .child(button(("craft-reset", 0), false).child("BASIC ORBS").on_click(cx.listener(|this, _, _, cx| this.reset(cx))))
            .child(button(("craft-none", 0), false).child("NONE · ALL ODDS").on_click(cx.listener(|this, _, _, cx| this.clear(cx))));

        // One block per ticked currency.
        let mut blocks = div().flex().flex_col().gap(px(10.)).px(px(PAD)).pt(px(10.));
        for (n, picked) in shown.picked.iter().enumerate() {
            let currency = picked.currency;
            let out = &picked.outcome;
            let mut block = div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .pl(px(8.))
                .border_l_2()
                .border_color(c(if out.error.is_some() || out.destructive { WARN } else { VIOLET }));
            let mut title = div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(4.))
                .child(game_icon(&currency_icon(currency, picked.grade, Some(out)), 26., 26.))
                .child(mono(currency.name().to_uppercase()).text_color(c(TEXT)).font_weight(FontWeight::BOLD).mr(px(4.)));
            let grades = a.grades(currency);
            if grades.len() > 1 {
                for (g, def) in grades.iter().enumerate() {
                    let grade = def.grade;
                    let items = currency.grade_items(grade, a.class.as_deref());
                    // Materials and bones go by their own names; orbs by their grade.
                    let label = if matches!(currency, Currency::Reforge | Currency::Desecrate) && !items.is_empty() {
                        items.join(" / ")
                    } else {
                        def.label.to_owned()
                    };
                    title = title.child(
                        button(("craft-grade", n * 10 + g), picked.grade == grade)
                            .h(px(24.))
                            .pl(px(2.))
                            .children(items.first().map(|item| game_icon(item, 20., 20.)))
                            .child(label.to_uppercase())
                            .on_click(cx.listener(move |this, _, _, cx| this.set_grade(currency, grade, cx))),
                    );
                }
            }
            block = block.child(title);
            let mut limits = Vec::new();
            if let Some(def) = currency.grade_def(picked.grade) {
                if def.min_level > 0 {
                    limits.push(format!("MODIFIERS OF LEVEL {}+", def.min_level));
                }
                if let Some(max) = def.max_item_level {
                    limits.push(format!("ITEMS UP TO LEVEL {max}"));
                }
                if !def.tip.is_empty() {
                    limits.push(def.tip.to_uppercase());
                }
            }
            block = block.child(mono(if limits.is_empty() { currency.effect().to_uppercase() } else { limits.join(" · ") }));

            // Its omens.
            let omens = a.omens(currency);
            if !omens.is_empty() {
                let mut row = div().flex().flex_wrap().gap(px(4.));
                for (o, (name, _)) in omens.iter().enumerate() {
                    let on = self.selection.omens.iter().any(|x| x == name);
                    let label = name.trim_start_matches("Omen of ").to_uppercase();
                    let price = self.price_of(name).and_then(|p| cost(self, p));
                    let name = (*name).to_owned();
                    row = row.child(
                        button(("craft-omen", n * 20 + o), false)
                            .h(px(24.))
                            .pl(px(2.))
                            .when(on, |b| b.bg(c(AMBER)).border_color(c(AMBER)).text_color(c(INK)).font_weight(FontWeight::BOLD))
                            .child(game_icon(&name, 20., 20.))
                            .child(label)
                            .children(price.map(|p| {
                                div().pl(px(4.)).border_l_1().border_color(c(if on { INK } else { LINE })).opacity(0.8).child(p)
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_omen(&name, cx))),
                    );
                }
                block = block.child(row);
                for (name, effect) in omens.iter().filter(|(name, _)| self.selection.omens.iter().any(|x| x == name)) {
                    block = block.child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(15.))
                            .text_color(c(AMBER))
                            .child(format!("{}: {effect}", name.trim_start_matches("Omen of "))),
                    );
                }
            }

            // What one use costs: the orb (or bone, or material) and the omens it uses up.
            if out.error.is_none()
                && let Some(try_cost) = self.try_cost(currency, picked.grade)
            {
                let mut parts = Vec::new();
                if let Some(item) = try_cost.item {
                    parts.push(format!("ORB {}", cost(self, item).unwrap_or_default()));
                }
                for (omen, price) in &try_cost.omens {
                    let short = omen.trim_start_matches("Omen of ").to_uppercase();
                    parts.push(match price.and_then(|p| cost(self, p)) {
                        Some(p) => format!("{short} {p}"),
                        None => format!("{short} NOT LISTED"),
                    });
                }
                let total = try_cost.total().and_then(|t| cost(self, t));
                if total.is_some() || !parts.is_empty() {
                    block = block.child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(8.))
                            .child(mono("PER USE"))
                            .child(serif(total.unwrap_or_else(|| "?".into()), 18.).text_color(c(LIME)))
                            .when(parts.len() > 1, |d| d.child(mono(parts.join(" + ")))),
                    );
                }
            }

            let line = |text: &str, color: u32| div().text_size(px(13.)).line_height(px(16.)).text_color(c(color)).child(text.to_owned());
            if let Some(error) = &out.error {
                block = block.child(line(error, WARN));
            }
            if let Some(bone) = &out.bone {
                block = block.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(game_icon(bone, 22., 22.))
                        .child(mono(format!("USE A {}", bone.to_uppercase())).text_color(c(AMBER))),
                );
            }
            if !out.materials.is_empty() {
                let mut row = div().flex().items_center().gap(px(6.));
                for material in &out.materials {
                    row = row.child(game_icon(material, 22., 22.));
                }
                block = block.child(row.child(mono(format!("USE {}", out.materials.join(" OR ").to_uppercase())).text_color(c(AMBER))));
            }
            if let Some(info) = &out.info {
                block = block.child(line(info, TEXT));
            }
            if !out.uniques.is_empty() {
                // Orb of Chance: the uniques it can give, two to a row.
                let mut grid = div().flex().flex_wrap().gap(px(4.));
                for unique in &out.uniques {
                    grid = grid.child(
                        div()
                            .w(px((LEFT - 2. * PAD - 12. - 4.) / 2.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(game_icon(unique, 24., 24.))
                            .child(div().text_size(px(13.)).text_color(c(AMBER)).child(unique.clone())),
                    );
                }
                block = block.child(grid);
            }
            if let Some(removal) = &out.removal {
                block = block.child(line(removal, WARN));
            }
            if let Some(note) = &out.note {
                block = block.child(line(note, DIM));
            }
            blocks = blocks.child(block);
        }
        let note = match self.selection.currencies.len() {
            0 => "NONE TICKED".to_owned(),
            n => format!("{n} TICKED"),
        };
        let mut out = div()
            .child(section("03", "CURRENCY", note, self.shows * 16 + 3))
            .child(bar)
            .child(actions)
            .child(blocks);
        if shown.none_applies {
            out = out.child(mono("NONE OF THE TICKED CURRENCIES WORKS ON THIS ITEM").text_color(c(WARN)).px(px(PAD)).pt(px(8.)));
        }
        out
    }

    /// One of the item's own modifiers.
    fn current(&self, current: &Current, cx: &mut Context<Self>) -> impl IntoElement {
        let key = format!("mod{}", current.index);
        let open = self.open.contains(&key);
        let tier = current.m.tier;
        let of = current.tiers.as_ref().map_or(0, Vec::len);
        let badge = mono(tier.map_or("T?".into(), |t| format!("T{t}")))
            .w(px(22.))
            .font_weight(FontWeight::BOLD)
            .text_color(c(tier.map_or(DIM, |t| tier_color(t, of))));
        let mut tags = Vec::new();
        if current.m.is_fractured() {
            tags.push(("FRACTURED", VIOLET));
        }
        if current.m.is_desecrated() {
            tags.push(("DESECRATED", AMBER));
        }
        let mut right = div().flex().flex_col().items_end().gap(px(1.));
        for (currency, chance) in &current.removed_by {
            let text = match chance {
                Some(chance) => format!("{} −{}", short(*currency), chance::format(*chance)),
                None => format!("{} MAY GO", short(*currency)),
            };
            right = right.child(mono(text).text_color(c(WARN)));
        }
        if let Some(chance) = current.fracture {
            right = right.child(mono(format!("FRACTURE {}", chance::format(chance))).text_color(c(VIOLET)));
        }
        let removed = !current.removed_by.is_empty();
        let mut detail = div().flex().flex_wrap().items_center().gap(px(8.)).pl(px(32.));
        if let Some(name) = &current.m.name {
            detail = detail.child(mono(name.to_uppercase()));
        }
        if let Some(level) = current.level {
            detail = detail.child(mono(format!("LV {level}")));
        }
        if of > 0 {
            detail = detail.child(mono(format!("OF {of} TIERS {}", if open { "▾" } else { "▸" })).text_color(c(VIOLET)));
        }
        for (tag, color) in tags {
            detail = detail.child(mono(tag).text_color(c(color)));
        }
        let index = current.index;
        let mut row = div()
            .id(("craft-mod", index))
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(6.))
            .py(px(6.))
            .border_b_1()
            .border_color(c(LINE))
            .cursor_pointer()
            .hover(|s| s.bg(fill(PANEL)))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(format!("mod{index}"), cx)))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(badge)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(14.))
                            .line_height(px(18.))
                            .text_color(c(if removed { WARN } else { SOFT }))
                            .child(tinted(current.m.lines.join(" / "))),
                    )
                    .child(right),
            )
            .child(detail);
        if open && let Some(tiers) = &current.tiers {
            row = row.child(tier_list(tiers, current.m.name.as_deref(), &[], None));
        }
        row
    }

    /// A modifier that can be added.
    fn possible(&self, side: usize, n: usize, p: &Possible, cx: &mut Context<Self>) -> impl IntoElement {
        let family: &Family = &p.family;
        let key = format!("pos{side}:{}", family.family);
        let open = self.open.contains(&key);
        let chance = chance_label(p.chance);
        let mut right = div().flex().flex_col().items_end().min_w(px(60.));
        match &chance {
            Some(label) => right = right.child(serif(label.clone(), 22.).text_color(c(if label == "?" { DIM } else { LIME }))),
            None => {
                for (currency, chance) in &p.chances_by {
                    if let Some(label) = chance_label(*chance) {
                        right = right.child(mono(format!("{} {label}", short(*currency))).text_color(c(LIME)));
                    }
                }
            }
        }
        let mut detail = div().flex().items_center().flex_wrap().gap(px(8.)).pl(px(4.));
        let target_key = family.key();
        let targeted = self.targets.contains(&target_key);
        detail = detail.child(
            div()
                .id(("craft-target", side * 10_000 + n))
                .px(px(5.))
                .h(px(16.))
                .flex()
                .items_center()
                .rounded(px(3.))
                .border_1()
                .border_color(c(if targeted { AMBER } else { LINE }))
                .when(targeted, |d| d.bg(c(AMBER)).text_color(c(INK)))
                .hover(|s| s.border_color(c(AMBER)))
                .child(mono(if targeted { "★ TARGET" } else { "☆ TARGET" }).when(targeted, |m| m.text_color(c(INK))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_target(target_key.clone(), cx);
                })),
        );
        detail = detail.child(mono(family.span()).text_color(c(TEXT)));
        if let (Some(best), Some(worst)) = (family.tiers.first(), family.tiers.last()) {
            detail = detail.child(mono(if best.level == worst.level {
                format!("LV {}", best.level)
            } else {
                format!("LV {}–{}", worst.level, best.level)
            }));
        }
        if family.abyssal {
            detail = detail.child(mono(format!("◆ {}", family.lord.as_deref().unwrap_or("ABYSSAL").to_uppercase())).text_color(c(AMBER)));
        }
        if p.by.len() > 1 || (p.by.len() == 1 && self.selection.currencies.len() > 1) {
            let by: Vec<&str> = p.by.iter().map(|(c, _)| short(*c)).collect();
            detail = detail.child(mono(format!("BY {}", by.join("·"))).text_color(c(VIOLET)));
        }
        detail = detail.child(mono(if open { "▾" } else { "▸" }).text_color(c(VIOLET)));
        let mut row = div()
            .id(("craft-pos", side * 10_000 + n))
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(6.))
            .py(px(5.))
            .border_b_1()
            .border_color(c(LINE))
            .cursor_pointer()
            .hover(|s| s.bg(fill(PANEL)))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(key.clone(), cx)))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(div().flex_1().min_w(px(0.)).text_size(px(14.)).line_height(px(18.)).text_color(c(SOFT)).child(tinted(one_line(family.text()))))
                    .child(right),
            )
            .child(detail);
        if open {
            // One chance per tier, or one per adding currency when several add.
            let odds: Vec<(Option<Currency>, Chance, &[Tier])> = match p.chance {
                Some(chance) => vec![(None, chance, family.tiers.as_slice())],
                None => p
                    .chances_by
                    .iter()
                    .filter_map(|(currency, chance)| {
                        let tiers = &p.by.iter().find(|(c, _)| c == currency)?.1;
                        Some((Some(*currency), (*chance)?, tiers.as_slice()))
                    })
                    .collect(),
            };
            row = row.child(tier_list(&family.all_tiers, None, &odds, Some(&family.tiers)));
            for (currency, tiers) in p.by.iter().filter(|_| p.by.len() > 1) {
                row = row.child(mono(format!("{}: {}", currency.name().to_uppercase(), craft::pool::span(tiers))).pl(px(30.)));
            }
        }
        row
    }

    /// The item's own modifiers of one side.
    fn own(&self, number: &str, side: usize, group: &Group, cx: &mut Context<Self>) -> impl IntoElement {
        let title = if group.kind == Kind::Prefix { "PREFIXES" } else { "SUFFIXES" };
        let note = format!("{} OF {}", group.used, group.max);
        let mut list = div().flex().flex_col().px(px(PAD));
        for (n, current) in group.current.iter().enumerate() {
            list = list.child(rise(div().child(self.current(current, cx)), ("craft-cur-row", self.shows * 100 + side * 10 + n), 60 + n as u64 * 30));
        }
        if group.current.is_empty() {
            list = list.child(mono(format!("NO {title}")).py(px(4.)).px(px(6.)).text_color(c(MUTED)));
        }
        let color = side_color(group.kind);
        div()
            .child(section_in(number, title, note, self.shows * 16 + 1 + side, color))
            .child(div().pl(px(PAD)).pr(px(PAD)).child(list.px(px(0.)).border_l_2().border_color(c(color)).ml(px(0.))))
    }

    /// What can be added on one side, with the chances.
    fn can_add(&self, number: &str, side: usize, group: &Group, cx: &mut Context<Self>) -> impl IntoElement {
        let side_name = if group.kind == Kind::Prefix { "PREFIX" } else { "SUFFIX" };
        let Some(possible) = &group.possible else {
            return div()
                .child(section_in(number, side_name, format!("{} OF {}", group.used, group.max), self.shows * 16 + 4 + side, side_color(group.kind)))
                .child(mono("NOTHING THE TICKED CURRENCIES CAN ADD HERE").px(px(PAD + 6.)).py(px(4.)).text_color(c(MUTED)));
        };
        let title = format!("{side_name} · {}", group.title);
        let mut list = div().flex().flex_col().px(px(PAD));
        for (n, p) in possible.iter().enumerate() {
            list = list.child(self.possible(side, n, p, cx));
        }
        let color = side_color(group.kind);
        div()
            .child(section_in(number, &title, format!("{} MODIFIERS", possible.len()), self.shows * 16 + 4 + side, color))
            .when(group.destructive, |d| d.child(mono("REPLACES ONE OF YOUR MODIFIERS").text_color(c(WARN)).px(px(PAD + 6.)).pb(px(4.))))
            .child(div().pl(px(PAD)).pr(px(PAD)).child(list.px(px(0.)).border_l_2().border_color(c(color))))
    }

    fn extras(&self) -> impl IntoElement {
        let Some(shown) = &self.shown else { return div() };
        let mut out = div();
        if !shown.enchants.is_empty() {
            let mut list = div().flex().flex_col().px(px(PAD));
            for family in &shown.enchants {
                list = list.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .px(px(6.))
                        .py(px(4.))
                        .border_b_1()
                        .border_color(c(LINE))
                        .child(div().flex_1().min_w(px(0.)).text_size(px(13.)).text_color(c(SOFT)).child(tinted(one_line(family.text()))))
                        .child(mono(family.span())),
                );
            }
            out = out.child(section("06", "VAAL ENCHANTMENTS", format!("{} POSSIBLE", shown.enchants.len()), self.shows * 16 + 6)).child(list);
        }
        out
    }

    /// Every essence for this kind of item, by kind, with all its tiers: the ones that can't be
    /// used now dimmed, with why.
    fn essences(&self) -> impl IntoElement {
        let Some(a) = &self.analysis else { return div() };
        let mut families = a.essence_families();
        if families.is_empty() {
            return div();
        }
        // The kinds that work now first.
        families.sort_by_key(|f| f.tiers.iter().all(|t| t.why_not.is_some()));
        let all: Vec<&craft::EssenceUse> = families.iter().flat_map(|f| &f.tiers).collect();
        let usable = all.iter().filter(|t| t.why_not.is_none()).count();
        let mut reasons: Vec<&str> = Vec::new();
        for why in all.iter().filter_map(|t| t.why_not.as_deref()) {
            if !reasons.contains(&why) {
                reasons.push(why);
            }
        }
        let mut list = div().flex().flex_col().px(px(PAD));
        for family in &families {
            let top = family.tiers.last().map(|t| t.option.name.as_str()).unwrap_or_default();
            let kind = family.tiers.iter().find_map(|t| t.option.kind);
            let mut block = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(6.))
                .py(px(5.))
                .border_b_1()
                .border_color(c(LINE))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(game_icon(top, 26., 26.))
                        .child(div().flex_1().text_size(px(14.)).text_color(c(AMBER)).child(format!("Essence of {}", family.name)))
                        .children(kind.map(|k| mono(k.label().to_uppercase()).text_color(c(side_color(k))))),
                );
            for tier in &family.tiers {
                let label = match tier.option.tier {
                    EssenceTier::Lesser => "LESSER",
                    EssenceTier::Normal => "ESSENCE",
                    EssenceTier::Greater => "GREATER",
                    EssenceTier::Perfect => "PERFECT",
                    EssenceTier::Corrupted => "CORRUPTED",
                };
                let off = tier.why_not.is_some();
                block = block.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pl(px(4.))
                        .when(off, |d| d.opacity(0.45))
                        .child(game_icon(&tier.option.name, 18., 18.))
                        .child(mono(label).w(px(70.)).text_color(c(if off { MUTED } else { VIOLET })))
                        .child(div().flex_1().min_w(px(0.)).text_size(px(13.)).line_height(px(16.)).text_color(c(SOFT)).child(tinted(tier.option.text.clone()))),
                );
            }
            list = list.child(block);
        }
        let mut out = div().child(section("07", "ESSENCES", format!("{usable} OF {} USABLE NOW", all.len()), self.shows * 16 + 7));
        if !reasons.is_empty() {
            out = out.child(mono(format!("DIMMED: {}", reasons.join(" · ").to_uppercase())).px(px(PAD)).pb(px(4.)));
        }
        out.child(list)
    }

    /// The modifiers picked as targets, and the odds of getting them with each ticked currency.
    fn targets(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shown) = &self.shown else { return div() };
        if self.targets.is_empty() {
            return div();
        }
        let mut list = div().flex().flex_col().gap(px(2.)).px(px(PAD));
        for key in &self.targets {
            let text = shown
                .groups
                .iter()
                .flat_map(|g| g.possible.iter().flatten())
                .find(|p| p.family.key() == *key)
                .map(|p| one_line(p.family.text()));
            let owned = key.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("craft-target-{}-{}", key.kind.label(), key.family)))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .py(px(3.))
                    .border_l_2()
                    .border_color(c(side_color(key.kind)))
                    .cursor_pointer()
                    .hover(|s| s.bg(fill(PANEL)))
                    .child(mono("★").text_color(c(AMBER)))
                    .child(div().flex_1().text_size(px(13.)).text_color(c(SOFT)).child(tinted(text.unwrap_or_else(|| "(not possible with what is ticked)".into()))))
                    .child(mono("✕"))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_target(owned.clone(), cx))),
            );
        }
        let odds = shown.target_odds(&self.targets);
        let mut rows = div().flex().flex_col().gap(px(6.)).px(px(PAD)).pt(px(8.));
        if odds.is_empty() {
            rows = rows.child(mono("NO TICKED CURRENCY CAN ADD THESE").text_color(c(WARN)));
        }
        let pct = |x: f64| chance::format(x);
        for o in &odds {
            let many = self.targets.len() > 1;
            let mut line = div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(10.))
                .child(game_icon(&currency_icon(o.currency, self.selection.grade_of(o.currency), None), 26., 26.))
                .child(mono(o.currency.short()).text_color(c(TEXT)).font_weight(FontWeight::BOLD).w(px(80.)))
                .child(serif(pct(o.per_use), 24.).text_color(c(LIME)))
                .child(mono(if many { "ONE OF THEM PER USE" } else { "PER USE" }));
            if o.uses.is_finite() && o.per_use > 0. {
                let uses = (o.uses.ceil() as u64).max(1);
                line = line.child(mono(format!("≈ {uses} USES")).text_color(c(AMBER)));
                // Roughly what those uses cost, with the omens ticked for each.
                let spent = self
                    .try_cost(o.currency, self.selection.grade_of(o.currency))
                    .and_then(|t| t.total())
                    .and_then(|t| cost(self, t * o.uses.max(1.)));
                if let Some(spent) = spent {
                    line = line.child(mono(format!("≈ {spent} IN ALL")).text_color(c(LIME)));
                }
            }
            let mut block = div().flex().flex_col().gap(px(2.)).child(line);
            if let Some(all) = o.all_in_a_row {
                block = block.child(
                    div()
                        .pl(px(36.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(serif(pct(all), 18.).text_color(c(LIME)))
                        .child(mono(format!("ALL {} IN THE NEXT {} USES", self.targets.len(), self.targets.len())))
                        .when(all > 0., |d| d.child(mono(format!("· 1 IN {}", (1. / all).round() as u64)).text_color(c(AMBER)))),
                );
            }
            if o.no_room {
                block = block.child(mono("NOT ENOUGH FREE SLOTS FOR THEM ALL").text_color(c(WARN)).pl(px(36.)));
            }
            if o.partial {
                block = block.child(mono("SOME WEIGHTS UNKNOWN: ROUGH").text_color(c(DIM)).pl(px(36.)));
            }
            rows = rows.child(block);
        }
        div()
            .pb(px(6.))
            .child(section_in("★", "TARGETS", format!("{} PICKED", self.targets.len()), self.shows * 16 + 10, AMBER))
            .child(list)
            .child(rows)
            .child(
                div().px(px(PAD)).pt(px(8.)).child(
                    button(("craft-target-clear", 0), false).child("CLEAR TARGETS").on_click(cx.listener(|this, _, _, cx| {
                        this.targets.clear();
                        cx.notify();
                    })),
                ),
            )
    }

    /// Every other currency for this kind of item: quality, catalysts, sockets, fluxes,
    /// alloys, the Mirror… Those that can't be used as the item is now are folded away.
    fn other_currencies(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(a) = &self.analysis else { return div() };
        if a.other.is_empty() {
            return div();
        }
        let usable = a.other.iter().filter(|u| !matches!(u.fit, Fit::NotNow(_))).count();
        let folded = a.other.len() - usable;
        let all = self.open.contains("other-all");
        let mut list = div().flex().flex_col().px(px(PAD));
        for u in a.other.iter().filter(|u| all || !matches!(u.fit, Fit::NotNow(_))) {
            let (why, color) = match &u.fit {
                Fit::Yes(why) => (why.clone(), VIOLET),
                Fit::Maybe(why) => (Some(why.clone()), DIM),
                Fit::NotNow(why) => (Some(why.clone()), WARN),
            };
            let off = matches!(u.fit, Fit::NotNow(_));
            list = list.child(
                div()
                    .flex()
                    .gap(px(10.))
                    .px(px(6.))
                    .py(px(5.))
                    .border_b_1()
                    .border_color(c(LINE))
                    .when(off, |d| d.opacity(0.55))
                    .child(game_icon(&u.currency.name, 30., 30.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(14.)).text_color(c(if off { MUTED } else { AMBER })).child(u.currency.name.clone()))
                            .child(div().text_size(px(13.)).line_height(px(16.)).text_color(c(SOFT)).child(tinted(prose(&u.currency.text))))
                            .children(why.map(|why| div().text_size(px(12.)).line_height(px(15.)).text_color(c(color)).child(why))),
                    ),
            );
        }
        let mut out = div()
            .child(section("08", "OTHER CURRENCY", format!("{usable} USABLE"), self.shows * 16 + 8))
            .child(list);
        if folded > 0 {
            let label = if all { "HIDE THE ONES THAT DON'T WORK NOW".to_owned() } else { format!("{folded} MORE FOR THIS KIND OF ITEM, NOT USABLE NOW") };
            out = out.child(
                div().px(px(PAD)).pt(px(6.)).child(
                    button(("craft-other-all", 0), all).child(label).on_click(cx.listener(|this, _, _, cx| this.toggle_open("other-all".into(), cx))),
                ),
            );
        }
        out
    }

    /// What can go in the item's Augment Sockets, by kind.
    fn socketables(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(a) = &self.analysis else { return div() };
        if a.augments.is_empty() {
            return div();
        }
        let mut kinds: Vec<&str> = Vec::new();
        for u in &a.augments {
            if !kinds.contains(&u.augment.kind.as_str()) {
                kinds.push(&u.augment.kind);
            }
        }
        let mut bar = div().flex().flex_wrap().gap(px(4.)).px(px(PAD)).pb(px(6.));
        for (n, kind) in kinds.iter().enumerate() {
            let count = a.augments.iter().filter(|u| u.augment.kind == *kind).count();
            let owned = (*kind).to_owned();
            bar = bar.child(
                button(("craft-aug-kind", n), self.augment_kind == *kind)
                    .child(format!("{} · {count}", kind.to_uppercase()))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_augment_kind(owned.clone(), cx))),
            );
        }
        let mut list = div().flex().flex_col().px(px(PAD));
        for u in a.augments.iter().filter(|u| u.augment.kind == self.augment_kind) {
            let mut side = div().w(px(150.)).flex().flex_col().child(div().text_size(px(13.)).text_color(c(AMBER)).child(u.augment.name.clone()));
            let mut meta = vec![format!("LV {}", u.augment.level)];
            if let Some(limit) = &u.augment.limit {
                meta.push(limit.to_uppercase());
            }
            side = side.child(mono(meta.join(" · ")));
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(6.))
                    .py(px(4.))
                    .border_b_1()
                    .border_color(c(LINE))
                    .child(game_icon(&u.augment.name, 28., 28.))
                    .child(side)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.)).line_height(px(16.)).text_color(c(SOFT)).child(tinted(prose(u.text))))
                            .children(u.bonded.map(|b| {
                                div().text_size(px(12.)).line_height(px(15.)).text_color(c(DIM)).child(tinted(format!("Bonded: {}", prose(b))))
                            })),
                    ),
            );
        }
        let sockets = a.item.sockets;
        let note = if sockets > 0 { format!("{sockets} SOCKET{}", if sockets == 1 { "" } else { "S" }) } else { "NO SOCKETS YET".into() };
        div().child(section("09", "SOCKETABLES", note, self.shows * 16 + 9)).child(bar).child(list)
    }

    fn notes(&self) -> impl IntoElement {
        let Some(shown) = &self.shown else { return div() };
        let mut notes = div().flex().flex_col().gap(px(3.)).px(px(PAD + 6.)).pt(px(10.));
        for note in &shown.chance_notes {
            notes = notes.child(div().text_size(px(12.)).line_height(px(15.)).text_color(c(DIM)).child(note.clone()));
        }
        notes
    }

    fn footer(&self) -> impl IntoElement {
        let data = self.analysis.as_ref().map(|a| a.data).or_else(|| craft::data::Data::get().ok());
        let (version, date) = data.map_or((String::new(), String::new()), |d| (d.game_version.clone(), d.generated_at.get(..10).unwrap_or_default().to_owned()));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(PAD))
            .py(px(7.))
            .bg(fill(PANEL))
            .border_t_1()
            .border_color(c(LINE))
            .child(mono(format!("POE2 {version} · DATA {date}")).text_color(c(TEXT)))
            .child(mono("CLICK A ROW FOR ITS TIERS · WEIGHTS: POE2DB"))
    }
}

impl Render for CraftWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown.clone();
        // Left: the item, its modifiers, the currencies.
        let mut left = div()
            .id("craft-left")
            .w(px(LEFT))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(self.hero(cx));
        if let Some(shown) = &shown {
            for (side, group) in shown.groups.iter().enumerate() {
                left = left.child(self.own(if side == 0 { "01" } else { "02" }, side, group, cx));
            }
        }
        left = left.child(self.currencies(cx)).child(self.notes()).child(div().h(px(16.)));
        // Right: what can roll.
        let mut right = div().id("craft-right").flex_1().h_full().overflow_y_scroll().track_scroll(&self.scroll_right);
        match &shown {
            Some(shown) => {
                right = right.child(self.targets(cx));
                for (side, group) in shown.groups.iter().enumerate() {
                    right = right.child(self.can_add(if side == 0 { "04" } else { "05" }, side, group, cx));
                }
                right = right.child(self.extras()).child(self.essences()).child(self.other_currencies(cx)).child(self.socketables(cx));
            }
            None => right = right.child(mono("WHAT CAN ROLL SHOWS HERE").px(px(PAD)).pt(px(20.)).text_color(c(MUTED))),
        }
        right = right.child(div().h(px(16.)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(fill(BG))
            .border_1()
            .border_color(c(LINE))
            .text_color(c(TEXT))
            .font_family(GROTESK)
            .child(self.header(cx))
            .child(div().flex_1().min_h(px(0.)).flex().child(left).child(div().w(px(1.)).h_full().bg(c(LINE))).child(right))
            .child(self.footer())
    }
}
