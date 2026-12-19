//! `createTradeRequest` of `pathofexile-trade.ts` and of `pathofexile-bulk.ts`.
use crate::Data;
use crate::js::{
    Js, V, as_num, at, get, if_number, is_bool, is_num, is_str, js, nullish, number, opt, prop_set,
    string_to_number, to_number, to_string, truthy,
};
use serde_json::Value;

/// `ItemCategory` value to the trade site's category id.
const CATEGORY_TO_TRADE_ID: &[(&str, &str)] = &[
    ("Map", "map"),
    ("Abyss Jewel", "jewel.abyss"),
    ("Amulet", "accessory.amulet"),
    ("Belt", "accessory.belt"),
    ("Body Armour", "armour.chest"),
    ("Boots", "armour.boots"),
    ("Bow", "weapon.bow"),
    ("Claw", "weapon.claw"),
    ("Dagger", "weapon.dagger"),
    ("Fishing Rod", "weapon.rod"),
    ("Flask", "flask"),
    ("Gloves", "armour.gloves"),
    ("Helmet", "armour.helmet"),
    ("Jewel", "jewel"),
    ("One Hand Axe", "weapon.oneaxe"),
    ("One Hand Mace", "weapon.onemace"),
    ("One Hand Sword", "weapon.onesword"),
    ("Quiver", "armour.quiver"),
    ("Ring", "accessory.ring"),
    ("Rune Dagger", "weapon.runedagger"),
    ("Sceptre", "weapon.sceptre"),
    ("Shield", "armour.towershield"),
    ("Targe", "armour.targe"),
    ("CrestShield", "armour.crestshield"),
    ("Staff", "weapon.staff"),
    ("TrapTool", "weapon.trap"),
    ("Two Hand Axe", "weapon.twoaxe"),
    ("Two Hand Mace", "weapon.twomace"),
    ("Two Hand Sword", "weapon.twosword"),
    ("Wand", "weapon.wand"),
    ("Warstaff", "weapon.warstaff"),
    ("Cluster Jewel", "jewel.cluster"),
    ("Heist Blueprint", "heistmission.blueprint"),
    ("Heist Contract", "heistmission.contract"),
    ("Heist Tool", "heistequipment.heisttool"),
    ("Heist Brooch", "heistequipment.heistreward"),
    ("Heist Gear", "heistequipment.heistweapon"),
    ("Heist Cloak", "heistequipment.heistutility"),
    ("Trinket", "accessory.trinket"),
    ("Sanctum Relic", "sanctum.relic"),
    ("Tincture", "tincture"),
    ("Charm", "flask.charm"),
    ("Crossbow", "weapon.crossbow"),
    ("Skill Gem", "gem.activegem"),
    ("Support Gem", "gem.supportgem"),
    ("Meta Gem", "gem.metagem"),
    ("Focus", "armour.focus"),
    ("Spear", "weapon.spear"),
    ("Flail", "weapon.flail"),
    ("Buckler", "armour.buckler"),
    ("TowerAugment", "map.tablet"),
    ("MapFragment", "map.fragment"),
    ("Talisman", "weapon.talisman"),
    ("Waystone", "map.waystone"),
];

const EMPTY_MODIFIERS: [&str; 3] = [
    "# Empty Modifiers",
    "# Empty Prefix Modifiers",
    "# Empty Suffix Modifiers",
];

const INTERNAL_TRADE_IDS: &[&str] = &[
    "item.base_percentile",
    "item.armour",
    "item.evasion_rating",
    "item.energy_shield",
    "item.block",
    "item.total_dps",
    "item.physical_dps",
    "item.elemental_dps",
    "item.crit",
    "item.aps",
    "item.has_empty_modifier",
    "item.spirit",
    "item.has_elemental_affix",
    "item.has_elemental_fire_affix",
    "item.has_elemental_cold_affix",
    "item.has_elemental_lightning_affix",
    "item.reload_time",
    "item.rarity_magic",
    "item.map_revives",
    "item.map_pack_size",
    "item.map_drop_chance",
    "item.map_item_rarity",
    "item.map_magic_monsters",
    "item.map_rare_monsters",
    "item.map_gold",
    "item.runic_ward",
    "item.duplicates",
];

/// Internal ids that set both bounds of one trade-site range filter.
const RANGE_FILTERS: &[(&str, &str)] = &[
    ("item.armour", "equipment_filters.filters.ar"),
    ("item.evasion_rating", "equipment_filters.filters.ev"),
    ("item.energy_shield", "equipment_filters.filters.es"),
    ("item.runic_ward", "equipment_filters.filters.ward"),
    ("item.block", "equipment_filters.filters.block"),
    ("item.total_dps", "equipment_filters.filters.dps"),
    ("item.physical_dps", "equipment_filters.filters.pdps"),
    ("item.elemental_dps", "equipment_filters.filters.edps"),
    ("item.crit", "equipment_filters.filters.crit"),
    ("item.aps", "equipment_filters.filters.aps"),
    ("item.spirit", "equipment_filters.filters.spirit"),
    ("item.reload_time", "equipment_filters.filters.reload_time"),
];

