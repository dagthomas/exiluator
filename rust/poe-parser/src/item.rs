//! The parsed item and its modifiers (`ParsedItem.ts`, `advanced-mod-desc.ts`,
//! `modifiers.ts`), kept in the shape and key order the original serializes.

use crate::js;
use crate::meta::ModType;
use indexmap::IndexMap;
use serde_json::{Map, Value};

/// `ModifierInfo`
#[derive(Debug, Clone, PartialEq)]
pub struct ModifierInfo {
    pub mod_type: ModType,
    pub generation: Option<&'static str>,
    pub name: Option<String>,
    pub tier: Option<f64>,
    pub rank: Option<f64>,
    pub tags: Vec<String>,
    /// `None` is `undefined`; `Some(NaN)` serializes as `null`.
    pub roll_incr: Option<f64>,
    /// The original wrote `{ tags, type }` for this one instead of `{ type, tags }`.
    pub tags_first: bool,
}

impl ModifierInfo {
    pub fn new(mod_type: ModType) -> ModifierInfo {
        ModifierInfo {
            mod_type,
            generation: None,
            name: None,
            tier: None,
            rank: None,
            tags: Vec::new(),
            roll_incr: None,
            tags_first: false,
        }
    }

    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        let tags = Value::from(self.tags.clone());
        if self.tags_first {
            out.insert("tags".into(), tags.clone());
        }
        out.insert("type".into(), Value::from(self.mod_type));
        if let Some(generation) = self.generation {
            out.insert("generation".into(), Value::from(generation));
        }
        if let Some(name) = &self.name {
            out.insert("name".into(), Value::from(name.clone()));
        }
        if let Some(tier) = self.tier {
            out.insert("tier".into(), js::num(tier));
        }
        if let Some(rank) = self.rank {
            out.insert("rank".into(), js::num(rank));
        }
        if !self.tags_first {
            out.insert("tags".into(), tags);
        }
        if let Some(roll_incr) = self.roll_incr {
            out.insert("rollIncr".into(), js::num(roll_incr));
        }
        Value::Object(out)
    }
}

/// `ParsedStat["roll"]`
#[derive(Debug, Clone, PartialEq)]
pub struct Roll {
    pub unscalable: bool,
    pub legacy: bool,
    /// `true`, `false`, or the stat's own `dp` when that is a number.
    pub dp: Value,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub option: Option<Value>,
    /// Incursion rooms are written `{ value, min, max, dp, unscalable }`.
    pub value_first: bool,
}

impl Roll {
    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        if self.value_first {
            out.insert("value".into(), js::num(self.value));
            out.insert("min".into(), js::num(self.min));
            out.insert("max".into(), js::num(self.max));
            out.insert("dp".into(), self.dp.clone());
            out.insert("unscalable".into(), Value::from(self.unscalable));
            return Value::Object(out);
        }
        out.insert("unscalable".into(), Value::from(self.unscalable));
        if self.legacy {
            out.insert("legacy".into(), Value::from(true));
        }
        out.insert("dp".into(), self.dp.clone());
        out.insert("value".into(), js::num(self.value));
        out.insert("min".into(), js::num(self.min));
        out.insert("max".into(), js::num(self.max));
        if let Some(option) = &self.option {
            out.insert("option".into(), option.clone());
        }
        Value::Object(out)
    }
}

/// `ParsedStat`
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedStat {
    /// The stat as stats.ndjson has it (or a naive one built from trade data).
    pub stat: Value,
    /// The matcher that matched.
    pub translation: Value,
    pub roll: Option<Roll>,
    pub from_added_augment: Option<Value>,
}

impl ParsedStat {
    pub fn stat_ref(&self) -> &str {
        self.stat.get("ref").and_then(Value::as_str).unwrap_or("")
    }

    pub fn translation_string(&self) -> Option<&str> {
        self.translation.get("string").and_then(Value::as_str)
    }

    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        out.insert("stat".into(), self.stat.clone());
        out.insert("translation".into(), self.translation.clone());
        if let Some(roll) = &self.roll {
            out.insert("roll".into(), roll.to_value());
        }
        if let Some(augment) = &self.from_added_augment {
            out.insert("fromAddedAugment".into(), augment.clone());
        }
        Value::Object(out)
    }
}

