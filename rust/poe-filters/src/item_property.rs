//! `filters/pseudo/item-property.ts`.
use crate::common::{ARMOUR, F, WEAPON, cat, fget, fset, one_of, rarity, ty};
use crate::js::{Js, Obj, R};
use crate::modifiers::{
    PropBounds, QUALITY_ARMOUR, QUALITY_ENERGY_SHIELD, QUALITY_EVASION, QUALITY_PHYSICAL_DAMAGE,
    QUALITY_WARD, Roll, StatRefs, calc_prop_bounds, prop_at_20_quality,
};
use crate::stat_filters::{Ctx, calculated_stat_to_filter, short_roll_to_filter};
use crate::{jsobj, obj};

pub fn filter_item_prop(ctx: &mut Ctx) -> R<()> {
    let category = ctx.item.get("category")?;
    if one_of(&category, ARMOUR) {
        armour_props(ctx)?;
    }
    if one_of(&category, WEAPON) {
        weapon_props(ctx)?;
    }
    Ok(())
}

pub fn filter_base_percentile(ctx: &mut Ctx) -> R<()> {
    let base_percentile = ctx.item.get("basePercentile")?;
    if !base_percentile.is_nullish() {
        let filter = prop_to_filter(
            ctx,
            Prop {
                disabled: Some(base_percentile.num() < 50.0),
                ..Prop::new(
                    "Base Percentile: #%",
                    "item.base_percentile",
                    jsobj! { "min" => 0.0, "max" => 100.0, "value" => base_percentile },
                    Vec::new(),
                )
            },
        )?;
        ctx.filters.push(filter);
    }
    Ok(())
}

const ARMOUR_STATS: &[&str] = &[
    "# to Armour",
    "# to Evasion Rating",
    "# to maximum Energy Shield",
    "# to maximum Runic Ward",
    "#% increased Armour",
    "#% increased Armour and Energy Shield",
    "#% increased Armour and Evasion",
    "#% increased Armour, Evasion and Energy Shield",
    "#% increased Evasion Rating",
    "#% increased Evasion and Energy Shield",
    "#% increased Energy Shield",
    "#% increased Runic Ward",
    "#% increased Block chance",
];

const WEAPON_STATS: &[&str] = &[
    "Adds # to # Physical Damage",
    "#% increased Physical Damage",
    "#% increased Attack Speed",
    "#% to Critical Hit Chance",
    "Adds # to # Lightning Damage",
    "Adds # to # Cold Damage",
    "Adds # to # Fire Damage",
    "#% increased Spirit",
];

const NO_STATS: StatRefs = StatRefs {
    flat: &[],
    incr: &[],
};

/// A truthy number property of the item, or `None`.
fn prop(item: &Js, key: &str) -> R<Option<f64>> {
    let value = item.get(key)?;
    Ok(if value.truthy() {
        Some(value.num())
    } else {
        None
    })
}

/// `item.key ?? 0`.
fn prop_or_zero(item: &Js, key: &str) -> R<f64> {
    Ok(item.get(key)?.or_nullish(Js::Num(0.0)).num())
}

fn armour_props(ctx: &mut Ctx) -> R<()> {
    let item = ctx.item.clone();

    let armour = prop(&item, "armourAR")?;
    if let Some(total) = armour {
        let total_q20 = prop_at_20_quality(total, &QUALITY_ARMOUR, &item)?;
        push_bounds(ctx, "Armour: #", "item.armour", total_q20, false)?;
    }

    let evasion = prop(&item, "armourEV")?;
    if let Some(total) = evasion {
        let total_q20 = prop_at_20_quality(total, &QUALITY_EVASION, &item)?;
        push_bounds(
            ctx,
            "Evasion Rating: #",
            "item.evasion_rating",
            total_q20,
            false,
        )?;
    }

    let energy_shield = prop(&item, "armourES")?;
    if let Some(total) = energy_shield {
        let total_q20 = prop_at_20_quality(total, &QUALITY_ENERGY_SHIELD, &item)?;
        push_bounds(
            ctx,
            "Energy Shield: #",
            "item.energy_shield",
            total_q20,
            false,
        )?;
    }

    let block_chance = prop(&item, "armourBLOCK")?;
    if let Some(total) = block_chance {
        let block = calc_prop_bounds(
            total,
            &StatRefs {
                flat: &[],
                incr: &["#% increased Block chance"],
            },
            &item,
            false,
        )?;
        push_bounds(ctx, "Block: #%", "item.block", block, true)?;
    }

    let ward = prop(&item, "armourRW")?;
    if let Some(total) = ward {
        let runic_ward = calc_prop_bounds(total, &QUALITY_WARD, &item, false)?;
        push_bounds(ctx, "Runic Ward: #", "item.runic_ward", runic_ward, true)?;
    }

    if armour.is_some()
        || evasion.is_some()
        || energy_shield.is_some()
        || ward.is_some()
        || block_chance.is_some()
    {
        remove_used_stats(ctx, ARMOUR_STATS)?;
    }
    Ok(())
}

