//! Every other item-modifying currency, and what can go in an Augment Socket.
//!
//! The craft rules model the currencies that add or remove modifiers (`currency`). The rest
//! (quality currencies, Catalysts, Artificer's Orb, Fluxes, Alloys, Distilled Emotions,
//! Infusers, Orbs of Sacrifice, Hinekora's Lock, the Mirror…) are listed with the game's own
//! description, and whether they can be used on this item. That is read from the game's
//! directions ("left click a ring or amulet to apply it") and description ("…on a Rare
//! Armour").

use crate::currency;
use crate::data::{Augment, Data, OtherCurrency};
use crate::item::{Item, Rarity};

/// Whether one of those currencies can be used on the item now.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub enum Fit {
    /// It can, with what it would do here when that is known.
    Yes(Option<String>),
    /// It is for this kind of item, but not as it is now (another rarity, not corrupted…).
    NotNow(String),
    /// It may: the game decides on something the copied text doesn't show.
    Maybe(String),
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct OtherUse {
    pub currency: &'static OtherCurrency,
    pub fit: Fit,
}

/// What it is used on, read from the game's words.
#[derive(Debug, Default, PartialEq)]
struct Target {
    rarities: Vec<Rarity>,
    /// Item classes; `None` when any item.
    classes: Option<Vec<&'static str>>,
    corrupted: bool,
    non_unique: bool,
    /// Basic jewels (`Some(false)`) or Time-Lost ones (`Some(true)`).
    time_lost: Option<bool>,
    socketed: bool,
    unidentified: bool,
}

const ONE_HAND: [&str; 7] = ["One Hand Sword", "One Hand Axe", "One Hand Mace", "Claw", "Dagger", "Spear", "Flail"];
const TWO_HAND: [&str; 5] = ["Two Hand Sword", "Two Hand Axe", "Two Hand Mace", "Warstaff", "Talisman"];
const RANGED: [&str; 2] = ["Bow", "Crossbow"];
const SHIELDS: [&str; 4] = ["TowerShield", "Targe", "CrestShield", "Buckler"];
const ARMOUR: [&str; 4] = ["Body Armour", "Helmet", "Gloves", "Boots"];

fn martial() -> Vec<&'static str> {
    ONE_HAND.iter().chain(&TWO_HAND).chain(&RANGED).copied().collect()
}

fn armour() -> Vec<&'static str> {
    ARMOUR.iter().chain(&SHIELDS).copied().chain(["Focus"]).collect()
}

fn equipment() -> Vec<&'static str> {
    let mut all = martial();
    all.extend(["Wand", "Staff", "Sceptre", "TrapTool", "Quiver", "Amulet", "Ring", "Belt"]);
    all.extend(armour());
    all
}

/// `phrase` as whole words in `text` (a plural `s` allowed).
fn has(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + phrase.len()..].chars().next();
        before.is_none_or(|c| !c.is_alphanumeric() && c != '-') && after.is_none_or(|c| !c.is_alphanumeric() || c == 's')
    })
}

/// The item classes a text names, or `None` when it names none.
fn classes_in(text: &str) -> Option<Vec<&'static str>> {
    let mut found: Vec<&'static str> = Vec::new();
    let mut named = false;
    let mut add = |list: &[&'static str]| {
        named = true;
        found.extend_from_slice(list);
    };
    // Things that aren't equipment: never this window's items.
    for never in ["skill gem", "support gem", "gem", "soul core", "runic remnant", "strongbox", "voidstone"] {
        if has(text, never) {
            add(&[]);
        }
    }
    if has(text, "martial weapon") {
        add(&martial());
    } else if has(text, "weapon") {
        let mut weapons = martial();
        weapons.extend(["Wand", "Staff", "Sceptre", "TrapTool"]);
        add(&weapons);
    }
    if has(text, "armour") {
        add(&armour());
    }
    if has(text, "equipment") || has(text, "equipable") {
        add(&equipment());
    }
    for (word, class) in [
        ("wand", "Wand"),
        ("staff", "Staff"),
        ("sceptre", "Sceptre"),
        ("quiver", "Quiver"),
        ("belt", "Belt"),
        ("ring", "Ring"),
        ("amulet", "Amulet"),
        ("jewel", "Jewel"),
        ("charm", "UtilityFlask"),
        ("tablet", "TowerAugmentation"),
        ("waystone", "Map"),
        ("map", "Map"),
    ] {
        if has(text, word) {
            add(&[class]);
        }
    }
    if has(text, "flask") {
        add(&["LifeFlask", "ManaFlask"]);
    }
    named.then_some(found)
}

