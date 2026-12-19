//! What each crafting currency does to an item: whether it can be used, what it can add, what
//! it may remove, and how omens change that.

use crate::data::{Essence, EssenceTier, Kind};
use crate::item::{Item, ItemMod, ModKind, Rarity};
use crate::pool::{Family, Pool};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Currency {
    Transmute,
    Aug,
    Regal,
    Alch,
    Exalted,
    Chaos,
    Divine,
    Annul,
    Fracture,
    Vaal,
    Chance,
    Essence,
    Desecrate,
    Reforge,
}

/// In the order the window lists them.
pub const ALL: [Currency; 14] = [
    Currency::Transmute,
    Currency::Aug,
    Currency::Regal,
    Currency::Alch,
    Currency::Exalted,
    Currency::Chaos,
    Currency::Divine,
    Currency::Annul,
    Currency::Fracture,
    Currency::Vaal,
    Currency::Chance,
    Currency::Essence,
    Currency::Desecrate,
    Currency::Reforge,
];

/// The orbs that only add: ticked by default where they can be used.
pub const BASIC: [Currency; 5] = [Currency::Transmute, Currency::Aug, Currency::Regal, Currency::Alch, Currency::Exalted];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Grade {
    Normal,
    Greater,
    Perfect,
    Gnawed,
    Preserved,
    Ancient,
    Upgrading,
    Bloodmark,
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct GradeDef {
    pub grade: Grade,
    pub label: &'static str,
    /// Only modifiers of this level or more.
    pub min_level: u32,
    /// Only on items of this level or less.
    pub max_item_level: Option<u32>,
    pub tip: &'static str,
}

const fn grade(grade: Grade, label: &'static str, min_level: u32) -> GradeDef {
    GradeDef { grade, label, min_level, max_item_level: None, tip: "" }
}

const ADD_GRADES: [GradeDef; 3] =
    [grade(Grade::Normal, "Normal", 0), grade(Grade::Greater, "Greater", 44), grade(Grade::Perfect, "Perfect", 70)];
const RARE_GRADES: [GradeDef; 3] =
    [grade(Grade::Normal, "Normal", 0), grade(Grade::Greater, "Greater", 35), grade(Grade::Perfect, "Perfect", 50)];
const BONE_GRADES: [GradeDef; 3] = [
    GradeDef { max_item_level: Some(64), ..grade(Grade::Gnawed, "Gnawed", 0) },
    grade(Grade::Preserved, "Preserved", 0),
    grade(Grade::Ancient, "Ancient", 40),
];
const REFORGE_GRADES: [GradeDef; 5] = [
    grade(Grade::Normal, "Forgemark", 0),
    grade(Grade::Greater, "Greater", 35),
    grade(Grade::Perfect, "Perfect", 50),
    GradeDef {
        max_item_level: Some(35),
        tip: "Upgrades the marked modifier by one tier instead of replacing it",
        ..grade(Grade::Upgrading, "Upgrading", 0)
    },
    GradeDef { tip: "Replaces a suffix with an exclusive Bloodforged modifier (one per item)", ..grade(Grade::Bloodmark, "Bloodmark", 0) },
];

impl Currency {
    pub fn name(self) -> &'static str {
        match self {
            Currency::Transmute => "Orb of Transmutation",
            Currency::Aug => "Orb of Augmentation",
            Currency::Regal => "Regal Orb",
            Currency::Alch => "Orb of Alchemy",
            Currency::Exalted => "Exalted Orb",
            Currency::Chaos => "Chaos Orb",
            Currency::Divine => "Divine Orb",
            Currency::Annul => "Orb of Annulment",
            Currency::Fracture => "Fracturing Orb",
            Currency::Vaal => "Vaal Orb",
            Currency::Chance => "Orb of Chance",
            Currency::Essence => "Essences",
            Currency::Desecrate => "Abyssal bones",
            Currency::Reforge => "Reforging",
        }
    }

    /// A short label for the currency bar.
    pub fn short(self) -> &'static str {
        match self {
            Currency::Transmute => "TRANSMUTE",
            Currency::Aug => "AUGMENT",
            Currency::Regal => "REGAL",
            Currency::Alch => "ALCHEMY",
            Currency::Exalted => "EXALTED",
            Currency::Chaos => "CHAOS",
            Currency::Divine => "DIVINE",
            Currency::Annul => "ANNUL",
            Currency::Fracture => "FRACTURE",
            Currency::Vaal => "VAAL",
            Currency::Chance => "CHANCE",
            Currency::Essence => "ESSENCE",
            Currency::Desecrate => "BONE",
            Currency::Reforge => "REFORGE",
        }
    }

    pub fn effect(self) -> &'static str {
        match self {
            Currency::Transmute => "Normal to Magic, with one modifier",
            Currency::Aug => "Adds a modifier to a Magic item",
            Currency::Regal => "Magic to Rare, adding one modifier",
            Currency::Alch => "Normal or Magic to Rare, with four new modifiers",
            Currency::Exalted => "Adds a modifier to a Rare item",
            Currency::Chaos => "Removes a modifier at random, then adds one",
            Currency::Divine => "Rerolls the values of the modifiers",
            Currency::Annul => "Removes a modifier at random",
            Currency::Fracture => "Locks one modifier of a Rare item in place",
            Currency::Vaal => "Corrupts the item, unpredictably",
            Currency::Chance => "Normal to Unique, or destroys it",
            Currency::Essence => "A guaranteed modifier",
            Currency::Desecrate => "An Unrevealed modifier, chosen at the Well of Souls",
            Currency::Reforge => "Marks modifiers; the Reforging Bench turns them into Fractured ones",
        }
    }

    pub fn grades(self) -> &'static [GradeDef] {
        match self {
            Currency::Transmute | Currency::Aug => &ADD_GRADES,
            Currency::Regal | Currency::Exalted | Currency::Chaos => &RARE_GRADES,
            Currency::Desecrate => &BONE_GRADES,
            Currency::Reforge => &REFORGE_GRADES,
            _ => &[],
        }
    }

    pub fn default_grade(self) -> Grade {
        match self {
            Currency::Desecrate => Grade::Preserved,
            _ => self.grades().first().map_or(Grade::Normal, |g| g.grade),
        }
    }

    pub fn grade_def(self, grade: Grade) -> Option<&'static GradeDef> {
        self.grades().iter().find(|g| g.grade == grade)
    }

    /// The grades that exist for this item (reforging materials depend on its class).
    pub fn grades_for(self, class: Option<&str>) -> Vec<&'static GradeDef> {
        if self == Currency::Desecrate {
            // Jewels and maps take only Preserved bones.
            return match bone_for(class) {
                Some((_, grades)) => self.grades().iter().filter(|g| grades.contains(&g.grade)).collect(),
                None => self.grades().iter().collect(),
            };
        }
        if self != Currency::Reforge {
            return self.grades().iter().collect();
        }
        let Some(slot) = reforge_slot(class) else { return Vec::new() };
        self.grades().iter().filter(|g| !materials(slot, g.grade).is_empty()).collect()
    }

    /// The game items that are this currency at a grade, on this kind of item: "Greater
    /// Exalted Orb", "Gnawed Jawbone", "Crimson Iron"… Empty when it has no such item.
    pub fn grade_items(self, grade: Grade, class: Option<&str>) -> Vec<String> {
        match self {
            Currency::Reforge => {
                reforge_slot(class).map(|slot| materials(slot, grade).iter().map(|m| (*m).to_owned()).collect()).unwrap_or_default()
            }
            Currency::Desecrate => match (bone_for(class), self.grade_def(grade)) {
                (Some((bone, grades)), Some(def)) if grades.contains(&grade) => vec![format!("{} {bone}", def.label)],
                _ => Vec::new(),
            },
            Currency::Essence => Vec::new(),
            _ => match grade {
                Grade::Greater => vec![format!("Greater {}", self.name())],
                Grade::Perfect => vec![format!("Perfect {}", self.name())],
                _ => vec![self.name().to_owned()],
            },
        }
    }

    /// Omens that change what this currency does (full names).
    pub fn omens(self) -> &'static [&'static str] {
        match self {
            Currency::Exalted => &[
                "Omen of Sinistral Exaltation",
                "Omen of Dextral Exaltation",
                "Omen of Greater Exaltation",
                "Omen of Homogenising Exaltation",
                "Omen of Catalysing Exaltation",
            ],
            Currency::Regal => &["Omen of Sinistral Coronation", "Omen of Dextral Coronation", "Omen of Homogenising Coronation"],
            Currency::Alch => &["Omen of Sinistral Alchemy", "Omen of Dextral Alchemy"],
            Currency::Chaos => &["Omen of Sinistral Erasure", "Omen of Dextral Erasure", "Omen of Whittling"],
            Currency::Annul => {
                &["Omen of Sinistral Annulment", "Omen of Dextral Annulment", "Omen of Greater Annulment", "Omen of Light"]
            }
            Currency::Essence => &["Omen of Sinistral Crystallisation", "Omen of Dextral Crystallisation"],
            Currency::Desecrate => &[
                "Omen of Sinistral Necromancy",
                "Omen of Dextral Necromancy",
                "Omen of the Sovereign",
                "Omen of the Liege",
                "Omen of the Blackblooded",
                "Omen of Abyssal Echoes",
                "Omen of Putrefaction",
            ],
            Currency::Divine => &["Omen of Sanctification", "Omen of the Blessed"],
            Currency::Vaal => &["Omen of Corruption"],
            Currency::Chance => &["Omen of Chance", "Omen of the Ancients"],
            _ => &[],
        }
    }
}

