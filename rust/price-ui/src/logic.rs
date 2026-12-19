//! The price-check logic, from the ported crates: item text in, search bodies out.

use std::borrow::Cow;
use std::path::PathBuf;

use anyhow::{Context as _, Result, anyhow};
use serde_json::{Value, json};

/// How recent a listing must be to count, as the trade site names it.
pub const LISTED_WITHIN: &str = "1week";

pub struct Logic {
    parser: poe_parser::Data,
    filters: poe_filters::Data,
    trade: poe_trade::Data,
    config: Value,
}

/// The game data the logic needs, built into the exe so it runs from anywhere. Setting
/// `POEPRICECHECK_DATA` to a `renderer/public/data` folder reads that instead, to try new
/// data without a rebuild.
pub(crate) mod builtin {
    pub const ITEMS: &str = include_str!("../../../renderer/public/data/en/items.ndjson");
    pub const STATS: &str = include_str!("../../../renderer/public/data/en/stats.ndjson");
    pub const STRINGS: &str = include_str!("../../../renderer/public/data/en/client_strings.json");
    pub const ITEM_DROP: &str = include_str!("../../../renderer/public/data/item-drop.json");
    pub const PATRONS: &str = include_str!("../../../renderer/public/data/patrons.json");
}

/// A data file, from `POEPRICECHECK_DATA` when it is set, else the built-in copy.
fn data(name: &str, builtin: &'static str) -> Result<Cow<'static, str>> {
    match std::env::var_os("POEPRICECHECK_DATA") {
        Some(dir) => {
            let path = PathBuf::from(dir).join(name);
            std::fs::read_to_string(&path)
                .map(Cow::Owned)
                .with_context(|| format!("reading {}", path.display()))
        }
        None => Ok(Cow::Borrowed(builtin)),
    }
}

impl Logic {
    pub fn load(trade_stats: &str, trade_items: &str) -> Result<Logic> {
        let items = data("en/items.ndjson", builtin::ITEMS)?;
        let stats = data("en/stats.ndjson", builtin::STATS)?;
        let strings = data("en/client_strings.json", builtin::STRINGS)?;
        let item_drop = data("item-drop.json", builtin::ITEM_DROP)?;
        let patrons = data("patrons.json", builtin::PATRONS)?;
        macro_rules! sources {
            ($krate:ident) => {
                $krate::Sources {
                    items_ndjson: &items,
                    stats_ndjson: &stats,
                    client_strings_json: &strings,
                    client_strings_ref_json: &strings,
                    item_drop_json: &item_drop,
                    patrons_json: &patrons,
                    trade_stats_json: trade_stats,
                    trade_items_json: trade_items,
                }
            };
        }
        let err = |e: String| anyhow!(e);
        Ok(Logic {
            parser: poe_parser::Data::new(&sources!(poe_parser)).map_err(err)?,
            filters: poe_filters::Data::new(&sources!(poe_filters)).map_err(err)?,
            trade: poe_trade::Data::new(&sources!(poe_trade)).map_err(err)?,
            config: json!({
                "language": "en",
                "realm": "pc-ggg",
                "preferredTradeSite": "default",
                "widgets": [{
                    "wmId": 2,
                    "wmType": "price-check",
                    "savedAugments": {},
                    "searchStatRange": 10,
                    "apiLatencySeconds": 2,
                }],
            }),
        })
    }

    /// The parsed item and its filter presets, with the one the original opens on.
    pub fn check(&self, clipboard: &str, league: &str) -> Result<Checked> {
        let mut parsed = poe_parser::parse_item(&self.parser, &self.config, clipboard);
        let item = match parsed.get_mut("ok") {
            Some(item) => item.take(),
            None => {
                let err = parsed.get("err").and_then(Value::as_str).unwrap_or("unknown item");
                return Err(anyhow!("{err}"));
            }
        };
        let opts = json!({
            "league": league,
            "currency": null,
            "listingType": "securable",
            "collapseListings": "app",
            "activateStockFilter": false,
            "useEn": false,
            "searchStatRange": 10,
            "defaultAllSelected": false,
        });
        let created = poe_filters::create_presets(&self.filters, &self.config, &item, &opts)
            .map_err(|e| anyhow!(e))?;
        let mut presets: Vec<Value> = created
            .get("presets")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        // Only what was listed lately: old listings from before the release are stale.
        for preset in &mut presets {
            if let Some(trade) = preset["filters"]["trade"].as_object_mut() {
                trade.insert("listed".into(), Value::from(LISTED_WITHIN));
            }
        }
        if presets.is_empty() {
            return Err(anyhow!("no search for this item"));
        }
        let own_rarity = own_rarity(&item);
        for preset in &mut presets {
            if let Some(stats) = preset["stats"].as_array_mut() {
                stats.iter_mut().for_each(|stat| round_min(&mut stat["roll"]));
                // Waystones search by their map properties, as the presets set them.
                if item["category"] != "Map" {
                    select_affixes(stats);
                }
            }
            // Magic against magic, rare against rare: a magic item's two modifiers are
            // worth something else on a rare, which has room for four more.
            if let Some(own) = own_rarity
                && preset["filters"]["rarity"].is_object()
            {
                preset["filters"]["rarity"] = json!({ "value": own, "disabled": false });
            }
        }
        let active_id = created.get("active").and_then(Value::as_str).unwrap_or_default();
        let active = presets
            .iter()
            .position(|p| p.get("id").and_then(Value::as_str) == Some(active_id))
            .unwrap_or(0);
        Ok(Checked { item, presets, active })
    }

    pub fn trade_body(&self, checked: &Checked) -> Result<Value> {
        let preset = checked.preset();
        poe_trade::create_trade_request(
            &self.trade,
            &self.config,
            &preset["filters"],
            &preset["stats"],
            &checked.item,
        )
        .map_err(|e| anyhow!(e))
    }

    pub fn bulk_body(&self, checked: &Checked, have: &[String]) -> Result<Value> {
        poe_trade::create_bulk_request(
            &self.trade,
            &self.config,
            &checked.preset()["filters"],
            &checked.item,
            have,
        )
        .map_err(|e| anyhow!(e))
    }
}

#[derive(Clone)]
pub struct Checked {
    pub item: Value,
    pub presets: Vec<Value>,
    pub active: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    Min,
    Max,
}

impl Bound {
    fn key(self) -> &'static str {
        match self {
            Bound::Min => "min",
            Bound::Max => "max",
        }
    }
}