fn rarities_in(text: &str) -> Vec<Rarity> {
    let text = text.replace("non-unique", "");
    [("normal", Rarity::Normal), ("magic", Rarity::Magic), ("rare", Rarity::Rare), ("unique", Rarity::Unique)]
        .into_iter()
        .filter(|(word, _)| has(&text, word))
        .map(|(_, rarity)| rarity)
        .collect()
}

fn target_of(c: &OtherCurrency) -> Target {
    let target = c.target.to_lowercase();
    // The description's first sentence often says more ("…on a Rare Armour").
    let text = c.text.lines().next().unwrap_or_default().to_lowercase();
    let mut classes = classes_in(&target);
    if let Some(from_text) = classes_in(&text) {
        classes = Some(match classes {
            Some(list) if !list.is_empty() && !from_text.is_empty() => {
                let both: Vec<&'static str> = list.iter().copied().filter(|c| from_text.contains(c)).collect();
                if both.is_empty() { list } else { both }
            }
            Some(list) if !list.is_empty() => list,
            _ => from_text,
        });
    }
    let mut rarities = rarities_in(&target);
    if rarities.is_empty() {
        rarities = rarities_in(&text);
    }
    let either = |word: &str| has(&target, word) || has(&text, word);
    Target {
        rarities,
        classes,
        corrupted: either("corrupted"),
        non_unique: either("non-unique"),
        time_lost: if either("time-lost jewel") {
            Some(true)
        } else if either("basic jewel") {
            Some(false)
        } else {
            None
        },
        socketed: has(&target, "socketed"),
        unidentified: has(&target, "unidentified"),
    }
}

/// Currencies whose rules the craft check models, left out of the others.
fn modelled(name: &str) -> bool {
    let plain = ["Greater ", "Perfect ", "Lesser "].iter().fold(name, |n, p| n.strip_prefix(p).unwrap_or(n));
    currency::ALL.iter().any(|c| c.name() == plain)
        || name.contains("Essence of")
        || ["Rib", "Jawbone", "Collarbone", "Cranium", "Vertebrae"].iter().any(|bone| name.ends_with(bone))
        || currency::reforge_materials().contains(&name)
}