fn times(a: Roll, b: Roll) -> Roll {
    Roll {
        value: a.value * b.value,
        min: a.min * b.min,
        max: a.max * b.max,
    }
}

fn weapon_props(ctx: &mut Ctx) -> R<()> {
    let item = ctx.item.clone();

    let attack_speed = calc_prop_bounds(
        prop_or_zero(&item, "weaponAS")?,
        &StatRefs {
            incr: &["#% increased Attack Speed"],
            flat: &[],
        },
        &item,
        false,
    )?;
    let phys_q20 = prop_at_20_quality(
        prop_or_zero(&item, "weaponPHYSICAL")?,
        &QUALITY_PHYSICAL_DAMAGE,
        &item,
    )?;
    let pdps_q20 = times(phys_q20.roll, attack_speed.roll);

    let ele_dmg = calc_prop_bounds(
        prop_or_zero(&item, "weaponELEMENTAL")?,
        &StatRefs {
            flat: &[
                "Adds # to # Lightning Damage",
                "Adds # to # Cold Damage",
                "Adds # to # Fire Damage",
            ],
            incr: &[],
        },
        &item,
        false,
    )?;

    let fire_dmg = calc_prop_bounds(
        prop_or_zero(&item, "weaponFIRE")?,
        &StatRefs {
            flat: &["Adds # to # Fire Damage"],
            incr: &[],
        },
        &item,
        false,
    )?;
    let cold_dmg = calc_prop_bounds(
        prop_or_zero(&item, "weaponCOLD")?,
        &StatRefs {
            flat: &["Adds # to # Cold Damage"],
            incr: &[],
        },
        &item,
        false,
    )?;
    let lightning_dmg = calc_prop_bounds(
        prop_or_zero(&item, "weaponLIGHTNING")?,
        &StatRefs {
            flat: &["Adds # to # Lightning Damage"],
            incr: &[],
        },
        &item,
        false,
    )?;

    let edps = times(ele_dmg.roll, attack_speed.roll);
    let dps = Roll {
        value: pdps_q20.value + edps.value,
        min: pdps_q20.min + edps.min,
        max: pdps_q20.max + edps.max,
    };
    let fire_dps = times(fire_dmg.roll, attack_speed.roll);
    let cold_dps = times(cold_dmg.roll, attack_speed.roll);
    let lightning_dps = times(lightning_dmg.roll, attack_speed.roll);

    let weapon_elemental = prop(&item, "weaponELEMENTAL")?;
    if weapon_elemental.is_some() {
        let mut elemental_info = Obj::new();
        for (dps_roll, trade_id) in [
            (fire_dps, "item.has_elemental_fire_affix"),
            (cold_dps, "item.has_elemental_cold_affix"),
            (lightning_dps, "item.has_elemental_lightning_affix"),
        ] {
            if dps_roll.value != 0.0 {
                elemental_info.insert(
                    trade_id.to_string(),
                    short_roll_to_filter(dps_roll, ctx.search_in_range, &item)?,
                );
            }
        }
        let mut total_sources = ele_dmg.sources.clone();
        total_sources.extend(phys_q20.sources.iter().cloned());
        let total_filter = prop_to_filter(
            ctx,
            Prop {
                disabled: Some(false),
                ..Prop::new("Total DPS: #", "item.total_dps", dps.to_js(), total_sources)
            },
        )?;
        ctx.filters.push(total_filter);

        let low_share = edps.value / dps.value < 0.15;
        let elemental_filter = prop_to_filter(
            ctx,
            Prop {
                disabled: Some(low_share),
                hidden: low_share.then_some("filters.hide_ele_dps"),
                option: Some(jsobj! { "value" => 0.0 }),
                ..Prop::new(
                    "Elemental DPS: #",
                    "item.elemental_dps",
                    edps.to_js(),
                    ele_dmg.sources.clone(),
                )
            },
        )?;

        if !elemental_info.is_empty() {
            elemental_info.insert(
                "item.has_elemental_affix".to_string(),
                fget(&elemental_filter, "roll"),
            );
            fset(
                &elemental_filter,
                "additionalInfo",
                jsobj! { "elementalInfo" => elemental_info },
            );
        }

        ctx.filters.push(elemental_filter);
    }

    let weapon_physical = prop(&item, "weaponPHYSICAL")?;
    if weapon_physical.is_some() {
        let low_share = pdps_q20.value / dps.value < 0.67;
        let filter = prop_to_filter(
            ctx,
            Prop {
                disabled: Some(!is_pdps_important(&item)? || low_share),
                hidden: low_share.then_some("filters.hide_phys_dps"),
                ..Prop::new(
                    "Physical DPS: #",
                    "item.physical_dps",
                    pdps_q20.to_js(),
                    phys_q20.sources.clone(),
                )
            },
        )?;
        ctx.filters.push(filter);
    }

    let weapon_as = prop(&item, "weaponAS")?;
    if weapon_as.is_some() {
        let filter = prop_to_filter(
            ctx,
            Prop {
                dp: Some(Js::Bool(true)),
                disabled: Some(true),
                ..Prop::new(
                    "Attacks per Second: #",
                    "item.aps",
                    attack_speed.roll.to_js(),
                    attack_speed.sources.clone(),
                )
            },
        )?;
        ctx.filters.push(filter);
    }

    let weapon_crit = prop(&item, "weaponCRIT")?;
    if let Some(total) = weapon_crit {
        let crit_chance = calc_prop_bounds(
            total,
            &StatRefs {
                incr: &["#% increased Critical Hit Chance"],
                flat: &["#% to Critical Hit Chance"],
            },
            &item,
            false,
        )?;
        let filter = prop_to_filter(
            ctx,
            Prop {
                dp: Some(Js::Num(2.0)),
                disabled: Some(true),
                ..Prop::new(
                    "Critical Hit Chance: #%",
                    "item.crit",
                    crit_chance.roll.to_js(),
                    crit_chance.sources,
                )
            },
        )?;
        ctx.filters.push(filter);
    }

    if let Some(total) = prop(&item, "weaponRELOAD")? {
        let reload_time = calc_prop_bounds(
            total,
            &StatRefs {
                incr: &["#% increased Attack Speed"],
                flat: &[],
            },
            &item,
            // Inverted since lower is better for reload time
            true,
        )?;
        let filter = prop_to_filter(
            ctx,
            Prop {
                dp: Some(Js::Bool(true)),
                disabled: Some(true),
                ..Prop::new(
                    "Reload Time: #",
                    "item.reload_time",
                    reload_time.roll.to_js(),
                    reload_time.sources,
                )
            },
        )?;
        ctx.filters.push(filter);
    }

    let weapon_spirit = prop(&item, "weaponSPIRIT")?;
    if let Some(total) = weapon_spirit {
        let spirit = calc_prop_bounds(
            total,
            &StatRefs {
                flat: &[],
                incr: &["#% increased Spirit"],
            },
            &item,
            false,
        )?;
        push_bounds(ctx, "Spirit: #%", "item.spirit", spirit, false)?;
    }

    if weapon_as.is_some()
        || weapon_crit.is_some()
        || weapon_elemental.is_some()
        || weapon_physical.is_some()
        || weapon_spirit.is_some()
    {
        remove_used_stats(ctx, WEAPON_STATS)?;
    }
    Ok(())
}

