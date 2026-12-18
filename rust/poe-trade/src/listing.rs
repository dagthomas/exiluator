//! `parseFetchResult` of `pathofexile-trade.ts`: one listing of the trade site's fetch API
//! as the item the UI shows.
use crate::Data;
use crate::js::{
    Js, V, as_num, at, at_key, get, has_length, is_bool, js, length, nullish, opt, to_string,
    truthy,
};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// `TradeNumberColors`.
mod color {
    pub const WHITE: f64 = 0.0;
    pub const AUGMENTED: f64 = 1.0;
    pub const UNMET: f64 = 2.0;
    pub const ENCHANT: f64 = 8729.0;
    pub const FRACTURED: f64 = 8730.0;
    pub const DESECRATED: f64 = 8731.0;
    pub const SANCTIFIED: f64 = 8732.0;
    pub const MUTATED: f64 = 8733.0;
}

/// `TradePropType`, as far as the name block tells the kinds apart.
mod prop {
    pub const MAP_TIER: f64 = 1.0;
    pub const MAP_RARITY_BONUS: f64 = 3.0;
    pub const MAP_PACK_SIZE_BONUS: f64 = 4.0;
    pub const QUALITY: f64 = 6.0;
    pub const WEAPON_PHYSICAL_DAMAGE: f64 = 9.0;
    pub const WEAPON_ELEMENTAL_DAMAGE: f64 = 10.0;
    pub const WEAPON_CRITICAL_CHANCE: f64 = 12.0;
    pub const WEAPON_SPEED: f64 = 13.0;
    pub const SHIELD_BLOCK: f64 = 15.0;
    pub const ARMOUR_REDUCTION: f64 = 16.0;
    pub const ARMOUR_EVASION: f64 = 17.0;
    pub const ARMOUR_ENERGY_SHIELD: f64 = 18.0;
    pub const SPIRIT: f64 = 25.0;
    pub const ARMOUR_WARD: f64 = 54.0;
    pub const MAP_ITEM_DROP_CHANCE_BONUS: f64 = 66.0;
    pub const WEAPON_RELOAD_TIME: f64 = 97.0;
    pub const MAP_PORTALS: f64 = 98.0;
    pub const MAP_GOLD_QUANTITY_BONUS: f64 = 100.0;
    pub const MAP_MAGIC_MONSTERS_QUANTITY_BONUS: f64 = 102.0;
    pub const MAP_RARE_MONSTERS_QUANTITY_BONUS: f64 = 103.0;
}

static AFFIX_STRING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\]|]+)\|?([^\]]*)\]").expect("the pattern is a constant"));

/// `parseAffixStrings` of the parser: `[Tag|Shown text]` and `[Shown]` become the shown text.
fn parse_affix_strings(text: V) -> Result<String, String> {
    match text {
        Some(Value::String(text)) => Ok(AFFIX_STRING
            .replace_all(text, |caps: &regex::Captures| {
                let shown = caps.get(2).map_or("", |m| m.as_str());
                if shown.is_empty() {
                    caps.get(1).map_or("", |m| m.as_str()).to_owned()
                } else {
                    shown.to_owned()
                }
            })
            .into_owned()),
        None | Some(Value::Null) => Err(get(text, "replace").unwrap_err()),
        Some(_) => Err("TypeError: text.replace is not a function".to_owned()),
    }
}

fn line(text: Js, value: Js, color: Js) -> Js {
    Js::obj([("text", text), ("value", value), ("color", color)])
}

fn tag(text: Js, color: f64) -> Js {
    Js::obj([("text", text), ("color", Js::num(color))])
}

fn not_a_function(what: &str) -> String {
    format!("TypeError: {what} is not a function")
}

/// `getTier`: the tiers of the mods behind the line at `display_index`, for mods given as text.
fn tier_by_hashes(display_index: usize, mods: V, hashes: V) -> Result<Js, String> {
    if nullish(mods) || !has_length(mods)? {
        return Ok(Js::Undef);
    }
    let hash_entry = if nullish(hashes) {
        None
    } else {
        at(hashes, display_index)?
    };
    if !truthy(hash_entry) {
        return Ok(Js::Undef);
    }
    let mod_indexes = at(hash_entry, 1)?;
    if !truthy(mod_indexes) {
        return Ok(Js::Undef);
    }
    let Some(Value::Array(mod_indexes)) = mod_indexes else {
        return Err(not_a_function("modIndexes.map"));
    };
    let mut tiers = Vec::new();
    for mod_index in mod_indexes {
        let tier = opt(at_key(mods, Some(mod_index))?, "tier");
        if !nullish(tier) {
            tiers.push(to_string(tier));
        }
    }
    Ok(Js::str(tiers.join(" + ")))
}

