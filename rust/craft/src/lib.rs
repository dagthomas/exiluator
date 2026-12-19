//! The craft check. Given the text the game copies for an item: its modifiers with their
//! tiers, every modifier that can still roll, what each crafting currency (with its grade and
//! omens) can add or remove, and the chance of each modifier from the real spawn weights.
//!
//! `Analysis::new` reads the item once; `Analysis::show` answers for one choice of currencies
//! and omens, in the shape the window draws.

pub mod chance;
pub mod currency;
pub mod data;
pub mod item;
pub mod other;
pub mod pool;

use std::collections::HashMap;

use chance::{ChaosSide, Chance, Chances};
use currency::{Context, Currency, EssenceOption, Grade, GradeDef, Outcome};
use data::{Data, Kind};
use item::{Dps, Item, ItemMod, ModKind, Rarity};
use pool::{Family, Pool, Tier};

/// The currencies ticked, each at a grade, and the omens in use.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    pub currencies: Vec<(Currency, Grade)>,
    pub omens: Vec<String>,
}

impl Selection {
    pub fn has(&self, currency: Currency) -> bool {
        self.currencies.iter().any(|(c, _)| *c == currency)
    }

    pub fn grade_of(&self, currency: Currency) -> Grade {
        self.currencies.iter().find(|(c, _)| *c == currency).map_or(currency.default_grade(), |(_, g)| *g)
    }
}

/// A base of the same kind as the item's, for the base ladder.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct LadderBase {
    pub name: String,
    pub level: u32,
    pub stats: String,
    pub this: bool,
}

pub struct Analysis {
    pub item: Item,
    pub data: &'static Data,
    /// The base found for the item, and its item class id.
    pub base_name: Option<String>,
    pub class: Option<String>,
    /// "Armour / Evasion" for armour bases.
    pub defence: Option<String>,
    pub ladder: Vec<LadderBase>,
    pub possible: Pool,
    fresh: Pool,
    desecrated: Pool,
    bloodforged: Pool,
    corruptions: Vec<Family>,
    /// Every tier of the family of each of the item's modifiers (item order).
    pub mod_tiers: Vec<Option<Vec<Tier>>>,
    mod_levels: Vec<Option<u32>>,
    pub dps: Option<Dps>,
    /// poe2db has no weights for this class: the chances are estimated from other classes.
    pub estimated: bool,
    /// The uniques of this base, and of its item class.
    uniques: Vec<String>,
    class_uniques: Vec<String>,
    /// Every other currency for this kind of item, with whether it can be used now.
    pub other: Vec<other::OtherUse>,
    /// What can go in its Augment Sockets.
    pub augments: Vec<other::AugmentUse>,
}

/// A ticked currency and what it does here.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Picked {
    pub currency: Currency,
    pub grade: Grade,
    pub outcome: Outcome,
}

/// One of the item's own modifiers.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Current {
    pub index: usize,
    pub m: ItemMod,
    /// Every tier of its family on this base, best first.
    pub tiers: Option<Vec<Tier>>,
    pub level: Option<u32>,
    /// The ticked currencies that may remove it, with the chance of each (when at random).
    pub removed_by: Vec<(Currency, Option<f64>)>,
    /// A ticked Fracturing Orb's chance to fracture it.
    pub fracture: Option<f64>,
}

/// A modifier family some ticked currencies (or none) can add.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Possible {
    pub family: Family,
    /// The currencies that can add it, and the tiers each can roll.
    pub by: Vec<(Currency, Vec<Tier>)>,
    /// The chance it is the one added, with one adding currency (or none) ticked.
    pub chance: Option<Chance>,
    /// With several adding currencies ticked: the chance with each.
    pub chances_by: Vec<(Currency, Option<Chance>)>,
    /// Each tier's share within the family.
    pub shares: HashMap<u32, f64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Group {
    pub kind: Kind,
    pub used: usize,
    pub max: usize,
    pub current: Vec<Current>,
    /// What can roll there; `None` when not listed.
    pub possible: Option<Vec<Possible>>,
    /// The list's heading ("CAN ROLL", "WITH A CHAOS ORB"…).
    pub title: String,
    /// What is listed comes at the cost of modifiers already there.
    pub destructive: bool,
}