/// `mapProps(ctx)` of `filters/pseudo/maps.ts`: the waystone's own figures, and its
/// modifier count when it has eight or more.
pub fn map_props(ctx: &mut Ctx) -> R<()> {
    let item = ctx.item.clone();
    if !item.get("category")?.is(cat::MAP) || item.get("rarity")?.is(rarity::UNIQUE) {
        return Ok(());
    }

    if let Some(total) = prop(&item, "mapRevives")? {
        let revives = calc_prop_bounds(total, &NO_STATS, &item, false)?;
        let filter = prop_to_filter(
            ctx,
            Prop {
                disabled: Some(true),
                hidden: Some("filters.hide_revives"),
                ..Prop::new(
                    "Revives Available: #",
                    "item.map_revives",
                    revives.roll.to_js(),
                    revives.sources,
                )
            },
        )?;
        ctx.filters.push(filter);
    }

    for (key, stat_ref, trade_id) in [
        ("mapPackSize", "Monster Pack Size: #", "item.map_pack_size"),
        // doesn't exist in 0.5.2
        (
            "mapMagicMonsters",
            "Magic Monsters: #",
            "item.map_magic_monsters",
        ),
        // doesn't exist in 0.5.2
        (
            "mapRareMonsters",
            "Rare Monsters: #",
            "item.map_rare_monsters",
        ),
        (
            "mapDropChance",
            "Waystone Drop Chance: #%",
            "item.map_drop_chance",
        ),
        (
            "mapItemRarity",
            "Map Item Rarity: #%",
            "item.map_item_rarity",
        ),
        // doesn't exist in 0.5.2
        ("mapGold", "Gold Found: #%", "item.map_gold"),
        // yes rare monsters replaced trade id
        (
            "mapMonsterRarity",
            "Monster Rarity: #%",
            "item.map_rare_monsters",
        ),
        // yes magic monsters
        (
            "mapEffectiveness",
            "Monster Effectiveness: #%",
            "item.map_magic_monsters",
        ),
    ] {
        if let Some(total) = prop(&item, key)? {
            let bounds = calc_prop_bounds(total, &NO_STATS, &item, false)?;
            push_bounds(ctx, stat_ref, trade_id, bounds, true)?;
        }
    }

    // for 8 mod maps
    let mut explicit_mods = 0.0;
    for m in item.get("newMods")?.list("item.newMods", "filter")? {
        let mod_type = m.path(&["info", "type"])?;
        if mod_type.is(ty::EXPLICIT) || mod_type.is(ty::FRACTURED) {
            explicit_mods += 1.0;
        }
    }
    if explicit_mods >= 8.0 {
        let filter = no_source_pseudo_to_filter(
            ctx.data,
            &item,
            ctx.data.pseudo_stat_by_ref("# Modifiers")?,
            jsobj! { "min" => 0.0, "max" => 9.0, "value" => explicit_mods },
            None,
            Some(false),
            None,
            0.0,
        )?;
        ctx.filters.push(filter);
    }
    Ok(())
}

