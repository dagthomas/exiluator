//! Stat lines to stats (`stat-translations.ts`), modifier description lines
//! (`advanced-mod-desc.ts`) and the per-type sums (`modifiers.ts`).

use crate::data::{Data, find_matcher, is_stat_group, stat_has_matcher};
use crate::item::{
    ModifierInfo, ParsedModifier, ParsedStat, Roll, StatCalculated, StatRoll, StatSource,
};
use crate::js;
use crate::meta::*;
use crate::{R, Thrown};
use fancy_regex::Regex;
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

pub const SCOURGE_LINE: &str = " (scourge)";
pub const AUGMENT_LINE: &str = " (rune)";
pub const ADDED_AUGMENT_LINE: &str = " (added rune)";
pub const ENCHANT_LINE: &str = " (enchant)";
pub const IMPLICIT_LINE: &str = " (implicit)";
pub const DESECRATED_LINE: &str = " (desecrated)";
pub const CRAFTED_LINE: &str = " (crafted)";
pub const FRACTURED_LINE: &str = " (fractured)";

/// A candidate stat text and whether it carried the "Unscalable Value" suffix.
#[derive(Debug, Clone)]
pub struct StatString {
    pub string: String,
    pub unscalable: bool,
}

/// What the item is, for stats whose meaning depends on it.
#[derive(Debug, Clone, Default)]
pub struct ResolveHelpers<'a> {
    pub item_category: Option<&'a str>,
    pub item_rarity: Option<&'a str>,
    pub ref_name: Option<&'a str>,
}

/// `LOCALIZED_PAREN_LEFT`: `/^\s*(?:\(|（)/`
fn paren_left(line: &str) -> bool {
    let rest = js::trim_start(line);
    rest.starts_with('(') || rest.starts_with('（')
}

/// `LOCALIZED_PAREN_RIGHT`: `/(?:\)|）)\s*$/`
fn paren_right(line: &str) -> bool {
    let rest = js::trim_end(line);
    rest.ends_with(')') || rest.ends_with('）')
}

/// `linesToStatStrings`, driven by a callback instead of a generator: `parse`
/// is given each candidate and says whether it was consumed. Returns the lines
/// nothing parsed.
pub fn lines_to_stat_strings(
    data: &Data,
    lines: &[String],
    mut parse: impl FnMut(StatString) -> R<bool>,
) -> R<Vec<String>> {
    let unscalable_suffix = data.strings.s("UNSCALABLE_VALUE");
    let mut not_parsed = Vec::new();
    let mut reminder = false;
    let mut start = 0;
    while start < lines.len() {
        if paren_left(&lines[start]) {
            reminder = true;
        }
        if reminder && paren_right(&lines[start]) {
            reminder = false;
            start += 1;
            continue;
        }
        if reminder {
            start += 1;
            continue;
        }
        let mut consumed_to = None;
        for end in start..lines.len() {
            let mut string = lines[start..=end].join("\n");
            let unscalable = string.ends_with(unscalable_suffix);
            if unscalable {
                string.truncate(string.len() - unscalable_suffix.len());
            }
            if parse(StatString { string, unscalable })? {
                consumed_to = Some(end);
                break;
            }
        }
        match consumed_to {
            Some(end) => start = end + 1,
            None => {
                not_parsed.push(lines[start].clone());
                start += 1;
            }
        }
    }
    Ok(not_parsed.into_iter().filter(|l| !l.is_empty()).collect())
}

const PLACEHOLDER_MAP: [&[&[usize]]; 5] = [
    &[&[]],
    &[&[0], &[]],
    &[&[0, 1], &[0], &[1], &[]],
    &[&[0, 1, 2], &[1, 2], &[0, 2], &[0, 1], &[2], &[1], &[0], &[]],
    &[
        &[0, 1, 2, 3],
        &[1, 2, 3],
        &[0, 2, 3],
        &[0, 1, 3],
        &[0, 1, 2],
        &[2, 3],
        &[1, 3],
        &[1, 2],
        &[0, 3],
        &[0, 2],
        &[0, 1],
        &[3],
        &[2],
        &[1],
        &[0],
        &[],
    ],
];

#[derive(Debug, Clone)]
struct RollMatch {
    roll: f64,
    roll_str: String,
    decimal: bool,
    bounds: Option<(f64, f64)>,
}