/// The desecration omens that guarantee one Abyssal lord's modifier.
const LORD_OMENS: [(&str, &str); 3] =
    [("Omen of the Sovereign", "Ulaman"), ("Omen of the Liege", "Amanamu"), ("Omen of the Blackblooded", "Kurgal")];

/// The Abyssal lord whose modifier a desecration omen guarantees.
pub fn omen_lord(omen: &str) -> Option<&'static str> {
    LORD_OMENS.iter().find(|(name, _)| *name == omen).map(|(_, lord)| *lord)
}

/// False when the omen cannot work on this item (it is then not offered).
pub fn omen_fits(currency: Currency, omen: &str, class: Option<&str>) -> bool {
    if currency != Currency::Desecrate || !LORD_OMENS.iter().any(|(name, _)| *name == omen) {
        return true;
    }
    matches!(bone_for(class).map(|b| b.0), Some("Jawbone" | "Collarbone"))
}

// ---- reforging ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReforgeSlot {
    Weapon,
    Armour,
    Belt,
    Amulet,
    Ring,
    Jewel,
}

const ARMOUR_CLASSES: [&str; 9] = ["Body Armour", "Helmet", "Gloves", "Boots", "TowerShield", "Targe", "CrestShield", "Buckler", "Focus"];
const NOT_WEAPONS: [&str; 8] = ["Amulet", "Ring", "Belt", "Jewel", "Map", "LifeFlask", "ManaFlask", "UtilityFlask"];