/// `ParsedModifier`
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedModifier {
    pub info: ModifierInfo,
    pub stats: Vec<ParsedStat>,
}

impl ParsedModifier {
    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        out.insert("info".into(), self.info.to_value());
        out.insert(
            "stats".into(),
            Value::Array(self.stats.iter().map(ParsedStat::to_value).collect()),
        );
        Value::Object(out)
    }
}

/// `StatRoll`
#[derive(Debug, Clone, PartialEq)]
pub struct StatRoll {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub option: Option<Value>,
}

impl StatRoll {
    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        out.insert("value".into(), js::num(self.value));
        out.insert("min".into(), js::num(self.min));
        out.insert("max".into(), js::num(self.max));
        if let Some(option) = &self.option {
            out.insert("option".into(), option.clone());
        }
        Value::Object(out)
    }
}

/// `StatSource`
#[derive(Debug, Clone, PartialEq)]
pub struct StatSource {
    pub modifier: ParsedModifier,
    pub stat: ParsedStat,
    pub contributes: Option<StatRoll>,
}

/// `StatCalculated`
#[derive(Debug, Clone, PartialEq)]
pub struct StatCalculated {
    pub stat: Value,
    pub mod_type: ModType,
    pub sources: Vec<StatSource>,
}

impl StatCalculated {
    pub fn stat_ref(&self) -> &str {
        self.stat.get("ref").and_then(Value::as_str).unwrap_or("")
    }

    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        out.insert("stat".into(), self.stat.clone());
        out.insert("type".into(), Value::from(self.mod_type));
        out.insert(
            "sources".into(),
            Value::Array(
                self.sources
                    .iter()
                    .map(|source| {
                        let mut s = Map::new();
                        s.insert("modifier".into(), source.modifier.to_value());
                        s.insert("stat".into(), source.stat.to_value());
                        if let Some(contributes) = &source.contributes {
                            s.insert("contributes".into(), contributes.to_value());
                        }
                        Value::Object(s)
                    })
                    .collect(),
            ),
        );
        Value::Object(out)
    }
}

/// `ParsedItem["augmentSockets"]`; an augment is an `EditorItem` as JSON, or `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct AugmentSockets {
    pub empty: i64,
    pub current: i64,
    pub available: i64,
    pub normal: i64,
    pub augments: Vec<Option<Value>>,
}

impl AugmentSockets {
    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        out.insert("empty".into(), Value::from(self.empty));
        out.insert("current".into(), Value::from(self.current));
        out.insert("available".into(), Value::from(self.available));
        out.insert("normal".into(), Value::from(self.normal));
        out.insert(
            "augments".into(),
            Value::Array(
                self.augments
                    .iter()
                    .map(|a| a.clone().unwrap_or(Value::Null))
                    .collect(),
            ),
        );
        Value::Object(out)
    }
}

/// A property the parser assigns as it goes. `Undefined` holds the key's place
/// (as an assignment of `undefined` does) without being serialized.
#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    Undefined,
    Num(f64),
    Bool(bool),
    Str(String),
    Json(Value),
    Sockets(AugmentSockets),
    Mods(Vec<Vec<ParsedModifier>>),
}

/// `ParserState`: the parsed item with `infoVariants`.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedItem {
    pub rarity: Option<&'static str>,
    pub category: Option<String>,
    pub name: String,
    pub base_type: Option<String>,
    pub is_unidentified: bool,
    pub new_mods: Vec<ParsedModifier>,
    pub stats_by_type: Vec<StatCalculated>,
    /// `(text, type)`
    pub unknown_modifiers: Vec<(String, ModType)>,
    pub influences: Vec<&'static str>,
    /// `infoVariants`; empty until the item is found in the database.
    pub info_variants: Vec<Value>,
    /// Which variant `info` is.
    pub info_index: usize,
    pub raw_text: String,
    /// Everything assigned later, in assignment order (`itemLevel`, `quality`, ...).
    pub props: IndexMap<&'static str, Prop>,
}

impl ParsedItem {
    /// `item.info`
    pub fn info(&self) -> &Value {
        &self.info_variants[self.info_index]
    }

    pub fn info_mut(&mut self) -> &mut Value {
        &mut self.info_variants[self.info_index]
    }