/// Internal ids that set only the lower bound.
const MIN_FILTERS: &[(&str, &str)] = &[
    ("item.map_revives", "map_filters.filters.map_revives"),
    ("item.map_pack_size", "map_filters.filters.map_packsize"),
    (
        "item.map_magic_monsters",
        "map_filters.filters.map_magic_monsters",
    ),
    (
        "item.map_rare_monsters",
        "map_filters.filters.map_rare_monsters",
    ),
    ("item.map_drop_chance", "map_filters.filters.map_bonus"),
    ("item.map_item_rarity", "map_filters.filters.map_iir"),
    ("item.map_gold", "map_filters.filters.map_gold"),
];

/// Property names every JS object answers `in` for, besides its own.
const OBJECT_PROTOTYPE_KEYS: &[&str] = &[
    "constructor",
    "toString",
    "toLocaleString",
    "valueOf",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
];

/// `EASY_LEGACY_DUPLICATE_TO_FILTER`: for 2 and for 1 duplicated legacies, how many of the
/// bounds below have to match.
const TWO_DUPLICATES: (f64, &[(&str, f64)]) = (4.0, &[("min", 1.0), ("min", 2.0), ("min", 3.0)]);
const ONE_DUPLICATE: (f64, &[(&str, f64)]) = (7.0, &[("min", 1.0), ("min", 2.0), ("max", 2.0)]);

fn find<'t>(table: &'t [(&str, &str)], key: &str) -> Option<&'t str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// `areaLevelByAscendancyPoints` of `create-item-filters.ts`.
fn area_level_by_ascendancy_points(ref_name: V, points: V) -> Js {
    let ref_name = to_string(ref_name);
    let levels: Option<&[(&str, f64)]> = match ref_name.as_str() {
        "Inscribed Ultimatum" => Some(&[("1", 1.0), ("2", 60.0), ("3", 75.0)]),
        "Djinn Barya" => Some(&[("1", 1.0), ("2", 45.0), ("3", 60.0), ("4", 75.0)]),
        _ => None,
    };
    if levels.is_none() && !OBJECT_PROTOTYPE_KEYS.contains(&ref_name.as_str()) {
        return Js::num(0.0);
    }
    let max_possible = if ref_name == "Inscribed Ultimatum" {
        3.0
    } else {
        4.0
    };
    let n = to_number(points);
    if n < 1.0 {
        return Js::num(1.0);
    } else if n > max_possible {
        return Js::num(75.0);
    }
    let key = to_string(points);
    levels
        .and_then(|levels| levels.iter().find(|(k, _)| *k == key))
        .map_or(Js::Undef, |(_, level)| Js::num(*level))
}

/// The stat (or group of stats) `STAT_BY_REF_V2` finds.
fn stat_by_ref<'a>(data: &'a Data, reference: Option<&str>) -> Result<V<'a>, String> {
    match reference {
        // the hash function reads the length of its argument first
        None => get(None, "length"),
        Some(reference) => Ok(data.stat_by_ref(reference)),
    }
}

fn in_operator_error(key: &str, v: V) -> String {
    format!(
        "TypeError: Cannot use 'in' operator to search for '{key}' in {}",
        to_string(v)
    )
}

/// `"key" in value` for a value that came from JSON.
fn has_key(v: V, key: &str) -> Result<bool, String> {
    match v {
        Some(Value::Object(map)) => Ok(map.contains_key(key)),
        Some(Value::Array(items)) => Ok(key.parse::<usize>().is_ok_and(|i| i < items.len())),
        _ => Err(in_operator_error(key, v)),
    }
}

fn group_stats<'a>(group: V<'a>) -> Result<&'a [Value], String> {
    match get(group, "stats")? {
        Some(Value::Array(stats)) => Ok(stats),
        _ => Err("TypeError: statOrGroup.stats is not iterable".to_owned()),
    }
}

/// `pseudoStatByRef` of the data layer.
fn pseudo_stat_by_ref<'a>(data: &'a Data, reference: Option<&str>) -> Result<V<'a>, String> {
    let stat_or_group = stat_by_ref(data, reference)?;
    if !nullish(stat_or_group) && has_key(stat_or_group, "stats")? {
        for stat in group_stats(stat_or_group)? {
            let stat = Some(stat);
            if get(stat, "ref")?.and_then(Value::as_str) == reference
                && has_key(get(get(stat, "trade")?, "ids")?, "pseudo")?
            {
                return Ok(stat);
            }
        }
        return Ok(None);
    }
    Ok(stat_or_group)
}

