//! Shared pieces: item categories (`parser/meta.ts`), `parser/ParsedItem.ts` helpers,
//! `filters/common.ts` and `filters/util.ts`.
use crate::js::{Js, Obj, R, pow10, set_in};
use std::cell::RefCell;
use std::rc::Rc;

/// A stat filter. The original shares and mutates these objects between lists.
pub type F = Rc<RefCell<Obj>>;

pub fn new_filter(o: Obj) -> F {
    Rc::new(RefCell::new(o))
}

pub fn fget(f: &F, key: &str) -> Js {
    f.borrow().get(key).cloned().unwrap_or(Js::Undef)
}

pub fn fset(f: &F, key: &str, value: impl Into<Js>) {
    f.borrow_mut().insert(key.to_string(), value.into());
}

/// `filter.roll.key`, where `roll` may be missing.
pub fn froll(f: &F, key: &str) -> R<Js> {
    fget(f, "roll").get(key)
}

pub fn fset_in(f: &F, path: &[&str], key: &str, value: impl Into<Js>) -> R<()> {
    set_in(&mut f.borrow_mut(), path, key, value.into())
}

pub fn filters_to_js(filters: &[F]) -> Js {
    Js::from(
        filters
            .iter()
            .map(|f| Js::from(f.borrow().clone()))
            .collect::<Vec<_>>(),
    )
}

pub mod cat {
    pub const MAP: &str = "Map";
    pub const CAPTURED_BEAST: &str = "Captured Beast";
    pub const METAMORPH_SAMPLE: &str = "Metamorph Sample";
    pub const HELMET: &str = "Helmet";
    pub const BODY_ARMOUR: &str = "Body Armour";
    pub const GLOVES: &str = "Gloves";
    pub const BOOTS: &str = "Boots";
    pub const SHIELD: &str = "Shield";
    pub const AMULET: &str = "Amulet";
    pub const BELT: &str = "Belt";
    pub const RING: &str = "Ring";
    pub const FLASK: &str = "Flask";
    pub const ABYSS_JEWEL: &str = "Abyss Jewel";
    pub const JEWEL: &str = "Jewel";
    pub const QUIVER: &str = "Quiver";
    pub const CLAW: &str = "Claw";
    pub const BOW: &str = "Bow";
    pub const SCEPTRE: &str = "Sceptre";
    pub const WAND: &str = "Wand";
    pub const FISHING_ROD: &str = "Fishing Rod";
    pub const STAFF: &str = "Staff";
    pub const WARSTAFF: &str = "Warstaff";
    pub const DAGGER: &str = "Dagger";
    pub const RUNE_DAGGER: &str = "Rune Dagger";
    pub const ONE_HANDED_AXE: &str = "One Hand Axe";
    pub const TWO_HANDED_AXE: &str = "Two Hand Axe";
    pub const ONE_HANDED_MACE: &str = "One Hand Mace";
    pub const TWO_HANDED_MACE: &str = "Two Hand Mace";
    pub const ONE_HANDED_SWORD: &str = "One Hand Sword";
    pub const TWO_HANDED_SWORD: &str = "Two Hand Sword";
    pub const CLUSTER_JEWEL: &str = "Cluster Jewel";
    pub const HEIST_BLUEPRINT: &str = "Heist Blueprint";
    pub const HEIST_CONTRACT: &str = "Heist Contract";
    pub const HEIST_TOOL: &str = "Heist Tool";
    pub const HEIST_BROOCH: &str = "Heist Brooch";
    pub const HEIST_GEAR: &str = "Heist Gear";
    pub const HEIST_CLOAK: &str = "Heist Cloak";
    pub const TRINKET: &str = "Trinket";
    pub const INVITATION: &str = "Invitation";
    pub const GEM: &str = "Gem";
    pub const CURRENCY: &str = "Currency";
    pub const DIVINATION_CARD: &str = "Divination Card";
    pub const VOIDSTONE: &str = "Voidstone";
    pub const SENTINEL: &str = "Sentinel";
    pub const MEMORY_LINE: &str = "Memory Line";
    pub const SANCTUM_RELIC: &str = "Sanctum Relic";
    pub const TINCTURE: &str = "Tincture";
    pub const CHARM: &str = "Charm";
    pub const CROSSBOW: &str = "Crossbow";
    pub const SKILL_GEM: &str = "Skill Gem";
    pub const SUPPORT_GEM: &str = "Support Gem";
    pub const META_GEM: &str = "Meta Gem";
    pub const UNCUT_GEM: &str = "UncutSkillGem";
    pub const FOCUS: &str = "Focus";
    pub const WAYSTONE: &str = "Waystone";
    pub const RELIC: &str = "Relic";
    pub const TABLET: &str = "TowerAugment";
    pub const SPEAR: &str = "Spear";
    pub const FLAIL: &str = "Flail";
    pub const BUCKLER: &str = "Buckler";
    pub const MAP_FRAGMENT: &str = "MapFragment";
    pub const TALISMAN: &str = "Talisman";
    pub const WOMBGIFT: &str = "BrequelFruit";
    pub const TRAP: &str = "TrapTool";
    pub const TOWER_SHIELD: &str = "Tower Shield";
    pub const TARGE: &str = "Targe";
    pub const CREST_SHIELD: &str = "Crest Shield";
    pub const ASSASSIN_COIN: &str = "AssassinCoin";
}

