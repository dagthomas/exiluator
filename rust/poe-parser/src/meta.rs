//! Item categories, rarities and modifier types (`meta.ts`, `ParsedItem.ts`, `modifiers.ts`).
//! They are plain strings: categories also come straight out of the game data.

pub const RARITY_NORMAL: &str = "Normal";
pub const RARITY_MAGIC: &str = "Magic";
pub const RARITY_RARE: &str = "Rare";
pub const RARITY_UNIQUE: &str = "Unique";

pub const CAT_UNKNOWN: &str = "Unknown";
pub const CAT_MAP: &str = "Map";
pub const CAT_CAPTURED_BEAST: &str = "Captured Beast";
pub const CAT_METAMORPH_SAMPLE: &str = "Metamorph Sample";
pub const CAT_HELMET: &str = "Helmet";
pub const CAT_BODY_ARMOUR: &str = "Body Armour";
pub const CAT_GLOVES: &str = "Gloves";
pub const CAT_BOOTS: &str = "Boots";
pub const CAT_SHIELD: &str = "Shield";
pub const CAT_AMULET: &str = "Amulet";
pub const CAT_BELT: &str = "Belt";
pub const CAT_RING: &str = "Ring";
pub const CAT_FLASK: &str = "Flask";
pub const CAT_JEWEL: &str = "Jewel";
pub const CAT_QUIVER: &str = "Quiver";
pub const CAT_CLAW: &str = "Claw";
pub const CAT_BOW: &str = "Bow";
pub const CAT_SCEPTRE: &str = "Sceptre";
pub const CAT_WAND: &str = "Wand";
pub const CAT_FISHING_ROD: &str = "Fishing Rod";
pub const CAT_STAFF: &str = "Staff";
pub const CAT_WARSTAFF: &str = "Warstaff";
pub const CAT_DAGGER: &str = "Dagger";
pub const CAT_RUNE_DAGGER: &str = "Rune Dagger";
pub const CAT_ONE_HANDED_AXE: &str = "One Hand Axe";
pub const CAT_TWO_HANDED_AXE: &str = "Two Hand Axe";
pub const CAT_ONE_HANDED_MACE: &str = "One Hand Mace";
pub const CAT_TWO_HANDED_MACE: &str = "Two Hand Mace";
pub const CAT_ONE_HANDED_SWORD: &str = "One Hand Sword";
pub const CAT_TWO_HANDED_SWORD: &str = "Two Hand Sword";
pub const CAT_HEIST_BLUEPRINT: &str = "Heist Blueprint";
pub const CAT_GEM: &str = "Gem";
pub const CAT_CURRENCY: &str = "Currency";
pub const CAT_DIVINATION_CARD: &str = "Divination Card";
pub const CAT_VOIDSTONE: &str = "Voidstone";
pub const CAT_SENTINEL: &str = "Sentinel";
pub const CAT_CROSSBOW: &str = "Crossbow";
pub const CAT_SUPPORT_GEM: &str = "Support Gem";
pub const CAT_META_GEM: &str = "Meta Gem";
pub const CAT_UNCUT_GEM: &str = "UncutSkillGem";
pub const CAT_FOCUS: &str = "Focus";
pub const CAT_RELIC: &str = "Relic";
pub const CAT_SPEAR: &str = "Spear";
pub const CAT_FLAIL: &str = "Flail";
pub const CAT_BUCKLER: &str = "Buckler";
pub const CAT_MAP_FRAGMENT: &str = "MapFragment";
pub const CAT_TALISMAN: &str = "Talisman";
pub const CAT_WOMBGIFT: &str = "BrequelFruit";
pub const CAT_TRAP: &str = "TrapTool";
pub const CAT_TOWER_SHIELD: &str = "Tower Shield";
pub const CAT_TARGE: &str = "Targe";
pub const CAT_CREST_SHIELD: &str = "Crest Shield";

/// `WEAPON_ONE_HANDED_MELEE`
pub const WEAPON_ONE_HANDED_MELEE: &[&str] = &[
    CAT_ONE_HANDED_AXE,
    CAT_ONE_HANDED_MACE,
    CAT_ONE_HANDED_SWORD,
    CAT_CLAW,
    CAT_DAGGER,
    CAT_RUNE_DAGGER,
    CAT_SPEAR,
    CAT_FLAIL,
];