fn remove_used_stats(ctx: &mut Ctx, stats: &[&str]) -> R<()> {
    let mut kept = Vec::new();
    for m in &ctx.stats_by_type {
        if !one_of(&m.path(&["stat", "ref"])?, stats) {
            kept.push(m.clone());
        }
    }
    ctx.stats_by_type = kept;
    Ok(())
}

fn is_pdps_important(item: &Js) -> R<bool> {
    Ok(one_of(
        &item.get("category")?,
        &[
            cat::ONE_HANDED_AXE,
            cat::TWO_HANDED_AXE,
            cat::ONE_HANDED_SWORD,
            cat::TWO_HANDED_SWORD,
            cat::ONE_HANDED_MACE,
            cat::TWO_HANDED_MACE,
            cat::BOW,
            cat::WARSTAFF,
            cat::CROSSBOW,
            cat::SPEAR,
            cat::FLAIL,
            cat::TRAP,
        ],
    ))
}

/// The options of `propToFilter`.
pub struct Prop {
    pub stat_ref: &'static str,
    pub trade_id: &'static str,
    /// A `StatRoll`.
    pub roll: Js,
    pub sources: Vec<Js>,
    pub dp: Option<Js>,
    pub disabled: Option<bool>,
    pub hidden: Option<&'static str>,
    pub option: Option<Js>,
}