/// One kind of essence (Body, Mind…) that works on this kind of item, with each of its tiers.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EssenceFamily {
    /// "the Body", "Hysteria"…
    pub name: String,
    pub tiers: Vec<EssenceUse>,
}

/// One essence tier, and why it can't be used on the item now (`None` when it can).
#[derive(Debug, Clone, serde::Serialize)]
pub struct EssenceUse {
    pub option: EssenceOption,
    pub why_not: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Shown {
    pub picked: Vec<Picked>,
    pub groups: Vec<Group>,
    /// Ticked currencies, none of which works here.
    pub none_applies: bool,
    /// How the chances were worked out, when shown.
    pub chance_notes: Vec<String>,
    pub enchants: Vec<Family>,
    pub essences: Vec<EssenceOption>,
}

impl Analysis {
    pub fn new(text: &str) -> Result<Analysis, String> {
        let data = Data::get()?;
        let item = Item::parse(text).ok_or("Not an item: copy one in game with the craft hotkey.")?;
        let found = pool::find_base(&item, data);
        let mut analysis = Analysis {
            dps: item.dps(),
            item,
            data,
            base_name: None,
            class: None,
            defence: None,
            ladder: Vec::new(),
            possible: Pool::default(),
            fresh: Pool::default(),
            desecrated: Pool::default(),
            bloodforged: Pool::default(),
            corruptions: Vec::new(),
            mod_tiers: Vec::new(),
            mod_levels: Vec::new(),
            estimated: false,
            uniques: Vec::new(),
            class_uniques: Vec::new(),
            other: Vec::new(),
            augments: Vec::new(),
        };
        let Some((base_name, base)) = found else {
            analysis.mod_tiers = vec![None; analysis.item.mods.len()];
            analysis.mod_levels = vec![None; analysis.item.mods.len()];
            return Ok(analysis);
        };
        let pools = pool::Analysed::new(data, base_name, base);
        let item = &analysis.item;
        analysis.possible = pools.possible(item);
        analysis.fresh = if item.rarity == Rarity::Magic { pools.fresh(item) } else { analysis.possible.clone() };
        analysis.desecrated = pools.desecrated(item);
        analysis.bloodforged = pools.bloodforged(item);
        analysis.corruptions = pools.corruptions();
        analysis.mod_tiers = pools.current_tiers(item);
        analysis.mod_levels = analysis
            .mod_tiers
            .iter()
            .zip(&item.mods)
            .map(|(tiers, m)| tiers.as_ref()?.iter().find(|t| Some(&t.name) == m.name.as_ref()).map(|t| t.level))
            .collect();
        analysis.defence = defence(&base.tags);
        analysis.ladder = pools
            .base_ladder()
            .into_iter()
            .map(|(name, b)| LadderBase { name: name.to_owned(), level: b.level, stats: base_stats(&b.props), this: name == base_name })
            .collect();
        analysis.estimated = data.weights_estimated(base_name);
        analysis.uniques = data.uniques.get(base_name).cloned().unwrap_or_default();
        let mut class_uniques: Vec<String> = data
            .uniques
            .iter()
            .filter(|(b, _)| data.bases.get(*b).is_some_and(|other| other.class == base.class))
            .flat_map(|(_, names)| names.iter().cloned())
            .collect();
        class_uniques.sort_unstable();
        class_uniques.dedup();
        analysis.class_uniques = class_uniques;
        analysis.other = other::other_currencies(data, &analysis.item, Some(&base.class), Some(base_name));
        analysis.augments = other::augments_for(data, Some(&base.class));
        analysis.class = Some(base.class.clone());
        analysis.base_name = Some(base_name.to_owned());
        Ok(analysis)
    }

    fn context<'a>(&'a self, omens: &'a [String]) -> Context<'a> {
        Context {
            possible: &self.possible,
            fresh: &self.fresh,
            desecrated: &self.desecrated,
            bloodforged: &self.bloodforged,
            corruptions: &self.corruptions,
            essences: &self.data.essences,
            class: self.class.as_deref(),
            mod_levels: &self.mod_levels,
            omens,
            uniques: &self.uniques,
            class_uniques: &self.class_uniques,
        }
    }