pub const WEAPON: &[&str] = &[
    cat::STAFF,
    cat::FISHING_ROD,
    cat::SCEPTRE,
    cat::WAND,
    cat::ONE_HANDED_AXE,
    cat::ONE_HANDED_MACE,
    cat::ONE_HANDED_SWORD,
    cat::CLAW,
    cat::DAGGER,
    cat::RUNE_DAGGER,
    cat::SPEAR,
    cat::FLAIL,
    cat::BOW,
    cat::CROSSBOW,
    cat::TRAP,
    cat::TWO_HANDED_AXE,
    cat::TWO_HANDED_MACE,
    cat::TWO_HANDED_SWORD,
    cat::WARSTAFF,
    cat::TALISMAN,
];

pub const ARMOUR: &[&str] = &[
    cat::BODY_ARMOUR,
    cat::BOOTS,
    cat::GLOVES,
    cat::HELMET,
    cat::SHIELD,
    cat::FOCUS,
    cat::BUCKLER,
    cat::TOWER_SHIELD,
    cat::TARGE,
    cat::CREST_SHIELD,
];

pub const GEM: &[&str] = &[cat::GEM, cat::META_GEM, cat::SUPPORT_GEM];

pub const MAGIC_ONLY_OR_UNIQUE_ITEM: &[&str] = &[
    cat::FLASK,
    cat::TINCTURE,
    cat::VOIDSTONE,
    cat::SANCTUM_RELIC,
    cat::CHARM,
];

pub const CONSUMABLE_CRAFTABLE_ITEM: &[&str] = &[cat::MAP, cat::TABLET];

/// `ModifierType` / `FilterTag` values.
pub mod ty {
    pub const PSEUDO: &str = "pseudo";
    pub const EXPLICIT: &str = "explicit";
    pub const IMPLICIT: &str = "implicit";
    pub const CRAFTED: &str = "crafted";
    pub const ENCHANT: &str = "enchant";
    pub const NECROPOLIS: &str = "necropolis";
    pub const VEILED: &str = "veiled";
    pub const FRACTURED: &str = "fractured";
    pub const AUGMENT: &str = "rune";
    pub const ADDED_AUGMENT: &str = "added-rune";
    pub const SANCTUM: &str = "sanctum";
    pub const DESECRATED: &str = "desecrated";
    pub const SKILL: &str = "skill";
    // FilterTag only
    pub const CORRUPTED: &str = "corrupted";
    pub const SYNTHESISED: &str = "synthesised";
    pub const ELDRITCH: &str = "eldritch";
    pub const VARIANT: &str = "variant";
    pub const PROPERTY: &str = "property";
    pub const DELVE: &str = "explicit-delve";
    pub const INCURSION: &str = "explicit-incursion";
    pub const MUTATED: &str = "mutated";
}

pub const EXPLICIT_MOD_TYPES: &[&str] = &[
    ty::EXPLICIT,
    ty::FRACTURED,
    ty::VEILED,
    ty::DESECRATED,
    ty::CRAFTED,
    ty::SANCTUM,
];

pub mod rarity {
    pub const NORMAL: &str = "Normal";
    pub const MAGIC: &str = "Magic";
    pub const RARE: &str = "Rare";
    pub const UNIQUE: &str = "Unique";
}

/// `set.has(value)` for a set of strings.
pub fn one_of(value: &Js, set: &[&str]) -> bool {
    value.as_str().is_some_and(|s| set.contains(&s))
}