fn reforge_slot(class: Option<&str>) -> Option<ReforgeSlot> {
    let class = class?;
    Some(match class {
        c if ARMOUR_CLASSES.contains(&c) => ReforgeSlot::Armour,
        "Belt" => ReforgeSlot::Belt,
        "Amulet" => ReforgeSlot::Amulet,
        "Ring" => ReforgeSlot::Ring,
        "Jewel" => ReforgeSlot::Jewel,
        c if NOT_WEAPONS.contains(&c) || c == "TowerAugmentation" || c == "AssassinCoin" => return None,
        // Weapons and quivers.
        _ => ReforgeSlot::Weapon,
    })
}

fn materials(slot: ReforgeSlot, grade: Grade) -> &'static [&'static str] {
    use Grade::*;
    use ReforgeSlot::*;
    match (slot, grade) {
        (Weapon, Normal) => &["Crimson Iron"],
        (Weapon, Greater) => &["Sanguine Iron"],
        (Weapon, Perfect) => &["Sovereign Iron"],
        (Weapon, Upgrading) => &["Sanguar Resin"],
        (Weapon, Bloodmark) => &["Bloodvial of Komaki"],
        (Armour | Belt, Normal) => &["Scarlet Hide"],
        (Armour | Belt, Greater) => &["Incurable Hide"],
        (Armour | Belt, Perfect) => &["Undying Hide"],
        (Armour | Belt, Upgrading) => &["Sanguar Thread"],
        (Armour, Bloodmark) => &["Bloodvial of Eldra"],
        (Belt, Bloodmark) => &["Bloodvial of Sevira"],
        (Amulet | Ring, Normal) => &["Vermilion Gold"],
        (Amulet | Ring, Greater) => &["Auric Gold"],
        (Amulet | Ring, Perfect) => &["Eternal Gold"],
        (Amulet | Ring, Upgrading) => &["Sanguar Oil"],
        (Amulet, Bloodmark) => &["Bloodvial of Rithva", "Bloodvial of Sevira"],
        (Ring, Bloodmark) => &["Bloodvial of Rithva"],
        (Jewel, Normal) => &["Raw Bloodstone"],
        _ => &[],
    }
}

/// Every reforging material.
pub fn reforge_materials() -> Vec<&'static str> {
    use Grade::*;
    use ReforgeSlot::*;
    let mut all: Vec<&'static str> = [Weapon, Armour, Belt, Amulet, Ring, Jewel]
        .into_iter()
        .flat_map(|slot| [Normal, Greater, Perfect, Upgrading, Bloodmark].into_iter().flat_map(move |g| materials(slot, g).iter().copied()))
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// The abyssal bone for an item class, and the grades it comes in.
fn bone_for(class: Option<&str>) -> Option<(&'static str, &'static [Grade])> {
    const ALL_BONES: &[Grade] = &[Grade::Gnawed, Grade::Preserved, Grade::Ancient];
    const PRESERVED: &[Grade] = &[Grade::Preserved];
    Some(match class? {
        "Amulet" | "Ring" | "Belt" => ("Collarbone", ALL_BONES),
        c if ARMOUR_CLASSES.contains(&c) => ("Rib", ALL_BONES),
        "Jewel" => ("Cranium", PRESERVED),
        "Map" => ("Vertebrae", PRESERVED),
        "LifeFlask" | "ManaFlask" | "UtilityFlask" | "TowerAugmentation" => return None,
        _ => ("Jawbone", ALL_BONES),
    })
}