fn list(rarities: &[Rarity]) -> String {
    let names: Vec<&str> = rarities.iter().map(|r| r.label()).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// Whether `c` can be used on the item; `None` when it's never for this kind of item.
fn fit(c: &OtherCurrency, item: &Item, class: Option<&str>, base: Option<&str>) -> Option<Fit> {
    let target = target_of(c);
    if let Some(classes) = &target.classes
        && !class.is_some_and(|class| classes.contains(&class))
    {
        return None;
    }
    if target.time_lost.is_some_and(|time_lost| base.is_some_and(|b| b.starts_with("Time-Lost")) != time_lost) {
        return None;
    }
    let text = c.text.to_lowercase();
    if item.mirrored {
        return Some(Fit::NotNow("Mirrored items can't be modified.".into()));
    }
    if item.sanctified {
        return Some(Fit::NotNow("Sanctified items can't be modified.".into()));
    }
    if !target.rarities.is_empty() && !target.rarities.contains(&item.rarity) {
        return Some(Fit::NotNow(format!("Needs a {} item.", list(&target.rarities))));
    }
    if target.corrupted != item.corrupted {
        return Some(Fit::NotNow(if target.corrupted { "Needs a corrupted item." } else { "Corrupted items can't be modified." }.into()));
    }
    if target.non_unique && item.rarity == Rarity::Unique {
        return Some(Fit::NotNow("Not on unique items.".into()));
    }
    if target.unidentified && !item.unidentified {
        return Some(Fit::NotNow("Needs an unidentified item.".into()));
    }
    if target.socketed {
        return Some(if item.sockets == 0 {
            Fit::NotNow("Needs an item with augments socketed.".into())
        } else {
            Fit::Maybe("Only when something is socketed.".into())
        });
    }
    let quality = item.quality.unwrap_or(0);
    if text.starts_with("improves the quality") {
        if text.contains("exceeding maximum quality") {
            if quality >= 30 {
                return Some(Fit::NotNow(format!("Already at the most quality ({quality}%).")));
            }
            return Some(Fit::Yes(Some(format!("Quality now {quality}%, up to 30%. It may corrupt the item."))));
        }
        if quality >= 20 {
            return Some(Fit::NotNow(format!("Already at the most quality ({quality}%).")));
        }
        return Some(Fit::Yes(Some(format!("Quality now {quality}%, up to 20%."))));
    }
    if text.contains("adds quality") {
        if quality >= 20 {
            return Some(Fit::Yes(Some(format!("Quality {quality}%: at most already, but it changes the kind."))));
        }
        return Some(Fit::Yes(Some(format!("Quality now {quality}%, up to 20%. It replaces any other kind of quality."))));
    }
    if text.contains("augment socket") {
        return Some(Fit::Yes(Some(format!(
            "The item has {} socket{} now; each kind of item has a most it can take.",
            item.sockets,
            if item.sockets == 1 { "" } else { "s" }
        ))));
    }
    if text.contains("skills on an item") {
        return Some(Fit::Maybe("Only on items that grant skills.".into()));
    }
    if text.contains("resistance modifier") && !item.mods.iter().any(|m| m.lines.iter().any(|l| l.contains("Resistance"))) {
        return Some(Fit::NotNow("No resistance modifier to transform.".into()));
    }
    Some(Fit::Yes(None))
}

/// Every other currency that is for this kind of item, those usable now first.
pub fn other_currencies(data: &'static Data, item: &Item, class: Option<&str>, base: Option<&str>) -> Vec<OtherUse> {
    if matches!(item.rarity, Rarity::Other) {
        return Vec::new();
    }
    let mut out: Vec<OtherUse> = data
        .currencies
        .iter()
        .filter(|c| !modelled(&c.name))
        .filter_map(|c| fit(c, item, class, base).map(|fit| OtherUse { currency: c, fit }))
        .collect();
    out.sort_by_key(|u| match u.fit {
        Fit::Yes(_) => 0,
        Fit::Maybe(_) => 1,
        Fit::NotNow(_) => 2,
    });
    out
}

/// What an augment adds on this item.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AugmentUse {
    pub augment: &'static Augment,
    pub text: &'static str,
    pub bonded: Option<&'static str>,
}

/// The game's augment slot categories that cover an item class, the closest first.
fn augment_categories(class: &str) -> Vec<&'static str> {
    const MARTIAL: [&str; 4] = ["Martial Weapon", "Martial Weapon Wand or Staff", "Martial Or Caster Weapon", "All"];
    const CASTER: [&str; 5] = ["Wand or Staff", "Caster Weapon", "Martial Weapon Wand or Staff", "Martial Or Caster Weapon", "All"];
    let own: &[&str] = match class {
        "Body Armour" => return vec!["Body Armour", "Armour", "All"],
        "Helmet" => return vec!["Helmet", "Armour", "All"],
        "Gloves" => return vec!["Gloves", "Armour", "All"],
        "Boots" => return vec!["Boots", "Armour", "All"],
        "TowerShield" | "CrestShield" => return vec!["Non-parrying Shields", "Shield", "Armour", "All"],
        "Buckler" => return vec!["Buckler", "Buckler or Targe", "Shield", "Armour", "All"],
        "Targe" => return vec!["Buckler or Targe", "Shield", "Armour", "All"],
        "Focus" => return vec!["Focus", "All"],
        "Sceptre" => return vec!["Sceptre", "All"],
        "Wand" => return [&["Wand"][..], &CASTER].concat(),
        "Staff" => return [&["Staff"][..], &CASTER].concat(),
        "Bow" => &["Bow", "Crossbow Bow or Spear"],
        "Crossbow" => &["Crossbow", "Crossbow Bow or Spear"],
        "Spear" => &["Spear", "Quarterstaff or Spear", "Crossbow Bow or Spear"],
        "Warstaff" => &["Quarterstaff", "Quarterstaff or Spear", "One Hand Mace or Quarterstaff"],
        "One Hand Mace" => &["One Hand Mace", "One Hand Mace or Quarterstaff", "Maces or Talisman"],
        "Two Hand Mace" => &["Two Hand Mace", "Maces or Talisman"],
        "Talisman" => &["Talisman", "Maces or Talisman"],
        "Dagger" => &["Dagger"],
        "One Hand Sword" => &["One Hand Sword", "Sword"],
        "Two Hand Sword" => &["Two Hand Sword", "Sword"],
        "TrapTool" => &["Trap"],
        "Claw" | "Flail" | "One Hand Axe" | "Two Hand Axe" => &[],
        _ => return Vec::new(),
    };
    [own, &MARTIAL].concat()
}