/// `value` rounded down to a figure buyers type into a search: 43 → 40, 134 → 130,
/// 1423 → 1400.
pub(crate) fn round_down(value: f64) -> f64 {
    let step = match value {
        v if v < 10. => 1.,
        v if v < 100. => 5.,
        v if v < 1000. => 10.,
        _ => 50.,
    };
    (value / step).floor() * step
}

/// Starts a whole-number roll's MIN at the item's own value rounded down, as buyers
/// search round numbers; decimal and negative rolls keep the MIN they were given.
fn round_min(roll: &mut Value) {
    let (Some(value), Some(_)) = (roll["value"].as_f64(), roll["min"].as_f64()) else { return };
    if value <= 0. || step_of(roll) < 1. {
        return;
    }
    roll["min"] = Value::from(round_down(value));
}

/// Whether any of a stat's sources is a modifier of `generation` (`prefix`, `suffix`).
fn from_generation(stat: &Value, generation: &str) -> bool {
    stat["sources"]
        .as_array()
        .is_some_and(|sources| sources.iter().any(|s| s["modifier"]["info"]["generation"] == generation))
}

/// The search starts on every prefix and one suffix (the best rolled, within its tier) of
/// the item's explicit stats, and of the pseudo totals they go into (total life, total
/// resistances…). A stat that comes from a prefix and a suffix counts as a prefix. Stats
/// that come from neither keep what the presets gave them.
fn select_affixes(stats: &mut [Value]) {
    let shown = |s: &Value| {
        (s["tag"] == "explicit" || s["tag"] == "pseudo") && s.get("hidden").is_none_or(Value::is_null)
    };
    let mut best_suffix: Option<(usize, f64)> = None;
    for (i, stat) in stats.iter().enumerate() {
        if !shown(stat) || from_generation(stat, "prefix") || !from_generation(stat, "suffix") {
            continue;
        }
        let goodness = stat["roll"]["goodness"].as_f64().filter(|g| g.is_finite()).unwrap_or(0.);
        if best_suffix.is_none_or(|(_, best)| goodness > best) {
            best_suffix = Some((i, goodness));
        }
    }
    for (i, stat) in stats.iter_mut().enumerate() {
        if !shown(stat) {
            continue;
        }
        if from_generation(stat, "prefix") {
            stat["disabled"] = Value::Bool(false);
        } else if from_generation(stat, "suffix") {
            stat["disabled"] = Value::Bool(best_suffix.map(|(b, _)| b) != Some(i));
        }
    }
}