    /// What one currency does here, at a grade, with omens.
    pub fn apply(&self, currency: Currency, grade: Grade, omens: &[String]) -> Outcome {
        if self.base_name.is_none() {
            return Outcome { error: Some("This base isn't in the craft data.".into()), ..Outcome::default() };
        }
        currency::apply(&self.item, currency, grade, &self.context(omens))
    }

    /// Why each currency can't be used here (at its default grade, no omens), if it can't.
    pub fn errors(&self) -> Vec<(Currency, Option<String>)> {
        currency::ALL.iter().map(|c| (*c, self.apply(*c, c.default_grade(), &[]).error)).collect()
    }

    /// Every essence that works on this kind of item, by kind, each tier with why it can't be
    /// used now. Lesser, plain and Greater essences take a Magic item; Perfect and Corrupted
    /// ones a Rare.
    pub fn essence_families(&self) -> Vec<EssenceFamily> {
        use data::EssenceTier;
        let Some(class) = self.class.as_deref() else { return Vec::new() };
        let error = self.apply(Currency::Essence, Grade::Normal, &[]).error;
        let mut families: Vec<EssenceFamily> = Vec::new();
        for essence in &self.data.essences {
            let Some(target) = essence.targets.iter().find(|t| t.classes.iter().any(|c| c == class)) else { continue };
            let magic_tier = matches!(essence.tier, EssenceTier::Lesser | EssenceTier::Normal | EssenceTier::Greater);
            let why_not = match self.item.rarity {
                Rarity::Magic if !magic_tier => Some("Needs a Rare item".to_owned()),
                Rarity::Rare if magic_tier => Some("Needs a Magic item".to_owned()),
                Rarity::Magic | Rarity::Rare => error.clone().filter(|e| !e.starts_with("No ") || e.contains("remove")),
                _ => Some(if magic_tier { "Needs a Magic item" } else { "Needs a Rare item" }.to_owned()),
            };
            let name = ["Lesser ", "Greater ", "Perfect "]
                .iter()
                .fold(essence.name.as_str(), |n, p| n.strip_prefix(p).unwrap_or(n))
                .trim_start_matches("Essence of ")
                .to_owned();
            let tier = EssenceUse {
                option: EssenceOption { name: essence.name.clone(), tier: essence.tier, text: target.text.clone(), kind: target.kind },
                why_not,
            };
            match families.iter_mut().find(|f| f.name == name) {
                Some(family) => family.tiers.push(tier),
                None => families.push(EssenceFamily { name, tiers: vec![tier] }),
            }
        }
        for family in &mut families {
            family.tiers.sort_by_key(|t| t.option.tier as u8);
        }
        families
    }

    /// The basic orbs that work on the item.
    pub fn default_selection(&self) -> Selection {
        let currencies = currency::BASIC
            .iter()
            .filter(|c| self.apply(**c, c.default_grade(), &[]).error.is_none())
            .map(|c| (*c, c.default_grade()))
            .collect();
        Selection { currencies, omens: Vec::new() }
    }

    pub fn grades(&self, currency: Currency) -> Vec<&'static GradeDef> {
        currency.grades_for(self.class.as_deref())
    }

    /// The omens that change a currency, with what each does, that can work on this item.
    pub fn omens(&self, currency: Currency) -> Vec<(&'static str, String)> {
        currency
            .omens()
            .iter()
            .filter(|name| self.data.omens.contains_key(**name) && currency::omen_fits(currency, name, self.class.as_deref()))
            // A lord's omen only where that lord has a modifier this item can take.
            .filter(|name| {
                currency::omen_lord(name).is_none_or(|lord| {
                    let pool = &self.desecrated;
                    pool.prefixes.iter().chain(&pool.suffixes).any(|f| f.lord.as_deref() == Some(lord))
                })
            })
            .map(|name| {
                let effect = self.data.omens[*name].as_str();
                let effect = effect.strip_prefix("While this item is active in your inventory").unwrap_or(effect);
                (*name, effect.trim_start_matches([',', ' ']).to_owned())
            })
            .collect()
    }