impl Prop {
    pub fn new(stat_ref: &'static str, trade_id: &'static str, roll: Js, sources: Vec<Js>) -> Prop {
        Prop {
            stat_ref,
            trade_id,
            roll,
            sources,
            dp: None,
            disabled: None,
            hidden: None,
            option: None,
        }
    }
}

fn push_bounds(
    ctx: &mut Ctx,
    stat_ref: &'static str,
    trade_id: &'static str,
    bounds: PropBounds,
    disabled: bool,
) -> R<()> {
    let filter = prop_to_filter(
        ctx,
        Prop {
            disabled: Some(disabled),
            ..Prop::new(stat_ref, trade_id, bounds.roll.to_js(), bounds.sources)
        },
    )?;
    ctx.filters.push(filter);
    Ok(())
}

/// `propToFilter(opts, ctx)`.
pub fn prop_to_filter(ctx: &Ctx, opts: Prop) -> R<F> {
    let matcher = jsobj! { "string" => opts.stat_ref };
    let stat = jsobj! {
        "ref" => opts.stat_ref,
        "matchers" => vec![matcher],
        "trade" => jsobj! { "ids" => jsobj! { "pseudo" => vec![Js::from(opts.trade_id)] } },
        "better" => 1.0,
        "dp" => opts.dp.clone().unwrap_or(Js::Bool(false)),
    };
    let filter = no_source_pseudo_to_filter(
        ctx.data,
        &ctx.item,
        stat,
        opts.roll,
        opts.dp,
        opts.disabled,
        opts.hidden,
        ctx.search_in_range,
    )?;

    fset(&filter, "tag", ty::PROPERTY);
    fset(&filter, "sources", opts.sources);
    if let Some(disabled) = opts.disabled {
        fset(&filter, "disabled", disabled);
    }
    if let Some(hidden) = opts.hidden {
        fset(&filter, "hidden", hidden);
    }
    if let Some(option) = opts.option {
        fset(&filter, "option", option);
    }

    Ok(filter)
}

/// `noSourcePseudoToFilter(opts, ctx)`: a pseudo filter of `pseudo` with `roll` (a
/// `StatRoll`, or undefined), and no sources of its own.
#[allow(clippy::too_many_arguments)]
pub fn no_source_pseudo_to_filter(
    data: &crate::data::Data,
    item: &Js,
    pseudo: Js,
    roll: Js,
    dp: Option<Js>,
    disabled: Option<bool>,
    hidden: Option<&'static str>,
    search_in_range: f64,
) -> R<F> {
    let source_roll = if roll.truthy() {
        let mut source_roll = obj! { "dp" => dp.unwrap_or(Js::Bool(false)), "unscalable" => false };
        if let Js::Obj(roll) = &roll {
            for (key, value) in roll.iter() {
                source_roll.insert(key.clone(), value.clone());
            }
        }
        Js::Obj(source_roll.into())
    } else {
        Js::Undef
    };
    let translation = pseudo.get("matchers")?.get("0")?;
    let calc = jsobj! {
        "stat" => pseudo.clone(),
        "type" => ty::PSEUDO,
        "sources" => vec![jsobj! {
            "modifier" => jsobj! {
                "info" => jsobj! { "type" => ty::PSEUDO, "tags" => Vec::new() },
                "stats" => Vec::new(),
            },
            "stat" => jsobj! {
                "stat" => pseudo,
                "translation" => translation,
                "roll" => source_roll,
            },
            "contributes" => roll,
        }],
    };
    let filter = calculated_stat_to_filter(data, &calc, search_in_range, item, true)?;

    fset(&filter, "sources", Vec::<Js>::new());
    if let Some(disabled) = disabled {
        fset(&filter, "disabled", disabled);
    }
    if let Some(hidden) = hidden {
        fset(&filter, "hidden", hidden);
    }

    Ok(filter)
}