/// The trade site's rarity option for the item's own rarity, when the search can keep to
/// it: magic and rare items.
fn own_rarity(item: &Value) -> Option<&'static str> {
    match item["rarity"].as_str()? {
        "Magic" => Some("magic"),
        "Rare" => Some("rare"),
        _ => None,
    }
}

/// One step of a roll: whole numbers, or as many decimals as the roll shows (`dp`).
fn step_of(roll: &Value) -> f64 {
    match &roll["dp"] {
        Value::Number(n) => 10f64.powi(-(n.as_i64().unwrap_or(0) as i32)),
        Value::Bool(true) => 0.01,
        _ => 1.,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Api {
    Trade,
    Bulk,
}

/// One stat filter as the window shows it.
pub struct StatRow {
    pub text: String,
    pub tag: String,
    pub value: Option<f64>,
    /// Where the roll sits in its tier, 0 (worst) to 1 (best), when known.
    pub goodness: Option<f64>,
    /// The tier's range, as the trade filter starts from it.
    pub range: Option<(f64, f64)>,
    /// The search's bounds; none means open.
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub enabled: bool,
}

impl Checked {
    pub fn preset(&self) -> &Value {
        &self.presets[self.active]
    }

    fn stats(&self) -> &[Value] {
        self.preset()["stats"].as_array().map(Vec::as_slice).unwrap_or_default()
    }

    /// The stats shown, with their index in the preset; crafting-only ones are left out.
    pub fn stat_rows(&self) -> Vec<(usize, StatRow)> {
        self.stats()
            .iter()
            .enumerate()
            .filter(|(_, s)| s.get("hidden").is_none_or(Value::is_null))
            .map(|(i, s)| {
                let roll = &s["roll"];
                (
                    i,
                    StatRow {
                        text: s["text"].as_str().unwrap_or_default().trim().to_owned(),
                        tag: s["tag"].as_str().unwrap_or_default().to_owned(),
                        value: roll["value"].as_f64(),
                        goodness: roll["goodness"].as_f64().filter(|g| g.is_finite()),
                        range: roll["default"]["min"]
                            .as_f64()
                            .zip(roll["default"]["max"].as_f64()),
                        min: roll["min"].as_f64(),
                        max: roll["max"].as_f64(),
                        enabled: !s["disabled"].as_bool().unwrap_or(false),
                    },
                )
            })
            .collect()
    }

    pub fn toggle_stat(&mut self, index: usize) {
        if let Some(stat) = self.presets[self.active]["stats"].get_mut(index) {
            let disabled = stat["disabled"].as_bool().unwrap_or(false);
            stat["disabled"] = Value::Bool(!disabled);
        }
    }

    /// Moves a bound of a stat's roll by `steps` (an open bound starts from the item's
    /// own value), and searches with that stat.
    pub fn nudge(&mut self, index: usize, bound: Bound, steps: f64) {
        let Some(stat) = self.presets[self.active]["stats"].get_mut(index) else { return };
        let step = step_of(&stat["roll"]);
        let roll = &mut stat["roll"];
        let current = roll[bound.key()].as_f64().or(roll["value"].as_f64()).unwrap_or(0.);
        let next = ((current + steps * step) / step).round() * step;
        roll[bound.key()] = Value::from(next);
        stat["disabled"] = Value::Bool(false);
    }

    /// A bound as it stands, when it is a number.
    pub fn bound(&self, index: usize, bound: Bound) -> Option<f64> {
        self.preset()["stats"].get(index)?["roll"][bound.key()].as_f64()
    }

    /// Sets a bound, or opens it with `None`.
    pub fn set_bound(&mut self, index: usize, bound: Bound, value: Option<f64>) {
        let Some(stat) = self.presets[self.active]["stats"].get_mut(index) else { return };
        if !stat["roll"].is_object() {
            return;
        }
        stat["roll"][bound.key()] = value.map_or(Value::String(String::new()), Value::from);
        if value.is_some() {
            stat["disabled"] = Value::Bool(false);
        }
    }

    /// `apiToSatisfySearch` of the original.
    pub fn api(&self) -> Api {
        if self.stats().iter().any(|s| !s["disabled"].as_bool().unwrap_or(false)) {
            return Api::Trade;
        }
        let filters = &self.preset()["filters"];
        let category = self.item["category"].as_str().unwrap_or_default();
        if let Some(stack) = filters.get("stackSize").filter(|v| v.is_object())
            && (category == "Divination Card" || category == "Map")
        {
            return if stack["disabled"].as_bool().unwrap_or(false) { Api::Trade } else { Api::Bulk };
        }
        if self.trade_tag().is_some() { Api::Bulk } else { Api::Trade }
    }

    pub fn trade_tag(&self) -> Option<&str> {
        self.item["info"]["tradeTag"].as_str()
    }

    /// The rarity the search keeps to: `Some((option, on))` when the item has a rarity
    /// filter, `on` false when it searches every rarity but unique.
    pub fn rarity_filter(&self) -> Option<(String, bool)> {
        let filter = self.preset()["filters"].get("rarity").filter(|f| f.is_object())?;
        let value = filter["value"].as_str().unwrap_or("nonunique").to_owned();
        let on = !filter["disabled"].as_bool().unwrap_or(false) && value != "nonunique";
        Some((value, on))
    }

    /// Switches between the item's own rarity and any rarity but unique.
    pub fn toggle_rarity(&mut self) {
        let own = own_rarity(&self.item);
        let filter = &mut self.presets[self.active]["filters"]["rarity"];
        if !filter.is_object() {
            return;
        }
        let on = !filter["disabled"].as_bool().unwrap_or(false) && filter["value"] != "nonunique";
        *filter = match (on, own) {
            (true, _) | (false, None) => json!({ "value": "nonunique", "disabled": false }),
            (false, Some(own)) => json!({ "value": own, "disabled": false }),
        };
    }

    pub fn rarity(&self) -> &str {
        self.item["rarity"].as_str().unwrap_or_default()
    }

    pub fn category(&self) -> &str {
        self.item["category"].as_str().unwrap_or_default()
    }

    /// The item's own name and, when it has one apart from that, its base type.
    pub fn names(&self) -> (String, Option<String>) {
        let name = self.item["name"].as_str().unwrap_or_default().to_owned();
        let base = self.item["baseType"]
            .as_str()
            .filter(|b| !b.is_empty() && *b != name)
            .map(str::to_owned);
        (name, base)
    }

    pub fn item_level(&self) -> Option<i64> {
        self.item["itemLevel"].as_i64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(roll: Value) -> Checked {
        Checked {
            item: json!({}),
            presets: vec![json!({ "filters": {}, "stats": [{ "text": "#", "disabled": true, "roll": roll }] })],
            active: 0,
        }
    }

    /// An advanced copy starts on every prefix and the best suffix, and on the item's own
    /// rarity.
    #[test]
    fn advanced_copy_starts_on_prefixes_one_suffix_and_own_rarity() {
        let read = |p: &str| std::fs::read_to_string(format!("{}/../../renderer/specs/data/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let logic = Logic::load(&read("stats.json"), &read("items.json")).unwrap();
        let text = "Item Class: Rings\nRarity: Rare\nRapture Loop\nRuby Ring\n--------\nRequires: Level 40\n--------\nItem Level: 80\n--------\n\
{ Implicit Modifier }\n+25(20-30)% to Fire Resistance (implicit)\n--------\n\
{ Prefix Modifier \"Hale\" (Tier: 6) — Life }\n+45(40-59) to maximum Life\n\
{ Prefix Modifier \"Glinting\" (Tier: 7) — Damage, Physical, Attack }\nAdds 2(1-2) to 4(3-5) Physical Damage to Attacks\n\
{ Suffix Modifier \"of the Lynx\" (Tier: 5) — Attribute }\n+12(9-12) to Dexterity\n\
{ Suffix Modifier \"of the Seal\" (Tier: 6) — Elemental, Cold, Resistance }\n+16(16-20)% to Cold Resistance\n";
        let checked = logic.check(text, "Standard").unwrap();
        let rows = checked.stat_rows();
        let on = |needle: &str| rows.iter().find(|(_, r)| r.text.contains(needle)).map(|(_, r)| r.enabled);
        let all = || rows.iter().map(|(_, r)| (r.text.clone(), r.enabled)).collect::<Vec<_>>();
        assert_eq!(on("maximum Life"), Some(true), "{:?}", all());
        assert_eq!(on("Physical Damage"), Some(true));
        // The suffixes, as pseudo totals: Dexterity at the top of its tier, the resistances
        // lower.
        assert_eq!(on("Dexterity"), Some(true), "{:?}", all());
        assert_eq!(on("Elemental Resistance"), Some(false), "{:?}", all());
        assert_eq!(checked.rarity_filter(), Some(("rare".into(), true)));
    }

    #[test]
    fn rarity_starts_on_the_items_own_and_toggles_to_any() {
        let mut checked = Checked {
            item: json!({ "rarity": "Magic" }),
            presets: vec![json!({ "filters": { "rarity": { "value": "magic", "disabled": false } }, "stats": [] })],
            active: 0,
        };
        assert_eq!(checked.rarity_filter(), Some(("magic".into(), true)));
        checked.toggle_rarity();
        assert_eq!(checked.rarity_filter(), Some(("nonunique".into(), false)));
        checked.toggle_rarity();
        assert_eq!(checked.rarity_filter(), Some(("magic".into(), true)));
    }

    #[test]
    fn minimums_round_down_to_searched_figures() {
        assert_eq!(round_down(43.), 40.);
        assert_eq!(round_down(7.), 7.);
        assert_eq!(round_down(134.), 130.);
        assert_eq!(round_down(1423.), 1400.);
        let mut roll = json!({ "value": 43, "min": 38 });
        round_min(&mut roll);
        assert_eq!(roll["min"].as_f64(), Some(40.));
        let mut decimal = json!({ "value": 1.43, "min": 1.3, "dp": 2 });
        round_min(&mut decimal);
        assert_eq!(decimal["min"].as_f64(), Some(1.3));
    }

    #[test]
    fn nudging_starts_from_the_value_and_enables_the_stat() {
        let mut c = checked(json!({ "value": 412, "min": "", "dp": false }));
        c.nudge(0, Bound::Max, 1.);
        assert_eq!(c.presets[0]["stats"][0]["roll"]["max"], json!(413.0));
        assert_eq!(c.presets[0]["stats"][0]["disabled"], json!(false));
    }

    #[test]
    fn nudging_keeps_to_the_decimals_shown() {
        let mut c = checked(json!({ "value": 1.43, "min": 1.4, "dp": true }));
        c.nudge(0, Bound::Min, 3.);
        let min = c.presets[0]["stats"][0]["roll"]["min"].as_f64().unwrap();
        assert!((min - 1.43).abs() < 1e-9, "{min}");
        c.set_bound(0, Bound::Min, None);
        assert_eq!(c.presets[0]["stats"][0]["roll"]["min"], json!(""));
    }
}
