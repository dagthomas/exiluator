//! Reads the text the game copies for an item. The advanced copy (Ctrl+Alt+C) heads each
//! modifier with its kind, affix name and tier:
//! `{ Prefix Modifier "Smouldering" (Tier: 9) — Damage, Elemental, Fire, Attack }`.

const SEPARATOR: &str = "--------";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
    /// Currency, gems and the like: nothing to craft.
    Other,
}

impl Rarity {
    fn read(text: &str) -> Rarity {
        match text {
            "Normal" => Rarity::Normal,
            "Magic" => Rarity::Magic,
            "Rare" => Rarity::Rare,
            "Unique" => Rarity::Unique,
            _ => Rarity::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Rarity::Normal => "Normal",
            Rarity::Magic => "Magic",
            Rarity::Rare => "Rare",
            Rarity::Unique => "Unique",
            Rarity::Other => "Other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum ModKind {
    Prefix,
    Suffix,
    Implicit,
    Unique,
}

impl ModKind {
    pub fn is_affix(self) -> bool {
        matches!(self, ModKind::Prefix | ModKind::Suffix)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ItemMod {
    pub kind: ModKind,
    /// Words before "Prefix Modifier": "Fractured", "Desecrated", "Crafted"…
    pub qualifier: Option<String>,
    /// The affix name ("Smouldering").
    pub name: Option<String>,
    pub tier: Option<u32>,
    pub tags: Vec<String>,
    /// The stat lines as the game shows them (a hybrid modifier has several).
    pub lines: Vec<String>,
}

impl ItemMod {
    pub fn is_fractured(&self) -> bool {
        self.qualifier.as_deref().is_some_and(|q| q.contains("Fractured"))
    }

    /// A Desecrated modifier, revealed or not.
    pub fn is_desecrated(&self) -> bool {
        self.qualifier.as_deref().is_some_and(|q| q.contains("Desecrated"))
            || self.lines.iter().any(|l| l.contains("Unrevealed") || l.contains("Desecrated"))
    }

    /// A Desecrated modifier not revealed at the Well of Souls yet.
    pub fn is_unrevealed(&self) -> bool {
        self.is_desecrated()
            && self.lines.iter().any(|l| l.contains("Unrevealed") || l == "Desecrated Prefix" || l == "Desecrated Suffix")
    }
}

/// A weapon's damage as the game shows it, quality and its own modifiers included.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct WeaponStats {
    pub physical: Option<(f64, f64)>,
    pub elemental: Vec<(f64, f64)>,
    pub chaos: Option<(f64, f64)>,
    pub attacks_per_second: f64,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Dps {
    pub physical: f64,
    pub elemental: f64,
    pub chaos: f64,
    pub total: f64,
    /// Physical DPS at 20% quality, when it has less and can still get it.
    pub physical_at_q20: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Item {
    /// As the game names it, plural: "Two Hand Swords", "Rings".
    pub class: String,
    pub rarity: Rarity,
    /// A rare or unique item's own name.
    pub name: Option<String>,
    /// The base for normal, rare and unique items; the whole name line for magic ones.
    pub base_type: String,
    pub item_level: Option<u32>,
    pub quality: Option<u32>,
    /// Augment sockets ("Sockets: S S").
    pub sockets: usize,
    pub corrupted: bool,
    pub sanctified: bool,
    pub mirrored: bool,
    pub unidentified: bool,
    /// Copied with Ctrl+Alt+C: the modifiers carry their kind and tier.
    pub advanced: bool,
    pub mods: Vec<ItemMod>,
    pub weapon: Option<WeaponStats>,
}

impl Item {
    pub fn parse(text: &str) -> Option<Item> {
        let text = text.replace('\r', "");
        let mut sections: Vec<Vec<&str>> = vec![Vec::new()];
        for line in text.lines().map(str::trim_end) {
            if line == SEPARATOR {
                sections.push(Vec::new());
            } else if !line.is_empty() {
                sections.last_mut()?.push(line);
            }
        }

        let header = sections.first()?;
        let class = header.iter().find_map(|l| l.strip_prefix("Item Class: "))?.trim().to_owned();
        let rarity = Rarity::read(header.iter().find_map(|l| l.strip_prefix("Rarity: "))?.trim());
        let names: Vec<&str> = header
            .iter()
            .copied()
            .filter(|l| !l.starts_with("Item Class: ") && !l.starts_with("Rarity: "))
            .collect();
        let mut item = Item {
            class,
            rarity,
            name: (names.len() >= 2).then(|| names[0].to_owned()),
            base_type: names.last().copied().unwrap_or_default().to_owned(),
            item_level: None,
            quality: None,
            sockets: 0,
            corrupted: false,
            sanctified: false,
            mirrored: false,
            unidentified: false,
            advanced: false,
            mods: Vec::new(),
            weapon: None,
        };

        for section in sections.iter().skip(1) {
            item.read_section(section);
        }
        item.weapon = sections.get(1).and_then(|lines| weapon_stats(lines));
        Some(item)
    }

    fn read_section(&mut self, section: &[&str]) {
        for line in section {
            if let Some(level) = line.strip_prefix("Item Level: ") {
                self.item_level = level.trim().parse().ok();
            }
            if let Some(quality) = line.strip_prefix("Quality: +") {
                self.quality = quality.split('%').next().and_then(|q| q.parse().ok());
            }
            if let Some(sockets) = line.strip_prefix("Sockets: ") {
                self.sockets = sockets.split_whitespace().count();
            }
            match *line {
                "Corrupted" => self.corrupted = true,
                "Sanctified" => self.sanctified = true,
                "Mirrored" => self.mirrored = true,
                _ => {}
            }
            if *line == "Unidentified" || line.starts_with("Unidentified (") {
                self.unidentified = true;
            }
        }
        if !section.iter().any(|l| mod_header(l).is_some()) {
            return;
        }
        self.advanced = true;
        for line in section {
            if let Some(header) = mod_header(line) {
                self.mods.push(header);
            } else if let Some(current) = self.mods.last_mut() {
                current.lines.push((*line).to_owned());
            }
        }
    }

    /// Flasks, charms and tablets never become Rare through currency.
    pub fn can_be_rare(&self) -> bool {
        !["Flask", "Flasks", "Charm", "Charms", "Tablet", "Tablets"]
            .iter()
            .any(|end| self.class.ends_with(&format!(" {end}")) || self.class == *end)
    }

    pub fn is_jewel(&self) -> bool {
        self.class.ends_with("Jewel") || self.class.ends_with("Jewels")
    }

    /// Most prefixes (and suffixes) the item can have at its rarity.
    pub fn max_affixes(&self) -> usize {
        self.max_affixes_as(self.rarity)
    }

    pub fn max_affixes_as(&self, rarity: Rarity) -> usize {
        match rarity {
            Rarity::Magic => 1,
            Rarity::Rare if self.is_jewel() => 2,
            Rarity::Rare => 3,
            _ => 0,
        }
    }

    pub fn count(&self, kind: ModKind) -> usize {
        self.mods.iter().filter(|m| m.kind == kind).count()
    }

    /// Something copied without Ctrl+Alt+C: affix kinds and tiers are unknown.
    pub fn is_simple_copy(&self) -> bool {
        !self.advanced && !self.unidentified && self.rarity != Rarity::Normal
    }

    pub fn locked(&self) -> Option<&'static str> {
        if self.corrupted {
            Some("Corrupted items can't be modified.")
        } else if self.sanctified {
            Some("Sanctified items can't be modified.")
        } else if self.mirrored {
            Some("Mirrored items can't be modified.")
        } else {
            None
        }
    }

    pub fn dps(&self) -> Option<Dps> {
        let w = self.weapon.as_ref()?;
        let average = |r: Option<(f64, f64)>| r.map_or(0., |(lo, hi)| (lo + hi) / 2.);
        let physical = average(w.physical) * w.attacks_per_second;
        let elemental = w.elemental.iter().map(|r| average(Some(*r))).sum::<f64>() * w.attacks_per_second;
        let chaos = average(w.chaos) * w.attacks_per_second;
        let quality = f64::from(self.quality.unwrap_or(0));
        let physical_at_q20 = (physical > 0. && quality < 20. && self.locked().is_none())
            // Quality is a multiplier of its own in PoE2, not part of "increased Physical Damage".
            .then(|| physical * 120. / (100. + quality));
        Some(Dps { physical, elemental, chaos, total: physical + elemental + chaos, physical_at_q20 })
    }
}

/// `{ Fractured Prefix Modifier "Name" (Tier: 3) — Tag, Tag }`, read into an empty modifier.
fn mod_header(line: &str) -> Option<ItemMod> {
    let body = line.strip_prefix("{ ")?.strip_suffix(" }")?;
    let (body, tags) = match body.split_once(" — ").or_else(|| body.split_once(" – ")) {
        Some((body, tags)) => (body, tags.split(", ").map(str::to_owned).collect()),
        None => (body, Vec::new()),
    };
    let (before, after) = body.split_once(" Modifier")?;
    let (qualifier, kind) = match before.rsplit_once(' ') {
        Some((qualifier, kind)) => (Some(qualifier.to_owned()), kind),
        None => (None, before),
    };
    let kind = match kind {
        "Prefix" => ModKind::Prefix,
        "Suffix" => ModKind::Suffix,
        "Implicit" => ModKind::Implicit,
        "Unique" => ModKind::Unique,
        _ => return None,
    };
    let name = after
        .split_once('"')
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(name, _)| name.to_owned())
        .filter(|name| !name.is_empty());
    let tier = ["(Tier: ", "(Rank: "]
        .iter()
        .find_map(|label| after.split_once(label))
        .and_then(|(_, rest)| rest.split(')').next())
        .and_then(|n| n.trim().parse().ok());
    Some(ItemMod { kind, qualifier, name, tier, tags, lines: Vec::new() })
}

fn ranges(text: &str) -> Vec<(f64, f64)> {
    text.split(", ")
        .filter_map(|part| {
            let range = part.split_whitespace().next()?;
            let (lo, hi) = range.split_once('-')?;
            Some((lo.parse().ok()?, hi.parse().ok()?))
        })
        .collect()
}

fn weapon_stats(lines: &[&str]) -> Option<WeaponStats> {
    let mut stats = WeaponStats::default();
    let sum = |list: Vec<(f64, f64)>| list.into_iter().reduce(|a, b| (a.0 + b.0, a.1 + b.1));
    for line in lines {
        let Some((label, value)) = line.split_once(": ") else { continue };
        match label {
            "Attacks per Second" => {
                stats.attacks_per_second = value.split_whitespace().next()?.replace(',', ".").parse().ok()?;
            }
            "Physical Damage" => stats.physical = sum(ranges(value)),
            "Chaos Damage" => stats.chaos = sum(ranges(value)),
            "Elemental Damage" | "Fire Damage" | "Cold Damage" | "Lightning Damage" => {
                stats.elemental.extend(ranges(value));
            }
            _ => {}
        }
    }
    (stats.attacks_per_second > 0.).then_some(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOW: &str = "Item Class: Bows
Rarity: Rare
Grim Thirst
Recurve Bow
--------
Physical Damage: 20-41 (augmented)
Lightning Damage: 1-30 (augmented)
Critical Hit Chance: 5.00%
Attacks per Second: 1.10
--------
Item Level: 50
--------
{ Fractured Prefix Modifier \"Tempered\" (Tier: 5) — Damage, Physical, Attack }
30(25-34)% increased Physical Damage
{ Prefix Modifier \"Humming\" (Tier: 6) — Damage, Elemental, Lightning, Attack }
Adds 1(1-2) to 30(25-33) Lightning Damage
{ Suffix Modifier \"of Skill\" (Tier: 4) — Attack, Speed }
8(8-10)% increased Attack Speed
--------
Corrupted";

    #[test]
    fn reads_an_advanced_copy() {
        let item = Item::parse(BOW).unwrap();
        assert_eq!(item.class, "Bows");
        assert_eq!(item.rarity, Rarity::Rare);
        assert_eq!(item.name.as_deref(), Some("Grim Thirst"));
        assert_eq!(item.base_type, "Recurve Bow");
        assert_eq!(item.item_level, Some(50));
        assert!(item.corrupted && item.advanced);
        assert_eq!(item.mods.len(), 3);
        assert_eq!(item.mods[0].qualifier.as_deref(), Some("Fractured"));
        assert!(item.mods[0].is_fractured());
        assert_eq!(item.mods[1].name.as_deref(), Some("Humming"));
        assert_eq!(item.mods[1].tier, Some(6));
        assert_eq!(item.mods[2].kind, ModKind::Suffix);
        assert_eq!(item.mods[2].lines, ["8(8-10)% increased Attack Speed"]);
        assert_eq!(item.count(ModKind::Prefix), 2);
        assert_eq!(item.max_affixes(), 3);
    }

    #[test]
    fn works_out_dps() {
        let dps = Item::parse(BOW).unwrap().dps().unwrap();
        assert!((dps.physical - 33.55).abs() < 0.01);
        assert!((dps.elemental - 17.05).abs() < 0.01);
        // Corrupted: no quality to add.
        assert_eq!(dps.physical_at_q20, None);
    }

    #[test]
    fn knows_what_cannot_be_rare() {
        let flask = Item::parse("Item Class: Life Flasks\nRarity: Magic\nUltimate Life Flask\n").unwrap();
        assert!(!flask.can_be_rare());
        // A Magic item with no modifier headers was copied without Ctrl+Alt+C.
        assert!(flask.is_simple_copy());
        assert!(Item::parse(BOW).unwrap().can_be_rare());
    }
}