    /// Everything the window shows for one choice of currencies and omens.
    pub fn show(&self, selection: &Selection) -> Shown {
        let picked: Vec<Picked> = currency::ALL
            .iter()
            .filter(|c| selection.has(**c))
            .map(|c| {
                let grade = selection.grade_of(*c);
                Picked { currency: *c, grade, outcome: self.apply(*c, grade, &selection.omens) }
            })
            .collect();
        let usable: Vec<&Picked> = picked.iter().filter(|p| p.outcome.error.is_none()).collect();
        let none_applies = !picked.is_empty() && usable.is_empty();
        let adders: Vec<&Picked> = usable.iter().copied().filter(|p| p.outcome.adds()).collect();
        let item = &self.item;
        let max = item.max_affixes();

        // What can roll on each side: the union of the ticked currencies, or everything.
        let combined = |kind: Kind| -> Option<Vec<Possible>> {
            if picked.is_empty() {
                return Some(
                    self.possible
                        .side(kind)
                        .iter()
                        .map(|f| Possible { family: f.clone(), by: Vec::new(), chance: None, chances_by: Vec::new(), shares: HashMap::new() })
                        .collect(),
                );
            }
            let lists: Vec<(&Picked, &Vec<Family>)> =
                usable.iter().filter_map(|p| p.outcome.side(kind).map(|list| (*p, list))).collect();
            if lists.is_empty() {
                return None;
            }
            let mut out: Vec<Possible> = Vec::new();
            for (p, list) in lists {
                for family in list {
                    match out.iter_mut().find(|x| x.family.family == family.family) {
                        Some(found) => {
                            found.by.push((p.currency, family.tiers.clone()));
                            for tier in &family.tiers {
                                if !found.family.tiers.iter().any(|t| t.tier == tier.tier) {
                                    found.family.tiers.push(tier.clone());
                                }
                            }
                            found.family.tiers.sort_by_key(|t| t.tier);
                        }
                        None => out.push(Possible {
                            family: family.clone(),
                            by: vec![(p.currency, family.tiers.clone())],
                            chance: None,
                            chances_by: Vec::new(),
                            shares: HashMap::new(),
                        }),
                    }
                }
            }
            out.sort_by(|a, b| a.family.text().cmp(b.family.text()));
            Some(out)
        };

        let mut groups: Vec<Group> = [Kind::Prefix, Kind::Suffix]
            .into_iter()
            .map(|kind| {
                let mod_kind = if kind == Kind::Prefix { ModKind::Prefix } else { ModKind::Suffix };
                let used = item.count(mod_kind);
                let current = item
                    .mods
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| m.kind == mod_kind)
                    .map(|(index, m)| Current {
                        index,
                        m: m.clone(),
                        tiers: self.mod_tiers.get(index).cloned().flatten(),
                        level: self.mod_levels.get(index).copied().flatten(),
                        removed_by: usable
                            .iter()
                            .filter(|p| p.outcome.removable.contains(&index))
                            .map(|p| (p.currency, p.outcome.remove_chance))
                            .collect(),
                        fracture: usable
                            .iter()
                            .find(|p| p.outcome.fracturable.contains(&index))
                            .and_then(|p| p.outcome.fracture_chance),
                    })
                    .collect();
                let mut possible = combined(kind);
                let listed = possible.as_ref().is_some_and(|l| !l.is_empty())
                    && !none_applies
                    && (!picked.is_empty() || (item.locked().is_none() && item.rarity != Rarity::Unique && item.rarity != Rarity::Other));
                if !listed {
                    possible = None;
                }
                let destructive = if picked.is_empty() {
                    used >= max && item.rarity != Rarity::Normal && (!item.can_be_rare() || item.rarity == Rarity::Rare)
                } else {
                    usable.iter().any(|p| p.outcome.side(kind).is_some() && p.outcome.destructive)
                };
                let title = if !picked.is_empty() {
                    "CAN BE ADDED".to_owned()
                } else if used < max {
                    "CAN ROLL".to_owned()
                } else if item.rarity == Rarity::Normal {
                    "CAN ROLL AFTER AN UPGRADE · TRANSMUTATION OR ALCHEMY".to_owned()
                } else if !item.can_be_rare() {
                    "CAN ROLL AFTER REMOVING ONE · ANNULMENT".to_owned()
                } else if item.rarity == Rarity::Magic {
                    "CAN ROLL AFTER AN UPGRADE · REGAL".to_owned()
                } else {
                    "CAN ROLL BY REPLACING ONE · CHAOS".to_owned()
                };
                Group { kind, used, max, current, possible, title, destructive }
            })
            .collect();