/// `resolveFirstStatRef` of the data layer.
fn resolve_first_stat_ref<'a>(data: &'a Data, reference: &str) -> Result<V<'a>, String> {
    let stat_or_group = stat_by_ref(data, Some(reference))?;
    if nullish(stat_or_group) {
        return Err(in_operator_error("stats", stat_or_group));
    }
    if has_key(stat_or_group, "stats")? {
        for stat in group_stats(stat_or_group)? {
            if is_str(get(Some(stat), "ref")?, reference) {
                return Ok(Some(stat));
            }
        }
        return Ok(None);
    }
    Ok(if is_str(get(stat_or_group, "ref")?, reference) {
        stat_or_group
    } else {
        None
    })
}

/// `getMinMax`: the bounds of a roll as the trade site wants them.
fn min_max(roll: V) -> Result<Js, String> {
    if !truthy(roll) {
        return Ok(Js::obj([("min", Js::Undef), ("max", Js::Undef)]));
    }
    let invert = truthy(get(roll, "tradeInvert")?);
    let sign = if invert { -1.0 } else { 1.0 };
    let bound = |v: V| match v.and_then(as_num) {
        Some(n) => Js::Val(number(n * sign)),
        None => Js::Undef,
    };
    let a = bound(get(roll, "min")?);
    let b = bound(get(roll, "max")?);
    Ok(if invert {
        Js::obj([("min", b), ("max", a)])
    } else {
        Js::obj([("min", a), ("max", b)])
    })
}

/// `tradeIdToQuery`, with the bounds given apart from the stat.
fn trade_id_to_query(id: V, stat: V, bounds: Js) -> Result<Js, String> {
    let option = get(stat, "option")?;
    // without an option the id goes out as it came in, whatever it is
    let trade_id = if nullish(option) {
        js(id)
    } else {
        Js::str(format!(
            "{}|{}",
            to_string(id),
            to_string(get(option, "value")?)
        ))
    };
    Ok(Js::obj([
        ("id", trade_id),
        ("value", bounds),
        ("disabled", js(get(stat, "disabled")?)),
    ]))
}

fn stat_to_query(id: V, stat: V) -> Result<Js, String> {
    let bounds = min_max(get(stat, "roll")?)?;
    trade_id_to_query(id, stat, bounds)
}