#[derive(Debug, Clone)]
struct Combination {
    stat: String,
    values: Vec<RollMatch>,
}

// /(?<value>(?<!\d|\))[+-]?\d+(?:\.\d+)?)(?:\((?<min>.[^)-]*)(?:-(?<max>[^)]+))?\))?/gm
static ROLL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"((?<![0-9]|\))[+-]?[0-9]+(?:\.[0-9]+)?)(?:\(([^\n\r\x{2028}\x{2029}][^)-]*)(?:-([^)]+))?\))?",
    )
    .expect("roll regex")
});

/// `_statPlaceholderGenerator`: the texts to look a stat line up by, numbers
/// replaced by `#` in every supported combination.
fn stat_placeholder_combinations(stat: &str) -> Vec<Combination> {
    let cleaned = stat.replace("()", "").replace("(...)", "");
    let mut matches: Vec<RollMatch> = Vec::new();
    let mut with_placeholders = String::new();
    let mut last = 0;
    let mut pos = 0;
    while pos <= cleaned.len() {
        let Ok(Some(caps)) = ROLL_RE.captures_from_pos(&cleaned, pos) else {
            break;
        };
        let whole = caps.get(0).expect("group 0");
        let roll = caps.get(1).map_or("", |m| m.as_str());
        let min = caps.get(2).map(|m| m.as_str());
        let max = caps.get(3).map(|m| m.as_str()).or(min);
        let lo = js::number_opt(min);
        let hi = js::number_opt(max);
        let nan_bounds = lo.is_nan() || hi.is_nan();
        matches.push(RollMatch {
            roll: js::number(roll),
            roll_str: roll.to_string(),
            decimal: roll.contains('.')
                || min.is_some_and(|m| m.contains('.'))
                || max.is_some_and(|m| m.contains('.')),
            bounds: if nan_bounds { None } else { Some((lo, hi)) },
        });
        with_placeholders.push_str(&cleaned[last..whole.start()]);
        match (nan_bounds, min, max) {
            (true, Some(min), Some(max)) => {
                with_placeholders.push_str(&format!("#({min}-{max})"));
            }
            _ => with_placeholders.push('#'),
        }
        last = whole.end();
        pos = if whole.end() > whole.start() {
            whole.end()
        } else {
            whole.end() + 1
        };
    }
    with_placeholders.push_str(&cleaned[last..]);

    let mut out = Vec::new();
    if matches.len() < PLACEHOLDER_MAP.len() {
        for replacements in PLACEHOLDER_MAP[matches.len()] {
            let mut idx: isize = -1;
            let mut replaced = String::new();
            for c in with_placeholders.chars() {
                if c == '#' {
                    idx += 1;
                    if replacements.contains(&(idx as usize)) {
                        replaced.push_str(&matches[idx as usize].roll_str);
                    } else {
                        replaced.push('#');
                    }
                } else {
                    replaced.push(c);
                }
            }
            out.push(Combination {
                stat: replaced,
                values: matches
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !replacements.contains(i))
                    .map(|(_, m)| m.clone())
                    .collect(),
            });
        }
    }
    // fallback to exact stat text, without any placeholders
    out.push(Combination {
        stat: stat.to_string(),
        values: Vec::new(),
    });
    out
}

fn stat_ref(stat: &Value) -> &str {
    stat.get("ref").and_then(Value::as_str).unwrap_or("")
}

/// `stat.trade.ids`; the original throws when reading through a missing `trade`.
fn trade_ids(stat: &Value) -> R<Option<&Map<String, Value>>> {
    let trade = stat.get("trade").and_then(Value::as_object).ok_or(Thrown)?;
    Ok(trade.get("ids").and_then(Value::as_object))
}

