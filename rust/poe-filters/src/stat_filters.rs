//! `filters/create-stat-filters.ts`, with the rules of `filters/pseudo/anointments.ts`,
//! `atzoatl-rules.ts`, `reflection-rules.ts` and `missing-fractured-rules.ts`.
use crate::common::{
    F, Method, cat, explicit_modifier_count, fget, froll, fset, fset_in, item_is_modifiable,
    max_useful_item_level, new_filter, one_of, percent_roll, percent_roll_delta, rarity,
    round_roll, ty,
};
use crate::data::Data;
use crate::item_property::{filter_base_percentile, filter_item_prop, map_props};
use crate::js::{Js, Obj, R, js_max, js_min, set_in, str_to_number};
use crate::modifiers::{Roll, calc_dp, stat_sources_total, translate_stat_with_roll};
use crate::pseudo::filter_pseudo;
use crate::{jsobj, obj};

pub struct Ctx<'a> {
    pub data: &'a Data,
    pub item: Js,
    pub search_in_range: f64,
    pub filters: Vec<F>,
    pub stats_by_type: Vec<Js>,
}

/// `StatBetter`.
const POSITIVE_ROLL: f64 = 1.0;
const NEGATIVE_ROLL: f64 = -1.0;
const NOT_COMPARABLE: f64 = 0.0;

const EMOTIONS: &[&str] = &[
    "Diluted Liquid Ire",
    "Diluted Liquid Guilt",
    "Diluted Liquid Greed",
    "Liquid Paranoia",
    "Liquid Envy",
    "Liquid Disgust",
    "Liquid Despair",
    "Concentrated Liquid Fear",
    "Concentrated Liquid Suffering",
    "Concentrated Liquid Isolation",
    "Potent Liquid Melancholy",
    "Potent Liquid Ferocity",
    "Potent Liquid Contempt",
];

const HARDCODED_HIGH_VALUE_OILS: &[&str] = &[
    "Concentrated Liquid Isolation",
    "Potent Liquid Ferocity",
    "Potent Liquid Contempt",
];