/// `getTierV2`: the tiers of a mod that comes with its own details.
fn tier_of_mods(mods: V) -> Result<Js, String> {
    if nullish(mods) || !has_length(mods)? {
        return Ok(Js::Undef);
    }
    let Some(Value::Array(mods)) = mods else {
        return Err(not_a_function("mods.map"));
    };
    let mut tiers = Vec::with_capacity(mods.len());
    for info in mods {
        let tier = get(Some(info), "tier")?;
        tiers.push(if nullish(tier) {
            String::new()
        } else {
            to_string(tier)
        });
    }
    Ok(Js::str(tiers.join(" + ")))
}

/// `parseModBlock`.
fn parse_mod_block(translated: V, color: f64, mods: V, hashes: V) -> Result<Js, String> {
    if !truthy(translated) {
        return Ok(Js::Undef);
    }
    if !has_length(translated)? {
        return Ok(Js::Arr(Vec::new()));
    }
    let Some(Value::Array(translated)) = translated else {
        return Err(not_a_function("translated.map"));
    };
    let mut lines = Vec::with_capacity(translated.len());
    if translated[0].is_string() {
        for (index, text) in translated.iter().enumerate() {
            let tier = tier_by_hashes(index, mods, hashes)?;
            lines.push(Js::obj([
                ("text", Js::str(parse_affix_strings(Some(text))?)),
                ("color", Js::num(color)),
                ("tier", tier),
            ]));
        }
    } else {
        for entry in translated {
            let entry = Some(entry);
            let text = parse_affix_strings(get(entry, "description")?)?;
            lines.push(Js::obj([
                ("text", Js::str(text)),
                ("color", Js::num(color)),
                ("tier", tier_of_mods(get(entry, "mods")?)?),
            ]));
        }
    }
    Ok(Js::Arr(lines))
}

fn dps_line(text: &str, extended: V, key: &str) -> Result<Js, String> {
    let color = if truthy(get(extended, &format!("{key}_aug"))?) {
        color::AUGMENTED
    } else {
        color::WHITE
    };
    Ok(line(Js::str(text), js(get(extended, key)?), Js::num(color)))
}

/// A defence line: the total from `extended`, augmented if that says so, else coloured as
/// the property is.
fn defence_line(text: &str, extended: V, key: &str, values: V) -> Result<Js, String> {
    let value = js(get(extended, key)?);
    let color = if truthy(get(extended, &format!("{key}_aug"))?) {
        Js::num(color::AUGMENTED)
    } else {
        js(at(at(values, 0)?, 1)?)
    };
    Ok(line(Js::str(text), value, color))
}

fn line_text(entry: &Js) -> Option<&str> {
    let Js::Obj(entries) = entry else {
        return None;
    };
    match entries.iter().find(|(k, _)| k == "text") {
        Some((_, Js::Val(Value::String(text)))) => Some(text),
        _ => None,
    }
}