/// `tryParseTranslation`
pub fn try_parse_translation(
    data: &Data,
    stat: &StatString,
    mod_type: ModType,
    helpers: &ResolveHelpers,
) -> R<Option<ParsedStat>> {
    let mut backup: Option<(ParsedStat, Combination)> = None;
    let real_type = if mod_type == MOD_ADDED_AUGMENT {
        MOD_AUGMENT
    } else {
        mod_type
    };
    let grants_skill = data.strings_ref.s("GRANTS_SKILL");

    for combination in stat_placeholder_combinations(&stat.string) {
        let found = find_and_resolve_translation(data, &combination.stat, mod_type, helpers)?;
        let usable = match &found {
            None => false,
            Some((found_stat, _)) => {
                let has_type =
                    trade_ids(found_stat)?.is_some_and(|ids| ids.contains_key(real_type));
                has_type || stat_ref(found_stat).starts_with(grants_skill)
            }
        };
        if !usable {
            if backup.is_some() {
                continue;
            }
            if let Some(parsed) = try_secondary_parse_translation(data, &combination.stat) {
                backup = Some((parsed, combination));
            }
            continue;
        }
        let (found_stat, matcher) = found.expect("checked above");
        let roll = parse_roll(&found_stat, &matcher, combination.values, stat.unscalable)?;
        return Ok(Some(ParsedStat {
            stat: found_stat,
            translation: matcher,
            roll,
            from_added_augment: None,
        }));
    }
    if let Some((mut parsed, combination)) = backup {
        parsed.roll = parse_roll(
            &parsed.stat,
            &parsed.translation,
            combination.values,
            stat.unscalable,
        )?;
        return Ok(Some(parsed));
    }
    Ok(None)
}

fn parse_roll(
    stat: &Value,
    matcher: &Value,
    mut values: Vec<RollMatch>,
    unscalable: bool,
) -> R<Option<Roll>> {
    let mut legacy = false;

    if matcher.get("negate").is_some_and(js::truthy) {
        for value in &mut values {
            value.roll *= -1.0;
            if let Some(bounds) = &mut value.bounds {
                bounds.0 *= -1.0;
                bounds.1 *= -1.0;
            }
        }
    }

    if stat_ref(stat) == "# uses remaining" {
        let uses = values.first_mut().ok_or(Thrown)?;
        uses.bounds = Some((1.0, uses.bounds.map_or(uses.roll, |b| b.1)));
    }

    for value in &mut values {
        let Some(bounds) = &mut value.bounds else {
            continue;
        };
        if bounds.0 > bounds.1 {
            *bounds = (bounds.1, bounds.0);
        }
        if value.roll > bounds.1 {
            bounds.1 = value.roll;
            legacy = true;
        }
        if value.roll < bounds.0 {
            bounds.0 = value.roll;
            legacy = true;
        }
    }

    let matcher_value = matcher.get("value");
    if values.is_empty()
        && let Some(v) = matcher_value.filter(|v| js::truthy(v))
    {
        let v = v.as_f64().unwrap_or(f64::NAN);
        values = vec![RollMatch {
            roll: v,
            roll_str: String::new(),
            decimal: false,
            bounds: Some((v, v)),
        }];
    }

    if values.is_empty() {
        return Ok(None);
    }

    let dp = match stat.get("dp") {
        Some(dp) if js::truthy(dp) => dp.clone(),
        _ => Value::from(values.iter().any(|v| v.decimal)),
    };
    let rolls: Vec<f64> = values.iter().map(|v| v.roll).collect();
    let mins: Vec<f64> = values
        .iter()
        .map(|v| v.bounds.map_or(v.roll, |b| b.0))
        .collect();
    let maxs: Vec<f64> = values
        .iter()
        .map(|v| v.bounds.map_or(v.roll, |b| b.1))
        .collect();
    Ok(Some(Roll {
        unscalable,
        legacy,
        dp,
        value: get_roll_or_minmax_avg(&rolls),
        min: get_roll_or_minmax_avg(&mins),
        max: get_roll_or_minmax_avg(&maxs),
        option: matcher_value.cloned(),
        value_first: false,
    }))
}

/// `getRollOrMinmaxAvg` (`NaN` where the original has `undefined`).
pub fn get_roll_or_minmax_avg(values: &[f64]) -> f64 {
    match values.len() {
        4 => (values[0] + values[1] + values[2] + values[3]) / 4.0,
        2 => (values[0] + values[1]) / 2.0,
        0 => f64::NAN,
        _ => values[0],
    }
}

/// A stat the game data does not know but the trade site does.
fn try_secondary_parse_translation(data: &Data, stat: &str) -> Option<ParsedStat> {
    let trade_stat = data.trade_stat_by_match_str(stat)?;
    let matcher = json!({ "string": stat });
    let stat_line = json!({
        "ref": stat,
        "better": 1,
        "matchers": [matcher.clone()],
        "trade": { "ids": Value::Object(trade_stat.clone()) },
    });
    Some(ParsedStat {
        stat: stat_line,
        translation: matcher,
        roll: None,
        from_added_augment: None,
    })
}