    /// `item.info.refName`
    pub fn ref_name(&self) -> &str {
        self.info()
            .get("refName")
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    /// Assigns a property; a key keeps the place of its first assignment.
    pub fn set(&mut self, key: &'static str, value: Prop) {
        self.props.insert(key, value);
    }

    pub fn set_num(&mut self, key: &'static str, value: f64) {
        self.set(key, Prop::Num(value));
    }

    /// A numeric property; `None` when it is missing or `undefined`.
    pub fn num(&self, key: &str) -> Option<f64> {
        match self.props.get(key) {
            Some(Prop::Num(v)) => Some(*v),
            _ => None,
        }
    }

    /// JS truthiness of a property.
    pub fn truthy(&self, key: &str) -> bool {
        match self.props.get(key) {
            None | Some(Prop::Undefined) => false,
            Some(Prop::Num(v)) => *v != 0.0 && !v.is_nan(),
            Some(Prop::Bool(b)) => *b,
            Some(Prop::Str(s)) => !s.is_empty(),
            Some(Prop::Json(v)) => js::truthy(v),
            Some(Prop::Sockets(_)) | Some(Prop::Mods(_)) => true,
        }
    }

    pub fn augment_sockets(&self) -> Option<&AugmentSockets> {
        match self.props.get("augmentSockets") {
            Some(Prop::Sockets(s)) => Some(s),
            _ => None,
        }
    }

    pub fn augment_sockets_mut(&mut self) -> Option<&mut AugmentSockets> {
        match self.props.get_mut("augmentSockets") {
            Some(Prop::Sockets(s)) => Some(s),
            _ => None,
        }
    }

    /// `itemIsModifiable`
    pub fn is_modifiable(&self) -> bool {
        self.info().get("craftable").is_some_and(js::truthy)
            && !self.truthy("isCorrupted")
            && !self.truthy("isMirrored")
            && !self.truthy("isSanctified")
    }

    /// The item as `JSON.stringify` writes the original's object.
    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        if let Some(rarity) = self.rarity {
            out.insert("rarity".into(), Value::from(rarity));
        }
        if let Some(category) = &self.category {
            out.insert("category".into(), Value::from(category.clone()));
        }
        out.insert("name".into(), Value::from(self.name.clone()));
        if let Some(base_type) = &self.base_type {
            out.insert("baseType".into(), Value::from(base_type.clone()));
        }
        out.insert("isUnidentified".into(), Value::from(self.is_unidentified));
        out.insert(
            "newMods".into(),
            Value::Array(self.new_mods.iter().map(ParsedModifier::to_value).collect()),
        );
        out.insert(
            "statsByType".into(),
            Value::Array(
                self.stats_by_type
                    .iter()
                    .map(StatCalculated::to_value)
                    .collect(),
            ),
        );
        out.insert(
            "unknownModifiers".into(),
            Value::Array(
                self.unknown_modifiers
                    .iter()
                    .map(|(text, mod_type)| {
                        let mut m = Map::new();
                        m.insert("text".into(), Value::from(text.clone()));
                        m.insert("type".into(), Value::from(*mod_type));
                        Value::Object(m)
                    })
                    .collect(),
            ),
        );
        out.insert("influences".into(), Value::from(self.influences.clone()));
        if !self.info_variants.is_empty() {
            out.insert("info".into(), self.info().clone());
            out.insert(
                "infoVariants".into(),
                Value::Array(self.info_variants.clone()),
            );
        }
        out.insert("rawText".into(), Value::from(self.raw_text.clone()));
        for (key, prop) in &self.props {
            let value = match prop {
                Prop::Undefined => continue,
                Prop::Num(v) => js::num(*v),
                Prop::Bool(b) => Value::from(*b),
                Prop::Str(s) => Value::from(s.clone()),
                Prop::Json(v) => v.clone(),
                Prop::Sockets(s) => s.to_value(),
                Prop::Mods(groups) => Value::Array(
                    groups
                        .iter()
                        .map(|mods| {
                            Value::Array(mods.iter().map(ParsedModifier::to_value).collect())
                        })
                        .collect(),
                ),
            };
            out.insert((*key).into(), value);
        }
        Value::Object(out)
    }
}
