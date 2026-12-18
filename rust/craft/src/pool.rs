//! Which modifiers can roll on an item: the base's tags, the item level, and the groups its
//! own modifiers already take.

use std::collections::{BTreeMap, HashSet};

use crate::data::{Base, Data, Kind, ModDef};
use crate::item::Item;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Tier {
    /// 1 is the best.
    pub tier: u32,
    pub name: String,
    pub level: u32,
    pub text: String,
    /// Spawn weight on this base, when known.
    pub weight: Option<f64>,
}

/// One modifier and its tiers.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Family {
    pub kind: Kind,
    pub family: String,
    /// The tiers that can roll here, best first.
    pub tiers: Vec<Tier>,
    /// Every tier of it on this base, best first.
    pub all_tiers: Vec<Tier>,
    /// Desecration-only (the Abyssal lords' and "Lightless" ones).
    pub abyssal: bool,
    pub lord: Option<String>,
}

impl Family {
    pub fn key(&self) -> FamilyKey {
        FamilyKey { kind: self.kind, family: self.family.clone() }
    }

    /// The text of its best tier that can roll.
    pub fn text(&self) -> &str {
        self.tiers.first().map_or("", |t| t.text.as_str())
    }

    /// Its tiers' weights added up (unknown ones count nothing).
    pub fn weight(&self) -> f64 {
        self.tiers.iter().filter_map(|t| t.weight).sum()
    }

    /// `T1–T4`, or `T3` when one tier.
    pub fn span(&self) -> String {
        span(&self.tiers)
    }

    /// Only its tiers of this level or more; `None` when none is left.
    pub fn from_level(&self, min_level: u32) -> Option<Family> {
        let tiers: Vec<Tier> = self.tiers.iter().filter(|t| t.level >= min_level).cloned().collect();
        (!tiers.is_empty()).then(|| Family { tiers, ..self.clone() })
    }
}