// ---- outcome ------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct EssenceOption {
    pub name: String,
    pub tier: EssenceTier,
    pub text: String,
    pub kind: Option<Kind>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Outcome {
    /// Why it can't be used on this item.
    pub error: Option<String>,
    /// What it can add on each side; `None` when it can't add there.
    pub prefixes: Option<Vec<Family>>,
    pub suffixes: Option<Vec<Family>>,
    /// The lowest modifier level it rolls (0 for the normal grade).
    pub min_level: u32,
    pub note: Option<String>,
    /// What it does, for currencies that add no affix.
    pub info: Option<String>,
    /// Vaal Orb: the enchantments it can add.
    pub enchants: Vec<Family>,
    /// The essences usable on the item and what each guarantees.
    pub essences: Vec<EssenceOption>,
    /// The abyssal bone to use.
    pub bone: Option<String>,
    /// Reforging: the material(s) to use.
    pub materials: Vec<String>,
    /// Orb of Chance: the uniques it can give.
    pub uniques: Vec<String>,
    /// It removes or replaces modifiers to add its own.
    pub destructive: bool,
    /// Indexes (in `item.mods`) of the modifiers it may remove.
    pub removable: Vec<usize>,
    pub removal: Option<String>,
    /// When it removes at random: each removable modifier's chance to go.
    pub remove_chance: Option<f64>,
    /// Fracturing Orb: what it may fracture, and each one's chance.
    pub fracturable: Vec<usize>,
    pub fracture_chance: Option<f64>,
}

impl Outcome {
    pub fn adds(&self) -> bool {
        self.error.is_none() && (self.prefixes.is_some() || self.suffixes.is_some())
    }

    pub fn side(&self, kind: Kind) -> Option<&Vec<Family>> {
        match kind {
            Kind::Prefix => self.prefixes.as_ref(),
            _ => self.suffixes.as_ref(),
        }
    }
}

/// What else some currencies need besides the item.
pub struct Context<'a> {
    pub possible: &'a Pool,
    /// What could roll once the affixes are gone (Alchemy on a Magic item).
    pub fresh: &'a Pool,
    pub desecrated: &'a Pool,
    pub bloodforged: &'a Pool,
    pub corruptions: &'a [Family],
    pub essences: &'a [Essence],
    /// The base's item class id ("Ring", "TowerShield").
    pub class: Option<&'a str>,
    /// Level of each of the item's modifiers (item order), when known.
    pub mod_levels: &'a [Option<u32>],
    /// Active omens.
    pub omens: &'a [String],
    /// Orb of Chance: the uniques of this base, and of its item class (Omen of the Ancients).
    pub uniques: &'a [String],
    pub class_uniques: &'a [String],
}

fn pct(n: usize) -> String {
    format!("{}%", (1000. / n as f64).round() / 10.)
}

fn only_levels(list: &[Family], min_level: u32) -> Vec<Family> {
    if min_level == 0 {
        return list.to_vec();
    }
    list.iter().filter_map(|f| f.from_level(min_level)).collect()
}

fn side_word(side: Option<Kind>) -> &'static str {
    match side {
        Some(Kind::Prefix) => "prefix modifiers",
        Some(Kind::Suffix) => "suffix modifiers",
        _ => "modifiers",
    }
}