        // The chances.
        let mut chance_notes = Vec::new();
        let erasure = if selection.omens.iter().any(|o| o == "Omen of Sinistral Erasure") {
            Some(Kind::Prefix)
        } else if selection.omens.iter().any(|o| o == "Omen of Dextral Erasure") {
            Some(Kind::Suffix)
        } else {
            None
        };
        let listed = |groups: &[Group]| -> Vec<Family> {
            groups.iter().flat_map(|g| g.possible.iter().flatten().map(|p| p.family.clone())).collect()
        };
        let any_desecrate = adders.iter().any(|p| p.currency == Currency::Desecrate);
        let chances: Option<Chances> = if adders.len() > 1 || any_desecrate {
            None
        } else if let Some(one) = adders.first().filter(|p| p.currency == Currency::Chaos) {
            chance::chaos_chances(
                &chaos_side(item, erasure, Kind::Prefix, listed_on(&one.outcome, Kind::Prefix)),
                &chaos_side(item, erasure, Kind::Suffix, listed_on(&one.outcome, Kind::Suffix)),
                &[Kind::Prefix, Kind::Suffix],
            )
        } else if adders.is_empty() && picked.is_empty() && item.rarity == Rarity::Rare {
            let free: Vec<Family> =
                groups.iter().filter(|g| g.used < g.max).flat_map(|g| g.possible.iter().flatten().map(|p| p.family.clone())).collect();
            let full: Vec<Kind> = groups.iter().filter(|g| g.used >= g.max && g.possible.is_some()).map(|g| g.kind).collect();
            if !free.is_empty() && !full.is_empty() {
                chance_notes.push("Side with room: the chance with an Exalted Orb. Full side: with a Chaos Orb, which removes one first.".into());
            } else if !full.is_empty() {
                chance_notes.push("The item is full: the chances are those of a Chaos Orb, which removes one first.".into());
            }
            let full_chances = (!full.is_empty())
                .then(|| {
                    chance::chaos_chances(
                        &chaos_side(item, erasure, Kind::Prefix, self.possible.prefixes.iter().collect()),
                        &chaos_side(item, erasure, Kind::Suffix, self.possible.suffixes.iter().collect()),
                        &full,
                    )
                })
                .flatten();
            Chances::merge(
                (!free.is_empty()).then(|| chance::family_chances(&free.iter().collect::<Vec<_>>())).flatten(),
                full_chances,
            )
        } else {
            let all = listed(&groups);
            chance::family_chances(&all.iter().collect::<Vec<_>>())
        };

        // With several adding currencies: each one's chances over what it alone can add.
        let chances_by: Vec<(Currency, Option<Chances>)> = if adders.len() > 1 {
            adders
                .iter()
                .map(|p| {
                    let chances = match p.currency {
                        Currency::Desecrate => None,
                        Currency::Chaos => {
                            chance::chaos_chances(
                                &chaos_side(item, erasure, Kind::Prefix, listed_on(&p.outcome, Kind::Prefix)),
                                &chaos_side(item, erasure, Kind::Suffix, listed_on(&p.outcome, Kind::Suffix)),
                                &[Kind::Prefix, Kind::Suffix],
                            )
                        }
                        _ => {
                            let own: Vec<Family> = groups
                                .iter()
                                .flat_map(|g| g.possible.iter().flatten())
                                .filter_map(|x| {
                                    let tiers = x.by.iter().find(|(c, _)| *c == p.currency)?.1.clone();
                                    Some(Family { tiers, ..x.family.clone() })
                                })
                                .collect();
                            chance::family_chances(&own.iter().collect::<Vec<_>>())
                        }
                    };
                    (p.currency, chances)
                })
                .collect()
        } else {
            Vec::new()
        };