fn find_and_resolve_translation(
    data: &Data,
    match_str: &str,
    mod_type: ModType,
    helpers: &ResolveHelpers,
) -> R<Option<(Value, Value)>> {
    let Some(stat_or_group) = data.stat_by_match_str_v2(match_str) else {
        return Ok(None);
    };
    let stat = if is_stat_group(&stat_or_group) {
        resolve_translation(&stat_or_group, match_str, mod_type, helpers)?
    } else {
        Some(stat_or_group)
    };
    Ok(stat.and_then(|stat| {
        let matcher = find_matcher(&stat, match_str)?.clone();
        Some((stat, matcher))
    }))
}

fn test_item_category(actual: Option<&str>, expected: &str) -> bool {
    let Some(actual) = actual else {
        return false;
    };
    match expected {
        "WEAPON" => is_weapon(actual),
        "ARMOUR" => is_armour(actual),
        _ => expected == actual,
    }
}

/// `_resolveTranslation`: which member of a stat group a text means on this item.
pub fn resolve_translation(
    stat_group: &Value,
    match_str: &str,
    mod_type: ModType,
    helpers: &ResolveHelpers,
) -> R<Option<Value>> {
    let empty = Vec::new();
    let stats = stat_group
        .get("stats")
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let resolve = stat_group.get("resolve").ok_or(Thrown)?;
    let strat = resolve.get("strat").and_then(Value::as_str).unwrap_or("");

    let mut mapping = Vec::with_capacity(stats.len());
    for stat in stats {
        mapping.push(trade_ids(stat)?.ok_or(Thrown)?.contains_key(mod_type));
    }
    let on_trade: Vec<&Value> = stats
        .iter()
        .zip(&mapping)
        .filter(|(_, on)| **on)
        .map(|(stat, _)| stat)
        .collect();
    if on_trade.len() == 1 {
        return Ok(Some(on_trade[0].clone()));
    }

    let test: Vec<&Value> = resolve
        .get("test")
        .and_then(Value::as_array)
        .map(|test| {
            test.iter()
                .enumerate()
                .filter(|(i, _)| mapping.get(*i).copied().unwrap_or(false))
                .map(|(_, t)| t)
                .collect()
        })
        .unwrap_or_default();
    let index_of_null = || test.iter().position(|t| t.is_null());
    let pick = |idx: Option<usize>| idx.and_then(|i| on_trade.get(i)).map(|s| (*s).clone());

    match strat {
        "select" => {
            let mut idx = test.iter().position(|expected| {
                expected
                    .as_str()
                    .is_some_and(|e| test_item_category(helpers.item_category, e))
            });
            if idx.is_none() {
                idx = test.iter().position(|expected| {
                    expected.as_str().is_some() && expected.as_str() == helpers.item_rarity
                });
            }
            if idx.is_none() {
                idx = index_of_null();
            }
            Ok(pick(idx))
        }
        "filter" => {
            let mut list: Vec<bool> = test
                .iter()
                .map(|expected| {
                    expected
                        .as_str()
                        .is_some_and(|e| test_item_category(helpers.item_category, e))
                })
                .collect();
            if !list.iter().any(|b| *b) {
                list = test.iter().map(|expected| expected.is_null()).collect();
            }
            for (i, on) in list.iter().enumerate() {
                if *on {
                    let stat = on_trade.get(i).ok_or(Thrown)?;
                    if stat_has_matcher(stat, match_str) {
                        return Ok(Some((*stat).clone()));
                    }
                }
            }
            Ok(None)
        }
        "only-type" => {
            let mut idx = test.iter().position(|expected| {
                expected
                    .as_object()
                    .and_then(|e| e.get(mod_type))
                    .and_then(Value::as_str)
                    .is_some_and(|e| test_item_category(helpers.item_category, e))
            });
            if idx.is_none() {
                idx = index_of_null();
            }
            Ok(pick(idx))
        }
        "with-ref" => {
            let mut idx = test.iter().position(|expected| {
                expected.as_str().is_some() && expected.as_str() == helpers.ref_name
            });
            if idx.is_none() {
                idx = index_of_null();
            }
            Ok(pick(idx))
        }
        "trivial-merge" => {
            let with_match_str: Vec<&Value> = if match_str.is_empty() {
                on_trade
            } else {
                on_trade
                    .into_iter()
                    .filter(|stat| stat_has_matcher(stat, match_str))
                    .collect()
            };
            let Some(first) = with_match_str.first() else {
                return Ok(None);
            };
            let mut merged = (*first).clone();
            for stat in &with_match_str[1..] {
                merge_trade_ids_into(&mut merged, stat)?;
            }
            Ok(Some(merged))
        }
        _ => Ok(None),
    }
}