/// What `currency` at `grade` does to `item`.
pub fn apply(item: &Item, currency: Currency, grade: Grade, ctx: &Context) -> Outcome {
    let omen = |name: &str| ctx.omens.iter().any(|o| o == name);
    let min_level = currency.grade_def(grade).map_or(0, |g| g.min_level);
    let max_item_level = currency.grade_def(grade).and_then(|g| g.max_item_level);
    let fail = |error: String| Outcome { error: Some(error), min_level, ..Outcome::default() };
    let info = |text: &str| Outcome { info: Some(text.to_owned()), min_level, ..Outcome::default() };
    if let Some(locked) = item.locked() {
        return fail(locked.into());
    }

    let used = |kind: ModKind| item.count(kind);
    let fractured = item.mods.iter().any(|m| m.kind.is_affix() && m.is_fractured());
    // Affixes that can be removed: fractured ones never are.
    let removable = |keep: &dyn Fn(&ItemMod) -> bool| -> Vec<usize> {
        item.mods
            .iter()
            .enumerate()
            .filter(|(_, m)| m.kind.is_affix() && !m.is_fractured() && keep(m))
            .map(|(i, _)| i)
            .collect()
    };
    let at_random = |mods: Vec<usize>, what: &str, two: bool| -> Outcome {
        let n = mods.len();
        Outcome {
            remove_chance: Some((if two { 2. } else { 1. } / n as f64).min(1.)),
            removal: Some(if two {
                format!("Removes two of your {n} {what} at random.")
            } else {
                format!("Removes one of your {n} {what} at random ({} each).", pct(n))
            }),
            removable: mods,
            ..Outcome::default()
        }
    };
    let rare_max = item.max_affixes_as(Rarity::Rare);
    const NOT_RARE: &str = "Flasks, charms and tablets can't be made Rare.";
    let side_omen = |left: &str, right: &str| {
        if omen(left) {
            Some(Kind::Prefix)
        } else if omen(right) {
            Some(Kind::Suffix)
        } else {
            None
        }
    };
    let on_side = |side: Option<Kind>| {
        move |m: &ItemMod| match side {
            Some(Kind::Prefix) => m.kind == ModKind::Prefix,
            Some(Kind::Suffix) => m.kind == ModKind::Suffix,
            _ => true,
        }
    };

    let mut pool = ctx.possible;
    let (can_prefix, can_suffix);
    let mut note: Vec<String> = Vec::new();
    let mut destructive = false;
    let mut removal = Outcome::default();

    match currency {
        Currency::Divine => {
            if item.rarity == Rarity::Normal || item.mods.is_empty() {
                return fail("No modifier to reroll.".into());
            }
            if omen("Omen of the Blessed") {
                return info("Rerolls only the values of the implicit modifiers.");
            }
            if omen("Omen of Sanctification") && item.rarity == Rarity::Rare {
                return info("Sanctifies the item: its values are rerolled, then can never change again.");
            }
            return info("Rerolls each modifier's value within its tier's range (in brackets). The tiers stay.");
        }
        Currency::Annul => {
            if !matches!(item.rarity, Rarity::Magic | Rarity::Rare) {
                return fail("Needs a Magic or Rare item.".into());
            }
            if omen("Omen of Light") {
                let mods = removable(&|m: &ItemMod| m.is_desecrated());
                if mods.is_empty() {
                    return fail("No Desecrated modifier to remove.".into());
                }
                return Outcome { min_level, ..at_random(mods, "Desecrated modifiers", false) };
            }
            let side = side_omen("Omen of Sinistral Annulment", "Omen of Dextral Annulment");
            let mods = removable(&on_side(side));
            if mods.is_empty() {
                return fail(format!("No {} to remove.", side.map_or("modifier", |k| k.label())));
            }
            return Outcome { min_level, ..at_random(mods, side_word(side), omen("Omen of Greater Annulment")) };
        }
        Currency::Fracture => {
            if item.rarity != Rarity::Rare {
                return fail("Needs a Rare item.".into());
            }
            if fractured {
                return fail("Already fractured.".into());
            }
            // Desecrated modifiers can't be fractured.
            let mods = removable(&|m: &ItemMod| !m.is_desecrated());
            let n = mods.len();
            if n < 4 {
                return fail(format!(
                    "Needs at least 4 modifiers that can be fractured (this item has {n}; Desecrated ones don't count)."
                ));
            }
            return Outcome {
                info: Some(format!("Fractures one of your {n} modifiers at random ({} each).", pct(n))),
                fracturable: mods,
                fracture_chance: Some(1. / n as f64),
                min_level,
                ..Outcome::default()
            };
        }
        Currency::Vaal => {
            let text = if omen("Omen of Corruption") {
                "Corrupts the item and always changes it (Omen of Corruption). It can't be modified after."
            } else {
                "Corrupts the item: it may change for better or worse, or not at all. It can't be modified after."
            };
            return Outcome { enchants: ctx.corruptions.to_vec(), ..info(text) };
        }
        Currency::Chance => {
            if item.rarity != Rarity::Normal {
                return fail("Needs a Normal item.".into());
            }
            let ancients = omen("Omen of the Ancients");
            let list = if ancients { ctx.class_uniques } else { ctx.uniques };
            if list.is_empty() {
                return fail(if ancients {
                    "No unique of this item class exists.".into()
                } else {
                    "No unique uses this base: the orb can only destroy it.".into()
                });
            }
            let n = list.len();
            let becomes = if ancients {
                format!("Becomes a random unique of the same item class (Omen of the Ancients): one of these {n}")
            } else if n == 1 {
                "Can become this unique".to_owned()
            } else {
                format!("Can become one of these {n} uniques of its base")
            };
            let text = if omen("Omen of Chance") {
                format!("{becomes}. If it fails, the item is kept (Omen of Chance).")
            } else {
                format!("{becomes}, or the item is destroyed.")
            };
            return Outcome {
                uniques: list.to_vec(),
                note: Some(
                    "The odds aren't published. Some uniques can't come from an Orb of Chance (those only some sources drop), and the game data doesn't say which."
                        .into(),
                ),
                ..info(&text)
            };
        }
        Currency::Essence => {
            if !matches!(item.rarity, Rarity::Magic | Rarity::Rare) {
                return fail("Needs a Magic or Rare item.".into());
            }
            if !item.can_be_rare() {
                return fail(NOT_RARE.into());
            }
            let magic = item.rarity == Rarity::Magic;
            let essences: Vec<EssenceOption> = ctx
                .essences
                .iter()
                .filter(|e| matches!(e.tier, EssenceTier::Lesser | EssenceTier::Normal | EssenceTier::Greater) == magic)
                .flat_map(|e| {
                    e.targets.iter().filter(|t| ctx.class.is_some_and(|c| t.classes.iter().any(|x| x == c))).map(|t| {
                        EssenceOption { name: e.name.clone(), tier: e.tier, text: t.text.clone(), kind: t.kind }
                    })
                })
                .collect();
            if essences.is_empty() {
                return fail(format!("No {}essence works on this item.", if magic { "" } else { "Perfect or Corrupted " }));
            }
            if magic {
                return Outcome { essences, ..info("Makes the item Rare and adds the guaranteed modifier.") };
            }
            let side = side_omen("Omen of Sinistral Crystallisation", "Omen of Dextral Crystallisation");
            let mods = removable(&on_side(side));
            if mods.is_empty() {
                return fail(format!("No {} to remove.", side.map_or("modifier", |k| k.label())));
            }
            return Outcome {
                essences,
                destructive: true,
                info: Some("Then adds the guaranteed modifier.".into()),
                min_level,
                ..at_random(mods, side_word(side), false)
            };
        }
        Currency::Desecrate => {
            if item.rarity != Rarity::Rare {
                return fail("Needs a Rare item.".into());
            }
            let bone = bone_for(ctx.class);
            // Not revealed yet: what the Well of Souls can offer for it.
            if let Some(hidden) = item.mods.iter().find(|m| m.is_unrevealed()) {
                let prefix = match hidden.kind {
                    ModKind::Prefix => true,
                    ModKind::Suffix => false,
                    _ => hidden.lines.iter().any(|l| l.contains("Prefix") || l.contains("prefix")),
                };
                let side = if prefix { "prefix" } else { "suffix" };
                return Outcome {
                    prefixes: prefix.then(|| ctx.desecrated.prefixes.clone()),
                    suffixes: (!prefix).then(|| ctx.desecrated.suffixes.clone()),
                    note: Some(format!(
                        "Your Unrevealed Desecrated {side} becomes one of these at the Well of Souls: you pick from the options offered."
                    )),
                    ..Outcome::default()
                };
            }
            if item.mods.iter().any(ItemMod::is_desecrated) {
                return fail("An item with a Desecrated modifier can't be desecrated again.".into());
            }
            let Some((bone, bone_grades)) = bone.filter(|_| !ctx.desecrated.is_empty()) else {
                return fail("This item can't be desecrated.".into());
            };
            if !bone_grades.contains(&grade) {
                return fail(format!("Only the Preserved {bone} exists for this item."));
            }
            if let Some(max) = max_item_level
                && item.item_level.unwrap_or(0) > max
            {
                return fail(format!("Only on items of level {max} or less."));
            }
            let lord = LORD_OMENS.iter().find(|(name, _)| omen(name)).map(|(_, lord)| *lord);
            if let Some(lord) = lord
                && bone != "Jawbone"
                && bone != "Collarbone"
            {
                return fail(format!("The {lord} omen only works on weapons and jewellery."));
            }
            let full = used(ModKind::Prefix) + used(ModKind::Suffix) >= rare_max * 2;
            let keep = |list: &[Family]| -> Vec<Family> {
                only_levels(list, min_level).into_iter().filter(|f| lord.is_none_or(|l| f.lord.as_deref() == Some(l))).collect()
            };
            let prefixes = (!omen("Omen of Dextral Necromancy") && (used(ModKind::Prefix) < rare_max || full))
                .then(|| keep(&ctx.desecrated.prefixes));
            let suffixes = (!omen("Omen of Sinistral Necromancy") && (used(ModKind::Suffix) < rare_max || full))
                .then(|| keep(&ctx.desecrated.suffixes));
            if prefixes.as_ref().is_none_or(Vec::is_empty) && suffixes.as_ref().is_none_or(Vec::is_empty) {
                return fail("No desecrated modifier fits these options.".into());
            }
            let label = currency.grade_def(grade).map_or("", |g| g.label);
            let mut notes = vec![
                "Revealed at the Well of Souls: you pick one of the options offered (regular or Abyssal, marked ◆).".to_owned(),
            ];
            if omen("Omen of Abyssal Echoes") {
                notes.push("Omen of Abyssal Echoes: you can reroll the options once.".into());
            }
            if let Some(lord) = lord {
                notes.push(format!("A {lord} modifier is guaranteed."));
            }
            let mut out = Outcome {
                prefixes,
                suffixes,
                min_level,
                note: Some(notes.join(" ")),
                bone: Some(format!("{label} {bone}")),
                destructive: full || omen("Omen of Putrefaction"),
                ..Outcome::default()
            };
            if omen("Omen of Putrefaction") {
                out.removable = removable(&|_| true);
                out.removal =
                    Some("Omen of Putrefaction: every modifier is replaced with up to 6 Unrevealed ones, and the item is corrupted.".into());
            } else if full {
                let mods = removable(&|_| true);
                let n = mods.len();
                out.remove_chance = (n > 0).then(|| 1. / n as f64);
                out.removal = Some(format!("The item is full: one of your {n} modifiers is removed at random first ({} each).", pct(n.max(1))));
                out.removable = mods;
            }
            return out;
        }
        Currency::Reforge => {
            let Some(slot) = reforge_slot(ctx.class) else {
                return fail("Reforging materials can't be used on this item.".into());
            };
            let names = materials(slot, grade);
            if names.is_empty() {
                return fail("There is no such material for this item.".into());
            }
            let materials: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
            let fail = |error: String| Outcome { materials: materials.clone(), ..fail(error) };
            if !matches!(item.rarity, Rarity::Magic | Rarity::Rare) {
                return fail("Needs a Magic or Rare item.".into());
            }
            if fractured {
                return fail("An item with a Fractured modifier can't be marked.".into());
            }
            if let Some(max) = max_item_level
                && item.item_level.unwrap_or(0) > max
            {
                return fail(format!("Only on items of level {max} or less."));
            }
            const BENCH: &str = "Reforge the item at the Reforging Bench to reveal the marks.";
            if grade == Grade::Upgrading {
                if removable(&|_| true).is_empty() {
                    return fail("No modifier to mark.".into());
                }
                return Outcome {
                    materials,
                    info: Some("Mark a modifier of your choice: reforging upgrades it by one tier instead of replacing it.".into()),
                    note: Some(BENCH.into()),
                    min_level,
                    ..Outcome::default()
                };
            }
            if grade == Grade::Bloodmark {
                let marked = removable(&|m: &ItemMod| m.kind == ModKind::Suffix);
                if marked.is_empty() {
                    return fail("No suffix to mark.".into());
                }
                if ctx.bloodforged.suffixes.is_empty() {
                    return fail(if item.item_level.unwrap_or(0) < 65 {
                        "Bloodforged modifiers need an item of level 65 or more.".into()
                    } else {
                        "No Bloodforged modifier can roll on this item.".into()
                    });
                }
                let mut notes = vec![
                    "One Bloodmark per item. Reforging turns it into one of these Bloodforged modifiers, Fractured.".to_owned(),
                    BENCH.to_owned(),
                ];
                if slot == ReforgeSlot::Amulet {
                    notes.push("Both Bloodvials work on amulets; whether each has its own list isn't known, so all are listed.".into());
                }
                return Outcome {
                    suffixes: Some(ctx.bloodforged.suffixes.clone()),
                    min_level,
                    materials,
                    destructive: true,
                    removable: marked,
                    removal: Some("Replaces a suffix of your choice with a Bloodmark.".into()),
                    note: Some(notes.join(" ")),
                    ..Outcome::default()
                };
            }
            let marked = removable(&|_| true);
            if marked.is_empty() {
                return fail("No modifier to mark.".into());
            }
            let has = |kind: ModKind| marked.iter().any(|i| item.mods[*i].kind == kind);
            let prefixes = has(ModKind::Prefix).then(|| only_levels(&ctx.possible.prefixes, min_level));
            let suffixes = has(ModKind::Suffix).then(|| only_levels(&ctx.possible.suffixes, min_level));
            if min_level > 0 && prefixes.as_ref().is_none_or(Vec::is_empty) && suffixes.as_ref().is_none_or(Vec::is_empty) {
                return fail(format!("No modifier of level {min_level}+ can roll on this item."));
            }
            return Outcome {
                prefixes,
                suffixes,
                min_level,
                materials,
                destructive: true,
                removable: marked,
                removal: Some("Replaces the modifiers you choose with Forgemarks, as many as you like.".into()),
                note: Some(format!(
                    "Reforging turns each Forgemark into a random Fractured modifier of the same kind, from these; the marked one's family can come back. {BENCH}"
                )),
                ..Outcome::default()
            };
        }
        Currency::Alch => {
            if !matches!(item.rarity, Rarity::Normal | Rarity::Magic) {
                return fail("Needs a Normal or Magic item.".into());
            }
            if !item.can_be_rare() {
                return fail(NOT_RARE.into());
            }
            can_prefix = true;
            can_suffix = true;
            if item.rarity == Rarity::Magic {
                removal = Outcome {
                    removable: removable(&|_| true),
                    removal: Some("Removes all your modifiers: the item gets 4 new random ones.".into()),
                    ..Outcome::default()
                };
                destructive = true;
                pool = ctx.fresh;
            }
            if omen("Omen of Sinistral Alchemy") {
                note.push("Omen: the item gets as many prefixes as it can.".into());
            }
            if omen("Omen of Dextral Alchemy") {
                note.push("Omen: the item gets as many suffixes as it can.".into());
            }
        }
        Currency::Transmute => {
            if item.rarity != Rarity::Normal {
                return fail("Needs a Normal item.".into());
            }
            can_prefix = true;
            can_suffix = true;
        }
        Currency::Aug => {
            if item.rarity != Rarity::Magic {
                return fail("Needs a Magic item.".into());
            }
            can_prefix = used(ModKind::Prefix) < 1;
            can_suffix = used(ModKind::Suffix) < 1;
            if !can_prefix && !can_suffix {
                return fail("No free affix: a Magic item has one prefix and one suffix at most.".into());
            }
        }
        Currency::Regal => {
            if item.rarity != Rarity::Magic {
                return fail("Needs a Magic item.".into());
            }
            if !item.can_be_rare() {
                return fail(NOT_RARE.into());
            }
            can_prefix = used(ModKind::Prefix) < rare_max && !omen("Omen of Dextral Coronation");
            can_suffix = used(ModKind::Suffix) < rare_max && !omen("Omen of Sinistral Coronation");
            if omen("Omen of Homogenising Coronation") {
                note.push("Omen: adds a modifier of the same type as one already there.".into());
            }
        }
        Currency::Exalted => {
            if item.rarity != Rarity::Rare {
                return fail("Needs a Rare item.".into());
            }
            can_prefix = used(ModKind::Prefix) < rare_max && !omen("Omen of Dextral Exaltation");
            can_suffix = used(ModKind::Suffix) < rare_max && !omen("Omen of Sinistral Exaltation");
            if !can_prefix && !can_suffix {
                if used(ModKind::Prefix) < rare_max || used(ModKind::Suffix) < rare_max {
                    return fail("No free affix on the side the omens allow.".into());
                }
                return fail(format!("No free affix: {rare_max} prefixes and {rare_max} suffixes at most."));
            }
            if omen("Omen of Greater Exaltation") {
                let free = if can_prefix { rare_max - used(ModKind::Prefix) } else { 0 }
                    + if can_suffix { rare_max - used(ModKind::Suffix) } else { 0 };
                note.push(if free < 2 {
                    "Omen: adds two modifiers, but only one affix is free: the second may not fit.".into()
                } else {
                    "Omen: adds two modifiers.".into()
                });
            }
            if omen("Omen of Homogenising Exaltation") {
                note.push("Omen: adds a modifier of the same type as one already there.".into());
            }
            if omen("Omen of Catalysing Exaltation") {
                note.push("Omen: the catalyst quality is used up to favour its modifier type.".into());
            }
        }
        Currency::Chaos => {
            if item.rarity != Rarity::Rare {
                return fail("Needs a Rare item.".into());
            }
            let side = side_omen("Omen of Sinistral Erasure", "Omen of Dextral Erasure");
            if let Some(side) = side
                && used(if side == Kind::Prefix { ModKind::Prefix } else { ModKind::Suffix }) == 0
            {
                return fail(format!("No {} to remove.", side.label()));
            }
            // A full side gets a new modifier only when the removed one was on it.
            can_prefix = used(ModKind::Prefix) < rare_max || (used(ModKind::Prefix) > 0 && side != Some(Kind::Suffix));
            can_suffix = used(ModKind::Suffix) < rare_max || (used(ModKind::Suffix) > 0 && side != Some(Kind::Prefix));
            destructive = true;
            let mods = removable(&on_side(side));
            removal = if omen("Omen of Whittling") {
                whittled(mods, ctx.mod_levels)
            } else if mods.is_empty() {
                Outcome::default()
            } else {
                at_random(mods, side_word(side), false)
            };
            note.push("The removed modifier's family can come back too.".into());
        }
    }

    let prefixes = can_prefix.then(|| only_levels(&pool.prefixes, min_level));
    let suffixes = can_suffix.then(|| only_levels(&pool.suffixes, min_level));
    if min_level > 0 && prefixes.as_ref().is_none_or(Vec::is_empty) && suffixes.as_ref().is_none_or(Vec::is_empty) {
        return fail(format!("No modifier of level {min_level}+ can roll on this item."));
    }
    Outcome {
        prefixes,
        suffixes,
        min_level,
        note: (!note.is_empty()).then(|| note.join(" ")),
        destructive,
        ..removal
    }
}