pub fn span(tiers: &[Tier]) -> String {
    match (tiers.first(), tiers.last()) {
        (Some(best), Some(worst)) if best.tier != worst.tier => format!("T{}–T{}", best.tier, worst.tier),
        (Some(best), _) => format!("T{}", best.tier),
        _ => String::new(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct FamilyKey {
    pub kind: Kind,
    pub family: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pool {
    pub prefixes: Vec<Family>,
    pub suffixes: Vec<Family>,
}

impl Pool {
    pub fn side(&self, kind: Kind) -> &[Family] {
        match kind {
            Kind::Prefix => &self.prefixes,
            _ => &self.suffixes,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.prefixes.is_empty() && self.suffixes.is_empty()
    }
}

/// Whether a modifier can roll on a base: the first of its spawn tags the base has decides.
pub fn rolls_on(m: &ModDef, base: &Base) -> bool {
    // Desecrated and Bloodforged modifiers roll on any domain: only the tags decide.
    if m.domain != base.domain && m.domain != "desecrated" && m.domain != "conquerors" {
        return false;
    }
    m.spawn
        .iter()
        .find(|(tag, _)| base.tags.iter().any(|t| t == tag))
        .is_some_and(|(_, weight)| *weight > 0)
}

/// The base of an item: magic items wrap it in their affix names.
pub fn find_base<'a>(item: &Item, data: &'a Data) -> Option<(&'a str, &'a Base)> {
    if let Some((name, base)) = data.bases.get_key_value(&item.base_type) {
        return Some((name.as_str(), base));
    }
    data.bases
        .iter()
        .filter(|(name, _)| contains_words(&item.base_type, name))
        .max_by_key(|(name, _)| name.len())
        .map(|(name, base)| (name.as_str(), base))
}

/// `name` is in `text` as whole words ("Ring" is not in "Ringmail Gloves").
fn contains_words(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        before.is_none_or(|c| c == ' ') && after.is_none_or(|c| c == ' ')
    })
}

/// What the item's own modifiers are, against its base's modifiers.
pub struct Analysed<'a> {
    pub data: &'a Data,
    pub base_name: &'a str,
    pub base: &'a Base,
    /// Modifiers that can roll on the base.
    pub mods: Vec<&'a ModDef>,
}

impl<'a> Analysed<'a> {
    pub fn new(data: &'a Data, base_name: &'a str, base: &'a Base) -> Self {
        let mods = data.mods.iter().filter(|m| rolls_on(m, base)).collect();
        Analysed { data, base_name, base, mods }
    }

    fn tiers(&self, mut defs: Vec<&ModDef>, with_weights: bool) -> Vec<Tier> {
        defs.sort_by_key(|d| std::cmp::Reverse(d.level));
        defs.iter()
            .enumerate()
            .map(|(i, d)| Tier {
                tier: i as u32 + 1,
                name: d.name.clone(),
                level: d.level,
                text: d.text.clone(),
                weight: if with_weights { self.data.weight(self.base_name, &d.id) } else { None },
            })
            .collect()
    }

    /// The definition of one of the item's affixes, by kind and affix name.
    fn def_of(&self, kind: Kind, name: &str) -> Option<&'a ModDef> {
        self.mods.iter().copied().find(|d| d.kind == kind && d.name == name)
    }

    /// Every tier of the family of each of the item's modifiers (`None` for implicits and
    /// modifiers not found), in the item's order.
    pub fn current_tiers(&self, item: &Item) -> Vec<Option<Vec<Tier>>> {
        item.mods
            .iter()
            .map(|m| {
                let kind = affix_kind(m.kind)?;
                let def = self.def_of(kind, m.name.as_deref()?)?;
                let family = self.mods.iter().copied().filter(|d| d.kind == def.kind && d.family == def.family).collect();
                Some(self.tiers(family, true))
            })
            .collect()
    }

    /// Groups the item's own affixes take.
    fn taken_groups(&self, item: &Item) -> HashSet<&'a str> {
        let mut taken = HashSet::new();
        for m in &item.mods {
            let (Some(kind), Some(name)) = (affix_kind(m.kind), m.name.as_deref()) else { continue };
            for def in self.mods.iter().filter(|d| d.kind == kind && d.name == name) {
                taken.extend(def.groups.iter().map(String::as_str));
            }
        }
        taken
    }

    /// Families of `defs` that can roll on the item: groups free, tiers up to its level.
    fn families(&self, item: &Item, defs: Vec<&'a ModDef>, taken: &HashSet<&str>, with_weights: bool) -> Pool {
        let level = item.item_level.unwrap_or(100);
        let mut by_family: BTreeMap<(Kind, &str), Vec<&ModDef>> = BTreeMap::new();
        for def in defs {
            by_family.entry((def.kind, def.family.as_str())).or_default().push(def);
        }
        let mut pool = Pool::default();
        for defs in by_family.into_values() {
            if defs.iter().any(|d| d.groups.iter().any(|g| taken.contains(g.as_str()))) {
                continue;
            }
            let first = defs[0];
            let abyssal = first.domain == "desecrated";
            let lord = defs.iter().find_map(|d| d.lord.clone());
            let all_tiers = self.tiers(defs, with_weights);
            // Desecration-only modifiers ignore the item level.
            let tiers: Vec<Tier> = if abyssal {
                all_tiers.clone()
            } else {
                all_tiers.iter().filter(|t| t.level <= level).cloned().collect()
            };
            if tiers.is_empty() {
                continue;
            }
            let family = Family { kind: first.kind, family: first.family.clone(), tiers, all_tiers, abyssal, lord };
            match family.kind {
                Kind::Prefix => pool.prefixes.push(family),
                Kind::Suffix => pool.suffixes.push(family),
                Kind::Corrupted => {}
            }
        }
        pool.prefixes.sort_by(|a, b| a.text().cmp(b.text()));
        pool.suffixes.sort_by(|a, b| a.text().cmp(b.text()));
        pool
    }

    /// What can still roll on the item.
    pub fn possible(&self, item: &Item) -> Pool {
        self.families(item, self.mods.clone(), &self.taken_groups(item), true)
    }

    /// What could roll once its affixes are all gone (an Orb of Alchemy on a Magic item).
    pub fn fresh(&self, item: &Item) -> Pool {
        self.families(item, self.mods.clone(), &HashSet::new(), true)
    }

    /// What an abyssal bone can add: the regular modifiers and the desecration-only ones.
    /// Their weights are not published: none.
    pub fn desecrated(&self, item: &Item) -> Pool {
        let mut defs = self.mods.clone();
        defs.extend(self.data.desecrated.iter().filter(|m| rolls_on(m, self.base)));
        self.families(item, defs, &self.taken_groups(item), false)
    }

    /// What a Bloodmark can become at the Reforging Bench.
    pub fn bloodforged(&self, item: &Item) -> Pool {
        let defs = self.data.bloodforged.iter().filter(|m| rolls_on(m, self.base)).collect();
        self.families(item, defs, &self.taken_groups(item), false)
    }

    /// The enchantments a Vaal Orb can add, by text.
    pub fn corruptions(&self) -> Vec<Family> {
        let mut by_family: BTreeMap<&str, Vec<&ModDef>> = BTreeMap::new();
        for def in self.data.corruptions.iter().filter(|m| rolls_on(m, self.base)) {
            by_family.entry(def.family.as_str()).or_default().push(def);
        }
        let mut list: Vec<Family> = by_family
            .into_values()
            .map(|defs| {
                let family = defs[0].family.clone();
                let tiers = self.tiers(defs, false);
                Family { kind: Kind::Corrupted, family, all_tiers: tiers.clone(), tiers, abyssal: false, lord: None }
            })
            .collect();
        list.sort_by(|a, b| a.text().cmp(b.text()));
        list
    }

    /// Bases of the same class and defence type, highest level first.
    pub fn base_ladder(&self) -> Vec<(&'a str, &'a Base)> {
        let defence = |b: &Base| {
            b.tags.iter().find(|t| (t.ends_with("_armour") || t.ends_with("_shield")) && t.contains('_')).cloned()
        };
        let variant = |name: &str| name.starts_with("Runeforged ") || name.starts_with("Runemastered ");
        let has_props = |b: &Base| b.props.armour.is_some() || b.props.evasion.is_some() || b.props.energy_shield.is_some() || b.props.physical.is_some();
        let mut list: Vec<(&str, &Base)> = self
            .data
            .bases
            .iter()
            .filter(|(name, b)| {
                b.class == self.base.class
                    && defence(b) == defence(self.base)
                    && variant(name) == variant(self.base_name)
                    && (has_props(b) || !has_props(self.base))
            })
            .map(|(name, b)| (name.as_str(), b))
            .collect();
        list.sort_by(|a, b| b.1.level.cmp(&a.1.level).then(a.0.cmp(b.0)));
        list
    }
}

pub fn affix_kind(kind: crate::item::ModKind) -> Option<Kind> {
    match kind {
        crate::item::ModKind::Prefix => Some(Kind::Prefix),
        crate::item::ModKind::Suffix => Some(Kind::Suffix),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_base_names_as_words() {
        assert!(contains_words("Crackling Saw Blade of Conflict", "Saw Blade"));
        assert!(!contains_words("Ringmail Gloves", "Ring"));
        assert!(contains_words("Ring", "Ring"));
    }
}