        let shown_chances = chances.is_some() || chances_by.iter().any(|(_, c)| c.is_some());
        for group in &mut groups {
            for p in group.possible.iter_mut().flatten() {
                if let Some(chances) = &chances {
                    p.chance = chances.of(&p.family);
                    p.shares = chance::tier_shares(&p.family);
                }
                p.chances_by = chances_by.iter().map(|(c, chances)| (*c, chances.as_ref().and_then(|x| x.of(&p.family)))).collect();
            }
        }
        if shown_chances {
            if adders.len() > 1 {
                chance_notes.insert(0, "Chances when each ticked currency adds one modifier, from poe2db's spawn weights.".into());
            } else {
                chance_notes.insert(0, "Chance that a modifier is the one added, from poe2db's spawn weights.".into());
            }
            if self.estimated {
                chance_notes.push("poe2db has no weights for this item class: estimated from the same modifiers on other items.".into());
            }
            let incomplete = chances.as_ref().is_some_and(|c| c.incomplete) || chances_by.iter().any(|(_, c)| c.as_ref().is_some_and(|c| c.incomplete));
            if incomplete {
                chance_notes.push("Some weights are unknown (?): the other chances are a little high.".into());
            }
        } else if any_desecrate {
            chance_notes.push("Desecrated modifiers have no published weights: no chances for bones.".into());
        }

        let enchants = usable.iter().find(|p| !p.outcome.enchants.is_empty()).map(|p| p.outcome.enchants.clone()).unwrap_or_default();
        let essences = usable.iter().find(|p| !p.outcome.essences.is_empty()).map(|p| p.outcome.essences.clone()).unwrap_or_default();
        Shown { picked, groups, none_applies, chance_notes, enchants, essences }
    }
}

/// What an outcome can add on one side.
fn listed_on(outcome: &Outcome, kind: Kind) -> Vec<&Family> {
    outcome.side(kind).map(|list| list.iter().collect()).unwrap_or_default()
}

/// One side of a Rare item for the Chaos Orb's odds. With an Erasure omen, the other side
/// loses nothing.
fn chaos_side<'f>(item: &Item, erasure: Option<Kind>, kind: Kind, families: Vec<&'f Family>) -> ChaosSide<'f> {
    let mod_kind = if kind == Kind::Prefix { ModKind::Prefix } else { ModKind::Suffix };
    let removable = item.mods.iter().filter(|m| m.kind == mod_kind && !m.is_fractured()).count();
    ChaosSide {
        families,
        used: item.count(mod_kind),
        max: item.max_affixes(),
        removable: if erasure.is_some_and(|e| e != kind) { 0 } else { removable },
    }
}

/// "Armour / Evasion", from tags such as `str_dex_armour`.
fn defence(tags: &[String]) -> Option<String> {
    let tag = tags.iter().find(|t| {
        let Some(stem) = t.strip_suffix("_armour").or_else(|| t.strip_suffix("_shield")) else { return false };
        !stem.is_empty() && stem.split('_').all(|a| matches!(a, "str" | "dex" | "int"))
    })?;
    let stem = tag.rsplit_once('_')?.0;
    Some(
        stem.split('_')
            .map(|a| match a {
                "str" => "Armour",
                "dex" => "Evasion",
                _ => "Energy Shield",
            })
            .collect::<Vec<_>>()
            .join(" / "),
    )
}