/// Omen of Whittling: the lowest level modifier goes. Those of unknown level stay candidates;
/// a tie goes at random.
fn whittled(mods: Vec<usize>, levels: &[Option<u32>]) -> Outcome {
    let level = |i: usize| levels.get(i).copied().flatten();
    let Some(lowest) = mods.iter().filter_map(|i| level(*i)).min() else {
        return Outcome {
            removal: Some("Removes the lowest level modifier (Omen of Whittling); their levels are unknown here.".into()),
            removable: mods,
            ..Outcome::default()
        };
    };
    let picked: Vec<usize> = mods.into_iter().filter(|i| level(*i).is_none_or(|l| l == lowest)).collect();
    let n = picked.len();
    Outcome {
        remove_chance: Some(1. / n as f64),
        removal: Some(if n == 1 {
            format!("Removes your lowest level modifier (level {lowest}, Omen of Whittling).")
        } else {
            format!("Removes your lowest level modifier (Omen of Whittling): one of these {n} at random ({} each).", pct(n))
        }),
        removable: picked,
        ..Outcome::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whittling_picks_the_lowest() {
        let out = whittled(vec![0, 1, 2], &[Some(40), Some(12), Some(70)]);
        assert_eq!(out.removable, vec![1]);
        assert_eq!(out.remove_chance, Some(1.));
        let tie = whittled(vec![0, 1, 2], &[Some(12), None, Some(70)]);
        assert_eq!(tie.removable, vec![0, 1]);
    }

    #[test]
    fn reforging_materials_follow_the_item() {
        let grades: Vec<Grade> = Currency::Reforge.grades_for(Some("Jewel")).iter().map(|g| g.grade).collect();
        assert_eq!(grades, vec![Grade::Normal]);
        assert_eq!(Currency::Reforge.grades_for(Some("LifeFlask")).len(), 0);
        assert_eq!(Currency::Reforge.grades_for(Some("Bow")).len(), 5);
    }

    #[test]
    fn lord_omens_need_weapons_or_jewellery() {
        assert!(omen_fits(Currency::Desecrate, "Omen of the Liege", Some("Ring")));
        assert!(!omen_fits(Currency::Desecrate, "Omen of the Liege", Some("Helmet")));
        assert!(omen_fits(Currency::Desecrate, "Omen of Putrefaction", Some("Helmet")));
    }
}