/// `buildNameBlock`.
fn build_name_block(extended: V, props: V) -> Result<Js, String> {
    let mut block: Vec<Js> = Vec::new();
    if !truthy(props) || !truthy(extended) {
        return Ok(Js::Arr(block));
    }
    let props = match props {
        Some(Value::Array(props)) => props,
        // a string is iterated by character, and a character has no name
        Some(Value::String(_)) => return Err(get(None, "replace").unwrap_err()),
        _ => return Err("TypeError: props is not iterable".to_owned()),
    };

    let mut has_damage = false;
    for entry in props {
        let entry = Some(entry);
        if nullish(entry) {
            return Err(
                "TypeError: Cannot destructure property 'name' of 'prop' as it is null.".to_owned(),
            );
        }
        let name = get(entry, "name")?;
        let values = get(entry, "values")?;
        let kind = get(entry, "type")?.and_then(as_num);
        let is = |expected: f64| kind == Some(expected);

        if is(prop::WEAPON_PHYSICAL_DAMAGE) {
            block.push(dps_line("item.physical_dps", extended, "pdps")?);
            has_damage = true;
            continue;
        }
        if is(prop::WEAPON_ELEMENTAL_DAMAGE) {
            block.push(dps_line("item.elemental_dps", extended, "edps")?);
            has_damage = true;
            continue;
        }
        let defence = [
            (prop::ARMOUR_REDUCTION, "item.armour", "ar"),
            (prop::ARMOUR_EVASION, "item.evasion_rating", "ev"),
            (prop::ARMOUR_ENERGY_SHIELD, "item.energy_shield", "es"),
            (prop::ARMOUR_WARD, "item.runic_ward", "ward"),
        ]
        .into_iter()
        .find(|(kind, _, _)| is(*kind));
        if let Some((_, text, key)) = defence {
            block.push(defence_line(text, extended, key, values)?);
            continue;
        }

        let fixed = [
            (prop::WEAPON_SPEED, "item.aps"),
            (prop::WEAPON_CRITICAL_CHANCE, "item.crit"),
            (prop::WEAPON_RELOAD_TIME, "item.reload_time"),
            (prop::SHIELD_BLOCK, "item.block"),
            (prop::SPIRIT, "item.spirit"),
            (prop::MAP_TIER, "item.map_tier"),
            (prop::MAP_PORTALS, "item.map_revives"),
            (prop::MAP_PACK_SIZE_BONUS, "item.map_pack_size"),
            (
                prop::MAP_MAGIC_MONSTERS_QUANTITY_BONUS,
                "item.map_magic_monsters",
            ),
            (
                prop::MAP_RARE_MONSTERS_QUANTITY_BONUS,
                "item.map_rare_monsters",
            ),
            (prop::MAP_ITEM_DROP_CHANCE_BONUS, "item.map_drop_chance"),
            (prop::MAP_RARITY_BONUS, "item.map_item_rarity"),
            (prop::MAP_GOLD_QUANTITY_BONUS, "item.map_gold"),
        ]
        .into_iter()
        .find(|(kind, _)| is(*kind));
        let text = if is(prop::QUALITY) {
            format!("{}: {{0}}", parse_affix_strings(name)?)
        } else if let Some((_, text)) = fixed {
            text.to_owned()
        } else {
            format!("{} ", parse_affix_strings(name)?)
        };

        // if there is a value, there should be only one
        let (value, color) = if has_length(values)? {
            let first = at(values, 0)?;
            (js(at(first, 0)?), js(at(first, 1)?))
        } else {
            (Js::str(""), Js::num(color::WHITE))
        };
        block.push(line(Js::str(text), value, color));
    }

    if has_damage {
        let total = dps_line("item.total_dps", extended, "dps")?;
        let dps_index = block
            .iter()
            .position(|entry| line_text(entry).is_some_and(|text| text.contains("dps")));
        // `splice(-1, 0, ..)` would insert before the last line
        let index = dps_index.unwrap_or(block.len().saturating_sub(1));
        block.insert(index, total);
    }
    Ok(Js::Arr(block))
}

/// `buildItemProps`.
fn build_item_props(ilvl: V, requirements: V) -> Result<Js, String> {
    if !truthy(ilvl) && !truthy(requirements) {
        return Ok(Js::Undef);
    }
    let mut block = Vec::new();
    if truthy(ilvl) {
        block.push(line(
            Js::str("item.item_level"),
            js(ilvl),
            Js::num(color::WHITE),
        ));
    }
    if truthy(requirements) && has_length(requirements)? {
        let first = at(requirements, 0)?;
        let first_value = at(at(get(first, "values")?, 0)?, 0)?;
        let mut value = js(first_value);

        let rest: &[Value] = match requirements {
            Some(Value::Array(all)) => all.get(1..).unwrap_or_default(),
            Some(Value::String(text)) if text.encode_utf16().count() > 1 => {
                return Err(not_a_function("requirements.slice(...).map"));
            }
            _ => &[],
        };
        if !rest.is_empty() {
            let mut others = Vec::with_capacity(rest.len());
            for requirement in rest {
                let requirement = Some(requirement);
                let amount = at(at(get(requirement, "values")?, 0)?, 0)?;
                let name = get(requirement, "name")?;
                others.push(format!("{} {}", to_string(amount), to_string(name)));
            }
            let all = Value::String(format!("{}, {}", to_string(first_value), others.join(", ")));
            value = Js::str(parse_affix_strings(Some(&all))?);
        }

        // no colon for requirements
        let text = format!("{} ", parse_affix_strings(get(first, "name")?)?);
        block.push(line(Js::str(text), value, Js::num(color::WHITE)));
    }
    Ok(Js::Arr(block))
}

/// `buildGrantSkillBlock`.
fn build_grant_skill_block(skills: V) -> Result<Js, String> {
    let mut block = Vec::new();
    if !truthy(skills) {
        return Ok(Js::Arr(block));
    }
    let skills = match skills {
        Some(Value::Array(skills)) => skills,
        // a string is iterated by character, and a character has no name
        Some(Value::String(_)) => return Err(get(None, "replace").unwrap_err()),
        _ => return Err("TypeError: skills is not iterable".to_owned()),
    };
    for skill in skills {
        let skill = Some(skill);
        let text = format!("{}: ", parse_affix_strings(get(skill, "name")?)?);
        let first = at(get(skill, "values")?, 0)?;
        let value = parse_affix_strings(at(first, 0)?)?;
        block.push(line(Js::str(text), Js::str(value), js(at(first, 1)?)));
    }
    Ok(Js::Arr(block))
}