fn merge_trade_ids_into(dest: &mut Value, source: &Value) -> R<()> {
    let source_ids = trade_ids(source)?.ok_or(Thrown)?;
    let dest_ids = dest
        .pointer_mut("/trade/ids")
        .and_then(Value::as_object_mut)
        .ok_or(Thrown)?;
    for (mod_type, ids) in source_ids {
        // an empty list gives `undefined`, which JSON writes as null inside an array
        let trade_id = ids.get(0).cloned().unwrap_or(Value::Null);
        match dest_ids.get_mut(mod_type) {
            Some(existing) => {
                let existing = existing.as_array_mut().ok_or(Thrown)?;
                if !existing.contains(&trade_id) {
                    existing.push(trade_id);
                }
            }
            None => {
                dest_ids.insert(mod_type.clone(), Value::Array(vec![trade_id]));
            }
        }
    }
    Ok(())
}

/// `isModInfoLine`
pub fn is_mod_info_line(line: &str) -> bool {
    line.starts_with('{') && line.ends_with('}')
}

/// `groupLinesByMod`: `(modLine, statLines)`.
pub fn group_lines_by_mod(lines: &[String]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    if lines.is_empty() || !is_mod_info_line(&lines[0]) {
        return out;
    }
    for line in lines {
        if is_mod_info_line(line) {
            out.push((line.clone(), Vec::new()));
        } else if let Some(last) = out.last_mut() {
            last.1.push(line.clone());
        }
    }
    out
}

/// `removeLinesEnding`
pub fn remove_lines_ending(lines: &[String], ending: &str) -> Vec<String> {
    lines
        .iter()
        .map(|line| line.strip_suffix(ending).unwrap_or(line).to_string())
        .collect()
}

/// `parseModType`: the type the lines' suffix says, and the lines without it.
pub fn parse_mod_type(data: &Data, lines: &[String]) -> (ModType, Vec<String>) {
    let first = lines.first().map(String::as_str);
    if first == Some(data.strings.s("VEILED_PREFIX"))
        || first == Some(data.strings.s("VEILED_SUFFIX"))
    {
        return (MOD_VEILED, lines.to_vec());
    }
    for (suffix, mod_type) in [
        (SCOURGE_LINE, MOD_SCOURGE),
        (ENCHANT_LINE, MOD_ENCHANT),
        (IMPLICIT_LINE, MOD_IMPLICIT),
        (FRACTURED_LINE, MOD_FRACTURED),
        (CRAFTED_LINE, MOD_CRAFTED),
        (AUGMENT_LINE, MOD_AUGMENT),
        (ADDED_AUGMENT_LINE, MOD_ADDED_AUGMENT),
        (DESECRATED_LINE, MOD_DESECRATED),
    ] {
        if lines.iter().any(|line| line.ends_with(suffix)) {
            return (mod_type, remove_lines_ending(lines, suffix));
        }
    }
    (MOD_EXPLICIT, lines.to_vec())
}