/// Every augment that can go on this item class, with what it adds there.
pub fn augments_for(data: &'static Data, class: Option<&str>) -> Vec<AugmentUse> {
    let Some(class) = class else { return Vec::new() };
    let categories = augment_categories(class);
    if categories.is_empty() {
        return Vec::new();
    }
    data.augments
        .iter()
        .filter_map(|augment: &'static Augment| {
            let effect = categories.iter().find_map(|cat| augment.effects.iter().find(|e| e.category == *cat))?;
            Some(AugmentUse { augment, text: &effect.text, bonded: effect.bonded.as_deref() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn currency(name: &str, target: &str, text: &str) -> OtherCurrency {
        OtherCurrency { name: name.into(), text: text.into(), directions: String::new(), target: target.into() }
    }

    #[test]
    fn targets_read_the_game_words() {
        let kopec = target_of(&currency(
            "Kopec's Orb of Sacrifice",
            "a corrupted item",
            "Upgrades a Corruption Enchantment on a Rare Armour\nand removes a random Modifier",
        ));
        assert!(kopec.corrupted);
        assert_eq!(kopec.rarities, vec![Rarity::Rare]);
        assert!(kopec.classes.unwrap().contains(&"Body Armour"));

        let liquid = target_of(&currency(
            "Liquid Envy",
            "a Rare Jewel",
            "Removes a random modifer and Augments a Rare Basic Jewel with a\nnew guaranteed Crafted modifier",
        ));
        assert_eq!(liquid.time_lost, Some(false));
        assert_eq!(liquid.classes, Some(vec!["Jewel"]));

        let mirror = target_of(&currency("Mirror of Kalandra", "an equipable non-unique item", "Creates a Mirrored copy of an item"));
        assert!(mirror.non_unique && mirror.rarities.is_empty());

        let gem = target_of(&currency("Gemcutter's Prism", "a skill gem", "Improves the quality of a Skill Gem"));
        assert_eq!(gem.classes, Some(vec![]));

        let whetstone = target_of(&currency("Blacksmith's Whetstone", "a martial weapon", "Improves the quality of a martial weapon"));
        assert!(whetstone.classes.as_ref().unwrap().contains(&"Bow"));
        assert!(!whetstone.classes.unwrap().contains(&"Wand"));
    }

    #[test]
    fn the_modelled_ones_are_left_out() {
        assert!(modelled("Greater Exalted Orb"));
        assert!(modelled("Orb of Chance"));
        assert!(modelled("Perfect Essence of the Body"));
        assert!(modelled("Crimson Iron"));
        assert!(!modelled("Artificer's Orb"));
        assert!(!modelled("Flesh Catalyst"));
    }

    #[test]
    fn augments_pick_the_closest_slot() {
        assert_eq!(augment_categories("Helmet"), vec!["Helmet", "Armour", "All"]);
        assert!(augment_categories("Bow").starts_with(&["Bow"]));
        assert!(augment_categories("Ring").is_empty());
    }
}