fn first_trade_id(stat: V<'_>) -> Result<V<'_>, String> {
    at(get(stat, "tradeId")?, 0)
}

/// `buildFilterWithValue(stat, undefined)`.
fn legacy_filter(stat: V) -> Result<Js, String> {
    stat_to_query(first_trade_id(stat)?, stat)
}

fn name_to_query(name: V, filters: V) -> Result<Js, String> {
    let discriminator = get(filters, "discriminator")?;
    if !truthy(discriminator) {
        return Ok(js(name));
    }
    Ok(Js::obj([
        ("discriminator", js(get(discriminator, "trade")?)),
        ("option", js(name)),
    ]))
}

/// Whether the item's rarity is Normal, Magic or Rare.
fn is_craftable_rarity(item: V) -> Result<bool, String> {
    let rarity = get(item, "rarity")?;
    Ok(["Normal", "Magic", "Rare"]
        .iter()
        .any(|expected| is_str(rarity, expected)))
}

/// `Object.values(ids).flat().map((id) => ({ id }))`.
fn map_ids(ids: V) -> Result<Vec<Js>, String> {
    let values: Vec<&Value> = match ids {
        None | Some(Value::Null) => {
            return Err("TypeError: Cannot convert undefined or null to object".to_owned());
        }
        Some(Value::Object(map)) => map.values().collect(),
        Some(Value::Array(items)) => items.iter().collect(),
        Some(_) => Vec::new(),
    };
    let mut flat = Vec::new();
    for value in values {
        match value {
            Value::Array(inner) => flat.extend(inner.iter()),
            other => flat.push(other),
        }
    }
    Ok(flat
        .into_iter()
        .map(|id| Js::obj([("id", Js::Val(id.clone()))]))
        .collect())
}

fn elemental_ids(data: &Data, reference: &str) -> Result<Vec<Js>, String> {
    let stat = resolve_first_stat_ref(data, reference)?;
    map_ids(get(get(stat, "trade")?, "ids")?)
}

/// The "not" group that leaves only the chosen element of an elemental dps filter.
fn elemental_not_group(data: &Data, stat: V) -> Result<Option<Js>, String> {
    let fire = elemental_ids(data, "Adds # to # Fire Damage")?;
    let cold = elemental_ids(data, "Adds # to # Cold Damage")?;
    let lightning = elemental_ids(data, "Adds # to # Lightning Damage")?;

    let selected = get(get(stat, "option")?, "value")?;
    let not_group: Vec<Js> = if is_num(selected, 1.0) {
        cold.into_iter().chain(lightning).collect()
    } else if is_num(selected, 2.0) {
        fire.into_iter().chain(lightning).collect()
    } else if is_num(selected, 3.0) {
        fire.into_iter().chain(cold).collect()
    } else {
        Vec::new()
    };
    if not_group.is_empty() {
        return Ok(None);
    }
    Ok(Some(Js::obj([
        ("type", Js::str("not")),
        ("filters", Js::Arr(not_group)),
    ])))
}

/// `buildMageBloodNotFilter`: adds the item's own legacies to the "and" group and returns
/// the count group that stands for the duplicated ones.
fn mageblood_filter(
    duplicate_stat: V,
    legacy_stats: &[&Value],
    q_and: &mut Vec<Js>,
) -> Result<Option<Js>, String> {
    let mut known = 0.0;
    for stat in legacy_stats {
        if !truthy(get(Some(*stat), "disabled")?) {
            known += 1.0;
        }
    }
    let roll = get(duplicate_stat, "roll")?;
    let roll_min = get(roll, "min")?;
    let dup = if nullish(roll_min) {
        get(roll, "value")?
    } else {
        roll_min
    };
    // `dup + known`: a sum, unless `dup` is one of the things `+` concatenates
    let sum = match dup {
        Some(Value::String(_) | Value::Array(_) | Value::Object(_)) => {
            string_to_number(&format!("{}{}", to_string(dup), known))
        }
        _ => to_number(dup) + known,
    };
    if sum > 4.0 {
        return Err(
            "Error: not valid Mageblood, reduce duplicates or unselect a Legacy".to_owned(),
        );
    }
    // what `dupCount === n` can be true for
    let dup_count = dup.and_then(as_num);

    let push_plain = |q_and: &mut Vec<Js>| -> Result<(), String> {
        for stat in legacy_stats {
            q_and.push(legacy_filter(Some(*stat))?);
        }
        Ok(())
    };

    if truthy(get(duplicate_stat, "disabled")?) || dup_count == Some(0.0) {
        push_plain(q_and)?;
        return Ok(None);
    }

    let mut count_filters: Vec<Js> = Vec::new();
    if dup_count.is_some() && sum == 4.0 {
        if dup_count == Some(3.0) {
            for stat in legacy_stats {
                let stat = Some(*stat);
                // `buildFilterWithValue` with a roll of its own: `{ value: 4, min: 4 }`
                let bounds = Js::obj([("min", Js::num(4.0)), ("max", Js::Undef)]);
                q_and.push(trade_id_to_query(first_trade_id(stat)?, stat, bounds)?);
            }
            return Ok(None);
        }
        let easy = if dup_count == Some(2.0) {
            Some(TWO_DUPLICATES)
        } else if dup_count == Some(1.0) {
            Some(ONE_DUPLICATE)
        } else {
            None
        };
        if let Some((count, values)) = easy {
            push_plain(q_and)?;
            for stat in legacy_stats {
                let plain = legacy_filter(Some(*stat))?;
                for (bound, n) in values {
                    let mut filter = plain.clone();
                    filter.set("value", Js::obj([(*bound, Js::num(*n))]));
                    count_filters.push(filter);
                }
            }
            return Ok(Some(Js::obj([
                ("type", Js::str("count")),
                ("filters", Js::Arr(count_filters)),
                ("value", Js::obj([("min", Js::num(count))])),
            ])));
        }
    }

    // the "hard cases": one or two duplicates of legacies that are not all known
    push_plain(q_and)?;

    let some_legacy = legacy_stats.first().copied();
    let first_id = first_trade_id(some_legacy)?;
    let trade_id = match first_id {
        Some(Value::String(id)) => id.split('|').next().unwrap_or_default().to_owned(),
        None | Some(Value::Null) => return Err(get(first_id, "split").unwrap_err()),
        Some(_) => {
            return Err("TypeError: someLegacy.tradeId[0].split is not a function".to_owned());
        }
    };
    let source = at(get(some_legacy, "sources")?, 0)?;
    let matchers = get(get(get(source, "stat")?, "stat")?, "matchers")?;
    let matchers = match matchers {
        Some(Value::Array(matchers)) => matchers,
        None | Some(Value::Null) => return Err(get(matchers, "map").unwrap_err()),
        Some(_) => {
            return Err(
                "TypeError: someLegacy.sources[0].stat.stat.matchers.map is not a function"
                    .to_owned(),
            );
        }
    };
    let mut legacy_trade_ids = Vec::with_capacity(matchers.len());
    for matcher in matchers {
        let value = get(Some(matcher), "value")?;
        legacy_trade_ids.push(format!("{trade_id}|{}", to_string(value)));
    }

    let each_min = if dup_count == Some(1.0) {
        Some(2.0)
    } else if dup_count == Some(2.0) {
        Some(1.0)
    } else {
        None
    };
    if let Some(min) = each_min {
        for id in legacy_trade_ids {
            count_filters.push(Js::obj([
                ("id", Js::str(id)),
                ("value", Js::obj([("min", Js::num(min))])),
            ]));
        }
    }
    Ok(Some(Js::obj([
        ("type", Js::str("count")),
        ("filters", Js::Arr(count_filters)),
        ("value", Js::obj([("min", Js::num(1.0))])),
    ])))
}

fn stat_ref_starts_with(stat: V, prefix: &str) -> Result<bool, String> {
    match get(stat, "statRef")? {
        Some(Value::String(s)) => Ok(s.starts_with(prefix)),
        other @ (None | Some(Value::Null)) => Err(get(other, "startsWith").unwrap_err()),
        Some(_) => Err("TypeError: s.statRef.startsWith is not a function".to_owned()),
    }
}

/// Whether a filter of the form `{ disabled, .. }` is there and switched on.
fn enabled(filter: V) -> Result<bool, String> {
    Ok(truthy(filter) && !truthy(get(filter, "disabled")?))
}

pub fn create_trade_request(
    data: &Data,
    filters: &Value,
    stats: &Value,
    item: &Value,
) -> Result<Value, String> {
    let filters = Some(filters);
    let item = Some(item);

    let trade = get(filters, "trade")?;
    let listing_type = get(trade, "listingType")?;
    // "onlineleague" is not supported for trade: the original rewrites the filter
    let status = if is_str(listing_type, "onlineleague") {
        Js::str("securable")
    } else {
        js(listing_type)
    };

    let mut qf = Js::Obj(Vec::new());

    let currency = get(trade, "currency")?;
    if truthy(currency) {
        prop_set(&mut qf, "trade_filters.filters.price.option", js(currency));
    }
    if is_str(get(trade, "collapseListings")?, "api") {
        let on = Js::str("true");
        prop_set(&mut qf, "trade_filters.filters.collapse.option", on);
    }
    let listed = get(trade, "listed")?;
    if truthy(listed) {
        prop_set(&mut qf, "trade_filters.filters.indexed.option", js(listed));
    }

    let relaxed = get(filters, "searchRelaxed")?;
    let active = if enabled(relaxed)? {
        relaxed
    } else {
        get(filters, "searchExact")?
    };

    let mut query_name = Js::Undef;
    let name_trade = get(active, "nameTrade")?;
    if truthy(name_trade) {
        query_name = name_to_query(name_trade, filters)?;
    } else {
        let name = get(active, "name")?;
        if truthy(name) {
            query_name = name_to_query(name, filters)?;
        }
    }
    let mut query_type = Js::Undef;
    let base_type_trade = get(active, "baseTypeTrade")?;
    if truthy(base_type_trade) {
        query_type = name_to_query(base_type_trade, filters)?;
    } else {
        let base_type = get(active, "baseType")?;
        if truthy(base_type) {
            query_type = name_to_query(base_type, filters)?;
        }
    }

    // TYPE FILTERS
    let category = get(active, "category")?;
    if truthy(category) {
        let id = category
            .and_then(Value::as_str)
            .and_then(|category| find(CATEGORY_TO_TRADE_ID, category));
        match id {
            Some(id) => prop_set(&mut qf, "type_filters.filters.category.option", Js::str(id)),
            None => return Err(format!("Error: Invalid category: {}", to_string(category))),
        }
    }

    let rarity = get(filters, "rarity")?;
    if enabled(get(filters, "foil")?)? {
        let foil = Js::str("uniquefoil");
        prop_set(&mut qf, "type_filters.filters.rarity.option", foil);
    } else if truthy(rarity) {
        let value = if truthy(get(rarity, "disabled")?) {
            Js::str("nonunique")
        } else {
            js(get(rarity, "value")?)
        };
        prop_set(&mut qf, "type_filters.filters.rarity.option", value);
    }

    let item_level = get(filters, "itemLevel")?;
    if enabled(item_level)? {
        let value = js(get(item_level, "value")?);
        prop_set(&mut qf, "type_filters.filters.ilvl.min", value);
        let max = get(item_level, "max")?;
        if truthy(max) {
            prop_set(&mut qf, "type_filters.filters.ilvl.max", js(max));
        }
    }

    let requires = get(filters, "requires")?;
    if truthy(requires) {
        let level = get(requires, "level")?;
        if enabled(level)? {
            let value = js(get(level, "value")?);
            prop_set(&mut qf, "req_filters.filters.lvl.max", value);
        }
    }

    let quality = get(filters, "quality")?;
    if enabled(quality)? {
        let value = js(get(quality, "value")?);
        prop_set(&mut qf, "type_filters.filters.quality.min", value);
    }

    // EQUIPMENT FILTERS
    let augment_sockets = get(filters, "augmentSockets")?;
    if enabled(augment_sockets)? {
        let value = js(get(augment_sockets, "value")?);
        prop_set(&mut qf, "equipment_filters.filters.rune_sockets.min", value);
    }

    // MAP (WAYSTONE) FILTERS
    let map_tier = get(filters, "mapTier")?;
    if enabled(map_tier)? {
        let value = get(map_tier, "value")?;
        prop_set(&mut qf, "map_filters.filters.map_tier.min", js(value));
        prop_set(&mut qf, "map_filters.filters.map_tier.max", js(value));
    }

    let ultimatum_hint = get(filters, "ultimatumHint")?;
    if enabled(ultimatum_hint)? {
        let value = js(get(ultimatum_hint, "value")?);
        prop_set(&mut qf, "map_filters.filters.ultimatum_hint.option", value);
    }

    // MISC FILTERS
    let gem_level = get(filters, "gemLevel")?;
    if enabled(gem_level)? {
        let value = js(get(gem_level, "value")?);
        prop_set(&mut qf, "misc_filters.filters.gem_level.min", value);
        let max = get(gem_level, "max")?;
        if truthy(max) {
            prop_set(&mut qf, "misc_filters.filters.gem_level.max", js(max));
        }
    }

    let socket_number = get(filters, "socketNumber")?;
    if enabled(socket_number)? {
        let value = js(get(socket_number, "value")?);
        prop_set(&mut qf, "misc_filters.filters.gem_sockets.min", value);
    }

    let area_level = get(filters, "areaLevel")?;
    let ascendancy_points = get(filters, "awardedAscendancyPoints")?;
    if enabled(area_level)? {
        let value = js(get(area_level, "value")?);
        if truthy(ascendancy_points) {
            // lower is worth more here, so this excludes the worse (higher) area levels
            prop_set(&mut qf, "misc_filters.filters.area_level.max", value);
        } else {
            prop_set(&mut qf, "misc_filters.filters.area_level.min", value);
        }
    }
    if enabled(ascendancy_points)? {
        let ref_name = get(get(item, "info")?, "refName")?;
        let points = get(ascendancy_points, "value")?;
        let level = area_level_by_ascendancy_points(ref_name, points);
        prop_set(&mut qf, "misc_filters.filters.area_level.min", level);
    }

    if enabled(get(filters, "unidentified")?)? {
        let off = Js::str("false");
        prop_set(&mut qf, "misc_filters.filters.identified.option", off);
    }

    let unidentified_tier = get(filters, "unidentifiedTier")?;
    if enabled(unidentified_tier)? {
        let value = js(get(unidentified_tier, "value")?);
        prop_set(&mut qf, "misc_filters.filters.unidentified_tier.min", value);
    }

    let corrupted = get(filters, "corrupted")?;
    let corrupted_value = opt(corrupted, "value");
    let corrupted_exact = opt(corrupted, "exact");
    let sanctified = get(filters, "sanctified")?;
    if (is_bool(corrupted_value, false) || truthy(corrupted_exact))
        && truthy(corrupted)
        && (!truthy(sanctified) || truthy(get(sanctified, "disabled")?))
    {
        let value = Js::str(to_string(get(corrupted, "value")?));
        prop_set(&mut qf, "misc_filters.filters.corrupted.option", value);
    }
    if is_bool(corrupted_value, true)
        && is_bool(get(corrupted, "twice")?, false)
        && truthy(corrupted)
        && (!truthy(sanctified) || truthy(get(sanctified, "disabled")?))
    {
        let off = Js::str("false");
        prop_set(&mut qf, "misc_filters.filters.twice_corrupted.option", off);
    }

    if is_bool(opt(get(filters, "fractured")?, "value"), false) {
        let off = Js::str("false");
        prop_set(&mut qf, "misc_filters.filters.fractured_item.option", off);
    }

    let mirrored = get(filters, "mirrored")?;
    let not_mirrored = if truthy(mirrored) {
        truthy(get(mirrored, "disabled")?)
    } else {
        is_craftable_rarity(item)?
    };
    if not_mirrored {
        let off = Js::str("false");
        prop_set(&mut qf, "misc_filters.filters.mirrored.option", off);
    }

    let not_sanctified =
        if truthy(sanctified) || (is_bool(corrupted_value, true) && !truthy(corrupted_exact)) {
            truthy(opt(sanctified, "disabled"))
        } else {
            is_craftable_rarity(item)?
        };
    if not_sanctified {
        let off = Js::str("false");
        prop_set(&mut qf, "misc_filters.filters.sanctified.option", off);
    }

    // Internal stats: empty modifiers, weapon and armour properties, map properties
    let stats = match stats {
        Value::Array(stats) => stats,
        // a string is iterated by character, and a character has no trade id
        Value::String(text) if !text.is_empty() => return Err(get(None, "0").unwrap_err()),
        Value::String(_) => return Err("TypeError: stats.filter is not a function".to_owned()),
        _ => return Err("TypeError: stats is not iterable".to_owned()),
    };
    let mut q_and: Vec<Js> = Vec::new();
    let mut groups: Vec<Js> = Vec::new();

    for stat in stats {
        let stat = Some(stat);
        let trade_id = first_trade_id(stat)?;
        if is_str(trade_id, "item.has_empty_modifier") {
            let choice = to_string(get(get(stat, "option")?, "value")?);
            let reference = ["0", "1", "2"]
                .iter()
                .position(|index| *index == choice)
                .map(|index| EMPTY_MODIFIERS[index]);
            let target = pseudo_stat_by_ref(data, reference)?;
            let target_id = at(get(get(get(target, "trade")?, "ids")?, "pseudo")?, 0)?;
            let disabled = get(stat, "disabled")?;
            let filter = Js::obj([
                ("id", js(target_id)),
                ("value", min_max(get(stat, "roll")?)?),
                ("disabled", js(disabled)),
            ]);
            groups.push(Js::obj([
                ("type", Js::str("count")),
                (
                    "value",
                    Js::obj([("min", Js::num(1.0)), ("max", Js::num(1.0))]),
                ),
                ("disabled", js(disabled)),
                ("filters", Js::Arr(vec![filter])),
            ]));
        } else if is_str(get(item, "category")?, "Flask")
            && is_str(get(stat, "statRef")?, "#% increased Charge Recovery")
            && !has_stat_ref(stats, "#% increased effect")?
        {
            // a flask with reduced effect is a different item: leave those out
            let effect = resolve_first_stat_ref(data, "#% increased effect")?;
            let effect_id = at(get(get(get(effect, "trade")?, "ids")?, "explicit")?, 0)?;
            let disabled = get(stat, "disabled")?;
            let filter = Js::obj([("id", js(effect_id)), ("disabled", js(disabled))]);
            groups.push(Js::obj([
                ("type", Js::str("not")),
                ("disabled", js(disabled)),
                ("filters", Js::Arr(vec![filter])),
            ]));
        }

        if truthy(get(stat, "disabled")?) {
            continue;
        }

        let Some(id) = trade_id.and_then(Value::as_str) else {
            continue;
        };
        let input = get(stat, "roll")?;
        if let Some(path) = find(RANGE_FILTERS, id) {
            let min = if_number(get(input, "min")?);
            prop_set(&mut qf, &format!("{path}.min"), min);
            let max = if_number(get(input, "max")?);
            prop_set(&mut qf, &format!("{path}.max"), max);
            if id == "item.elemental_dps"
                && let Some(group) = elemental_not_group(data, stat)?
            {
                groups.push(group);
            }
        } else if let Some(path) = find(MIN_FILTERS, id) {
            let min = if_number(get(input, "min")?);
            prop_set(&mut qf, &format!("{path}.min"), min);
        } else if id == "item.rarity_magic" {
            let magic = Js::str("magic");
            prop_set(&mut qf, "type_filters.filters.rarity.option", magic);
        } else if id == "item.duplicates" {
            if !is_str(get(get(item, "info")?, "refName")?, "Mageblood") {
                return Err("Error: Duplicates filter applied to non-mageblood".to_owned());
            }
            let mut legacy_stats = Vec::new();
            for other in stats {
                if stat_ref_starts_with(Some(other), "Legacy of")? {
                    legacy_stats.push(other);
                }
            }
            if let Some(group) = mageblood_filter(stat, &legacy_stats, &mut q_and)? {
                groups.push(group);
            }
        }
    }

    // The "not" group: where it goes among the groups (it is made at its first stat) and
    // its filters.
    let mut not_group: Option<(usize, Vec<Js>)> = None;
    for stat in stats {
        let stat = Some(stat);
        let trade_ids = get(stat, "tradeId")?;
        let first_id = at(trade_ids, 0)?;
        if first_id
            .and_then(Value::as_str)
            .is_some_and(|id| INTERNAL_TRADE_IDS.contains(&id))
        {
            continue;
        }

        if truthy(get(stat, "not")?) {
            let (_, filters) = not_group.get_or_insert_with(|| (groups.len(), Vec::new()));
            filters.push(stat_to_query(first_id, stat)?);
            continue;
        }

        if is_str(get(stat, "statRef")?, "Only affects Passives in # Ring") {
            let meta_source = get(stat, "roll")?;
            let count = to_number(get(get(meta_source, "bounds")?, "max")?);
            let current = get(meta_source, "min")?;
            let count = if count.is_nan() || count < 1.0 {
                0
            } else {
                count.min(4_294_967_295.0) as u64
            };
            let prefix = to_string(first_id);
            let built = (1..=count)
                .map(|ring| {
                    Js::obj([
                        ("id", Js::str(format!("{prefix}|{ring}"))),
                        ("disabled", Js::bool(!is_num(current, ring as f64))),
                    ])
                })
                .collect();
            groups.push(Js::obj([
                ("type", Js::str("count")),
                ("value", Js::obj([("min", Js::num(1.0))])),
                ("disabled", js(get(stat, "disabled")?)),
                ("filters", Js::Arr(built)),
            ]));
            continue;
        }

        match trade_ids {
            Some(Value::Array(ids)) if ids.len() == 1 => {
                q_and.push(stat_to_query(first_id, stat)?);
            }
            // a string of length 1 passes for a list of one id
            Some(Value::String(id)) if id.encode_utf16().count() == 1 => {
                q_and.push(stat_to_query(first_id, stat)?);
            }
            Some(Value::Array(ids)) => {
                let mut group_filters = Vec::with_capacity(ids.len());
                for id in ids {
                    group_filters.push(stat_to_query(Some(id), stat)?);
                }
                groups.push(Js::obj([
                    ("type", Js::str("count")),
                    ("value", Js::obj([("min", Js::num(1.0))])),
                    ("disabled", js(get(stat, "disabled")?)),
                    ("filters", Js::Arr(group_filters)),
                ]));
            }
            _ => return Err("TypeError: stat2.tradeId.map is not a function".to_owned()),
        }
    }
    if let Some((at_index, filters)) = not_group {
        groups.insert(
            at_index,
            Js::obj([
                ("type", Js::str("not")),
                ("disabled", Js::bool(false)),
                ("filters", Js::Arr(filters)),
            ]),
        );
    }

    let veiled = get(filters, "veiled")?;
    if enabled(veiled)? {
        let on = Js::str("true");
        prop_set(&mut qf, "misc_filters.filters.veiled.option", on);
        // the number of veiled modifiers goes in as a pseudo stat, when there are any
        let veiled_count = get(veiled, "value")?;
        if to_number(veiled_count) > 0.0 {
            q_and.push(Js::obj([
                ("id", Js::str("pseudo.pseudo_number_of_unrevealed_mods")),
                (
                    "value",
                    Js::obj([("min", if_number(veiled_count)), ("max", Js::Undef)]),
                ),
                ("disabled", Js::bool(false)),
            ]));
        }
    }

    let mut query_stats = vec![Js::obj([
        ("type", Js::str("and")),
        ("filters", Js::Arr(q_and)),
    ])];
    query_stats.extend(groups);

    let body = Js::obj([
        (
            "query",
            Js::obj([
                ("status", Js::obj([("option", status)])),
                ("stats", Js::Arr(query_stats)),
                ("filters", qf),
                ("name", query_name),
                ("type", query_type),
            ]),
        ),
        ("sort", Js::obj([("price", Js::str("asc"))])),
    ]);
    Ok(body.into_json().unwrap_or(Value::Null))
}

/// `stats.some((s) => s.statRef === reference)`.
fn has_stat_ref(stats: &[Value], reference: &str) -> Result<bool, String> {
    for stat in stats {
        if is_str(get(Some(stat), "statRef")?, reference) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn create_bulk_request(
    filters: &Value,
    item: &Value,
    have: &[String],
) -> Result<Value, String> {
    let filters = Some(filters);
    let trade = get(filters, "trade")?;
    let listing_type = get(trade, "listingType")?;
    // "securable" and "available" are not supported for bulk: the original rewrites the filter
    let status = if is_str(listing_type, "securable") || is_str(listing_type, "available") {
        Js::str("online")
    } else {
        js(listing_type)
    };
    let trade_tag = get(get(Some(item), "info")?, "tradeTag")?;
    let stack_size = get(filters, "stackSize")?;
    let minimum = if enabled(stack_size)? {
        js(get(stack_size, "value")?)
    } else {
        Js::Undef
    };
    let have = have.iter().map(|tag| Js::str(tag.as_str())).collect();
    let body = Js::obj([
        ("engine", Js::str("new")),
        (
            "query",
            Js::obj([
                ("have", Js::Arr(have)),
                ("want", Js::Arr(vec![js(trade_tag)])),
                ("status", Js::obj([("option", status)])),
                ("minimum", minimum),
            ]),
        ),
        ("sort", Js::obj([("have", Js::str("asc"))])),
    ]);
    Ok(body.into_json().unwrap_or(Value::Null))
}