/// `WEAPON_TWO_HANDED_MELEE`
pub const WEAPON_TWO_HANDED_MELEE: &[&str] = &[
    CAT_TWO_HANDED_AXE,
    CAT_TWO_HANDED_MACE,
    CAT_TWO_HANDED_SWORD,
    CAT_WARSTAFF,
    CAT_TALISMAN,
];

/// `GEM.has(category)`
pub fn is_gem(category: &str) -> bool {
    matches!(category, CAT_GEM | CAT_META_GEM | CAT_SUPPORT_GEM)
}

/// `MARTIAL_WEAPON.has(category)`
pub fn is_martial_weapon(category: &str) -> bool {
    matches!(category, CAT_BOW | CAT_CROSSBOW | CAT_TRAP)
        || WEAPON_ONE_HANDED_MELEE.contains(&category)
        || WEAPON_TWO_HANDED_MELEE.contains(&category)
}

/// `WEAPON.has(category)`
pub fn is_weapon(category: &str) -> bool {
    matches!(
        category,
        CAT_STAFF | CAT_FISHING_ROD | CAT_SCEPTRE | CAT_WAND
    ) || is_martial_weapon(category)
}

/// `ARMOUR.has(category)`
pub fn is_armour(category: &str) -> bool {
    matches!(
        category,
        CAT_BODY_ARMOUR
            | CAT_BOOTS
            | CAT_GLOVES
            | CAT_HELMET
            | CAT_SHIELD
            | CAT_FOCUS
            | CAT_BUCKLER
            | CAT_TOWER_SHIELD
            | CAT_TARGE
            | CAT_CREST_SHIELD
    )
}

/// `isArmourOrWeaponOrCaster`
pub fn armour_or_weapon_or_caster(category: Option<&str>) -> Option<&'static str> {
    match category? {
        CAT_BODY_ARMOUR | CAT_BOOTS | CAT_GLOVES | CAT_HELMET | CAT_SHIELD | CAT_FOCUS
        | CAT_BUCKLER | CAT_TOWER_SHIELD | CAT_TARGE | CAT_CREST_SHIELD => Some("armour"),
        CAT_ONE_HANDED_AXE | CAT_ONE_HANDED_MACE | CAT_ONE_HANDED_SWORD | CAT_QUIVER | CAT_CLAW
        | CAT_DAGGER | CAT_SCEPTRE | CAT_TWO_HANDED_AXE | CAT_TWO_HANDED_MACE
        | CAT_TWO_HANDED_SWORD | CAT_CROSSBOW | CAT_BOW | CAT_WARSTAFF | CAT_SPEAR | CAT_FLAIL
        | CAT_TALISMAN | CAT_TRAP => Some("weapon"),
        CAT_WAND | CAT_STAFF => Some("caster"),
        _ => None,
    }
}

/// `ModifierType`
pub type ModType = &'static str;

pub const MOD_PSEUDO: ModType = "pseudo";
pub const MOD_EXPLICIT: ModType = "explicit";
pub const MOD_IMPLICIT: ModType = "implicit";
pub const MOD_CRAFTED: ModType = "crafted";
pub const MOD_ENCHANT: ModType = "enchant";
pub const MOD_SCOURGE: ModType = "scourge";
pub const MOD_NECROPOLIS: ModType = "necropolis";
pub const MOD_VEILED: ModType = "veiled";
pub const MOD_FRACTURED: ModType = "fractured";
pub const MOD_AUGMENT: ModType = "rune";
pub const MOD_ADDED_AUGMENT: ModType = "added-rune";
pub const MOD_SANCTUM: ModType = "sanctum";
pub const MOD_DESECRATED: ModType = "desecrated";
pub const MOD_SKILL: ModType = "skill";

/// `EXPLICIT_MOD_TYPES.has(type)`
pub fn is_explicit_mod_type(mod_type: &str) -> bool {
    matches!(
        mod_type,
        MOD_EXPLICIT | MOD_FRACTURED | MOD_VEILED | MOD_DESECRATED | MOD_CRAFTED | MOD_SANCTUM
    )
}

/// `INTERNAL_AUGMENT_TYPES.has(type)`
pub fn is_internal_augment_type(mod_type: &str) -> bool {
    matches!(mod_type, MOD_AUGMENT | MOD_ADDED_AUGMENT)
}