fn veiled_mods(mods: V) -> Result<Js, String> {
    if nullish(mods) {
        return Ok(Js::Undef);
    }
    let Some(Value::Array(mods)) = mods else {
        return Err(not_a_function("result.item.veiledMods?.map"));
    };
    let mut lines = Vec::with_capacity(mods.len());
    for veiled in mods {
        let text = match veiled {
            Value::String(_) => Some(veiled),
            other => get(Some(other), "description")?,
        };
        let is_prefix = match text {
            Some(Value::String(text)) => text.starts_with("Prefix"),
            None | Some(Value::Null) => return Err(get(text, "startsWith").unwrap_err()),
            Some(_) => return Err(not_a_function("text.startsWith")),
        };
        let shown = if is_prefix {
            "Unrevealed Prefix"
        } else {
            "Unrevealed Suffix"
        };
        lines.push(tag(Js::str(shown), color::DESECRATED));
    }
    Ok(Js::Arr(lines))
}

pub fn parse_fetch_result(data: &Data, listing: &Value) -> Result<Value, String> {
    let item = get(Some(listing), "item")?;

    let mut title = Vec::new();
    let name = get(item, "name")?;
    if truthy(name) && length(name)?.is_some_and(|n| n > 0.0) {
        title.push(js(name));
    }
    let type_line = get(item, "typeLine")?;
    if truthy(type_line) {
        title.push(js(type_line));
    }

    let mut item_tags = Vec::new();
    // exclusive to all other tags, except corrupted
    if is_bool(get(item, "identified")?, false) {
        let tier = get(item, "unidentifiedTier")?;
        if truthy(tier) {
            let text = format!("Unidentified (Tier {})", to_string(tier));
            item_tags.push(tag(Js::str(text), color::UNMET));
        } else {
            item_tags.push(tag(Js::str("item.unidentified"), color::UNMET));
        }
    }
    if truthy(get(item, "doubleCorrupted")?) {
        item_tags.push(tag(data.client_string("DOUBLE_CORRUPTED"), color::UNMET));
    } else if truthy(get(item, "corrupted")?) {
        item_tags.push(tag(data.client_string("CORRUPTED"), color::UNMET));
    }
    if truthy(get(item, "duplicated")?) {
        item_tags.push(tag(data.client_string("MIRRORED"), color::AUGMENTED));
    }
    if truthy(get(item, "sanctified")?) {
        item_tags.push(tag(data.client_string("SANCTIFIED"), color::SANCTIFIED));
    }

    let extended = get(item, "extended")?;
    let rarity = get(item, "rarity")?;
    let frame_type = get(item, "frameType")?;
    let name_block = build_name_block(extended, get(item, "properties")?)?;
    let item_props = build_item_props(get(item, "ilvl")?, get(item, "requirements")?)?;
    let grant_skill = build_grant_skill_block(get(item, "grantedSkills")?)?;

    let mod_metadata = opt(extended, "mods");
    let mod_hashes = opt(extended, "hashes");
    // an absent colour means "augmented" for the block
    let blocks = [
        ("enchantMods", "enchant", color::ENCHANT),
        ("runeMods", "rune", color::ENCHANT),
        ("implicitMods", "implicit", color::AUGMENTED),
        ("fracturedMods", "fractured", color::FRACTURED),
        ("explicitMods", "explicit", color::AUGMENTED),
        ("craftedMods", "crafted", color::AUGMENTED),
        ("desecratedMods", "desecrated", color::DESECRATED),
        ("mutatedMods", "mutated", color::MUTATED),
        ("pseudoMods", "pseudo", color::AUGMENTED),
    ];
    let mut display = vec![
        ("title".to_owned(), Js::Arr(title)),
        ("rarity".to_owned(), js(rarity)),
        ("frameType".to_owned(), js(frame_type)),
        ("nameBlock".to_owned(), name_block),
        ("itemProps".to_owned(), item_props),
        ("grantSkill".to_owned(), grant_skill),
    ];
    for (key, kind, color) in blocks {
        let block = parse_mod_block(
            get(item, key)?,
            color,
            opt(mod_metadata, kind),
            opt(mod_hashes, kind),
        )?;
        display.push((key.to_owned(), block));
    }
    display.push((
        "veiledMods".to_owned(),
        veiled_mods(get(item, "veiledMods")?)?,
    ));
    display.push(("sockets".to_owned(), js(get(item, "sockets")?)));
    display.push(("itemTags".to_owned(), Js::Arr(item_tags)));
    display.push((
        "icon".to_owned(),
        Js::obj([
            ("url", js(get(item, "icon")?)),
            ("w", js(get(item, "w")?)),
            ("h", js(get(item, "h")?)),
        ]),
    ));
    Ok(Js::Obj(display).into_json().unwrap_or(Value::Null))
}