/// `sources.some((s) => pred(s))`.
fn some(sources: &Js, expr: &str, pred: impl Fn(&Js) -> R<bool>) -> R<bool> {
    for s in sources.list(expr, "some")? {
        if pred(s)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `decodeOils(calc)`.
fn decode_oils(calc: &Js) -> R<Js> {
    if !calc.get("type")?.is(ty::ENCHANT) {
        return Ok(Js::Undef);
    }

    let first = calc.get("sources")?.at(0)?;
    // try Amulet enchant
    let mut encoded = first.path(&["stat", "translation", "oils"])?;
    // else try Ring enchant
    if !encoded.truthy() {
        let anointments = calc.path(&["stat", "anointments"])?;
        if anointments.truthy() {
            if anointments.get("length")?.is_num(1.0) {
                encoded = anointments.at(0)?.get("oils")?;
            } else {
                let mut found = Js::Undef;
                for anoint in anointments.list("calc.stat.anointments", "find")? {
                    let roll_value = first.get("stat")?.get("roll")?.opt("value");
                    if anoint.get("roll")?.seq(&roll_value) {
                        found = anoint.clone();
                        break;
                    }
                }
                encoded = found.opt("oils");
            }
        }
    }
    if !encoded.truthy() {
        return Ok(Js::Undef);
    }

    let Some(encoded) = encoded.as_str() else {
        return Err("TypeError: encoded.split is not a function".to_string());
    };
    let decoded = encoded
        .split(',')
        .map(str_to_number)
        .map(|idx| {
            if idx >= 0.0 && idx == idx.trunc() && (idx as usize) < EMOTIONS.len() {
                Js::from(EMOTIONS[idx as usize])
            } else {
                Js::Undef
            }
        })
        .collect::<Vec<_>>();
    Ok(Js::from(decoded))
}

fn min_max(min: f64, max: f64) -> Js {
    jsobj! { "min" => min, "max" => max }
}

/// `shortRollToFilter(roll, percent, item)`.
pub fn short_roll_to_filter(roll: Roll, percent: f64, item: &Js) -> R<Js> {
    // NOTE: assuming no dp since currently only for ele rolls
    let dp = Js::Bool(false);
    let bounds_min = percent_roll(roll.min, -0.0, Method::Floor, &dp);
    let bounds_max = percent_roll(roll.max, 0.0, Method::Ceil, &dp);
    let mut default_min = percent_roll(roll.value, -percent, Method::Floor, &dp);
    let mut default_max = percent_roll(roll.value, percent, Method::Ceil, &dp);

    default_min = js_max(default_min, bounds_min);
    default_max = js_min(default_max, bounds_max);

    let bounds = if item.get("rarity")?.is(rarity::UNIQUE) && roll.min != roll.max {
        min_max(bounds_min, bounds_max)
    } else {
        Js::Undef
    };
    let mut filter_roll = obj! {
        "value" => round_roll(roll.value, &dp),
        "min" => Js::Undef,
        "max" => Js::Undef,
        "default" => min_max(default_min, default_max),
        "bounds" => bounds,
        "dp" => dp,
        // NOTE: currently only for ele rolls so we know it's not negated
        "isNegated" => false,
        "tradeInvert" => false,
    };
    // NOTE: currently only for ele rolls so we know better is 1
    filter_fill_min_max(&mut filter_roll, &Js::Num(POSITIVE_ROLL))?;
    Ok(Js::from(filter_roll))
}

/// `calculatedStatToFilter(calc, percent, item, disabled)`.
pub fn calculated_stat_to_filter(
    data: &Data,
    calc: &Js,
    mut percent: f64,
    item: &Js,
    disabled: bool,
) -> R<F> {
    let stat = calc.get("stat")?;
    let sources = calc.get("sources")?;
    let ty_ = calc.get("type")?;

    let max_mode = item.path(&["info", "refName"])?.is("Mirrored Tablet");
    let roll = stat_sources_total(&sources, max_mode)?;
    let translation = translate_stat_with_roll(calc, &roll)?;

    let trade = stat.get("trade")?;
    let trade_id = || -> R<Js> {
        let key = if ty_.is(ty::ADDED_AUGMENT) {
            ty::AUGMENT.to_string()
        } else {
            ty_.to_js_string()
        };
        trade.get("ids")?.get(&key)
    };

    let mut filter: Obj = if trade.get("option")?.truthy() {
        let first = sources.at(0)?;
        let text = if roll.opt("option").seq(&roll.opt("value")) {
            first.path(&["stat", "translation", "string"])?
        } else {
            translation.string.clone()
        };
        obj! {
            "tradeId" => trade_id()?,
            "statRef" => stat.get("ref")?,
            "text" => text,
            "tag" => if ty_.is(ty::ENCHANT) { ty::ENCHANT } else { ty::VARIANT },
            "oils" => decode_oils(calc)?,
            "sources" => sources.clone(),
            "option" => jsobj! { "value" => first.get("contributes")?.get("option")? },
            "disabled" => false,
        }
    } else {
        obj! {
            "tradeId" => trade_id()?,
            "statRef" => stat.get("ref")?,
            "text" => translation.string.clone(),
            "tag" => ty_.clone(),
            "oils" => decode_oils(calc)?,
            "sources" => sources.clone(),
            "roll" => Js::Undef,
            "disabled" => disabled,
        }
    };
    let stat_ref = stat.get("ref")?;
    let item_rarity = item.get("rarity")?;
    let category = item.get("category")?;
    let unique = item.path(&["info", "unique"])?;
    let generation_is = |s: &Js, generation: &str| -> R<bool> {
        Ok(s.path(&["modifier", "info", "generation"])?.is(generation))
    };

    if ty_.is(ty::IMPLICIT) {
        if some(&sources, "sources", |s| generation_is(s, "eldritch"))? {
            filter.insert("tag".into(), Js::from(ty::ELDRITCH));
        } else if item.get("isSynthesised")?.truthy() {
            filter.insert("tag".into(), Js::from(ty::SYNTHESISED));
        } else if !unique.is_nullish() {
            let base = unique.get("base")?;
            let runemastered = match &base {
                Js::Str(s) => s.starts_with("Runemastered"),
                Js::Undef | Js::Null => {
                    base.get("startsWith")?;
                    false
                }
                _ => {
                    return Err(
                        "TypeError: item.info.unique?.base.startsWith is not a function"
                            .to_string(),
                    );
                }
            };
            if runemastered {
                let fixed_stats = unique.get("fixedStats")?;
                if fixed_stats.truthy() && !fixed_stats.includes("fixedStats", &stat_ref)? {
                    filter.insert("tag".into(), Js::from(ty::VARIANT));
                }
            }
        }
    } else if ty_.is(ty::EXPLICIT) {
        if item_rarity.is(rarity::UNIQUE)
            && some(&sources, "sources", |s| generation_is(s, "mutated"))?
        {
            filter.insert("tag".into(), Js::from(ty::MUTATED));
        }

        let fixed_stats = unique.opt("fixedStats");
        let named_in = |list: &str| -> R<bool> {
            some(&sources, "sources", |s| {
                data.client_strings.get(list)?.includes(
                    &format!("CLIENT_STRINGS.{list}"),
                    &s.path(&["modifier", "info", "name"])?,
                )
            })
        };
        if fixed_stats.truthy() {
            if !fixed_stats.includes("fixedStats", &stat_ref)? {
                filter.insert("tag".into(), Js::from(ty::VARIANT));
            }
        } else if named_in("DELVE_MODS")? {
            filter.insert("tag".into(), Js::from(ty::DELVE));
        } else if named_in("VEILED_MODS")? {
            // can't drop from ground, so don't show
        } else if named_in("INCURSION_MODS")? {
            filter.insert("tag".into(), Js::from(ty::INCURSION));
        }
    } else if ty_.is(ty::ENCHANT) && some(&sources, "sources", |s| generation_is(s, "corrupted"))? {
        filter.insert("tag".into(), Js::from(ty::CORRUPTED));
    }

    let has_option = filter.get("option").is_some_and(Js::truthy);
    if roll.truthy() && (!has_option || !roll.get("option")?.seq(&roll.get("value")?)) {
        let better = stat.get("better")?;
        let value = roll.get("value")?.num();
        let min = roll.get("min")?.num();
        let max = roll.get("max")?.num();

        // Determine goodness first
        let mut goodness = Js::Undef;
        if !better.is_num(NOT_COMPARABLE) {
            goodness = Js::Num(if min == max {
                1.0
            } else {
                let g = (value - min) / (max - min);
                if better.is_num(NEGATIVE_ROLL) {
                    1.0 - g
                } else {
                    g
                }
            });
        }

        if (item_rarity.is(rarity::MAGIC)
            && (item.get("isUnmodifiable")?.truthy() || !item_is_modifiable(item)?.truthy()))
            || stat_ref.is("Has # Charm Slot")
        {
            percent = 0.0;
        } else if item_rarity.is(rarity::UNIQUE)
            || (item_rarity.is(rarity::MAGIC)
                && (category.is(cat::JEWEL) || category.is(cat::TABLET)))
            || some(&sources, "calc.sources", |s| {
                let info = s.get("modifier")?.get("info")?;
                Ok(info.get("tier")?.is_num(1.0) && info.get("type")?.is(ty::FRACTURED))
            })?
        {
            let perfect_roll = (better.is_num(POSITIVE_ROLL) && value >= max)
                || (better.is_num(NEGATIVE_ROLL) && value <= min);
            if perfect_roll {
                percent = 0.0;
            }
        }

        let dp = calc_dp(calc)?;

        let bounds_min = percent_roll(min, -0.0, Method::Floor, &dp);
        let bounds_max = percent_roll(max, 0.0, Method::Ceil, &dp);

        let (mut default_min, mut default_max) = if better.is_num(NOT_COMPARABLE) {
            (value, value)
        } else if item_rarity.is(rarity::UNIQUE) || dp.is_num(2.0) {
            // dp is hijacked for the crit chance pseudo, so when it is 2 then use deltas
            (
                percent_roll_delta(value, max - min, -percent, Method::Floor, &dp),
                percent_roll_delta(value, max - min, percent, Method::Ceil, &dp),
            )
        } else {
            (
                percent_roll(value, -percent, Method::Floor, &dp),
                percent_roll(value, percent, Method::Ceil, &dp),
            )
        };

        default_min = js_max(default_min, bounds_min);
        default_max = js_min(default_max, bounds_max);

        let bounds =
            if item_rarity.is(rarity::UNIQUE) && min != max && !better.is_num(NOT_COMPARABLE) {
                min_max(bounds_min, bounds_max)
            } else {
                Js::Undef
            };

        let mut filter_roll = obj! {
            "value" => round_roll(value, &dp),
            "min" => Js::Undef,
            "max" => Js::Undef,
            "default" => min_max(default_min, default_max),
            "bounds" => bounds,
            "dp" => dp,
            "isNegated" => false,
            "tradeInvert" => trade.get("inverted")?,
            "goodness" => goodness,
        };

        let mut used_better = better.clone();
        let pseudo_ids = trade.get("ids")?.get("pseudo")?;
        if pseudo_ids.opt("length").is_num(1.0) && pseudo_ids.at(0)?.is("item.reload_time") {
            used_better = Js::Num(NEGATIVE_ROLL);
        }

        filter_fill_min_max(&mut filter_roll, &used_better)?;

        if translation.negate.truthy() {
            filter_adjustment_for_negate(&mut filter_roll)?;
        }
        filter.insert("roll".into(), Js::from(filter_roll));
    }

    hide_not_variable_stat(&mut filter, item)?;

    Ok(new_filter(filter))
}

fn hide_not_variable_stat(filter: &mut Obj, item: &Js) -> R<()> {
    if !item.get("rarity")?.is(rarity::UNIQUE) {
        return Ok(());
    }
    let tag = filter.get("tag").cloned().unwrap_or(Js::Undef);
    if tag.is(ty::IMPLICIT) && item.get("category")?.is(cat::JEWEL) {
        return Ok(());
    }
    if !tag.is(ty::IMPLICIT) && !tag.is(ty::EXPLICIT) && !tag.is(ty::PSEUDO) {
        return Ok(());
    }
    let sources = filter.get("sources").cloned().unwrap_or(Js::Undef);
    if tag.is(ty::PSEUDO)
        && some(&sources, "filter.sources", |s| {
            Ok(s.path(&["modifier", "info", "type"])?.is(ty::ENCHANT))
        })?
    {
        return Ok(());
    }

    if filter
        .get("statRef")
        .is_some_and(|r| r.is("# uses remaining"))
    {
        return Ok(());
    }

    let roll = filter.get("roll").cloned().unwrap_or(Js::Undef);
    if !roll.truthy() {
        filter.insert("hidden".into(), Js::from("filters.hide_const_roll"));
    } else if !roll.get("bounds")?.truthy() {
        set_in(filter, &["roll"], "min", Js::Undef)?;
        set_in(filter, &["roll"], "max", Js::Undef)?;
        filter.insert("hidden".into(), Js::from("filters.hide_const_roll"));
    }
    Ok(())
}

fn filter_fill_min_max(roll: &mut Obj, better: &Js) -> R<()> {
    let default = roll.get("default").cloned().unwrap_or(Js::Undef);
    if better.is_num(POSITIVE_ROLL) {
        roll.insert("min".into(), default.get("min")?);
    } else if better.is_num(NEGATIVE_ROLL) {
        roll.insert("max".into(), default.get("max")?);
    } else if better.is_num(NOT_COMPARABLE) {
        roll.insert("min".into(), default.get("min")?);
        roll.insert("max".into(), default.get("max")?);
    }
    Ok(())
}

fn filter_adjustment_for_negate(roll: &mut Obj) -> R<()> {
    let invert = !roll.get("tradeInvert").is_some_and(Js::truthy);
    roll.insert("tradeInvert".into(), Js::Bool(invert));
    roll.insert("isNegated".into(), Js::Bool(true));
    let swap = Js::from(roll.clone()).json_roundtrip();

    let negated = |v: Js| Js::Num(-v.num());
    let swap_bounds = swap.get("bounds")?;
    if swap_bounds.truthy() && roll.get("bounds").is_some_and(Js::truthy) {
        set_in(roll, &["bounds"], "min", negated(swap_bounds.get("max")?))?;
        set_in(roll, &["bounds"], "max", negated(swap_bounds.get("min")?))?;
    }

    let swap_default = swap.get("default")?;
    set_in(roll, &["default"], "min", negated(swap_default.get("max")?))?;
    set_in(roll, &["default"], "max", negated(swap_default.get("min")?))?;

    roll.insert("value".into(), negated(swap.get("value")?));
    let swap_max = swap.get("max")?;
    let swap_min = swap.get("min")?;
    roll.insert(
        "min".into(),
        if matches!(swap_max, Js::Num(_)) {
            negated(swap_max)
        } else {
            Js::Undef
        },
    );
    roll.insert(
        "max".into(),
        if matches!(swap_min, Js::Num(_)) {
            negated(swap_min)
        } else {
            Js::Undef
        },
    );
    Ok(())
}

/// `createExactStatFilters(item, statsByType, opts)`.
pub fn create_exact_stat_filters(
    data: &Data,
    item: &Js,
    stats_by_type: &Js,
    opts: &Js,
) -> R<Vec<F>> {
    let category = item.get("category")?;
    let item_rarity = item.get("rarity")?;
    let mut search_in_range = if category.is(cat::MAP) {
        opts.get("searchStatRange")?.num()
    } else {
        js_min(2.0, opts.get("searchStatRange")?.num())
    };
    if category.is(cat::TABLET) || category.is(cat::RELIC) {
        search_in_range = 0.0;
    }

    if item.get("mapBlighted")?.truthy() || category.is(cat::INVITATION) {
        return Ok(Vec::new());
    }
    if item.get("isUnidentified")?.truthy()
        && item_rarity.is(rarity::UNIQUE)
        && !item.get("isSynthesised")?.truthy()
    {
        // want implicit here
        let mut implicits = Vec::new();
        for m in stats_by_type.list("statsByType", "filter")? {
            if m.get("type")?.is(ty::IMPLICIT) {
                implicits.push(m.clone());
            }
        }
        let filters = implicits
            .iter()
            .map(|m| calculated_stat_to_filter(data, m, search_in_range, item, true))
            .collect::<R<Vec<_>>>()?;
        for filter in &filters {
            fset(filter, "disabled", false);
        }
        return Ok(filters);
    }

    let mut keep_by_type = vec![
        ty::PSEUDO,
        ty::FRACTURED,
        ty::DESECRATED,
        ty::CRAFTED,
        ty::ENCHANT,
        ty::NECROPOLIS,
        ty::SANCTUM,
        ty::SKILL,
    ];

    if !item.get("influences")?.get("length")?.truthy()
        && !item.get("isFractured")?.truthy()
        && !category.is(cat::TINCTURE)
    {
        keep_by_type.push(ty::IMPLICIT);
    }

    if (item_rarity.is(rarity::MAGIC) || item_rarity.is(rarity::RARE))
        && !category.is(cat::CLUSTER_JEWEL)
        && !category.is(cat::HEIST_CONTRACT)
        && !category.is(cat::HEIST_BLUEPRINT)
        && !category.is(cat::SENTINEL)
    {
        keep_by_type.push(ty::EXPLICIT);
    }

    let mut kept = Vec::new();
    for calc in stats_by_type.list("statsByType", "filter")? {
        if one_of(&calc.get("type")?, &keep_by_type) {
            kept.push(calc.clone());
        }
    }
    let mut ctx = Ctx {
        data,
        item: item.clone(),
        search_in_range,
        filters: Vec::new(),
        stats_by_type: kept,
    };

    map_props(&mut ctx)?;

    // want to get "uses remaining" pseudo for tablets
    if category.is(cat::TABLET) {
        filter_pseudo(&mut ctx)?;
    }

    let created = ctx
        .stats_by_type
        .iter()
        .map(|m| calculated_stat_to_filter(data, m, ctx.search_in_range, item, true))
        .collect::<R<Vec<_>>>()?;
    ctx.filters.extend(created);

    if category.is(cat::MAP) {
        for filter in &ctx.filters {
            let tag = fget(filter, "tag");
            if !tag.is(ty::PROPERTY) && !tag.is(ty::PSEUDO) && !tag.is(ty::DESECRATED) {
                fset(filter, "disabled", true);
                fset(filter, "hidden", "filters.hide_for_map");
            }
        }
        return Ok(ctx.filters);
    }

    let ref_name = item.path(&["info", "refName"])?;
    if ref_name.is("Chronicle of Atzoatl") {
        apply_atzoatl_rules(&ctx.filters);
        return Ok(ctx.filters);
    }
    if ref_name.is("Mirrored Tablet") {
        apply_mirrored_tablet_rules(&mut ctx.filters)?;
        return Ok(ctx.filters);
    }

    let is_fractured = item.get("isFractured")?.truthy();
    for filter in &ctx.filters {
        // show all mods for exact
        fset(filter, "hidden", Js::Undef);

        let tag = fget(filter, "tag");
        // skip these
        if (is_fractured && tag.is(ty::EXPLICIT))
            || (category.is(cat::TABLET) && tag.is(ty::IMPLICIT))
        {
            continue;
        }

        if category.is(cat::TABLET) {
            fset(filter, "disabled", false);
        } else if tag.is(ty::EXPLICIT) {
            let low_tier = some(&fget(filter, "sources"), "filter.sources", |source| {
                let tier = source.path(&["modifier", "info", "tier"])?;
                Ok(!tier.is_nullish() && tier.num() <= 2.0)
            })?;
            fset(filter, "disabled", !low_tier);
        } else if tag.is(ty::DESECRATED) || tag.is(ty::CRAFTED) {
            fset(filter, "disabled", true);
        } else if !tag.is(ty::PROPERTY) {
            fset(filter, "disabled", false);
        }

        if fget(filter, "statRef").is("# uses remaining") {
            let value = froll(filter, "value")?;
            fset_in(filter, &["roll"], "min", value)?;
            let value = froll(filter, "value")?;
            fset_in(filter, &["roll", "default"], "min", value)?;
            let value = froll(filter, "value")?;
            fset_in(filter, &["roll", "default"], "max", value)?;
        }
    }

    // fractured but no mods are actually fractured
    // game bug associated with this is fixed, nearly no cost to keeping this though
    if is_fractured && !ctx.filters.iter().any(|f| fget(f, "tag").is(ty::FRACTURED)) {
        let mut explicit_stats = Vec::new();
        for calc in stats_by_type.list("statsByType", "filter")? {
            if calc.get("type")?.is(ty::EXPLICIT) {
                explicit_stats.push(calc.clone());
            }
        }
        let explicit_stats = explicit_stats
            .iter()
            .map(|m| calculated_stat_to_filter(data, m, ctx.search_in_range, item, true))
            .collect::<R<Vec<_>>>()?;
        // applyMissingFracturedRules
        for f in explicit_stats {
            if fget(&f, "tag").is(ty::EXPLICIT) {
                let copy = new_filter(f.borrow().clone());
                fset(&copy, "tag", ty::FRACTURED);
                ctx.filters.push(copy);
            }
        }
    }

    if let Some(empty) = show_has_empty_modifier(&ctx)? {
        let roll = empty.counts[empty.empty];
        ctx.filters.push(new_filter(obj! {
            "tradeId" => vec![Js::from("item.has_empty_modifier")],
            "text" => "# Empty Modifier",
            "statRef" => "# Empty Modifier",
            "disabled" => false,
            "tag" => ty::PSEUDO,
            "sources" => Vec::new(),
            "option" => jsobj! { "value" => empty.empty as f64 },
            "additionalInfo" => jsobj! { "emptyModifierInfo" => empty.counts_js() },
            "roll" => empty_modifier_roll(roll),
        }));
    }

    if category.is(cat::CLUSTER_JEWEL) {
        apply_cluster_jewel_rules(&ctx.filters)?;
    } else if category.is(cat::FLASK) {
        apply_flask_rules(&ctx.filters);
    } else if category.is(cat::CROSSBOW) {
        apply_crossbow_rules(&mut ctx, ref_name.is("Trarthan Cannon"), true)?;
    } else if category.is(cat::MEMORY_LINE)
        || category.is(cat::SANCTUM_RELIC)
        || category.is(cat::CHARM)
        || category.is(cat::RELIC)
    {
        enable_all_filters(&ctx.filters);
    }

    if opts.get("defaultAllSelected")?.truthy() {
        enable_all_filters(&ctx.filters);
    }

    Ok(ctx.filters)
}

/// `applyCrossbowRules(ctx, isCannon, exact)`: crossbows other than the Trarthan Cannon
/// search with "not: Cannot load or fire Ammunition", so cannons stay out of their
/// listings; outside the exact preset that filter is hidden.
fn apply_crossbow_rules(ctx: &mut Ctx, is_cannon: bool, exact: bool) -> R<()> {
    if is_cannon {
        return Ok(());
    }
    let cannon_stat =
        ctx.data
            .find_and_resolve_by_ref("Cannot load or fire Ammunition", ty::IMPLICIT)?;
    let filter = stat_to_not_filter(&cannon_stat, ty::IMPLICIT, false, false)?;
    if !exact {
        fset(&filter, "hidden", "filters.hide_not_cannon");
    }
    ctx.filters.push(filter);
    Ok(())
}

/// `statToNotFilter(opts)` of `filters/pseudo/utils.ts`.
fn stat_to_not_filter(stat: &Js, mod_type: &str, negate_string: bool, disabled: bool) -> R<F> {
    let matchers = stat.get("matchers")?;
    let mut text = Js::Undef;
    for matcher in matchers.list("opts.stat.matchers", "find")? {
        if matcher.get("negate")?.truthy() == negate_string {
            text = matcher.get("string")?;
            break;
        }
    }
    if matches!(text, Js::Undef) {
        text = matchers.get("0")?.get("string")?;
    }
    Ok(new_filter(obj! {
        "tradeId" => stat.path(&["trade", "ids"])?.get(mod_type)?,
        "statRef" => stat.get("ref")?,
        "text" => text,
        "tag" => "not",
        "sources" => Vec::new(),
        "disabled" => disabled,
        "not" => true,
    }))
}

fn empty_modifier_roll(roll: f64) -> Js {
    jsobj! {
        "value" => roll,
        "min" => roll,
        "max" => Js::Undef,
        "default" => min_max(roll, roll),
        "dp" => false,
        "isNegated" => false,
    }
}

/// `initUiModFilters(item, opts)`.
pub fn init_ui_mod_filters(data: &Data, item: &Js, opts: &Js) -> R<Vec<F>> {
    let item_rarity = item.get("rarity")?;
    let search_stat_range = opts.get("searchStatRange")?;
    let item_stats = item.get("statsByType")?;
    let special = [ty::FRACTURED, ty::DESECRATED, ty::CRAFTED];

    let mut stats_by_type = Vec::new();
    for calc in item_stats.list("item.statsByType", "map")? {
        if one_of(&calc.get("type")?, &special)
            && calc
                .path(&["stat", "trade", "ids"])?
                .get(ty::EXPLICIT)?
                .truthy()
        {
            let mut copy = calc.clone();
            copy.set("type", Js::from(ty::EXPLICIT))?;
            stats_by_type.push(copy);
        } else {
            stats_by_type.push(calc.clone());
        }
    }
    let mut ctx = Ctx {
        data,
        item: item.clone(),
        filters: Vec::new(),
        search_in_range: if item_rarity.is(rarity::NORMAL) {
            100.0
        } else {
            search_stat_range.num()
        },
        stats_by_type,
    };

    let ref_name = item.path(&["info", "refName"])?;
    if !ref_name.is("Split Personality") {
        filter_item_prop(&mut ctx)?;
        // TODO: see if there are other options here, don't want to include trade site uniques with random augments
        if !item_rarity.is(rarity::UNIQUE) || get_max_sockets(item)? == 0 {
            filter_pseudo(&mut ctx)?;
        }
        if ref_name.is("Emperor's Vigilance") {
            filter_base_percentile(&mut ctx)?;
        }
    }

    if item_is_modifiable(item)?.truthy() {
        let mut kept = Vec::new();
        for m in &ctx.stats_by_type {
            if !one_of(&m.get("type")?, &special) {
                kept.push(m.clone());
            }
        }
        ctx.stats_by_type = kept;
        // since sources are merged, need to filter out the explicit ones here and
        let mut stats_with_all_sources = Vec::new();
        for m in item_stats.list("item.statsByType", "filter")? {
            if one_of(&m.get("type")?, &special) {
                stats_with_all_sources.push(m.clone());
            }
        }
        let mut stats_filtered_sources = Vec::new();
        for m in &stats_with_all_sources {
            let mod_type = m.get("type")?;
            let mut filtered_sources = Vec::new();
            for source in m.get("sources")?.list("mod.sources", "filter")? {
                if source.path(&["modifier", "info", "type"])?.seq(&mod_type) {
                    filtered_sources.push(source.clone());
                }
            }
            let mut copy = m.clone();
            copy.set("sources", Js::from(filtered_sources))?;
            stats_filtered_sources.push(copy);
        }
        // since filtered now, below calcStatToFilter should only include the correct rolls for special ones
        ctx.stats_by_type.extend(stats_filtered_sources);
    }

    let is_veiled = item.get("isVeiled")?.truthy();
    if is_veiled {
        let mut kept = Vec::new();
        for m in &ctx.stats_by_type {
            if !m.get("type")?.is(ty::VEILED) {
                kept.push(m.clone());
            }
        }
        ctx.stats_by_type = kept;
    }

    let created = ctx
        .stats_by_type
        .iter()
        .map(|m| calculated_stat_to_filter(data, m, ctx.search_in_range, item, true))
        .collect::<R<Vec<_>>>()?;
    ctx.filters.extend(created);

    if is_veiled {
        for filter in &ctx.filters {
            fset(filter, "disabled", true);
        }
    }

    final_filter_tweaks(&mut ctx)?;

    if opts.get("defaultAllSelected")?.truthy() {
        enable_all_filters(&ctx.filters);
    }

    // LAST apply not rule for cannons
    if item.get("category")?.is(cat::CROSSBOW) {
        apply_crossbow_rules(&mut ctx, ref_name.is("Trarthan Cannon"), false)?;
    }

    Ok(ctx.filters)
}

/// `getMaxSockets(item)` of `parser/Parser.ts`.
fn get_max_sockets(item: &Js) -> R<u32> {
    match item.path(&["info", "refName"])?.as_str() {
        Some("Atziri's Splendour") => return Ok(6),
        Some("Runeseeker's Call") => return Ok(5),
        Some("Greymake" | "Morior Invictus" | "The Bringer of Rain") => return Ok(4),
        Some("Serle's Grit") => return Ok(3),
        Some("Darkness Enthroned" | "Mahuxotl's Machination") => return Ok(2),
        Some("Grasping Ring" | "Corona Amulet" | "Stalking Belt") => return Ok(1),
        _ => {}
    }

    Ok(match item.get("category")?.as_str() {
        Some(
            cat::BODY_ARMOUR
            | cat::TWO_HANDED_AXE
            | cat::TWO_HANDED_MACE
            | cat::TWO_HANDED_SWORD
            | cat::CROSSBOW
            | cat::BOW
            | cat::WARSTAFF
            | cat::STAFF
            | cat::TALISMAN
            | cat::TRAP,
        ) => 2,
        Some(
            cat::HELMET
            | cat::GLOVES
            | cat::BOOTS
            | cat::ONE_HANDED_AXE
            | cat::ONE_HANDED_MACE
            | cat::ONE_HANDED_SWORD
            | cat::CLAW
            | cat::DAGGER
            | cat::FOCUS
            | cat::SPEAR
            | cat::FLAIL
            | cat::WAND
            | cat::BUCKLER
            | cat::SCEPTRE
            | cat::TOWER_SHIELD
            | cat::TARGE
            | cat::CREST_SHIELD,
        ) => 1,
        _ => 0,
    })
}

/// `finalFilterTweaks(ctx)`.
pub fn final_filter_tweaks(ctx: &mut Ctx) -> R<()> {
    let item = ctx.item.clone();
    let category = item.get("category")?;
    let item_rarity = item.get("rarity")?;
    let ref_name = item.path(&["info", "refName"])?;

    if category.is(cat::CLUSTER_JEWEL) && !item_rarity.is(rarity::UNIQUE) {
        apply_cluster_jewel_rules(&ctx.filters)?;
    } else if category.is(cat::FLASK) {
        apply_flask_rules(&ctx.filters);
    }

    if item_rarity.is(rarity::UNIQUE)
        && !ref_name.is("Morior Invictus")
        && !ref_name.is("Darkness Enthroned")
    {
        hide_all_augments(&ctx.filters);
    }

    if let Some(empty) = show_has_empty_modifier(ctx)? {
        let roll = empty.counts[empty.empty];
        ctx.filters.push(new_filter(obj! {
            "tradeId" => vec![Js::from("item.has_empty_modifier")],
            "text" => "# Empty Modifier",
            "statRef" => "# Empty Modifier",
            "disabled" => true,
            "hidden" => "filters.hide_empty_mod",
            "tag" => ty::PSEUDO,
            "sources" => Vec::new(),
            "option" => jsobj! { "value" => empty.empty as f64 },
            "additionalInfo" => jsobj! { "emptyModifierInfo" => empty.counts_js() },
            "roll" => empty_modifier_roll(roll),
        }));
    }

    if category.is(cat::AMULET) || category.is(cat::RING) {
        apply_anointment_rules(&ctx.filters, &item)?;
    }

    let quality_type = item.get("qualityType")?;
    let mut possible_catalyst = Js::Undef;
    if quality_type.truthy() {
        let catalysts = if category.is(cat::JEWEL) {
            ctx.data.catalysts_refined.clone()
        } else if category.is(cat::RING) || category.is(cat::AMULET) {
            ctx.data.catalysts_normal.clone()
        } else {
            Js::Undef
        };
        if !catalysts.is_nullish() {
            for c in catalysts.list("CATALYST_TYPES", "find")? {
                if c.get("tags")?.get("1")?.seq(&quality_type) {
                    possible_catalyst = c.clone();
                    break;
                }
            }
        }
    }

    for filter in &ctx.filters {
        let tag = fget(filter, "tag");
        if tag.is(ty::FRACTURED) || tag.is(ty::DESECRATED) || tag.is(ty::CRAFTED) {
            let stat_ref = fget(filter, "statRef");
            let mut found = Js::Undef;
            for m in item
                .get("statsByType")?
                .list("ctx.item.statsByType", "find")?
            {
                if m.path(&["stat", "ref"])?.seq(&stat_ref) {
                    found = m.clone();
                    break;
                }
            }
            if found
                .path(&["stat", "trade", "ids"])?
                .get(ty::EXPLICIT)?
                .truthy()
            {
                // hide only if fractured or desecrated mod has corresponding explicit variant
                fset(filter, "hidden", "filters.hide_for_crafting");
            }
        } else if tag.is(ty::SKILL) && fget(filter, "roll").truthy() {
            // TODO: enable ilvl for these guys if over 80 i think
            let disabled = froll(filter, "value")?.num() < 19.0;
            fset(filter, "disabled", disabled);
            if disabled {
                fset(filter, "hidden", "filters.hide_not_max_level");
            }
        }
        if category.is(cat::MAP) && !tag.is(ty::PROPERTY) && !tag.is(ty::DESECRATED) {
            fset(filter, "disabled", true);
            fset(filter, "hidden", "filters.hide_for_map");
        }
        if category.is(cat::TABLET) {
            // never hide uses remaining on tablets, even unique ones
            if fget(filter, "statRef").is("# uses remaining") {
                fset(filter, "hidden", Js::Undef);
            }
        }
        let sources = fget(filter, "sources");
        let mut from_added = Js::Undef;
        for s in sources.list("filter.sources", "some")? {
            let value = s.path(&["stat", "fromAddedAugment"])?;
            if value.truthy() {
                from_added = value;
                break;
            }
        }
        if from_added.truthy() {
            fset(filter, "editorAdded", from_added);
        }
        if some(&sources, "filter.sources", |s| {
            Ok(s.path(&["modifier", "info", "addedIncr"])?.truthy())
        })? && possible_catalyst.truthy()
        {
            fset(filter, "editorAdded", possible_catalyst.clone());
        }
    }

    let item_level = item.get("itemLevel")?;
    if item_rarity.is(rarity::MAGIC)
        && item_is_modifiable(&item)?.truthy()
        && item_level.truthy()
        && max_useful_item_level(&category) - 3.0 > item_level.num()
    {
        ctx.filters.push(new_filter(obj! {
            "tradeId" => vec![Js::from("item.rarity_magic")],
            "text" => "Rarity: Magic",
            "statRef" => "Rarity: Magic",
            "disabled" => true,
            "hidden" => "filters.hide_low_ilvl",
            "tag" => ty::PSEUDO,
            "sources" => Vec::new(),
        }));
    }

    if item_rarity.is(rarity::UNIQUE) || category.is(cat::RELIC) {
        let count_visible = ctx
            .filters
            .iter()
            .filter(|f| !fget(f, "hidden").truthy())
            .count();
        if count_visible <= 3 {
            enable_all_filters(&ctx.filters);
        }
    }
    Ok(())
}

fn apply_cluster_jewel_rules(filters: &[F]) -> R<()> {
    for filter in filters {
        let stat_ref = fget(filter, "statRef");
        if stat_ref.is("# Added Passive Skills are Jewel Sockets") {
            fset(filter, "hidden", "filters.hide_const_roll");
            fset(filter, "disabled", true);
        }

        // https://www.poewiki.net/wiki/Cluster_Jewel#Optimal_passive_skill_amounts
        if stat_ref.is("Adds # Passive Skills") {
            fset(filter, "disabled", false);

            let value = froll(filter, "value")?;
            // 4 is [_, 5]
            if value.is_num(4.0) {
                fset_in(filter, &["roll"], "max", 5.0)?;
                // 5 is [5, 5]
            } else if value.is_num(5.0) {
                let min = fget(filter, "roll").path(&["default", "min"])?;
                fset_in(filter, &["roll"], "min", min)?;
                // 3, 6, 10, 11, 12 are [n, _]
            } else if [3.0, 6.0, 10.0, 11.0, 12.0]
                .iter()
                .any(|n| value.is_num(*n))
            {
                let min = fget(filter, "roll").path(&["default", "min"])?;
                fset_in(filter, &["roll"], "min", min)?;
                fset_in(filter, &["roll"], "max", Js::Undef)?;
            }
            // else 2, 8, 9 are [_ , n]
        }
    }
    Ok(())
}

fn apply_flask_rules(filters: &[F]) {
    let used_enkindling = filters
        .iter()
        .any(|f| fget(f, "statRef").is("Gains no Charges during Flask Effect"));
    for filter in filters {
        if fget(filter, "tag").is(ty::ENCHANT) && !used_enkindling {
            fset(filter, "hidden", "hide_harvest_and_instilling");
            fset(filter, "disabled", true);
        }
    }
}

fn hide_all_augments(filters: &[F]) {
    for filter in filters {
        let tag = fget(filter, "tag");
        if tag.is(ty::AUGMENT) || tag.is(ty::ADDED_AUGMENT) {
            // disable all
            fset(filter, "disabled", true);

            // don't hide some specific ones
            if fget(filter, "statRef")
                .is("Destroys all Augment Sockets on the item to create a Jewel Socket")
            {
                continue;
            }

            // hide rest
            fset(filter, "hidden", "filters.hide_const_roll");
        }
    }
}

/// `applyAnointmentRules(filters, item)`.
fn apply_anointment_rules(filters: &[F], item: &Js) -> R<()> {
    let Some(anointment) = filters.iter().find(|f| fget(f, "oils").truthy()) else {
        return Ok(());
    };

    if item.get("talismanTier")?.truthy() {
        fset(anointment, "disabled", false);
    } else if item_is_modifiable(item)?.truthy() {
        let oils = fget(anointment, "oils");
        let high_value = oils
            .list("oils", "some")?
            .iter()
            .any(|oil| one_of(oil, HARDCODED_HIGH_VALUE_OILS));
        if !high_value {
            fset(anointment, "hidden", "filters.hide_anointment");
            fset(anointment, "disabled", true);
        }
    }
    Ok(())
}

/// `applyRules` of `atzoatl-rules.ts`, whose list of rules is empty.
fn apply_atzoatl_rules(filters: &[F]) {
    for filter in filters {
        fset(filter, "disabled", true);
    }
}

/// `applyRules` of `reflection-rules.ts`, whose list of rules is empty.
fn apply_mirrored_tablet_rules(filters: &mut Vec<F>) -> R<()> {
    let mut i = 0;
    while i < filters.len() {
        let difficulty = froll(&filters[i], "value")?;
        if difficulty.num() < 8.0 {
            filters.remove(i);
            continue;
        }
        fset(&filters[i], "hidden", "low_tier_reflection");
        i += 1;
    }
    Ok(())
}

/// `ItemHasEmptyModifier`: Any = 0, Prefix = 1, Suffix = 2.
struct EmptyModifier {
    empty: usize,
    counts: [f64; 3],
}

impl EmptyModifier {
    fn counts_js(&self) -> Js {
        jsobj! { "0" => self.counts[0], "1" => self.counts[1], "2" => self.counts[2] }
    }
}

fn show_has_empty_modifier(ctx: &Ctx) -> R<Option<EmptyModifier>> {
    let item = &ctx.item;
    let category = item.get("category")?;

    if !item_is_modifiable(item)?.truthy() || category.is(cat::MAP) {
        return Ok(None);
    }

    let item_rarity = item.get("rarity")?;
    if !item_rarity.is(rarity::RARE) && !item_rarity.is(rarity::MAGIC) {
        return Ok(None);
    }

    let count = explicit_modifier_count(item)?;
    let max_amount = item_max_modifiers_by_slot(&category, &item_rarity, &ctx.filters);

    if count.total != max_amount[0] && count.total != 0.0 {
        let empty = if count.suffixes == max_amount[2] {
            1
        } else if count.prefixes == max_amount[1] {
            2
        } else {
            0
        };

        return Ok(Some(EmptyModifier {
            empty,
            counts: [
                max_amount[0] - count.total,
                max_amount[1] - count.prefixes,
                max_amount[2] - count.suffixes,
            ],
        }));
    }

    Ok(None)
}

fn enable_all_filters(filters: &[F]) {
    for filter in filters {
        if !fget(filter, "hidden").truthy() {
            fset(filter, "disabled", false);
        }
    }
}

fn item_base_max_modifiers_of_type(category: &Js, item_rarity: &Js) -> f64 {
    if item_rarity.is(rarity::NORMAL) {
        0.0
    } else if item_rarity.is(rarity::MAGIC) {
        1.0
    } else if one_of(
        category,
        &[cat::JEWEL, cat::TABLET, cat::RELIC, cat::SANCTUM_RELIC],
    ) {
        2.0
    } else {
        3.0
    }
}

fn item_max_modifiers_by_slot(category: &Js, item_rarity: &Js, filters: &[F]) -> [f64; 3] {
    let base = item_base_max_modifiers_of_type(category, item_rarity);

    let mut max_amount = [2.0 * base, base, base];
    for filter in filters {
        let stat_ref = fget(filter, "statRef");
        let slot = if stat_ref.is("# Prefix Modifier allowed") {
            1
        } else if stat_ref.is("# Suffix Modifier allowed") {
            2
        } else {
            continue;
        };
        max_amount[slot] += fget(filter, "roll")
            .opt("value")
            .or_nullish(Js::Num(0.0))
            .num();
    }

    if max_amount[1] < 0.0 {
        max_amount[1] = 0.0;
    }
    if max_amount[2] < 0.0 {
        max_amount[2] = 0.0;
    }

    max_amount[0] = max_amount[1] + max_amount[2];

    max_amount
}
