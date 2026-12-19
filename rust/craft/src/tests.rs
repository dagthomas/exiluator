//! The craft check against the real data, on items written as the game copies them.

use super::*;

const MAGIC_RING: &str = "Item Class: Rings
Rarity: Magic
Virile Gold Ring of the Brute
--------
Requires: Level 54
--------
Item Level: 60
--------
{ Prefix Modifier \"Virile\" (Tier: 1) — Life }
+125(120-139) to maximum Life
{ Suffix Modifier \"of the Brute\" (Tier: 8) — Attribute }
+6(5-8) to Strength";

const FULL_RING: &str = "Item Class: Rings
Rarity: Rare
Doom Loop
Gold Ring
--------
Item Level: 82
--------
{ Prefix Modifier \"Virile\" (Tier: 1) — Life }
+125(120-139) to maximum Life
{ Fractured Prefix Modifier \"Zaffre\" (Tier: 1) — Mana }
+170(165-179) to maximum Mana
{ Prefix Modifier \"Adroit\" (Tier: 1) — Defences, Evasion }
+210(203-233) to Evasion Rating
{ Suffix Modifier \"of Tzteosh\" (Tier: 1) — Elemental, Fire, Resistance }
+43(41-45)% to Fire Resistance
{ Suffix Modifier \"of Haast\" (Tier: 1) — Elemental, Cold, Resistance }
+43(41-45)% to Cold Resistance
{ Suffix Modifier \"of the Lost\" (Tier: 6) — Chaos, Resistance }
+12(11-15)% to Chaos Resistance";

const NORMAL_RING: &str = "Item Class: Rings
Rarity: Normal
Gold Ring
--------
Item Level: 82";

fn total(group: &Group) -> f64 {
    group.possible.iter().flatten().filter_map(|p| p.chance?.chance).sum()
}

#[test]
fn finds_the_base_inside_a_magic_name() {
    let a = Analysis::new(MAGIC_RING).unwrap();
    assert_eq!(a.base_name.as_deref(), Some("Gold Ring"));
    assert_eq!(a.class.as_deref(), Some("Ring"));
    // Its own modifiers are found, with every tier of their family.
    let life = a.mod_tiers[0].as_ref().unwrap();
    assert_eq!(life[0].name, "Virile");
    assert!(life.len() >= 8);
    // Life is taken: it can't roll again.
    assert!(!a.possible.prefixes.iter().any(|f| f.family == "IncreasedLife"));
    assert!(a.possible.prefixes.iter().any(|f| f.family == "IncreasedMana"));
}

#[test]
fn default_currencies_are_the_usable_basic_orbs() {
    let magic = Analysis::new(MAGIC_RING).unwrap();
    let picked: Vec<Currency> = magic.default_selection().currencies.iter().map(|(c, _)| *c).collect();
    // A full Magic item: no Augmentation; Regal and Alchemy work.
    assert_eq!(picked, vec![Currency::Regal, Currency::Alch]);
    let normal = Analysis::new(NORMAL_RING).unwrap();
    let picked: Vec<Currency> = normal.default_selection().currencies.iter().map(|(c, _)| *c).collect();
    assert_eq!(picked, vec![Currency::Transmute, Currency::Alch]);
}

#[test]
fn transmutation_chances_add_up_to_one() {
    let a = Analysis::new(NORMAL_RING).unwrap();
    let shown = a.show(&Selection { currencies: vec![(Currency::Transmute, Grade::Normal)], omens: vec![] });
    let sum: f64 = shown.groups.iter().map(total).sum();
    assert!((sum - 1.).abs() < 1e-9, "sum {sum}");
    // Each tier's share within its family adds up to one too.
    let first = shown.groups[0].possible.as_ref().unwrap().iter().find(|p| p.family.weight() > 0.).unwrap();
    let shares: f64 = first.shares.values().sum();
    assert!((shares - 1.).abs() < 1e-9);
}

#[test]
fn greater_orbs_only_roll_high_tiers() {
    let a = Analysis::new(NORMAL_RING).unwrap();
    let out = a.apply(Currency::Transmute, Grade::Perfect, &[]);
    assert!(out.error.is_none());
    for family in out.prefixes.iter().flatten().chain(out.suffixes.iter().flatten()) {
        assert!(family.tiers.iter().all(|t| t.level >= 70), "{family:?}");
    }
}

#[test]
fn a_full_rare_shows_chaos_odds() {
    let a = Analysis::new(FULL_RING).unwrap();
    assert!(a.apply(Currency::Exalted, Grade::Normal, &[]).error.is_some());
    // Nothing ticked: both sides are full, so the odds are a Chaos Orb's.
    let shown = a.show(&Selection::default());
    assert!(shown.groups.iter().all(|g| g.possible.is_some()));
    assert!(shown.chance_notes.iter().any(|n| n.contains("Chaos")));
    let sum: f64 = shown.groups.iter().map(total).sum();
    assert!((sum - 1.).abs() < 1e-9, "sum {sum}");

    // The Chaos Orb ticked: the fractured modifier can't go; the 5 others at 20% each.
    let shown = a.show(&Selection { currencies: vec![(Currency::Chaos, Grade::Normal)], omens: vec![] });
    let mana = shown.groups[0].current.iter().find(|c| c.m.name.as_deref() == Some("Zaffre")).unwrap();
    assert!(mana.removed_by.is_empty());
    let life = &shown.groups[0].current[0];
    assert_eq!(life.removed_by, vec![(Currency::Chaos, Some(0.2))]);
    let sum: f64 = shown.groups.iter().map(total).sum();
    assert!((sum - 1.).abs() < 1e-9, "sum {sum}");

    // Omen of Dextral Erasure: only suffixes go, so only suffixes can come.
    let omen = vec!["Omen of Dextral Erasure".to_owned()];
    let out = a.apply(Currency::Chaos, Grade::Normal, &omen);
    assert!(out.prefixes.is_none());
    assert_eq!(out.removable.len(), 3);
}

#[test]
fn fracturing_and_annulment() {
    let a = Analysis::new(FULL_RING).unwrap();
    assert_eq!(a.apply(Currency::Fracture, Grade::Normal, &[]).error.as_deref(), Some("Already fractured."));
    let annul = a.apply(Currency::Annul, Grade::Normal, &[]);
    assert_eq!(annul.removable.len(), 5);
    let two = a.apply(Currency::Annul, Grade::Normal, &["Omen of Greater Annulment".to_owned()]);
    assert_eq!(two.remove_chance, Some(0.4));
}

#[test]
fn locked_items_refuse_everything() {
    let a = Analysis::new(&format!("{FULL_RING}\n--------\nCorrupted")).unwrap();
    assert!(a.errors().iter().all(|(_, e)| e.is_some()));
    let shown = a.show(&Selection::default());
    assert!(shown.groups.iter().all(|g| g.possible.is_none()));
}

#[test]
fn essences_for_a_magic_ring() {
    let a = Analysis::new(MAGIC_RING).unwrap();
    let out = a.apply(Currency::Essence, Grade::Normal, &[]);
    assert!(out.error.is_none(), "{:?}", out.error);
    assert!(!out.essences.is_empty());
    assert!(out.essences.iter().all(|e| matches!(e.tier, data::EssenceTier::Lesser | data::EssenceTier::Normal | data::EssenceTier::Greater)));
}

#[test]
fn bones_and_reforging_on_a_ring() {
    let a = Analysis::new(FULL_RING).unwrap();
    let bone = a.apply(Currency::Desecrate, Grade::Preserved, &[]);
    assert_eq!(bone.bone.as_deref(), Some("Preserved Collarbone"));
    assert!(bone.destructive);
    // A fractured modifier: nothing can be marked.
    assert!(a.apply(Currency::Reforge, Grade::Normal, &[]).error.is_some());
    // No chances for bones.
    let shown = a.show(&Selection { currencies: vec![(Currency::Desecrate, Grade::Preserved)], omens: vec![] });
    assert!(shown.groups.iter().flat_map(|g| g.possible.iter().flatten()).all(|p| p.chance.is_none()));
}

#[test]
fn flasks_stay_magic() {
    let text = "Item Class: Life Flasks
Rarity: Magic
Ultimate Life Flask
--------
Item Level: 70";
    let a = Analysis::new(text).unwrap();
    assert_eq!(a.base_name.as_deref(), Some("Ultimate Life Flask"));
    let regal = a.apply(Currency::Regal, Grade::Normal, &[]);
    assert!(regal.error.unwrap().contains("can't be made Rare"));
    let aug = a.apply(Currency::Aug, Grade::Normal, &[]);
    assert!(aug.error.is_none());
    assert!(!aug.prefixes.unwrap().is_empty());
}

#[test]
fn several_currencies_get_odds_each() {
    let a = Analysis::new(NORMAL_RING).unwrap();
    let shown = a.show(&Selection {
        currencies: vec![(Currency::Transmute, Grade::Normal), (Currency::Alch, Grade::Normal)],
        omens: vec![],
    });
    let p = shown.groups[1].possible.as_ref().unwrap().first().unwrap();
    assert_eq!(p.by.len(), 2);
    assert_eq!(p.chances_by.len(), 2);
    assert!(p.chance.is_none());
}

/// A Normal item of a class: its base is found, Transmutation adds something, and the
/// chances add up when weights are known.
fn normal(class: &str, base: &str) -> Analysis {
    let a = Analysis::new(&format!("Item Class: {class}\nRarity: Normal\n{base}\n--------\nItem Level: 80")).unwrap();
    assert_eq!(a.base_name.as_deref(), Some(base), "{class}");
    let shown = a.show(&Selection { currencies: vec![(Currency::Transmute, Grade::Normal)], omens: vec![] });
    assert!(shown.picked[0].outcome.error.is_none(), "{class}: {:?}", shown.picked[0].outcome.error);
    assert!(shown.groups.iter().any(|g| g.possible.as_ref().is_some_and(|l| !l.is_empty())), "{class}");
    let sum: f64 = shown.groups.iter().map(total).sum();
    assert!(sum == 0. || (sum - 1.).abs() < 1e-9, "{class}: {sum}");
    a
}

#[test]
fn every_kind_of_item() {
    for (class, base) in [
        ("Body Armours", "Steel Plate"),
        ("Crossbows", "Alloy Crossbow"),
        ("Two Hand Swords", "Bastard Sword"),
        ("Rings", "Gold Ring"),
        ("Jewels", "Sapphire"),
        ("Waystones", "Waystone (Tier 15)"),
        ("Tablet", "Breach Tablet"),
        ("Charms", "Thawing Charm"),
        ("Life Flasks", "Ultimate Life Flask"),
    ] {
        normal(class, base);
    }
    // Waystones and tablets have no published weights, so no odds; equipment does.
    assert!(!Analysis::new("Item Class: Body Armours\nRarity: Normal\nSteel Plate").unwrap().possible.prefixes[0].tiers[0].weight.is_none());
}

#[test]
fn jewels_take_two_affixes_a_side() {
    let a = Analysis::new("Item Class: Jewels\nRarity: Rare\nGlowing Spark\nSapphire\n--------\nItem Level: 80").unwrap();
    assert_eq!(a.item.max_affixes(), 2);
    // Only one bone exists for jewels.
    let gnawed = a.apply(Currency::Desecrate, Grade::Gnawed, &[]);
    assert_eq!(gnawed.error.as_deref(), Some("Only the Preserved Cranium exists for this item."));
}

#[test]
fn tablets_and_charms_stay_magic() {
    let tablet = Analysis::new("Item Class: Tablet\nRarity: Magic\nBreach Tablet\n--------\nItem Level: 80").unwrap();
    assert!(tablet.apply(Currency::Regal, Grade::Normal, &[]).error.is_some());
    assert!(tablet.apply(Currency::Aug, Grade::Normal, &[]).error.is_none());
    let charm = Analysis::new("Item Class: Charms\nRarity: Normal\nThawing Charm\n--------\nItem Level: 80").unwrap();
    assert!(charm.apply(Currency::Alch, Grade::Normal, &[]).error.is_some());
}

#[test]
fn vaal_lists_the_enchantments() {
    let a = Analysis::new("Item Class: Crossbows\nRarity: Rare\nGrim Bolt\nAlloy Crossbow\n--------\nItem Level: 80").unwrap();
    let shown = a.show(&Selection { currencies: vec![(Currency::Vaal, Grade::Normal)], omens: vec![] });
    assert!(!shown.enchants.is_empty());
    assert!(a.ladder.len() > 3 && a.ladder.iter().any(|b| b.this));
}

#[test]
fn not_an_item() {
    assert!(Analysis::new("hello").is_err());
}

#[test]
fn alchemy_takes_normal_and_magic_only() {
    // The game's own text (1.0.0.5.2): "Upgrades a Normal or Magic item to a Rare item".
    let normal = Analysis::new(NORMAL_RING).unwrap();
    assert!(normal.apply(Currency::Alch, Grade::Normal, &[]).error.is_none());
    let magic = Analysis::new(MAGIC_RING).unwrap();
    let on_magic = magic.apply(Currency::Alch, Grade::Normal, &[]);
    assert!(on_magic.error.is_none());
    assert!(on_magic.destructive, "Alchemy on a Magic item drops its modifiers");
    let rare = Analysis::new(FULL_RING).unwrap();
    assert!(rare.apply(Currency::Alch, Grade::Normal, &[]).error.is_some());
}

#[test]
fn chance_lists_the_uniques_of_the_base() {
    let a = Analysis::new(NORMAL_RING).unwrap();
    let out = a.apply(Currency::Chance, Grade::Normal, &[]);
    assert!(out.error.is_none(), "{out:?}");
    assert!(!out.uniques.is_empty());
    let ancients = a.apply(Currency::Chance, Grade::Normal, &["Omen of the Ancients".into()]);
    assert!(ancients.uniques.len() > out.uniques.len(), "every ring unique, not only Gold Ring ones");
    assert!(Analysis::new(MAGIC_RING).unwrap().apply(Currency::Chance, Grade::Normal, &[]).error.is_some());
    let omens: Vec<&str> = a.omens(Currency::Chance).iter().map(|(n, _)| *n).collect();
    assert_eq!(omens, ["Omen of Chance", "Omen of the Ancients"]);
}

#[test]
fn other_currencies_for_a_ring() {
    let names = |a: &Analysis, fit: fn(&other::Fit) -> bool| -> Vec<String> {
        a.other.iter().filter(|u| fit(&u.fit)).map(|u| u.currency.name.clone()).collect()
    };
    let rare = Analysis::new(FULL_RING).unwrap();
    let usable = names(&rare, |f| matches!(f, other::Fit::Yes(_)));
    for name in ["Flesh Catalyst", "Adaptive Alloy", "Blazing Flux", "Hinekora's Lock", "Mirror of Kalandra"] {
        assert!(usable.iter().any(|n| n == name), "{name} missing from {usable:?}");
    }
    let all = names(&rare, |_| true);
    for never in ["Blacksmith's Whetstone", "Armourer's Scrap", "Liquid Envy", "Gemcutter's Prism", "Exalted Orb", "Crimson Iron"] {
        assert!(!all.iter().any(|n| n == never), "{never} is not for a ring");
    }
    // Sacrifice orbs need a corrupted item: listed, but not usable now.
    let kamasa = rare.other.iter().find(|u| u.currency.name == "Kamasa's Orb of Sacrifice").unwrap();
    assert!(matches!(kamasa.fit, other::Fit::NotNow(_)));
    // Alloys need a Rare.
    let magic = Analysis::new(MAGIC_RING).unwrap();
    let alloy = magic.other.iter().find(|u| u.currency.name == "Adaptive Alloy").unwrap();
    assert!(matches!(alloy.fit, other::Fit::NotNow(_)));
    assert!(rare.augments.is_empty(), "rings have no augment sockets");
}

#[test]
fn a_helmet_takes_quality_sockets_and_runes() {
    let a = normal("Helmets", "Soldier Greathelm");
    let usable: Vec<&str> =
        a.other.iter().filter(|u| matches!(u.fit, other::Fit::Yes(_))).map(|u| u.currency.name.as_str()).collect();
    for name in ["Armourer's Scrap", "Artificer's Orb"] {
        assert!(usable.contains(&name), "{name} missing from {usable:?}");
    }
    assert!(!usable.contains(&"Arcanist's Etcher"));
    assert!(a.augments.iter().any(|u| u.augment.kind == "Rune"));
    assert!(a.augments.iter().any(|u| u.augment.kind == "Soul Core"));
}

#[test]
fn odds_of_the_targets() {
    let a = Analysis::new(NORMAL_RING).unwrap();
    let shown = a.show(&Selection { currencies: vec![(Currency::Transmute, Grade::Normal)], omens: vec![] });
    let families: Vec<pool::FamilyKey> =
        shown.groups.iter().flat_map(|g| g.possible.iter().flatten()).filter(|p| p.chance.and_then(|c| c.chance).is_some()).map(|p| p.family.key()).collect();
    let one = shown.target_odds(&families[..1]);
    assert_eq!(one.len(), 1);
    let two = shown.target_odds(&families[..2]);
    assert!(two[0].per_use > one[0].per_use);
    // Every family together: a Transmutation always hits one.
    let every = shown.target_odds(&families);
    assert!((every[0].per_use - 1.).abs() < 1e-9 || every[0].partial);

    // Two Exalted Orbs in a row on a rare with room for both.
    let rare = Analysis::new(
        "Item Class: Rings\nRarity: Rare\nDoom Loop\nGold Ring\n--------\nItem Level: 82\n--------\n{ Prefix Modifier \"Virile\" (Tier: 1) — Life }\n+125(120-139) to maximum Life",
    )
    .unwrap();
    let shown = rare.show(&Selection { currencies: vec![(Currency::Exalted, Grade::Normal)], omens: vec![] });
    let side = |kind: Kind| shown.groups.iter().find(|g| g.kind == kind).unwrap().possible.as_ref().unwrap()[0].family.key();
    let targets = [side(Kind::Prefix), side(Kind::Suffix)];
    let odds = &shown.target_odds(&targets)[0];
    let in_a_row = odds.all_in_a_row.unwrap();
    assert!(in_a_row > 0. && in_a_row < odds.per_use);
}

#[test]
fn every_essence_of_the_item_is_listed() {
    // A Normal helmet: no essence works yet, but each kind is listed with the tiers that
    // work on helmets (the Perfect one of the Body is for body armour only).
    let a = normal("Helmets", "Soldier Greathelm");
    let families = a.essence_families();
    let body = families.iter().find(|f| f.name == "the Body").expect("Essence of the Body");
    let tiers: Vec<&str> = body.tiers.iter().map(|t| t.option.name.as_str()).collect();
    assert_eq!(
        tiers,
        ["Lesser Essence of the Body", "Essence of the Body", "Greater Essence of the Body"]
    );
    assert!(families.iter().flat_map(|f| &f.tiers).all(|t| t.why_not.is_some()));
}

#[test]
fn grade_buttons_name_the_item() {
    assert_eq!(Currency::Reforge.grade_items(Grade::Normal, Some("Bow")), ["Crimson Iron"]);
    assert_eq!(Currency::Reforge.grade_items(Grade::Upgrading, Some("Bow")), ["Sanguar Resin"]);
    assert_eq!(Currency::Exalted.grade_items(Grade::Greater, Some("Ring")), ["Greater Exalted Orb"]);
    assert_eq!(Currency::Desecrate.grade_items(Grade::Gnawed, Some("Ring")), ["Gnawed Collarbone"]);
    assert_eq!(Currency::Desecrate.grades_for(Some("Jewel")).len(), 1);
}

#[test]
fn lord_omens_follow_the_lords_in_the_items_pool() {
    // A Rare ring with room on both sides.
    let rare = FULL_RING.split("{ Fractured").next().unwrap().to_owned();
    let a = Analysis::new(&rare).unwrap();
    let offered: Vec<&str> = a.omens(Currency::Desecrate).into_iter().map(|(name, _)| name).collect();
    assert!(offered.iter().any(|n| crate::currency::omen_lord(n).is_some()), "{offered:?}");
    // Every lord omen offered gives only its lord's modifiers, and there are some.
    for name in offered.iter().filter(|n| crate::currency::omen_lord(n).is_some()) {
        let lord = crate::currency::omen_lord(name).unwrap();
        let out = a.apply(Currency::Desecrate, Grade::Preserved, &[(*name).to_owned()]);
        let mut families = out.prefixes.iter().flatten().chain(out.suffixes.iter().flatten());
        assert!(families.clone().count() > 0 && families.all(|f| f.lord.as_deref() == Some(lord)), "{name} {:?}", out.error);
    }
}
