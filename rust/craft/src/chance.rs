//! The chance of each modifier when a currency adds one: its tiers' spawn weights over the
//! weights of everything that can roll then, prefixes and suffixes together.

use std::collections::HashMap;

use crate::data::Kind;
use crate::pool::{Family, FamilyKey};

#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize)]
pub struct Chance {
    /// 0 to 1; `None` when its weight is unknown.
    pub chance: Option<f64>,
    /// Some of its tiers have no known weight: they are left out of the chance.
    pub partial: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Chances {
    pub families: HashMap<FamilyKey, Chance>,
    /// Some weights are unknown: the other chances are a little too high.
    pub incomplete: bool,
}

impl Chances {
    pub fn of(&self, family: &Family) -> Option<Chance> {
        self.families.get(&family.key()).copied()
    }

    /// Both in one; their keys are on different sides.
    pub fn merge(a: Option<Chances>, b: Option<Chances>) -> Option<Chances> {
        match (a, b) {
            (Some(mut a), Some(b)) => {
                a.incomplete |= b.incomplete;
                a.families.extend(b.families);
                Some(a)
            }
            (a, b) => a.or(b),
        }
    }

    fn record(&mut self, family: &Family, chance: f64) {
        let known = family.tiers.iter().filter(|t| t.weight.is_some()).count();
        if known == 0 {
            self.incomplete = true;
            self.families.insert(family.key(), Chance::default());
            return;
        }
        let partial = known < family.tiers.len();
        self.incomplete |= partial;
        self.families.insert(family.key(), Chance { chance: Some(chance), partial });
    }
}

/// One modifier added out of `families`. `None` when no weight is known at all.
pub fn family_chances(families: &[&Family]) -> Option<Chances> {
    let total: f64 = families.iter().map(|f| f.weight()).sum();
    if total <= 0. {
        return None;
    }
    let mut out = Chances::default();
    for family in families {
        out.record(family, family.weight() / total);
    }
    Some(out)
}

/// One side of a Rare item, for the Chaos Orb.
#[derive(Debug, Clone)]
pub struct ChaosSide<'a> {
    /// What can roll on it (the item's own families are already out).
    pub families: Vec<&'a Family>,
    pub used: usize,
    pub max: usize,
    /// How many of its modifiers the orb can remove (fractured ones stay).
    pub removable: usize,
}

impl ChaosSide<'_> {
    fn weight(&self) -> f64 {
        self.families.iter().map(|f| f.weight()).sum()
    }
}

/// Chaos Orb: one removable modifier goes at random, then one is added on a side with room
/// after that. A family's chance adds up, over each side the removed one can come from, the
/// odds of removing from that side times its weight over the weights of the sides with room
/// then. Only the families of the `report` sides are returned. The removed family coming
/// back is left out.
pub fn chaos_chances(prefix: &ChaosSide, suffix: &ChaosSide, report: &[Kind]) -> Option<Chances> {
    let removable = prefix.removable + suffix.removable;
    if removable == 0 {
        return None;
    }
    let sides = [(Kind::Prefix, prefix), (Kind::Suffix, suffix)];
    let mut chance: HashMap<FamilyKey, f64> = HashMap::new();
    for (from, side) in sides {
        let odds = side.removable as f64 / removable as f64;
        if odds == 0. {
            continue;
        }
        let open: Vec<&ChaosSide> = sides
            .iter()
            .filter(|(kind, s)| s.used.saturating_sub(usize::from(*kind == from)) < s.max)
            .map(|(_, s)| *s)
            .collect();
        let total: f64 = open.iter().map(|s| s.weight()).sum();
        if total <= 0. {
            continue;
        }
        for side in open {
            for family in &side.families {
                *chance.entry(family.key()).or_default() += odds * family.weight() / total;
            }
        }
    }
    if chance.is_empty() {
        return None;
    }
    let mut out = Chances::default();
    for (kind, side) in sides {
        if !report.contains(&kind) {
            continue;
        }
        for family in &side.families {
            out.record(family, chance.get(&family.key()).copied().unwrap_or(0.));
        }
    }
    Some(out)
}

/// Each tier's share within its family, for the tier list: tier number -> 0 to 1.
pub fn tier_shares(family: &Family) -> HashMap<u32, f64> {
    let total = family.weight();
    if total <= 0. {
        return HashMap::new();
    }
    family.tiers.iter().filter_map(|t| Some((t.tier, t.weight? / total))).collect()
}

/// `12 %`, `3.4 %`, `< 0.1 %`.
pub fn format(chance: f64) -> String {
    let percent = chance * 100.;
    if percent >= 9.95 {
        format!("{} %", percent.round())
    } else if percent >= 0.1 {
        format!("{percent:.1} %")
    } else {
        "< 0.1 %".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::Tier;

    fn family(kind: Kind, name: &str, weights: &[Option<f64>]) -> Family {
        let tiers: Vec<Tier> = weights
            .iter()
            .enumerate()
            .map(|(i, w)| Tier { tier: i as u32 + 1, name: format!("{name}{i}"), level: 1, text: name.into(), weight: *w })
            .collect();
        Family { kind, family: name.into(), all_tiers: tiers.clone(), tiers, abyssal: false, lord: None }
    }

    #[test]
    fn shares_the_weights() {
        let life = family(Kind::Prefix, "life", &[Some(100.), Some(300.)]);
        let speed = family(Kind::Suffix, "speed", &[Some(600.)]);
        let chances = family_chances(&[&life, &speed]).unwrap();
        assert_eq!(chances.of(&life).unwrap().chance, Some(0.4));
        assert_eq!(chances.of(&speed).unwrap().chance, Some(0.6));
        assert!(!chances.incomplete);
        let shares = tier_shares(&life);
        assert_eq!(shares[&1], 0.25);
    }

    #[test]
    fn marks_unknown_weights() {
        let life = family(Kind::Prefix, "life", &[Some(100.), None]);
        let odd = family(Kind::Suffix, "odd", &[None]);
        let chances = family_chances(&[&life, &odd]).unwrap();
        assert!(chances.incomplete);
        assert!(chances.of(&life).unwrap().partial);
        assert_eq!(chances.of(&odd).unwrap().chance, None);
        assert!(family_chances(&[&odd]).is_none());
    }

    #[test]
    fn chaos_on_a_full_item() {
        // Three prefixes and three suffixes, all removable: the new one lands on the side
        // the removed one came from, half the time each.
        let a = family(Kind::Prefix, "a", &[Some(100.)]);
        let b = family(Kind::Prefix, "b", &[Some(300.)]);
        let c = family(Kind::Suffix, "c", &[Some(500.)]);
        let prefix = ChaosSide { families: vec![&a, &b], used: 3, max: 3, removable: 3 };
        let suffix = ChaosSide { families: vec![&c], used: 3, max: 3, removable: 3 };
        let chances = chaos_chances(&prefix, &suffix, &[Kind::Prefix, Kind::Suffix]).unwrap();
        assert_eq!(chances.of(&a).unwrap().chance, Some(0.125));
        assert_eq!(chances.of(&b).unwrap().chance, Some(0.375));
        assert_eq!(chances.of(&c).unwrap().chance, Some(0.5));
    }

    #[test]
    fn formats() {
        assert_eq!(format(0.5), "50 %");
        assert_eq!(format(0.034), "3.4 %");
        assert_eq!(format(0.0001), "< 0.1 %");
    }
}