/// `itemIsModifiable(item)`, as the value the `&&` chain gives.
pub fn item_is_modifiable(item: &Js) -> R<Js> {
    let craftable = item.path(&["info", "craftable"])?;
    if !craftable.truthy() {
        return Ok(craftable);
    }
    for key in ["isCorrupted", "isMirrored"] {
        if item.get(key)?.truthy() {
            return Ok(Js::Bool(false));
        }
    }
    Ok(Js::Bool(!item.get("isSanctified")?.truthy()))
}

pub fn max_useful_item_level(category: &Js) -> f64 {
    if !category.truthy() {
        return 82.0;
    }
    match category.as_str() {
        Some(cat::WAND | cat::STAFF) => 81.0,
        Some(cat::RELIC) => 80.0,
        Some(cat::TABLET | cat::JEWEL | cat::MAP | cat::ASSASSIN_COIN) => 1.0,
        _ => 82.0,
    }
}

pub fn likely_finished_item(item: &Js) -> R<bool> {
    if item.get("rarity")?.is(rarity::UNIQUE) {
        return Ok(true);
    }
    for calc in item.get("statsByType")?.list("item.statsByType", "some")? {
        if calc.get("type")?.is(ty::CRAFTED) {
            return Ok(true);
        }
    }
    if item.get("quality")?.is_num(20.0) && !item.get("qualityType")?.truthy() {
        return Ok(true);
    }
    Ok(!item_is_modifiable(item)?.truthy())
}

pub fn has_crafting_value(item: &Js) -> R<bool> {
    if !item_is_modifiable(item)?.truthy() {
        return Ok(false);
    }
    if item.get("isSynthesised")?.truthy() || item.get("isFractured")?.truthy() {
        return Ok(true);
    }
    if item.get("influences")?.get("length")?.truthy() {
        return Ok(true);
    }
    let category = item.get("category")?;
    if category.is(cat::CLUSTER_JEWEL) {
        return Ok(true);
    }
    if category.is(cat::JEWEL) && item.get("rarity")?.is(rarity::MAGIC) {
        return Ok(true);
    }
    if item.get("itemLevel")?.num() >= max_useful_item_level(&category) - 15.0 {
        return Ok(true);
    }
    let sockets = item.get("augmentSockets")?;
    if sockets.truthy() && sockets.get("current")?.num() > sockets.get("normal")?.num() {
        return Ok(true);
    }
    let quality = item.get("quality")?;
    Ok(quality.truthy() && quality.num() > 20.0)
}

pub struct ModifierCount {
    pub prefixes: f64,
    pub suffixes: f64,
    pub total: f64,
}

pub fn explicit_modifier_count(item: &Js) -> R<ModifierCount> {
    let mut random_mods = Vec::new();
    let new_mods = item.get("newMods")?;
    for m in new_mods.list("item.newMods", "filter")? {
        if one_of(&m.path(&["info", "type"])?, EXPLICIT_MOD_TYPES) {
            random_mods.push(m);
        }
    }
    let mut prefixes = 0.0;
    let mut suffixes = 0.0;
    for m in &random_mods {
        if m.path(&["info", "generation"])?.is("prefix") {
            prefixes += 1.0;
        }
    }
    for m in &random_mods {
        if m.path(&["info", "generation"])?.is("suffix") {
            suffixes += 1.0;
        }
    }
    Ok(ModifierCount {
        prefixes,
        suffixes,
        total: prefixes + suffixes,
    })
}

fn decimal_places(value: f64, dp: &Js) -> f64 {
    if let Js::Num(n) = dp {
        *n
    } else if !dp.truthy() || value.abs() >= 10.0 {
        0.0
    } else if value.abs() < 2.3 {
        2.0
    } else {
        1.0
    }
}

pub fn round_roll(value: f64, dp: &Js) -> f64 {
    let rounding = pow10(decimal_places(value, dp));
    (value * rounding).trunc() / rounding
}

#[derive(Clone, Copy)]
pub enum Method {
    Floor,
    Ceil,
}

impl Method {
    fn apply(self, x: f64) -> f64 {
        match self {
            Method::Floor => x.floor(),
            Method::Ceil => x.ceil(),
        }
    }
}

pub fn percent_roll(value: f64, percent: f64, method: Method, dp: &Js) -> f64 {
    let res = value + (value.abs() * percent) / 100.0;
    let rounding = pow10(decimal_places(value, dp));
    method.apply((res + f64::EPSILON) * rounding) / rounding
}

pub fn percent_roll_delta(value: f64, delta: f64, p: f64, method: Method, dp: &Js) -> f64 {
    let res = value + (delta * p) / 100.0;
    let rounding = pow10(decimal_places(value, dp));
    method.apply((res + f64::EPSILON) * rounding) / rounding
}