fn base_stats(p: &data::BaseProps) -> String {
    let mut parts = Vec::new();
    if let Some(v) = p.armour {
        parts.push(format!("{v} AR"));
    }
    if let Some(v) = p.evasion {
        parts.push(format!("{v} EV"));
    }
    if let Some(v) = p.energy_shield {
        parts.push(format!("{v} ES"));
    }
    if let Some((lo, hi)) = p.physical {
        parts.push(format!("{lo}-{hi} PHYS"));
        if let Some(aps) = p.attacks_per_second {
            parts.push(format!("{aps} APS"));
            parts.push(format!("{:.1} DPS", (lo + hi) / 2. * aps));
        }
    }
    if let Some(v) = p.crit {
        parts.push(format!("{v}% CRIT"));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests;

/// The odds of getting the modifiers picked as targets, with one ticked currency.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TargetOdds {
    pub currency: Currency,
    /// The chance one use adds one of the targets.
    pub per_use: f64,
    /// How many uses that takes on average (1 / chance).
    pub uses: f64,
    /// Orbs that add one modifier at a time to a free slot (Exalted, Augmentation): the chance
    /// the next uses add every target, one after the other. `None` when there are no free
    /// slots for them all, or with a single target.
    pub all_in_a_row: Option<f64>,
    /// The targets need more free slots than the item has.
    pub no_room: bool,
    /// Some weights are unknown: the odds are rough.
    pub partial: bool,
}

impl Shown {
    /// The odds of the targets with each ticked currency that can add them.
    pub fn target_odds(&self, targets: &[pool::FamilyKey]) -> Vec<TargetOdds> {
        if targets.is_empty() {
            return Vec::new();
        }
        let mut currencies: Vec<Currency> = Vec::new();
        for p in self.groups.iter().flat_map(|g| g.possible.iter().flatten()) {
            for (c, _) in &p.by {
                if !currencies.contains(c) {
                    currencies.push(*c);
                }
            }
        }
        currencies.sort();
        currencies
            .into_iter()
            .filter_map(|currency| {
                // Each family's chance with this currency, by side.
                let mut all: Vec<(Kind, pool::FamilyKey, f64)> = Vec::new();
                let mut partial = false;
                for group in &self.groups {
                    for p in group.possible.iter().flatten() {
                        let chance = if p.chances_by.is_empty() {
                            p.by.iter().any(|(c, _)| *c == currency).then_some(p.chance).flatten()
                        } else {
                            p.chances_by.iter().find(|(c, _)| *c == currency).and_then(|(_, ch)| *ch)
                        };
                        let Some(chance) = chance else { continue };
                        partial |= chance.partial;
                        match chance.chance {
                            Some(x) => all.push((group.kind, p.family.key(), x)),
                            None => partial = true,
                        }
                    }
                }
                let wanted: Vec<&(Kind, pool::FamilyKey, f64)> = all.iter().filter(|(_, k, _)| targets.contains(k)).collect();
                if wanted.is_empty() {
                    return None;
                }
                let per_use: f64 = wanted.iter().map(|(_, _, x)| x).sum();
                let free = |kind: Kind| self.groups.iter().find(|g| g.kind == kind).map_or(0, |g| g.max.saturating_sub(g.used));
                let need = |kind: Kind| targets.iter().filter(|k| k.kind == kind).count();
                let no_room = need(Kind::Prefix) > free(Kind::Prefix) || need(Kind::Suffix) > free(Kind::Suffix);
                let one_at_a_time = matches!(currency, Currency::Exalted | Currency::Aug);
                let all_in_a_row = (one_at_a_time && targets.len() > 1 && wanted.len() == targets.len() && !no_room).then(|| {
                    let side_total = |kind: Kind| all.iter().filter(|(k, _, _)| *k == kind).map(|(_, _, x)| x).sum::<f64>();
                    in_a_row(&wanted, side_total(Kind::Prefix), side_total(Kind::Suffix), free(Kind::Prefix), free(Kind::Suffix))
                });
                Some(TargetOdds { currency, per_use, uses: if per_use > 0. { 1. / per_use } else { f64::INFINITY }, all_in_a_row, no_room, partial })
            })
            .collect()
    }
}

/// The chance the next uses add every one of `wanted`, in any order. Each pick is weighted
/// among what can still roll: what was added leaves the pool, and so does a side once full.
/// Modifiers that share a group with one added still count, so it is a little low.
fn in_a_row(wanted: &[&(Kind, pool::FamilyKey, f64)], prefixes: f64, suffixes: f64, free_prefix: usize, free_suffix: usize) -> f64 {
    fn go(left: &[(Kind, f64)], pool: (f64, f64), free: (usize, usize)) -> f64 {
        if left.is_empty() {
            return 1.;
        }
        let total = (if free.0 > 0 { pool.0 } else { 0. }) + (if free.1 > 0 { pool.1 } else { 0. });
        if total <= 0. {
            return 0.;
        }
        let mut sum = 0.;
        for (i, (kind, x)) in left.iter().enumerate() {
            let prefix = *kind == Kind::Prefix;
            let rest: Vec<(Kind, f64)> = left.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, v)| *v).collect();
            let pool = if prefix { (pool.0 - x, pool.1) } else { (pool.0, pool.1 - x) };
            let free = if prefix { (free.0 - 1, free.1) } else { (free.0, free.1 - 1) };
            sum += x / total * go(&rest, pool, free);
        }
        sum
    }
    let left: Vec<(Kind, f64)> = wanted.iter().map(|(k, _, x)| (*k, *x)).collect();
    go(&left, (prefixes, suffixes), (free_prefix, free_suffix))
}
