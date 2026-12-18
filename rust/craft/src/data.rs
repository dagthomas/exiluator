//! The game data the craft check reads: bases, modifiers and their tiers, essences, omens and
//! spawn weights. Built by `tools/build-craft-data.mjs` into `data/craft-data.json`, which is
//! compiled into the program.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

/// Where a modifier goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Prefix,
    Suffix,
    /// An enchantment a Vaal Orb can add.
    Corrupted,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Prefix => "prefix",
            Kind::Suffix => "suffix",
            Kind::Corrupted => "enchantment",
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct BaseProps {
    pub armour: Option<f64>,
    pub evasion: Option<f64>,
    pub energy_shield: Option<f64>,
    /// Physical damage, low and high.
    pub physical: Option<(f64, f64)>,
    pub attacks_per_second: Option<f64>,
    /// Critical hit chance, in %.
    pub crit: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Base {
    /// The game's own item class id ("Two Hand Sword", "TowerShield"…).
    pub class: String,
    /// Modifier domain: "item" for equipment, "misc" for jewels, "area" for waystones…
    pub domain: String,
    pub tags: Vec<String>,
    /// Level from which the base drops.
    pub level: u32,
    #[serde(default)]
    pub props: BaseProps,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModDef {
    pub id: String,
    /// The affix name the game shows ("Smouldering", "of the Brute").
    pub name: String,
    pub kind: Kind,
    pub domain: String,
    /// Tiers of one modifier share their family.
    pub family: String,
    /// An item never has two modifiers that share a group.
    pub groups: Vec<String>,
    pub level: u32,
    pub text: String,
    /// Ordered tag and weight: the first tag the base has decides whether it can roll.
    pub spawn: Vec<(String, i64)>,
    /// The Abyssal lord a desecrated modifier belongs to.
    #[serde(default)]
    pub lord: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EssenceTier {
    Lesser,
    Normal,
    Greater,
    Perfect,
    Corrupted,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EssenceTarget {
    /// Item classes it works on.
    pub classes: Vec<String>,
    pub text: String,
    pub kind: Option<Kind>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Essence {
    pub name: String,
    pub tier: EssenceTier,
    pub effect: String,
    pub targets: Vec<EssenceTarget>,
}

/// What an augment (rune, soul core, idol…) adds in one kind of slot.
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct AugmentEffect {
    /// The game's slot category: "Helmet", "Martial Weapon", "Wand or Staff"…
    pub category: String,
    pub text: String,
    /// What it adds when bonded.
    #[serde(default)]
    pub bonded: Option<String>,
}

/// Something socketed into an Augment Socket.
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct Augment {
    pub name: String,
    /// "Rune", "Soul Core", "Idol", "Abyssal Eye"…
    pub kind: String,
    /// Character level it needs.
    pub level: u32,
    /// How many of it an item may hold, when limited ("1 Ancient Augment").
    #[serde(default)]
    pub limit: Option<String>,
    pub effects: Vec<AugmentEffect>,
}

/// A currency the craft rules don't model, as the game describes it.
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct OtherCurrency {
    pub name: String,
    /// Its description ("Improves the quality of a martial weapon").
    pub text: String,
    /// How it is used, in full.
    pub directions: String,
    /// What it is used on ("a ring or amulet", "a corrupted item").
    pub target: String,
}

/// Spawn weights from poe2db, one page per item class and defence type.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Weights {
    /// Each modifier's most frequent weight.
    pub usual: HashMap<String, f64>,
    /// Page -> the weights that differ from the usual one there (`None`: unknown).
    pub pages: HashMap<String, HashMap<String, Option<f64>>>,
    /// Base name -> its page.
    pub page_of: HashMap<String, String>,
    /// Pages with few weights of their own: their chances are estimated from other pages.
    pub estimated: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Data {
    pub game_version: String,
    pub generated_at: String,
    pub bases: HashMap<String, Base>,
    pub mods: Vec<ModDef>,
    pub corruptions: Vec<ModDef>,
    pub desecrated: Vec<ModDef>,
    pub bloodforged: Vec<ModDef>,
    pub essences: Vec<Essence>,
    /// Omen name -> what it does.
    pub omens: HashMap<String, String>,
    #[serde(default)]
    pub weights: Option<Weights>,
    /// Base name -> the uniques made on it.
    #[serde(default)]
    pub uniques: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub augments: Vec<Augment>,
    /// Every currency applied to an item, those with rules of their own included.
    #[serde(default)]
    pub currencies: Vec<OtherCurrency>,
}

static DATA: OnceLock<Result<Data, String>> = OnceLock::new();

impl Data {
    /// The data built into the program, read once.
    pub fn get() -> Result<&'static Data, String> {
        DATA.get_or_init(|| {
            serde_json::from_slice(include_bytes!("../data/craft-data.json"))
                .map_err(|error| format!("the craft data does not read: {error}"))
        })
        .as_ref()
        .map_err(Clone::clone)
    }

    /// The spawn weight of a modifier on a base, when poe2db knows it.
    pub fn weight(&self, base_name: &str, mod_id: &str) -> Option<f64> {
        let weights = self.weights.as_ref()?;
        let page = weights.page_of.get(base_name)?;
        match weights.pages.get(page).and_then(|differs| differs.get(mod_id)) {
            Some(differs) => *differs,
            None => weights.usual.get(mod_id).copied(),
        }
    }

    /// True when poe2db has no weights of its own for this base's class.
    pub fn weights_estimated(&self, base_name: &str) -> bool {
        self.weights.as_ref().is_some_and(|w| {
            w.page_of.get(base_name).is_some_and(|page| w.estimated.contains(page))
        })
    }
}
