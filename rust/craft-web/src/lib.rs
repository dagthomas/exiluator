//! The craft check for the web page: `Craft::new` reads the item once, `info` gives what doesn't
//! depend on the ticked currencies, `show` and `odds` answer for one choice of them. Everything
//! goes over as JSON text, in the shapes of the `craft` crate's own types.

use craft::currency::{self, Currency, Grade};
use craft::pool::FamilyKey;
use craft::{Analysis, Selection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Craft {
    a: Analysis,
}

#[derive(Deserialize)]
struct Choice {
    currencies: Vec<(Currency, Grade)>,
    #[serde(default)]
    omens: Vec<String>,
    #[serde(default)]
    targets: Vec<FamilyKey>,
}

impl Choice {
    fn selection(&self) -> Selection {
        Selection { currencies: self.currencies.clone(), omens: self.omens.clone() }
    }
}

#[derive(Serialize)]
struct GradeView {
    grade: Grade,
    label: &'static str,
    min_level: u32,
    max_item_level: Option<u32>,
    tip: &'static str,
    /// The game items this grade is: "Greater Exalted Orb", "Crimson Iron"…
    items: Vec<String>,
}

fn text<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|e| json!({ "error": e.to_string() }).to_string())
}

fn choice(json: &str) -> Result<Choice, JsError> {
    serde_json::from_str(json).map_err(|e| JsError::new(&format!("bad choice: {e}")))
}

/// The craft data's game version and date.
#[wasm_bindgen]
pub fn data_version() -> String {
    match craft::data::Data::get() {
        Ok(d) => text(&json!({ "game": d.game_version, "date": d.generated_at.get(..10).unwrap_or_default() })),
        Err(e) => text(&json!({ "error": e })),
    }
}

#[wasm_bindgen]
impl Craft {
    /// Reads an item as the game copies it (Ctrl+Alt+C for the modifiers' kinds and tiers).
    #[wasm_bindgen(constructor)]
    pub fn new(item_text: &str) -> Result<Craft, JsError> {
        Analysis::new(item_text).map(|a| Craft { a }).map_err(|e| JsError::new(&e))
    }

    /// The item, its base, and every currency with its grades, omens and why it can't be used.
    pub fn info(&self) -> String {
        let a = &self.a;
        let class = a.class.as_deref();
        let errors = a.errors();
        let currencies: Vec<Value> = currency::ALL
            .iter()
            .map(|c| {
                let grades: Vec<GradeView> = a
                    .grades(*c)
                    .into_iter()
                    .map(|g| GradeView {
                        grade: g.grade,
                        label: g.label,
                        min_level: g.min_level,
                        max_item_level: g.max_item_level,
                        tip: g.tip,
                        items: c.grade_items(g.grade, class),
                    })
                    .collect();
                json!({
                    "id": c,
                    "name": c.name(),
                    "short": c.short(),
                    "effect": c.effect(),
                    "default_grade": c.default_grade(),
                    "error": errors.iter().find(|(x, _)| x == c).and_then(|(_, e)| e.clone()),
                    "grades": grades,
                    "omens": a.omens(*c),
                })
            })
            .collect();
        let item = &a.item;
        text(&json!({
            "item": item,
            "rarity": item.rarity.label(),
            "locked": item.locked(),
            "simple_copy": item.is_simple_copy(),
            "base_name": a.base_name,
            "class": a.class,
            "defence": a.defence,
            "ladder": a.ladder,
            "dps": a.dps,
            "estimated": a.estimated,
            "currencies": currencies,
            "default_selection": a.default_selection().currencies,
            "essences": a.essence_families(),
            "other": a.other,
            "augments": a.augments,
        }))
    }

    /// What the window shows for a choice of currencies, grades and omens.
    pub fn show(&self, choice_json: &str) -> Result<String, JsError> {
        let choice = choice(choice_json)?;
        Ok(text(&self.a.show(&choice.selection())))
    }

    /// The odds of the targets with each ticked currency.
    pub fn odds(&self, choice_json: &str) -> Result<String, JsError> {
        let choice = choice(choice_json)?;
        let shown = self.a.show(&choice.selection());
        Ok(text(&shown.target_odds(&choice.targets)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RING: &str = "Item Class: Rings\nRarity: Normal\nGold Ring\n--------\nItem Level: 80\n--------\n{ Implicit Modifier }\n+(6-15)% to Rarity of Items found\n";

    #[test]
    fn answers_in_json() {
        let craft = Craft::new(RING).unwrap();
        let info: Value = serde_json::from_str(&craft.info()).unwrap();
        assert_eq!(info["base_name"], "Gold Ring");
        assert!(info["currencies"].as_array().unwrap().len() > 10);
        let shown: Value = serde_json::from_str(&craft.show(r#"{"currencies":[["Transmute","Normal"]]}"#).unwrap_or_default()).unwrap();
        assert!(shown["groups"][0]["possible"].as_array().is_some_and(|p| !p.is_empty()));
    }
}