/// `parseModInfoLine`: `{ Prefix Modifier "Name" (Tier: 1) — Tags — 20% Increased }`.
pub fn parse_mod_info_line(data: &Data, line: &str, mut mod_type: ModType) -> R<ModifierInfo> {
    let s = &data.strings;
    let inner = line.get(1..line.len().saturating_sub(1)).unwrap_or("");
    let parts: Vec<&str> = inner.split('\u{2014}').map(js::trim).collect();
    let mod_text = parts[0];
    let x_text2 = parts.get(1).copied();
    let x_text3 = parts.get(2).copied();

    let mut generation = None;
    let mut name = None;
    let mut tier = None;
    let mut rank = None;

    if s.re("EATER_IMPLICIT").test(mod_text) || s.re("EXARCH_IMPLICIT").test(mod_text) {
        let m = s
            .re("EATER_IMPLICIT")
            .exec(mod_text)
            .or_else(|| s.re("EXARCH_IMPLICIT").exec(mod_text))
            .ok_or(Thrown)?;
        generation = Some("eldritch");
        if m.named.is_none() {
            return Err(Thrown);
        }
        if let Some(text) = m.name("rank") {
            for (i, key) in [
                "ELDRITCH_MOD_R1",
                "ELDRITCH_MOD_R2",
                "ELDRITCH_MOD_R3",
                "ELDRITCH_MOD_R4",
                "ELDRITCH_MOD_R5",
                "ELDRITCH_MOD_R6",
            ]
            .iter()
            .enumerate()
            {
                if text == s.s(key) {
                    rank = Some((i + 1) as f64);
                    break;
                }
            }
        }
    } else {
        let m = s.re("MODIFIER_LINE").exec(mod_text).ok_or(Thrown)?;
        if m.named.is_none() {
            return Err(Thrown);
        }
        let mut g_type = m.name("type").ok_or(Thrown)?.to_string();
        let mut g_type2 = m.name("type2").map(str::to_string);
        let strip = |text: &str, prefix: &str| js::trim(&text[prefix.len()..]).to_string();

        let fractured = s.s("FRACTURED_MODIFIER");
        let desecrated = s.s("DESECRATED_MODIFIER");
        let crafted = s.s("CRAFTED_MODIFIER");
        if g_type.starts_with(fractured) {
            g_type = strip(&g_type, fractured);
            mod_type = MOD_FRACTURED;
        } else if let Some(t2) = g_type2.as_deref().filter(|t| t.starts_with(fractured)) {
            g_type2 = Some(strip(t2, fractured));
            mod_type = MOD_FRACTURED;
        }

        if g_type.starts_with(desecrated) {
            g_type = strip(&g_type, desecrated);
            if mod_type != MOD_FRACTURED {
                mod_type = MOD_DESECRATED;
            }
        } else if g_type.starts_with(crafted) {
            g_type = strip(&g_type, crafted);
            if mod_type != MOD_FRACTURED {
                mod_type = MOD_CRAFTED;
            }
        } else if g_type2
            .as_deref()
            .is_some_and(|t| t.starts_with(desecrated))
        {
            if mod_type != MOD_FRACTURED {
                mod_type = MOD_DESECRATED;
            }
        } else if g_type2.as_deref().is_some_and(|t| t.starts_with(crafted))
            && mod_type != MOD_FRACTURED
        {
            mod_type = MOD_CRAFTED;
        }

        if g_type == s.s("PREFIX_MODIFIER") {
            generation = Some("prefix");
        } else if g_type == s.s("SUFFIX_MODIFIER") {
            generation = Some("suffix");
        } else if g_type == s.s("CORRUPTED_MODIFIER") || g_type == s.s("CORRUPTED_IMPLICIT") {
            generation = Some("corrupted");
            mod_type = MOD_ENCHANT;
        } else if g_type == s.s("IMPLICIT_MODIFIER") {
            mod_type = MOD_IMPLICIT;
        } else if g_type == s.s("ENCHANT_MODIFIER") {
            mod_type = MOD_ENCHANT;
        } else if g_type == s.s("VAAL_UNIQUE_MODIFIER") {
            generation = Some("mutated");
        }

        name = m.name("name").filter(|n| !n.is_empty()).map(str::to_string);
        let number_or_undefined = |text: Option<&str>| {
            let v = js::number_opt(text);
            if v == 0.0 || v.is_nan() {
                None
            } else {
                Some(v)
            }
        };
        tier = number_or_undefined(m.name("tier"));
        rank = number_or_undefined(m.name("rank"));
    }

    let increased = s.re("MODIFIER_INCREASED");
    let incr_text = match (x_text3, x_text2) {
        (Some(t3), _) => Some(t3),
        (None, Some(t2)) if increased.test(t2) => Some(t2),
        _ => None,
    };
    let tags_text = x_text2.filter(|t2| incr_text != Some(*t2));
    let tags = match tags_text {
        Some(text) if !text.is_empty() => text.split(", ").map(str::to_string).collect(),
        _ => Vec::new(),
    };
    let roll_incr = match incr_text {
        Some(text) if !text.is_empty() => {
            let m = increased.exec(text).ok_or(Thrown)?;
            Some(js::number_opt(m.get(1)))
        }
        _ => None,
    };

    Ok(ModifierInfo {
        mod_type,
        generation,
        name,
        tier,
        rank,
        tags,
        roll_incr,
        tags_first: false,
    })
}

/// `incrRoll`
pub fn incr_roll(value: f64, p: f64, dp: i32) -> f64 {
    let res = value + (value * p) / 100.0;
    let rounding = 10f64.powi(dp);
    ((res + f64::EPSILON) * rounding).trunc() / rounding
}

/// `applyIncr`: the roll with the modifier's "x% Increased" applied, if it has one.
pub fn apply_incr(info: &ModifierInfo, parsed: &ParsedStat) -> Option<StatRoll> {
    let roll = parsed.roll.as_ref()?;
    let roll_incr = info.roll_incr.filter(|p| *p != 0.0 && !p.is_nan())?;
    if roll.unscalable {
        return None;
    }
    let dp = if js::truthy(&roll.dp) { 2 } else { 0 };
    Some(StatRoll {
        value: incr_roll(roll.value, roll_incr, dp),
        min: incr_roll(roll.min, roll_incr, dp),
        max: incr_roll(roll.max, roll_incr, dp),
        option: None,
    })
}

fn types_can_be_grouped(a: ModType, b: ModType) -> bool {
    a == b || (is_explicit_mod_type(a) && is_explicit_mod_type(b))
}

/// `sumStatsByModType`
pub fn sum_stats_by_mod_type(mods: &[ParsedModifier]) -> Vec<StatCalculated> {
    let mut out: Vec<StatCalculated> = Vec::new();
    for mod_a in mods {
        for stat_a in &mod_a.stats {
            let ref_a = stat_a.stat_ref();
            let multi = ref_a == "Allocates #" || ref_a == "Legacy of #";
            if out.iter().any(|merged| {
                merged.stat_ref() == ref_a
                    && types_can_be_grouped(merged.mod_type, mod_a.info.mod_type)
                    && (!multi
                        || merged.sources.iter().any(|src| {
                            src.stat.translation_string() == stat_a.translation_string()
                        }))
            }) {
                continue;
            }
            let mut has_fractured = false;
            let mut sources = Vec::new();
            for mod_b in mods {
                if !types_can_be_grouped(mod_b.info.mod_type, mod_a.info.mod_type) {
                    continue;
                }
                let target = mod_b.stats.iter().find(|stat_b| {
                    stat_b.stat_ref() == ref_a
                        && (!multi || stat_b.translation_string() == stat_a.translation_string())
                });
                if let Some(target) = target {
                    if mod_b.info.mod_type == MOD_FRACTURED {
                        has_fractured = true;
                    }
                    let contributes = apply_incr(&mod_b.info, target).or_else(|| {
                        target.roll.as_ref().map(|roll| StatRoll {
                            value: roll.value,
                            min: roll.min,
                            max: roll.max,
                            option: roll.option.clone(),
                        })
                    });
                    sources.push(StatSource {
                        modifier: mod_b.clone(),
                        stat: target.clone(),
                        contributes,
                    });
                }
            }
            out.push(StatCalculated {
                stat: stat_a.stat.clone(),
                mod_type: if has_fractured {
                    MOD_FRACTURED
                } else {
                    mod_a.info.mod_type
                },
                sources,
            });
        }
    }
    out
}

/// `statSourcesTotal(sources)` in its default "sum" mode.
pub fn stat_sources_total(sources: &[StatSource]) -> Option<StatRoll> {
    if sources.len() == 1 {
        return sources[0].contributes.clone();
    }
    let mut sum = StatRoll {
        value: 0.0,
        min: 0.0,
        max: 0.0,
        option: None,
    };
    for source in sources {
        match &source.contributes {
            Some(c) => {
                sum.value += c.value;
                sum.min += c.min;
                sum.max += c.max;
                sum.option = c.option.clone();
            }
            None => {
                sum.value += 1.0;
                sum.min += 1.0;
                sum.max += 1.0;
                sum.option = None;
            }
        }
    }
    Some(sum)
}
