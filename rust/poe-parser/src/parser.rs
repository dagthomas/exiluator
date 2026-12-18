//! `Parser.ts`: clipboard text to a parsed item.

use crate::data::{AugmentData, Data, TradeItemQuery};
use crate::item::{
    AugmentSockets, ModifierInfo, ParsedItem, ParsedModifier, ParsedStat, Prop, Roll,
    StatCalculated,
};
use crate::js;
use crate::meta::*;
use crate::stats::*;
use crate::{R, Thrown};
use fancy_regex::{Captures, Regex};
use indexmap::IndexMap;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::sync::LazyLock;

/// What a section parser did with a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sec {
    Parsed,
    Skipped,
    ParserSkipped,
}

struct Ctx<'a> {
    data: &'a Data,
    config: &'a Value,
}

type ParserFn = fn(&Ctx, &[String], &mut ParsedItem) -> R<Sec>;
/// `Ok(Some(message))` is the original's returned `err(message)`.
type VirtualFn = fn(&Ctx, &mut ParsedItem) -> R<Option<String>>;

enum Step {
    Section(ParserFn),
    Virtual(VirtualFn),
}

const PARSERS: &[Step] = &[
    Step::Section(parse_unidentified),
    Step::Virtual(parse_superior),
    Step::Virtual(parse_exceptional),
    // parseRuneforged does nothing
    Step::Section(parse_synthesised),
    Step::Section(parse_category_by_help_text),
    Step::Virtual(normalize_name),
    Step::Virtual(find_in_database),
    // -----------
    Step::Section(parse_item_level),
    Step::Section(parse_requirements),
    Step::Section(parse_talisman_tier),
    Step::Section(parse_gem),
    Step::Section(parse_armour),
    Step::Section(parse_weapon),
    Step::Section(parse_caster),
    Step::Section(parse_flask),
    Step::Section(parse_jewelery),
    Step::Section(parse_charm_slots),
    Step::Section(parse_spirit),
    Step::Section(parse_price_note),
    Step::Section(parse_timelost_radius),
    Step::Section(parse_stack_size),
    Step::Section(parse_corrupted),
    Step::Section(parse_foil),
    Step::Section(parse_influence),
    Step::Section(parse_map),
    Step::Section(parse_waystone),
    Step::Section(parse_sockets),
    Step::Section(parse_augment_sockets),
    Step::Section(parse_heist_blueprint),
    Step::Section(parse_trials),
    Step::Section(parse_area_level),
    Step::Section(parse_atzoatl_rooms),
    Step::Section(parse_mirrored_tablet),
    Step::Section(parse_filled_coffin),
    Step::Section(parse_mirrored),
    Step::Section(parse_sanctified),
    Step::Section(parse_sentinel_charge),
    Step::Section(parse_logbook_area),
    Step::Section(parse_logbook_area),
    Step::Section(parse_logbook_area),
    Step::Section(parse_modifiers), // enchant
    Step::Section(parse_modifiers), // augment
    Step::Section(parse_modifiers), // implicit
    Step::Section(parse_modifiers), // grant skill
    Step::Section(parse_modifiers), // explicit
    Step::Virtual(transform_to_legacy_modifiers),
    Step::Virtual(parse_fractured),
    Step::Virtual(parse_blighted_map),
    Step::Virtual(apply_augment_sockets),
    Step::Virtual(apply_elemental_added),
    Step::Virtual(pick_correct_variant),
    Step::Virtual(calc_base_percentile),
];

/// `(lang, displayLang, rarityLine)`
const LANGUAGE_DETECTOR: &[(&str, &str, &str)] = &[
    ("en", "English", "Rarity: "),
    ("ru", "Русский", "Редкость: "),
    ("fr", "Français", "Rareté: "),
    ("de", "Deutsch", "Seltenheit: "),
    ("pt", "Português (Brasil)", "Raridade: "),
    ("es", "Español", "Rareza: "),
    ("th", "ไทย", "Rarity: "),
    ("ko", "한국어", "아이템 희귀도: "),
    ("cmn-Hant", "正體中文", "稀有度: "),
    ("cmn-Hans", "普通话", "Rarity: "),
    ("ja", "日本語", "レアリティ: "),
];

/// `parseClipboard`: the item, or the original's error message.
pub fn parse_clipboard(data: &Data, config: &Value, clipboard: &str) -> Result<ParsedItem, String> {
    let ctx = Ctx { data, config };
    match parse_inner(&ctx, clipboard) {
        Ok(result) => result,
        // the original catches everything thrown while parsing
        Err(Thrown) => Err("item.parse_error".to_string()),
    }
}

fn parse_inner(ctx: &Ctx, clipboard: &str) -> R<Result<ParsedItem, String>> {
    let s = &ctx.data.strings;
    let mut sections = item_text_to_sections(clipboard);

    let first = sections.first().ok_or(Thrown)?;
    if first.get(2).map(String::as_str) == Some(s.s("CANNOT_USE_ITEM")) {
        let mut head = sections.remove(0);
        head.pop();
        let second = sections.first_mut().ok_or(Thrown)?;
        head.append(second);
        *second = head;
    }
    let mut item = match parse_name_plate(ctx, &sections[0])? {
        Ok(item) => item,
        Err(message) => return Ok(Err(message)),
    };
    sections.remove(0);
    item.raw_text = clipboard.to_string();

    // each section can be parsed at most by one parser
    // and each parser can only be used to parse one section
    for step in PARSERS {
        match step {
            Step::Virtual(parser) => {
                if let Some(message) = parser(ctx, &mut item)? {
                    return Ok(Err(message));
                }
            }
            Step::Section(parser) => {
                let mut parsed = None;
                for (index, section) in sections.iter().enumerate() {
                    match parser(ctx, section, &mut item)? {
                        Sec::Parsed => {
                            parsed = Some(index);
                            break;
                        }
                        Sec::ParserSkipped => break,
                        Sec::Skipped => {}
                    }
                }
                if let Some(index) = parsed {
                    sections.remove(index);
                }
            }
        }
    }
    Ok(Ok(item))
}

/// `itemTextToSections`
pub fn item_text_to_sections(text: &str) -> Vec<Vec<String>> {
    // gem icons representation in copied text
    let text = text.replace('\u{200b}', "");
    let mut lines: Vec<&str> = text.split('\n').collect();
    let count = lines.len();
    for line in lines.iter_mut().take(count - 1) {
        // the separator is /\r?\n/
        *line = line.strip_suffix('\r').unwrap_or(line);
    }
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let mut sections: Vec<Vec<String>> = vec![Vec::new()];
    for line in lines {
        if line != "--------" {
            sections
                .last_mut()
                .expect("one section")
                .push(line.to_string());
        } else {
            sections.push(Vec::new());
        }
    }
    sections.retain(|section| !section.is_empty());
    sections
}

static MARKUP_SET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<<set:[^\n\r\x{2028}\x{2029}]+?>>").expect("regex"));
static MARKUP_IF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"<(if:[^\n\r\x{2028}\x{2029}]+?|elif:[^\n\r\x{2028}\x{2029}]+?|else)>\{([^\n\r\x{2028}\x{2029}]+?)\}",
    )
    .expect("regex")
});

/// `markupConditionParser`: ignores `<<set:__>>`, takes the first `<if:__>{...}`.
pub fn markup_condition_parser(text: &str) -> String {
    let text = MARKUP_SET.replace_all(text, "");
    MARKUP_IF
        .replace_all(&text, |caps: &Captures| {
            let kind = caps.get(1).map_or("", |m| m.as_str());
            if kind.starts_with("if:") {
                caps.get(2).map_or("", |m| m.as_str()).to_string()
            } else {
                String::new()
            }
        })
        .into_owned()
}

fn is_item_missing_item_class(ctx: &Ctx, section: &[String]) -> bool {
    if section.len() > 3 || section.len() < 2 {
        return false;
    }
    section[0].starts_with(ctx.data.strings.s("RARITY"))
}

fn parse_name_plate(ctx: &Ctx, section: &[String]) -> R<Result<ParsedItem, String>> {
    let s = &ctx.data.strings;
    let mut section: std::collections::VecDeque<String> = section.iter().cloned().collect();
    let mut line = section.pop_front();
    let mut missing_item_class = false;

    if !line
        .as_deref()
        .is_some_and(|l| l.starts_with(s.s("ITEM_CLASS")))
    {
        // HACK: Meta skill gems
        let mut restored = false;
        if let Some(l) = line.as_deref().filter(|l| !l.is_empty()) {
            section.push_front(l.to_string());
            restored = true;
        }
        let as_slice: Vec<String> = section.iter().cloned().collect();
        if restored && is_item_missing_item_class(ctx, &as_slice) {
            missing_item_class = true;
        } else {
            // figure out if this was an issue with wrong language, or a bug
            let second = section.get(1).ok_or(Thrown)?;
            let lang_found = LANGUAGE_DETECTOR
                .iter()
                .find(|(_, _, rarity_line)| second.starts_with(rarity_line));
            if let Some((_, display_lang, _)) = lang_found {
                let language = ctx.config.get("language").and_then(Value::as_str);
                let (_, current, _) = LANGUAGE_DETECTOR
                    .iter()
                    .find(|(lang, _, _)| Some(*lang) == language)
                    .ok_or(Thrown)?;
                return Ok(Err(format!("item.wrong_language|{display_lang}|{current}")));
            }
            return Ok(Err("item.parse_error".to_string()));
        }
    }

    line = section.pop_front();
    let mut rarity_text: Option<String> = None;
    if let Some(rest) = line.as_deref().and_then(|l| l.strip_prefix(s.s("RARITY"))) {
        rarity_text = Some(rest.to_string());
        line = section.pop_front();
    }

    let name = match line {
        Some(line) => markup_condition_parser(&line),
        None => return Ok(Err("item.parse_error".to_string())),
    };

    // `line && markupConditionParser(line)`
    let base_type = section.pop_front().map(|line| {
        if line.is_empty() {
            line
        } else {
            markup_condition_parser(&line)
        }
    });

    let mut item = ParsedItem {
        rarity: None,
        category: None,
        name,
        base_type,
        is_unidentified: false,
        new_mods: Vec::new(),
        stats_by_type: Vec::new(),
        unknown_modifiers: Vec::new(),
        influences: Vec::new(),
        info_variants: Vec::new(),
        info_index: 0,
        raw_text: String::new(),
        props: IndexMap::new(),
    };

    if let Some(rarity_text) = rarity_text.as_deref() {
        if rarity_text == s.s("RARITY_CURRENCY") {
            item.category = Some(CAT_CURRENCY.to_string());
        } else if rarity_text == s.s("RARITY_DIVCARD") {
            item.category = Some(CAT_DIVINATION_CARD.to_string());
        } else if rarity_text == s.s("RARITY_GEM") {
            item.category = Some(CAT_GEM.to_string());
        } else if rarity_text == s.s("RARITY_NORMAL") || rarity_text == s.s("RARITY_QUEST") {
            item.rarity = Some(RARITY_NORMAL);
        } else if rarity_text == s.s("RARITY_MAGIC") {
            item.rarity = Some(RARITY_MAGIC);
        } else if rarity_text == s.s("RARITY_RARE") {
            item.rarity = Some(RARITY_RARE);
        } else if rarity_text == s.s("RARITY_UNIQUE") {
            item.rarity = Some(RARITY_UNIQUE);
        }
    }

    if missing_item_class {
        item.category = Some(CAT_GEM.to_string());
    }

    Ok(Ok(item))
}

fn category_is(item: &ParsedItem, category: &str) -> bool {
    item.category.as_deref() == Some(category)
}

/// `item.category && GEM.has(item.category)`
fn category_is_gem(item: &ParsedItem) -> bool {
    item.category.as_deref().is_some_and(is_gem)
}

/// `magicBasetype`: the longest known base type inside a magic item's name.
fn magic_basetype(ctx: &Ctx, name: &str) -> R<Option<String>> {
    let data = ctx.data;
    let mut separator = " ";
    if ctx.config.get("language").and_then(Value::as_str) == Some("cmn-Hant") {
        separator = if name.chars().any(|c| ('\u{4e00}'..='\u{9fa5}').contains(&c)) {
            ""
        } else {
            " "
        };
    }
    let words: Vec<String> = if separator.is_empty() {
        name.chars().map(String::from).collect()
    } else {
        name.split(separator).map(str::to_string).collect()
    };

    struct Candidate {
        name: String,
        trade_item: bool,
    }
    let mut result: Vec<Candidate> = Vec::new();
    for start in 0..words.len() {
        for end in start..words.len() {
            let candidate = words[start..=end].join(separator);
            // BUG[UPSTREAM]: https://www.pathofexile.com/forum/view-thread/3913283
            let found = data
                .item_by_ref("ITEM", &candidate)
                .or_else(|| data.item_by_translated("ITEM", &candidate));
            if let Some(found) = found {
                // an empty list (hash collision) makes the original throw here
                let first = found.first().ok_or(Thrown)?;
                if first.get("craftable").is_some_and(js::truthy) {
                    result.push(Candidate {
                        name: candidate,
                        trade_item: false,
                    });
                }
                continue;
            }
            let query = TradeItemQuery {
                name: Some(&candidate),
                ..Default::default()
            };
            if data.trade_item_by_ref(&query, true).is_some() {
                result.push(Candidate {
                    name: candidate,
                    trade_item: true,
                });
            }
        }
    }
    let weight =
        |c: &Candidate| js::utf16_len(&c.name) as i64 + if c.trade_item { 0 } else { 100_000 };
    result.sort_by_key(|c| std::cmp::Reverse(weight(c)));
    Ok(result.into_iter().next().map(|c| c.name))
}

fn normalize_name(ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    let s = &ctx.data.strings;
    let s_ref = &ctx.data.strings_ref;
    if item.rarity == Some(RARITY_MAGIC)
        && let Some(base_type) = magic_basetype(ctx, &item.name)?.filter(|b| !b.is_empty())
    {
        item.name = base_type;
    }

    if item.rarity == Some(RARITY_NORMAL) || item.rarity == Some(RARITY_RARE) {
        let strip = |text: &str| -> Option<Option<String>> {
            for re in [
                s_ref.re("MAP_BLIGHTED"),
                s_ref.re("MAP_BLIGHT_RAVAGED"),
                s.re("MAP_BLIGHTED"),
                s.re("MAP_BLIGHT_RAVAGED"),
            ] {
                if let Some(m) = re.exec(text) {
                    return Some(m.get(1).map(str::to_string));
                }
            }
            None
        };
        match item.base_type.as_deref().filter(|b| !b.is_empty()) {
            Some(base_type) => {
                if let Some(stripped) = strip(base_type) {
                    item.base_type = stripped;
                }
            }
            None => {
                if let Some(stripped) = strip(&item.name) {
                    // a missing group would leave `undefined` here
                    item.name = stripped.ok_or(Thrown)?;
                }
            }
        }
    }

    if category_is(item, CAT_METAMORPH_SAMPLE) {
        for (key, name) in [
            ("METAMORPH_BRAIN", "Metamorph Brain"),
            ("METAMORPH_EYE", "Metamorph Eye"),
            ("METAMORPH_LUNG", "Metamorph Lung"),
            ("METAMORPH_HEART", "Metamorph Heart"),
            ("METAMORPH_LIVER", "Metamorph Liver"),
        ] {
            if s.re(key).test(&item.name) {
                item.name = name.to_string();
                break;
            }
        }
    }
    Ok(None)
}

fn find_in_database(ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    let data = ctx.data;
    let lookup = |by_ref: bool| -> Option<Vec<Value>> {
        let find = |ns: &str, name: &str| {
            if by_ref {
                data.item_by_ref(ns, name)
            } else {
                data.item_by_translated(ns, name)
            }
        };
        let base_or_name = item.base_type.as_deref().unwrap_or(&item.name);
        if category_is(item, CAT_DIVINATION_CARD) {
            find("DIVINATION_CARD", &item.name)
        } else if category_is(item, CAT_CAPTURED_BEAST) {
            find("CAPTURED_BEAST", base_or_name)
        } else if category_is_gem(item) {
            find("GEM", &item.name)
        } else if category_is(item, CAT_METAMORPH_SAMPLE) {
            find("ITEM", &item.name)
        } else if category_is(item, CAT_VOIDSTONE) {
            find("ITEM", "Charged Compass")
        } else if item.rarity == Some(RARITY_UNIQUE) && !item.is_unidentified {
            find("UNIQUE", &item.name)
        } else {
            find("ITEM", base_or_name)
        }
    };
    let non_empty = |info: Option<Vec<Value>>| info.filter(|i| !i.is_empty());

    let mut info = non_empty(lookup(true));
    if info.is_none() {
        // BUG[UPSTREAM]: https://www.pathofexile.com/forum/view-thread/3913283
        info = non_empty(lookup(false));
    }
    if info.is_none() {
        // First attempt to find item in trade items data
        info = non_empty(data.trade_item_by_ref(
            &TradeItemQuery {
                name: Some(&item.name),
                category: item.category.as_deref(),
                rarity: item.rarity,
                base_type: item.base_type.as_deref(),
            },
            false,
        ));
    }
    let Some(mut info) = info else {
        return Ok(Some("item.unknown".to_string()));
    };

    if info[0].get("unique").is_some_and(js::truthy) {
        // `info.unique!.base === item.baseType`, reading through a missing `unique` throws
        let base_of = |i: &Value| -> R<Option<String>> {
            let unique = i.get("unique").filter(|u| js::truthy(u)).ok_or(Thrown)?;
            Ok(unique
                .get("base")
                .and_then(Value::as_str)
                .map(str::to_string))
        };
        let mut unique_info = Vec::new();
        for i in &info {
            if base_of(i)? == item.base_type {
                unique_info.push(i.clone());
            }
        }
        if !unique_info.is_empty() {
            info = unique_info;
        } else if let Some(base_type) = item.base_type.as_deref().filter(|b| !b.is_empty()) {
            let base_info = non_empty(data.item_by_translated("ITEM", base_type));
            if let Some(base_info) = base_info {
                let ref_name = base_info[0]
                    .get("refName")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let mut filtered = Vec::new();
                for i in &info {
                    if base_of(i)? == ref_name {
                        filtered.push(i.clone());
                    }
                }
                info = filtered;
            }
        }
    }
    if info.is_empty() {
        // `item.info` would be undefined, and the next read through it throws
        return Err(Thrown);
    }
    item.info_variants = info;
    // choose 1st variant, correct one will be picked at the end of parsing
    item.info_index = 0;
    // same for every variant
    let craftable = item
        .info()
        .get("craftable")
        .filter(|c| js::truthy(c))
        .cloned();
    let craftable_category = craftable
        .as_ref()
        .and_then(|c| c.get("category"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let no_category = item.category.as_deref().is_none_or(str::is_empty);
    if no_category || craftable_category.as_deref() == Some(CAT_WOMBGIFT) {
        if craftable.is_some() {
            item.category = craftable_category;
        } else if let Some(unique) = item.info().get("unique").filter(|u| js::truthy(u)) {
            let base = unique
                .get("base")
                .and_then(Value::as_str)
                .unwrap_or("undefined");
            let base_info = data.item_by_ref("ITEM", base).ok_or(Thrown)?;
            let base_craftable = base_info
                .first()
                .ok_or(Thrown)?
                .get("craftable")
                .filter(|c| js::truthy(c))
                .ok_or(Thrown)?;
            item.category = base_craftable
                .get("category")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
    }
    Ok(None)
}

fn parse_map(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if let Some(rest) = section[0].strip_prefix(ctx.data.strings.s("MAP_TIER")) {
        item.set_num("mapTier", js::number(rest));
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn parse_waystone(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    let tier = item
        .info()
        .pointer("/map/tier")
        .filter(|t| js::truthy(t))
        .cloned();
    if !section[0].starts_with(s.s("WAYSTONE_REVIVES")) {
        return Ok(Sec::Skipped);
    }
    let Some(tier) = tier else {
        return Ok(Sec::Skipped);
    };
    // we are a map now
    match tier.as_f64() {
        Some(tier) => item.set_num("mapTier", tier),
        None => item.set("mapTier", Prop::Json(tier)),
    }
    for line in section {
        for (prefix, key) in [
            ("WAYSTONE_REVIVES", "mapRevives"),
            ("WAYSTONE_PACK_SIZE", "mapPackSize"),
            ("WAYSTONE_MAGIC_MONSTERS", "mapMagicMonsters"),
            ("WAYSTONE_RARE_MONSTERS", "mapRareMonsters"),
            ("WAYSTONE_DROP_CHANCE", "mapDropChance"),
            ("WAYSTONE_RARITY", "mapItemRarity"),
            ("WAYSTONE_MONSTER_RARITY", "mapMonsterRarity"),
            ("WAYSTONE_EFFECTIVENESS", "mapEffectiveness"),
        ] {
            if let Some(rest) = line.strip_prefix(s.s(prefix)) {
                item.set_num(key, js::parse_int(rest));
                break;
            }
        }
    }
    Ok(Sec::Parsed)
}

fn parse_blighted_map(ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    if !category_is(item, CAT_MAP) {
        return Ok(None);
    }
    let calc = item.stats_by_type.iter().find(|calc| {
        calc.mod_type == MOD_IMPLICIT
            && calc
                .stat_ref()
                .starts_with("Area is infested with Fungal Growths")
    });
    if let Some(calc) = calc {
        let value = calc
            .sources
            .first()
            .and_then(|s| s.contributes.as_ref())
            .ok_or(Thrown)?
            .value;
        let (blighted, base) = if value == 9.0 {
            ("Blight-ravaged", "Blight-ravaged Map")
        } else {
            ("Blighted", "Blighted Map")
        };
        item.set("mapBlighted", Prop::Str(blighted.to_string()));
        let found = ctx.data.item_by_ref("ITEM", base).ok_or(Thrown)?;
        let icon = found.first().ok_or(Thrown)?.get("icon").cloned();
        if let Some(info) = item.info_mut().as_object_mut() {
            match icon {
                Some(icon) => {
                    info.insert("icon".into(), icon);
                }
                // assigning `undefined` keeps the key but JSON drops it
                None => {
                    info.shift_remove("icon");
                }
            }
        }
    }
    Ok(None)
}

fn parse_fractured(_ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    if item
        .new_mods
        .iter()
        .any(|m| m.info.mod_type == MOD_FRACTURED)
    {
        item.set("isFractured", Prop::Bool(true));
    }
    Ok(None)
}

fn pick_correct_variant(_ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    if !item.info().get("disc").is_some_and(js::truthy) {
        return Ok(None);
    }
    let map_tier = item.num("mapTier").unwrap_or(f64::NAN);
    let mut picked = None;
    for (index, variant) in item.info_variants.iter().enumerate() {
        let cond = variant
            .get("disc")
            .filter(|d| js::truthy(d))
            .ok_or(Thrown)?;
        let flag = |key: &str| cond.get(key).is_some_and(js::truthy);
        if flag("propAR") && !item.truthy("armourAR") {
            continue;
        }
        if flag("propEV") && !item.truthy("armourEV") {
            continue;
        }
        if flag("propES") && !item.truthy("armourES") {
            continue;
        }
        let tier = cond.get("mapTier").and_then(Value::as_str);
        if tier == Some("W") && !(f64::NEG_INFINITY..=5.0).contains(&map_tier) {
            continue;
        }
        if tier == Some("Y") && !(6.0..=10.0).contains(&map_tier) {
            continue;
        }
        if tier == Some("R") && !(11.0..=f64::INFINITY).contains(&map_tier) {
            continue;
        }
        let has_stat = |key: &str, mod_type: ModType| -> bool {
            match cond.get(key).filter(|c| js::truthy(c)) {
                None => true,
                Some(c) => {
                    let wanted = c.get("ref").and_then(Value::as_str);
                    item.stats_by_type.iter().any(|calc| {
                        calc.mod_type == mod_type
                            && calc.stat.get("ref").and_then(Value::as_str) == wanted
                            && wanted.is_some()
                    })
                }
            }
        };
        if !has_stat("hasImplicit", MOD_IMPLICIT) {
            continue;
        }
        if !has_stat("hasExplicit", MOD_EXPLICIT) {
            continue;
        }
        if let Some(text) = cond
            .get("sectionText")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            && !item.raw_text.contains(text)
        {
            continue;
        }
        picked = Some(index);
    }
    // it may happen that we don't find correct variant
    // i.e. corrupted implicit on Two-Stone Ring
    if let Some(index) = picked {
        item.info_index = index;
    }
    Ok(None)
}

fn parse_influence(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    if section.len() <= 2 {
        let count_before = item.influences.len();
        for line in section {
            for (key, influence) in [
                ("INFLUENCE_CRUSADER", "Crusader"),
                ("INFLUENCE_ELDER", "Elder"),
                ("INFLUENCE_SHAPER", "Shaper"),
                ("INFLUENCE_HUNTER", "Hunter"),
                ("INFLUENCE_REDEEMER", "Redeemer"),
                ("INFLUENCE_WARLORD", "Warlord"),
            ] {
                if line == s.s(key) {
                    item.influences.push(influence);
                    break;
                }
            }
        }
        if count_before < item.influences.len() {
            return Ok(Sec::Parsed);
        }
    }
    Ok(Sec::Skipped)
}

fn parse_corrupted(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    if js::trim(&section[0]) == s.s("CORRUPTED") {
        item.set("isCorrupted", Prop::Json(Value::Object(Map::new())));
        Ok(Sec::Parsed)
    } else if js::trim(&section[0]) == s.s("DOUBLE_CORRUPTED") {
        let mut twice = Map::new();
        twice.insert("twice".into(), Value::from(true));
        item.set("isCorrupted", Prop::Json(Value::Object(twice)));
        Ok(Sec::Parsed)
    } else if section[0] == s.s("UNMODIFIABLE") {
        item.set("isCorrupted", Prop::Json(Value::Object(Map::new())));
        item.set("isUnmodifiable", Prop::Bool(true));
        Ok(Sec::Parsed)
    } else {
        Ok(Sec::Skipped)
    }
}

fn parse_foil(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if item.rarity != Some(RARITY_UNIQUE) {
        return Ok(Sec::ParserSkipped);
    }
    if section[0] == ctx.data.strings.s("FOIL_UNIQUE") {
        item.set("isFoil", Prop::Bool(true));
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn parse_unidentified(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if let Some(m) = ctx.data.strings.re("UNIDENTIFIED").exec(&section[0]) {
        item.is_unidentified = true;
        if m.named.is_none() {
            return Err(Thrown);
        }
        if let Some(tier) = m.name("tier").filter(|t| !t.is_empty()) {
            item.set_num("unidentifiedTier", js::number(tier));
        }
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn parse_item_level(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    let prefix = if item.ref_name() == "Filled Coffin" {
        s.s("CORPSE_LEVEL")
    } else {
        s.s("ITEM_LEVEL")
    };
    for line in section {
        if let Some(rest) = line.strip_prefix(prefix) {
            item.set_num("itemLevel", js::number(rest));
            return Ok(Sec::Parsed);
        }
    }
    Ok(Sec::Skipped)
}

fn parse_requirements(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    if !section[0].starts_with(s.s("REQUIRES")) {
        return Ok(Sec::Skipped);
    }
    if category_is_gem(item) {
        return Ok(Sec::Skipped);
    }
    // the original throws "Failed to parse requirements"
    let m = s.re("REQUIRES_LINE").exec(&section[0]).ok_or(Thrown)?;
    if m.named.is_none() {
        return Err(Thrown);
    }
    let mut requires = Map::new();
    for key in ["level", "str", "dex", "int"] {
        requires.insert(
            key.into(),
            js::num(js::parse_int(m.name(key).unwrap_or("0"))),
        );
    }
    item.set("requires", Prop::Json(Value::Object(requires)));
    Ok(Sec::Parsed)
}

fn parse_talisman_tier(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if let Some(rest) = section[0].strip_prefix(ctx.data.strings.s("TALISMAN_TIER")) {
        item.set_num("talismanTier", js::number(rest));
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn parse_gem(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let is_gem_or_meta = category_is(item, CAT_GEM) || category_is(item, CAT_META_GEM);
    if !is_gem_or_meta && !category_is(item, CAT_UNCUT_GEM) {
        return Ok(Sec::ParserSkipped);
    }
    let line_number = if is_gem_or_meta { 1 } else { 0 };
    if let Some(rest) = section
        .get(line_number)
        .and_then(|l| l.strip_prefix(ctx.data.strings.s("GEM_LEVEL")))
    {
        // "Level: 20 (Max)"
        item.set_num("gemLevel", js::parse_int(rest));
        parse_quality_nested(ctx, section, item)?;
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn parse_stack_size(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if item.rarity != Some(RARITY_NORMAL)
        && !category_is(item, CAT_CURRENCY)
        && !category_is(item, CAT_DIVINATION_CARD)
        && !category_is(item, CAT_MAP_FRAGMENT)
    {
        return Ok(Sec::ParserSkipped);
    }
    if let Some(rest) = section[0].strip_prefix(ctx.data.strings.s("STACK_SIZE")) {
        // Portal Scroll "Stack Size: 2[localized separator]448/40"
        let digits: String = rest
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '/')
            .collect();
        let parts: Vec<f64> = digits.split('/').map(js::number).collect();
        if item.ref_name() != "Idol of Estazunti" {
            let mut stack = Map::new();
            stack.insert("value".into(), js::num(parts[0]));
            if let Some(max) = parts.get(1) {
                stack.insert("max".into(), js::num(*max));
            }
            item.set("stackSize", Prop::Json(Value::Object(stack)));
        }
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn parse_augment_sockets(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let category_max = get_max_sockets(item);
    if category_max == 0 {
        return Ok(Sec::ParserSkipped);
    }
    if let Some(rest) = section[0].strip_prefix(ctx.data.strings.s("SOCKETS")) {
        let current = js::trim_end(rest).matches('S').count() as i64;
        let slots = if !item.is_modifiable() {
            current
        } else {
            category_max.max(current)
        };
        item.set(
            "augmentSockets",
            Prop::Sockets(AugmentSockets {
                empty: 0,
                current,
                available: current,
                normal: category_max,
                augments: vec![None; slots as usize],
            }),
        );
        return Ok(Sec::Parsed);
    }
    // don't have any....possibly "yet"....
    if item.is_modifiable() {
        item.set(
            "augmentSockets",
            Prop::Sockets(AugmentSockets {
                empty: category_max,
                current: 0,
                available: 0,
                normal: category_max,
                augments: vec![None; category_max as usize],
            }),
        );
    }
    Ok(Sec::Skipped)
}

fn parse_sockets(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if !category_is_gem(item) {
        return Ok(Sec::Skipped);
    }
    if let Some(rest) = section[0].strip_prefix(ctx.data.strings.s("SOCKETS")) {
        // every UTF-16 unit that is not a space or a hyphen becomes "#"
        let mut sockets = String::new();
        for c in js::trim_end(rest).chars() {
            if c == ' ' || c == '-' {
                sockets.push(c);
            } else {
                for _ in 0..c.len_utf16() {
                    sockets.push('#');
                }
            }
        }
        let mut gem_sockets = Map::new();
        gem_sockets.insert("number".into(), Value::from(sockets.matches('#').count()));
        gem_sockets.insert("white".into(), Value::from(sockets.matches('W').count()));
        if sockets == "#-#-#-#-#-#" {
            gem_sockets.insert("linked".into(), Value::from(6));
        } else if sockets == "# #-#-#-#-#" || sockets == "#-#-#-#-# #" || sockets == "#-#-#-#-#" {
            gem_sockets.insert("linked".into(), Value::from(5));
        }
        item.set("gemSockets", Prop::Json(Value::Object(gem_sockets)));
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn parse_quality_nested(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<()> {
    let data = ctx.data;
    for line in section {
        let Some(rest) = line.strip_prefix(data.strings.s("QUALITY")) else {
            continue;
        };
        // "Quality: +20% (augmented)"
        item.set_num("quality", js::parse_int(rest));

        let is_jewel = category_is(item, CAT_JEWEL);
        if category_is(item, CAT_RING) || category_is(item, CAT_AMULET) || is_jewel {
            let catalysts = if is_jewel {
                &data.catalysts_refined
            } else {
                &data.catalysts_normal
            };
            for catalyst in catalysts {
                let kind = catalyst.pointer("/tags/1").and_then(Value::as_str);
                // iterating a missing entry throws in the original
                let tags = data
                    .catalyst_to_tag
                    .get(kind.unwrap_or("undefined"))
                    .ok_or(Thrown)?;
                for tag in tags {
                    if line.contains(tag.as_str()) {
                        match kind {
                            Some(kind) => item.set("qualityType", Prop::Str(kind.to_string())),
                            None => item.set("qualityType", Prop::Undefined),
                        }
                        return Ok(());
                    }
                }
            }
        }
        return Ok(());
    }
    Ok(())
}

fn parse_armour(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    let mut is_parsed = Sec::Skipped;
    for line in section {
        for (prefix, key) in [
            ("ARMOUR", "armourAR"),
            ("EVASION", "armourEV"),
            ("ENERGY_SHIELD", "armourES"),
            ("BLOCK_CHANCE", "armourBLOCK"),
            ("RUNIC_WARD", "armourRW"),
        ] {
            if let Some(rest) = line.strip_prefix(s.s(prefix)) {
                item.set_num(key, js::parse_int(rest));
                is_parsed = Sec::Parsed;
                break;
            }
        }
    }
    if is_parsed == Sec::Parsed {
        parse_quality_nested(ctx, section, item)?;
    }
    if item.rarity == Some(RARITY_UNIQUE) {
        // undo everything
        for key in [
            "armourAR",
            "armourEV",
            "armourES",
            "armourRW",
            "armourBLOCK",
        ] {
            item.set(key, Prop::Undefined);
        }
    }
    Ok(is_parsed)
}

/// `"10-20"` to the average of its ends, as the weapon lines are read.
fn damage_range(text: &str, hyphen: &str) -> f64 {
    let values: Vec<f64> = text
        .split(hyphen)
        .map(|part| {
            let digits: String = part.chars().filter(char::is_ascii_digit).collect();
            js::parse_int(&digits)
        })
        .collect();
    get_roll_or_minmax_avg(&values)
}

fn damage_sum(text: &str, hyphen: &str) -> f64 {
    text.split(", ")
        .map(|element| damage_range(element, hyphen))
        .fold(0.0, |sum, x| sum + x)
}

fn parse_weapon(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    let hyphen = s.s("HYPHEN");
    let mut is_parsed = Sec::Skipped;

    for line in section {
        if let Some(rest) = line.strip_prefix(s.s("CRIT_CHANCE")) {
            item.set_num("weaponCRIT", js::parse_float(rest));
        } else if let Some(rest) = line.strip_prefix(s.s("ATTACK_SPEED")) {
            item.set_num("weaponAS", js::parse_float(rest));
        } else if let Some(rest) = line.strip_prefix(s.s("PHYSICAL_DAMAGE")) {
            item.set_num("weaponPHYSICAL", damage_range(rest, hyphen));
        } else if let Some(rest) = line.strip_prefix(s.s("ELEMENTAL_DAMAGE")) {
            item.set_num("weaponELEMENTAL", damage_sum(rest, hyphen));
        } else if let Some(rest) = line
            .strip_prefix(s.s("FIRE_DAMAGE"))
            .or_else(|| line.strip_prefix(s.s("COLD_DAMAGE")))
            .or_else(|| line.strip_prefix(s.s("LIGHTNING_DAMAGE")))
        {
            let damage = damage_sum(rest, hyphen);
            let total = if item.truthy("weaponELEMENTAL") {
                damage + item.num("weaponELEMENTAL").unwrap_or(f64::NAN)
            } else {
                damage
            };
            item.set_num("weaponELEMENTAL", total);
        } else if let Some(rest) = line.strip_prefix(s.s("RELOAD_SPEED")) {
            item.set_num("weaponRELOAD", js::parse_float(rest));
        } else if let Some(rest) = line.strip_prefix(s.s("BASE_SPIRIT")) {
            item.set_num("weaponSPIRIT", js::parse_int(rest));
        } else {
            continue;
        }
        is_parsed = Sec::Parsed;
    }

    if is_parsed == Sec::Parsed {
        parse_quality_nested(ctx, section, item)?;
    }

    if item.rarity == Some(RARITY_UNIQUE) {
        // undo everything
        for key in [
            "weaponELEMENTAL",
            "weaponAS",
            "weaponPHYSICAL",
            "weaponCOLD",
            "weaponLIGHTNING",
            "weaponFIRE",
            "weaponCRIT",
            "weaponRELOAD",
            "weaponSPIRIT",
        ] {
            item.set(key, Prop::Undefined);
        }
    }
    Ok(is_parsed)
}

fn parse_caster(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if !category_is(item, CAT_WAND)
        && !category_is(item, CAT_SCEPTRE)
        && !category_is(item, CAT_STAFF)
    {
        return Ok(Sec::ParserSkipped);
    }
    if section.len() == 1 && section[0].starts_with(ctx.data.strings.s("QUALITY")) {
        parse_quality_nested(ctx, section, item)?;
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn parse_logbook_area(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if item.ref_name() != "Expedition Logbook" {
        return Ok(Sec::ParserSkipped);
    }
    if section.len() < 3 {
        return Ok(Sec::Skipped);
    }
    // skip Area, parse Faction
    if ctx.data.stat_by_match_str(&section[1]).is_none() {
        return Ok(Sec::Skipped);
    }

    let mut area_mods: Vec<ParsedModifier> = Vec::new();
    let (mod_type, lines) = parse_mod_type(ctx.data, &section[2..]);
    for line in lines {
        let found = try_parse_translation(
            ctx.data,
            &StatString {
                string: line,
                unscalable: false,
            },
            mod_type,
            &ResolveHelpers::default(),
        )?;
        if let Some(found) = found {
            let mut info = ModifierInfo::new(mod_type);
            info.tags_first = true;
            area_mods.push(ParsedModifier {
                info,
                stats: vec![found],
            });
        }
    }

    if !area_mods.is_empty() {
        match item.props.get_mut("logbookAreaMods") {
            Some(Prop::Mods(groups)) => groups.push(area_mods),
            _ => item.set("logbookAreaMods", Prop::Mods(vec![area_mods])),
        }
    }
    Ok(Sec::Parsed)
}

fn has_item_rarity(item: &ParsedItem) -> bool {
    item.rarity.is_some()
}

fn parse_modifiers(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if !has_item_rarity(item) {
        return Ok(Sec::ParserSkipped);
    }
    let grants_skill = ctx.data.strings.s("GRANTS_SKILL");
    let recognized_line = section.iter().find(|line| {
        line.ends_with(ENCHANT_LINE)
            || line.ends_with(AUGMENT_LINE)
            || line.starts_with(grants_skill)
            || is_mod_info_line(line)
    });
    let Some(recognized_line) = recognized_line.filter(|l| !l.is_empty()) else {
        return Ok(Sec::Skipped);
    };

    if is_mod_info_line(recognized_line) {
        for (mod_line, stat_lines) in group_lines_by_mod(section) {
            let (mod_type, lines) = parse_mod_type(ctx.data, &stat_lines);
            let mut mod_info = parse_mod_info_line(ctx.data, &mod_line, mod_type)?;
            if category_is(item, CAT_RELIC) && mod_info.mod_type == MOD_EXPLICIT {
                mod_info.mod_type = MOD_SANCTUM;
            }
            parse_stats_from_mod(ctx, &lines, item, mod_info, None)?;
            if mod_type == MOD_VEILED {
                item.set("isVeiled", Prop::Bool(true));
            }
        }
    } else {
        let (_, lines) = parse_mod_type(ctx.data, section);
        let mod_type = if recognized_line.ends_with(ENCHANT_LINE) {
            MOD_ENCHANT
        } else if recognized_line.starts_with(grants_skill) {
            MOD_SKILL
        } else {
            MOD_AUGMENT
        };
        parse_stats_from_mod(ctx, &lines, item, ModifierInfo::new(mod_type), None)?;
    }
    Ok(Sec::Parsed)
}

/// `EditorItem` as JSON.
fn build_editor_item(augment: &Value, stats: Vec<Value>, existing: bool) -> Value {
    let mut out = Map::new();
    if existing {
        out.insert("existing".into(), Value::from(true));
    }
    for key in ["name", "refName", "icon"] {
        if let Some(v) = augment.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    out.insert(
        "displayString".into(),
        Value::from(zip_hash_and_values(&stats)),
    );
    let socket_bound = stats
        .iter()
        .any(|s| s.get("socketBound").is_some_and(js::truthy));
    out.insert("stats".into(), Value::Array(stats));
    out.insert("baseItem".into(), augment.clone());
    out.insert("socketBound".into(), Value::from(socket_bound));
    Value::Object(out)
}

fn zip_hash_and_values(stats: &[Value]) -> String {
    let values: Vec<Vec<f64>> = stats
        .iter()
        .map(|s| {
            s.get("values")
                .and_then(Value::as_array)
                .map(|v| v.iter().map(|n| n.as_f64().unwrap_or(f64::NAN)).collect())
                .unwrap_or_default()
        })
        .collect();
    // if each value array is not the same, return empty
    if !values
        .iter()
        .all(|v| v.len() == values[0].len() && v.iter().zip(&values[0]).all(|(a, b)| a == b))
    {
        return "ve(shouldn't see this)".to_string();
    }
    let mut value_iter = values.first().cloned().unwrap_or_default().into_iter();
    stats
        .iter()
        .map(|s| {
            let text = s.get("string").and_then(Value::as_str).unwrap_or("");
            let count = text.matches('#').count();
            let to_add: Vec<f64> = (0..count)
                .map(|_| value_iter.next().unwrap_or(0.0))
                .collect();
            replace_hash_with_values(text, &to_add)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `replaceHashWithValues`
pub fn replace_hash_with_values(template: &str, values: &[f64]) -> String {
    let mut result = template.to_string();
    for value in values {
        // Replace the first occurrence of #
        result = result.replacen('#', &js::num_to_string(*value), 1);
    }
    result
}

/// `buildEditorItems`
fn build_editor_items(augments: &[Value], category: &str, existing: bool) -> Vec<Value> {
    augments
        .iter()
        .filter_map(|augment| {
            let effect: Vec<Value> = augment
                .get("augment")?
                .as_array()?
                .iter()
                .filter(|line| {
                    line.get("categories")
                        .and_then(Value::as_array)
                        .is_some_and(|c| c.iter().any(|c| c.as_str() == Some(category)))
                })
                .cloned()
                .collect();
            if effect.is_empty() {
                return None;
            }
            Some(build_editor_item(augment, effect, existing))
        })
        .collect()
}

/// `combinations` of indices, in the original's order.
fn combinations(count: usize) -> Vec<Vec<usize>> {
    let mut acc: Vec<Vec<usize>> = vec![Vec::new()];
    for curr in 0..count {
        let mut next = acc.clone();
        next.extend(acc.iter().map(|a| {
            let mut a = a.clone();
            a.push(curr);
            a
        }));
        acc = next;
    }
    acc
}

fn apply_augment_sockets(ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    // If we have any augment sockets
    if item.augment_sockets().is_some() {
        let augment_stats: Vec<&StatCalculated> = item
            .stats_by_type
            .iter()
            .filter(|calc| calc.mod_type == MOD_AUGMENT)
            .filter(|calc| !calc.stat_ref().starts_with("Bonded"))
            .collect();

        let mut stat_combinations: Vec<Vec<usize>> = combinations(augment_stats.len())
            .into_iter()
            .filter(|f| !f.is_empty())
            .collect();
        stat_combinations.sort_by_key(|c| std::cmp::Reverse(c.len()));

        let mut augs: Vec<Vec<Value>> = Vec::new();
        let mut i = 0;
        while i < stat_combinations.len() {
            let combination = stat_combinations[i].clone();
            let calcs: Vec<&StatCalculated> =
                combination.iter().map(|idx| augment_stats[*idx]).collect();
            let found = determine_augments(ctx, &calcs)?;
            if !found.is_empty() {
                augs.push(found);
                // drop any that we use here
                stat_combinations.retain(|f| !f.iter().any(|s| combination.contains(s)));
                i = 0;
                continue;
            }
            i += 1;
        }

        let category = item.category.clone().unwrap_or_else(|| CAT_UNKNOWN.into());
        let mut augments: Vec<Option<Value>> = augs
            .iter()
            .flat_map(|group| build_editor_items(group, &category, true))
            .map(Some)
            .collect();

        let corrupted = item.truthy("isCorrupted");
        let sockets = item.augment_sockets_mut().expect("checked above");
        let most = sockets.current.max(sockets.normal);
        if (augments.len() as i64) < most {
            // have possible empty sockets
            let empty = if corrupted {
                sockets.current - augments.len() as i64
            } else {
                most - augments.len() as i64
            };
            for _ in 0..empty.max(0) {
                augments.push(None);
            }
        }

        // set all the stuff
        sockets.empty = augments.iter().filter(|a| a.is_none()).count() as i64;
        sockets.available = augments
            .iter()
            .filter(|a| match a {
                None => true,
                Some(a) => !a.get("socketBound").is_some_and(js::truthy),
            })
            .count() as i64;
        sockets.augments = augments;
    }

    let Some(sockets) = item.augment_sockets() else {
        return Ok(None);
    };
    if (sockets.empty == sockets.normal
        || (sockets.empty == sockets.current && sockets.current > sockets.normal))
        && item.rarity != Some(RARITY_UNIQUE)
    {
        // fill sockets, if all are empty && if chosen
        let augment_bases = get_saved_augments(ctx, item)?;
        let category = item.category.clone().unwrap_or_else(|| CAT_UNKNOWN.into());
        // `None` is null, `Some(None)` is undefined (the augment does nothing on this item)
        let editor_items: Vec<Option<Option<Value>>> = augment_bases
            .iter()
            .map(|base| {
                base.as_ref().map(|base| {
                    build_editor_items(std::slice::from_ref(base), &category, false)
                        .into_iter()
                        .next()
                })
            })
            .collect();
        if editor_items.is_empty() || editor_items.iter().all(Option::is_none) {
            return Ok(None);
        }
        // fill the correct number of sockets; every looked-up base is its own object
        let objects = augment_bases.iter().filter(|b| b.is_some()).count();
        let nulls = augment_bases.len() - objects;
        let all_same_augment = (objects == 1 && nulls == 0) || objects == 0;
        let count_to_apply = if item.is_modifiable() && sockets.normal > sockets.current {
            sockets.normal
        } else {
            sockets.current
        };

        if all_same_augment {
            let augment = editor_items[0].clone().flatten();
            for i in 0..count_to_apply {
                use_augment(ctx, item, augment.clone(), i as usize)?;
            }
        } else {
            for i in 0..count_to_apply {
                let Some(Some(Some(augment))) = editor_items.get(i as usize) else {
                    continue;
                };
                use_augment(ctx, item, Some(augment.clone()), i as usize)?;
            }
        }
    }
    Ok(None)
}

/// `getSavedAugments`: the augments the user wants assumed in empty sockets.
fn get_saved_augments(ctx: &Ctx, item: &ParsedItem) -> R<Vec<Option<Value>>> {
    if item.augment_sockets().is_none() {
        return Ok(Vec::new());
    }
    let widget = ctx
        .config
        .get("widgets")
        .and_then(Value::as_array)
        .ok_or(Thrown)?
        .iter()
        .find(|w| w.get("wmType").and_then(Value::as_str) == Some("price-check"))
        .ok_or(Thrown)?;
    let lookup = widget
        .get("savedAugments")
        .filter(|l| !l.is_null())
        .ok_or(Thrown)?;
    let list = |key: &str| {
        lookup
            .get(key)
            .and_then(Value::as_array)
            .filter(|l| !l.is_empty())
    };
    let category = item.category.as_deref().filter(|c| !c.is_empty());

    let ref_names = if let Some(l) = category.and_then(list) {
        Some(l)
    } else if let Some(l) =
        list("martialWeapon").filter(|_| category.is_some_and(is_martial_weapon))
    {
        Some(l)
    } else if let Some(l) =
        list("casterWeapon").filter(|_| matches!(category, Some(CAT_WAND) | Some(CAT_STAFF)))
    {
        Some(l)
    } else if let Some(l) = list("armour").filter(|_| category.is_some_and(is_armour)) {
        Some(l)
    } else {
        list("all")
    };

    Ok(ref_names
        .map(|names| {
            names
                .iter()
                .map(|ref_name| {
                    let ref_name = ref_name.as_str().filter(|r| !r.is_empty())?;
                    ctx.data
                        .item_by_ref("ITEM", ref_name)
                        .and_then(|found| found.into_iter().next())
                })
                .collect()
        })
        .unwrap_or_default())
}

/// `useAugment`: puts an augment into a socket and recalculates the item.
fn use_augment(ctx: &Ctx, item: &mut ParsedItem, augment: Option<Value>, index: usize) -> R<()> {
    if item
        .augment_sockets()
        .is_none_or(|sockets| sockets.augments.len() < index)
    {
        return Err(Thrown);
    }
    // deep copy
    let old_item = item.clone();

    // remove old augment stats from item
    item.new_mods
        .retain(|m| !is_internal_augment_type(m.info.mod_type));
    item.stats_by_type
        .retain(|s| !is_internal_augment_type(s.mod_type));

    // add augment
    let sockets = item.augment_sockets_mut().expect("checked above");
    if index == sockets.augments.len() {
        sockets.augments.push(augment);
    } else {
        sockets.augments[index] = augment;
    }
    // add augment stat to item
    let augments = sockets.augments.clone();
    for this_augment in augments.iter().flatten() {
        // need to keep pre-existing ones marked as non-added
        let existing = this_augment.get("existing").is_some_and(js::truthy);
        let mod_info = ModifierInfo::new(if existing {
            MOD_AUGMENT
        } else {
            MOD_ADDED_AUGMENT
        });
        let lines: Vec<String> = this_augment
            .get("displayString")
            .and_then(Value::as_str)
            .ok_or(Thrown)?
            .split('\n')
            .map(str::to_string)
            .collect();
        let base_item = if existing {
            None
        } else {
            this_augment.get("baseItem")
        };
        parse_stats_from_mod(ctx, &lines, item, mod_info, base_item)?;
    }
    item.stats_by_type = sum_stats_by_mod_type(&item.new_mods);

    recalculate_item_properties(item, &old_item)
}

const QUALITY_ARMOUR: (&[&str], &[&str]) = (
    &["# to Armour"],
    &[
        "#% increased Armour",
        "#% increased Armour and Energy Shield",
        "#% increased Armour and Evasion",
        "#% increased Armour, Evasion and Energy Shield",
    ],
);
const QUALITY_EVASION: (&[&str], &[&str]) = (
    &["# to Evasion Rating"],
    &[
        "#% increased Evasion Rating",
        "#% increased Armour and Evasion",
        "#% increased Evasion and Energy Shield",
        "#% increased Armour, Evasion and Energy Shield",
    ],
);
const QUALITY_ENERGY_SHIELD: (&[&str], &[&str]) = (
    &["# to maximum Energy Shield"],
    &[
        "#% increased Energy Shield",
        "#% increased Armour and Energy Shield",
        "#% increased Evasion and Energy Shield",
        "#% increased Armour, Evasion and Energy Shield",
    ],
);
const QUALITY_PHYSICAL_DAMAGE: (&[&str], &[&str]) = (
    &["Adds # to # Physical Damage"],
    &["#% increased Physical Damage"],
);
const QUALITY_WARD: (&[&str], &[&str]) =
    (&["# to maximum Runic Ward"], &["#% increased Runic Ward"]);
const OTHER_ATTACK_SPEED: (&[&str], &[&str]) = (&[], &["#% increased Attack Speed"]);
const OTHER_FIRE_DAMAGE: (&[&str], &[&str]) = (&["Adds # to # Fire Damage"], &[]);
const OTHER_COLD_DAMAGE: (&[&str], &[&str]) = (&["Adds # to # Cold Damage"], &[]);
const OTHER_LIGHTNING_DAMAGE: (&[&str], &[&str]) = (&["Adds # to # Lightning Damage"], &[]);
const OTHER_ELEMENTAL_DAMAGE: (&[&str], &[&str]) = (
    &[
        "Adds # to # Fire Damage",
        "Adds # to # Cold Damage",
        "Adds # to # Lightning Damage",
    ],
    &[],
);
const OTHER_CRIT_CHANCE: (&[&str], &[&str]) = (
    &["#% to Critical Hit Chance"],
    &["#% increased Critical Hit Chance"],
);
const OTHER_SPIRIT: (&[&str], &[&str]) = (&["# to Spirit"], &["#% increased Spirit"]);
const OTHER_BLOCK: (&[&str], &[&str]) = (&[], &["#% increased Block chance"]);

/// `calcPropBase`: `(incr.value, flat.value)`.
fn calc_prop_base(stat_refs: (&[&str], &[&str]), item: &ParsedItem) -> R<(f64, f64)> {
    let mut incr = 0.0;
    let mut flat = 0.0;
    for calc in &item.stats_by_type {
        let stat_ref = calc.stat_ref();
        let total = if stat_refs.0.contains(&stat_ref) {
            &mut flat
        } else if stat_refs.1.contains(&stat_ref) {
            &mut incr
        } else {
            continue;
        };
        // a lone source without a roll makes the original throw
        let roll = stat_sources_total(&calc.sources).ok_or(Thrown)?;
        *total += roll.value;
    }
    Ok((incr, flat))
}

/// `calcFlat` (not inverted)
fn calc_flat(total: f64, incr_pct: f64, more_pct: f64) -> f64 {
    total / (1.0 + more_pct / 100.0) / (1.0 + incr_pct / 100.0)
}

/// `calcIncreased` (not inverted)
fn calc_increased(flat: f64, incr_pct: f64, more_pct: f64) -> f64 {
    flat * (1.0 + incr_pct / 100.0) * (1.0 + more_pct / 100.0)
}

/// A number of the JSON copy the original makes of the old item: `value ?? 0`,
/// where `NaN` has become `null`.
fn copied_or_zero(item: &ParsedItem, key: &str) -> f64 {
    item.num(key).filter(|v| v.is_finite()).unwrap_or(0.0)
}

fn recalculate_property(
    new_item: &mut ParsedItem,
    old_item: &ParsedItem,
    key: &'static str,
    stat_refs: (&[&str], &[&str]),
    use_quality: bool,
) -> R<()> {
    // calcBase
    let (incr, flat) = calc_prop_base(stat_refs, old_item)?;
    let old_quality = if use_quality {
        copied_or_zero(old_item, "quality")
    } else {
        0.0
    };
    let base = calc_flat(copied_or_zero(old_item, key), incr, old_quality) - flat;
    // calcTotal
    let (incr, flat) = calc_prop_base(stat_refs, new_item)?;
    let quality = if use_quality {
        new_item.num("quality").unwrap_or(0.0)
    } else {
        0.0
    };
    new_item.set_num(key, calc_increased(base + flat, incr, quality));
    Ok(())
}

/// `recalculateItemProperties`
fn recalculate_item_properties(new_item: &mut ParsedItem, old_item: &ParsedItem) -> R<()> {
    let Some(category) = new_item.category.clone().filter(|c| !c.is_empty()) else {
        return Ok(());
    };
    if new_item.category != old_item.category {
        return Ok(());
    }
    if is_armour(&category) {
        for (key, refs) in [
            ("armourAR", QUALITY_ARMOUR),
            ("armourEV", QUALITY_EVASION),
            ("armourES", QUALITY_ENERGY_SHIELD),
            ("armourRW", QUALITY_WARD),
            ("armourBLOCK", OTHER_BLOCK),
        ] {
            if new_item.truthy(key) {
                recalculate_property(new_item, old_item, key, refs, true)?;
            }
        }
    }
    if is_weapon(&category) {
        for (key, refs, use_quality) in [
            ("weaponPHYSICAL", QUALITY_PHYSICAL_DAMAGE, true),
            ("weaponAS", OTHER_ATTACK_SPEED, false),
            ("weaponFIRE", OTHER_FIRE_DAMAGE, false),
            ("weaponCOLD", OTHER_COLD_DAMAGE, false),
            ("weaponLIGHTNING", OTHER_LIGHTNING_DAMAGE, false),
            ("weaponELEMENTAL", OTHER_ELEMENTAL_DAMAGE, false),
            ("weaponCRIT", OTHER_CRIT_CHANCE, true),
            ("weaponSPIRIT", OTHER_SPIRIT, true),
        ] {
            recalculate_property(new_item, old_item, key, refs, use_quality)?;
        }
    }
    Ok(())
}

fn parse_single_line_flag(
    section: &[String],
    item: &mut ParsedItem,
    text: &str,
    key: &'static str,
) -> Sec {
    if section.len() == 1 && section[0] == text {
        item.set(key, Prop::Bool(true));
        return Sec::Parsed;
    }
    Sec::Skipped
}

fn parse_mirrored(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    Ok(parse_single_line_flag(
        section,
        item,
        ctx.data.strings.s("MIRRORED"),
        "isMirrored",
    ))
}

fn parse_sanctified(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    Ok(parse_single_line_flag(
        section,
        item,
        ctx.data.strings.s("SANCTIFIED"),
        "isSanctified",
    ))
}

fn parse_flask(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    // the purpose of this parser is to "consume" flask buffs
    // so they are not recognized as modifiers
    let charges = ctx.data.strings.re("FLASK_CHARGES");
    let is_parsed = if section.iter().any(|line| charges.test(line)) {
        Sec::Parsed
    } else {
        Sec::Skipped
    };
    // `if (isParsed)` is always true in the original: it holds a non-empty string
    parse_quality_nested(ctx, section, item)?;
    Ok(is_parsed)
}

fn parse_jewelery(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if !category_is(item, CAT_AMULET)
        && !category_is(item, CAT_RING)
        && !category_is(item, CAT_BELT)
    {
        return Ok(Sec::ParserSkipped);
    }
    // `QUALITY.substring(0, QUALITY.indexOf(":"))`, empty when there is no colon
    let quality = ctx.data.strings.s("QUALITY");
    let prefix = quality.find(':').map_or("", |at| &quality[..at]);
    if section.iter().any(|line| line.starts_with(prefix)) {
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn consume_section_with(section: &[String], prefix: &str) -> Sec {
    if section.iter().any(|line| line.starts_with(prefix)) {
        Sec::Parsed
    } else {
        Sec::Skipped
    }
}

fn parse_charm_slots(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    // the purpose of this parser is to "consume" charm slot 1 sections
    // so they are not recognized as modifiers
    if !category_is(item, CAT_BELT) {
        return Ok(Sec::ParserSkipped);
    }
    Ok(consume_section_with(
        section,
        ctx.data.strings.s("CHARM_SLOTS"),
    ))
}

fn parse_spirit(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    // the purpose of this parser is to "consume" Spirit: 100 sections
    // so they are not recognized as modifiers
    if !category_is(item, CAT_SCEPTRE) {
        return Ok(Sec::ParserSkipped);
    }
    Ok(consume_section_with(
        section,
        ctx.data.strings.s("BASE_SPIRIT"),
    ))
}

fn parse_price_note(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    for line in section {
        if let Some(rest) = line.strip_prefix(ctx.data.strings.s("PRICE_NOTE")) {
            item.set("note", Prop::Str(rest.to_string()));
            return Ok(Sec::Parsed);
        }
    }
    Ok(Sec::Skipped)
}

fn parse_timelost_radius(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if !category_is(item, CAT_JEWEL) {
        return Ok(Sec::ParserSkipped);
    }
    Ok(consume_section_with(
        section,
        ctx.data.strings.s("TIMELESS_RADIUS"),
    ))
}

fn parse_sentinel_charge(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if !category_is(item, CAT_SENTINEL) {
        return Ok(Sec::ParserSkipped);
    }
    if section.len() == 1
        && let Some(rest) = section[0].strip_prefix(ctx.data.strings.s("SENTINEL_CHARGE"))
    {
        item.set_num("sentinelCharge", js::parse_int(rest));
        return Ok(Sec::Parsed);
    }
    Ok(Sec::Skipped)
}

fn parse_synthesised(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    if section.len() != 1 || section[0] != s.s("SECTION_SYNTHESISED") {
        return Ok(Sec::Skipped);
    }
    item.set("isSynthesised", Prop::Bool(true));
    let strip = |text: &str| -> R<Option<String>> {
        let mut m = ctx.data.strings_ref.re("ITEM_SYNTHESISED").exec(text);
        if m.as_ref().is_none_or(|m| m.groups.len() < 2) {
            m = s.re("ITEM_SYNTHESISED").exec(text);
        }
        Ok(m.ok_or(Thrown)?.get(1).map(str::to_string))
    };
    match item.base_type.as_deref().filter(|b| !b.is_empty()) {
        Some(base_type) => item.base_type = strip(base_type)?,
        None => item.name = strip(&item.name)?.ok_or(Thrown)?,
    }
    Ok(Sec::Parsed)
}

fn is_normal_or_unidentified(item: &ParsedItem) -> bool {
    item.rarity == Some(RARITY_NORMAL) || (item.rarity.is_some() && item.is_unidentified)
}

fn strip_name_prefix(ctx: &Ctx, item: &mut ParsedItem, key: &str) -> R<()> {
    if is_normal_or_unidentified(item) {
        let m = ctx
            .data
            .strings_ref
            .re(key)
            .exec(&item.name)
            .or_else(|| ctx.data.strings.re(key).exec(&item.name));
        if let Some(m) = m {
            item.name = m.get(1).ok_or(Thrown)?.to_string();
        }
    }
    Ok(())
}

fn parse_superior(ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    strip_name_prefix(ctx, item, "ITEM_SUPERIOR")?;
    Ok(None)
}

fn parse_exceptional(ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    strip_name_prefix(ctx, item, "ITEM_EXCEPTIONAL")?;
    Ok(None)
}

fn parse_category_by_help_text(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    let category = if section[0] == s.s("BEAST_HELP") {
        CAT_CAPTURED_BEAST
    } else if section[0] == s.s("METAMORPH_HELP") {
        CAT_METAMORPH_SAMPLE
    } else if section[0] == s.s("VOIDSTONE_HELP") {
        CAT_VOIDSTONE
    } else {
        return Ok(Sec::Skipped);
    };
    item.category = Some(category.to_string());
    Ok(Sec::Parsed)
}

fn parse_heist_blueprint(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    if !category_is(item, CAT_HEIST_BLUEPRINT) {
        return Ok(Sec::ParserSkipped);
    }
    parse_area_level_nested(ctx, section, item);
    if !item.truthy("areaLevel") {
        return Ok(Sec::Skipped);
    }
    let mut heist = Map::new();
    for line in section {
        if let Some(target) = line.strip_prefix(s.s("HEIST_TARGET")) {
            for (key, value) in [
                ("HEIST_BLUEPRINT_ENCHANTS", "Enchants"),
                ("HEIST_BLUEPRINT_GEMS", "Gems"),
                ("HEIST_BLUEPRINT_REPLICAS", "Replicas"),
                ("HEIST_BLUEPRINT_TRINKETS", "Trinkets"),
            ] {
                if target == s.s(key) {
                    heist.insert("target".into(), Value::from(value));
                    break;
                }
            }
        } else if let Some(rest) = line.strip_prefix(s.s("HEIST_WINGS_REVEALED")) {
            heist.insert("wingsRevealed".into(), js::num(js::parse_int(rest)));
        }
    }
    item.set("heist", Prop::Json(Value::Object(heist)));
    Ok(Sec::Parsed)
}

fn parse_trials(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    let is_ultimatum = item.ref_name() == "Inscribed Ultimatum";
    if item.ref_name() != "Djinn Barya" && !is_ultimatum {
        return Ok(Sec::ParserSkipped);
    }
    parse_area_level_nested(ctx, section, item);
    if !item.truthy("areaLevel") {
        return Ok(Sec::Skipped);
    }
    let mut trials = Map::new();
    for line in section {
        if let Some(rest) = line.strip_prefix(s.s("TRIAL_COUNT")) {
            trials.insert("numberOfTrials".into(), js::num(js::number(rest)));
        } else if is_ultimatum {
            for (key, hint) in [
                ("ULTIMATUM_VICTORIOUS", "Victorious"),
                ("ULTIMATUM_COWARDLY", "Cowardly"),
                ("ULTIMATUM_DEADLY", "Deadly"),
            ] {
                if line.starts_with(s.s(key)) {
                    trials.insert("ultimatumHint".into(), Value::from(hint));
                    break;
                }
            }
        }
    }
    item.set("trials", Prop::Json(Value::Object(trials)));
    Ok(Sec::Parsed)
}

fn parse_area_level_nested(ctx: &Ctx, section: &[String], item: &mut ParsedItem) {
    for line in section {
        if let Some(rest) = line.strip_prefix(ctx.data.strings.s("AREA_LEVEL")) {
            item.set_num("areaLevel", js::number(rest));
            break;
        }
    }
}

fn parse_area_level(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if !matches!(
        item.ref_name(),
        "Chronicle of Atzoatl" | "Expedition Logbook" | "Mirrored Tablet" | "Forbidden Tome"
    ) {
        return Ok(Sec::ParserSkipped);
    }
    parse_area_level_nested(ctx, section, item);
    Ok(if item.truthy("areaLevel") {
        Sec::Parsed
    } else {
        Sec::Skipped
    })
}

fn parse_atzoatl_rooms(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    let s = &ctx.data.strings;
    if item.ref_name() != "Chronicle of Atzoatl" {
        return Ok(Sec::ParserSkipped);
    }
    if section[0] != s.s("INCURSION_OPEN") {
        return Ok(Sec::Skipped);
    }
    // IncursionRoom.Open = 1, Obstructed = 2
    let mut state = 1.0;
    for line in &section[1..] {
        if line == s.s("INCURSION_OBSTRUCTED") {
            state = 2.0;
            continue;
        }
        if let Some((stat, matcher)) = ctx.data.stat_by_match_str(line) {
            let matcher_string = matcher.get("string").and_then(Value::as_str).unwrap_or("");
            let mut translation = Map::new();
            translation.insert(
                "string".into(),
                Value::from(if state == 1.0 {
                    matcher_string.to_string()
                } else {
                    format!("{} {matcher_string}", s.s("INCURSION_OBSTRUCTED"))
                }),
            );
            let mut info = ModifierInfo::new(MOD_PSEUDO);
            info.tags_first = true;
            item.new_mods.push(ParsedModifier {
                info,
                stats: vec![ParsedStat {
                    stat,
                    translation: Value::Object(translation),
                    roll: Some(Roll {
                        unscalable: true,
                        legacy: false,
                        dp: Value::from(false),
                        value: state,
                        min: state,
                        max: state,
                        option: None,
                        value_first: true,
                    }),
                    from_added_augment: None,
                }],
            });
        } else {
            item.unknown_modifiers.push((line.clone(), MOD_PSEUDO));
        }
    }
    Ok(Sec::Parsed)
}

fn parse_mirrored_tablet(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if item.ref_name() != "Mirrored Tablet" {
        return Ok(Sec::ParserSkipped);
    }
    if section.len() < 8 {
        return Ok(Sec::Skipped);
    }
    for line in section {
        let found = try_parse_translation(
            ctx.data,
            &StatString {
                string: line.clone(),
                unscalable: true,
            },
            MOD_PSEUDO,
            &ResolveHelpers::default(),
        )?;
        match found {
            Some(found) => {
                let mut info = ModifierInfo::new(MOD_PSEUDO);
                info.tags_first = true;
                item.new_mods.push(ParsedModifier {
                    info,
                    stats: vec![found],
                });
            }
            None => item.unknown_modifiers.push((line.clone(), MOD_PSEUDO)),
        }
    }
    Ok(Sec::Parsed)
}

fn parse_filled_coffin(ctx: &Ctx, section: &[String], item: &mut ParsedItem) -> R<Sec> {
    if item.ref_name() != "Filled Coffin" {
        return Ok(Sec::ParserSkipped);
    }
    if !section.iter().any(|line| line.ends_with(IMPLICIT_LINE)) {
        return Ok(Sec::Skipped);
    }
    let (_, lines) = parse_mod_type(ctx.data, section);
    parse_stats_from_mod(ctx, &lines, item, ModifierInfo::new(MOD_NECROPOLIS), None)?;
    Ok(Sec::Parsed)
}

/// `parseStatsFromMod`: adds a modifier with the stats its lines translate to.
fn parse_stats_from_mod(
    ctx: &Ctx,
    lines: &[String],
    item: &mut ParsedItem,
    info: ModifierInfo,
    added_augment: Option<&Value>,
) -> R<bool> {
    let mod_type = info.mod_type;
    let mut modifier = ParsedModifier {
        info,
        stats: Vec::new(),
    };
    if mod_type == MOD_VEILED {
        item.new_mods.push(modifier);
        return Ok(true);
    }

    let ref_name = item.ref_name().to_string();
    let helpers = ResolveHelpers {
        item_category: item.category.as_deref(),
        item_rarity: item.rarity,
        ref_name: Some(&ref_name),
    };
    let not_parsed = lines_to_stat_strings(ctx.data, lines, |stat| {
        let Some(mut parsed) = try_parse_translation(ctx.data, &stat, mod_type, &helpers)? else {
            return Ok(false);
        };
        // fully skip builtin skills
        if matches!(
            parsed.stat_ref(),
            "Grants Skill: Parry" | "Grants Skill: Raise Shield" | "Grants Skill: Spear Throw"
        ) {
            return Ok(true);
        }
        // keep augment basetype on the stat
        if mod_type == MOD_ADDED_AUGMENT {
            parsed.from_added_augment = added_augment.cloned();
        }
        modifier.stats.push(parsed);
        Ok(true)
    })?;

    item.new_mods.push(modifier);
    item.unknown_modifiers
        .extend(not_parsed.into_iter().map(|line| (line, mod_type)));
    Ok(true)
}

fn transform_to_legacy_modifiers(_ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    item.stats_by_type = sum_stats_by_mod_type(&item.new_mods);
    Ok(None)
}

fn apply_elemental_added(_ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    if !item.truthy("weaponELEMENTAL") || item.rarity == Some(RARITY_UNIQUE) {
        return Ok(None);
    }
    let mut additions: Vec<(&'static str, f64)> = Vec::new();
    for calc in &item.stats_by_type {
        let key = match calc.stat_ref() {
            "Adds # to # Lightning Damage" => "weaponLIGHTNING",
            "Adds # to # Cold Damage" => "weaponCOLD",
            "Adds # to # Fire Damage" => "weaponFIRE",
            _ => continue,
        };
        for source in &calc.sources {
            additions.push((key, source.contributes.as_ref().ok_or(Thrown)?.value));
        }
    }
    for (key, value) in additions {
        let total = if item.truthy(key) {
            value + item.num(key).unwrap_or(f64::NAN)
        } else {
            value
        };
        item.set_num(key, total);
    }
    Ok(None)
}

fn calc_base_percentile(ctx: &Ctx, item: &mut ParsedItem) -> R<Option<String>> {
    // use ref since we have ref from unique.base
    let armour = match item.info().get("unique").filter(|u| js::truthy(u)) {
        Some(unique) => {
            let base = unique
                .get("base")
                .and_then(Value::as_str)
                .unwrap_or("undefined");
            let found = ctx.data.item_by_ref("ITEM", base).ok_or(Thrown)?;
            found.first().ok_or(Thrown)?.get("armour").cloned()
        }
        None => item.info().get("armour").cloned(),
    };
    let Some(armour) = armour.filter(js::truthy) else {
        return Ok(None);
    };

    // Base percentile is the same for all defences.
    // Using `AR/EV -> ES` order to improve accuracy
    // of calculation (larger rolls = more precise).
    for (prop, bounds_key, refs) in [
        ("armourAR", "ar", QUALITY_ARMOUR),
        ("armourEV", "ev", QUALITY_EVASION),
        ("armourES", "es", QUALITY_ENERGY_SHIELD),
    ] {
        let Some(bounds) = armour.get(bounds_key).filter(|b| js::truthy(b)) else {
            continue;
        };
        if !item.truthy(prop) {
            continue;
        }
        let bound = |index: usize| {
            bounds
                .get(index)
                .and_then(Value::as_f64)
                .unwrap_or(f64::NAN)
        };
        let total = item.num(prop).unwrap_or(f64::NAN);
        // calcPropPercentile
        let (incr, flat) = calc_prop_base(refs, item)?;
        let roll = calc_flat(total, incr, item.num("quality").unwrap_or(0.0)) - flat;
        let (min, max) = (bound(0), bound(1));
        let result = js::math_round(((roll - min) / (max - min)) * 100.0);
        item.set_num(
            "basePercentile",
            js::math_min(js::math_max(result, 0.0), 100.0),
        );
        break;
    }
    // no ward since base percent isn't used anymore
    Ok(None)
}

/// `getMaxSockets`
pub fn get_max_sockets(item: &ParsedItem) -> i64 {
    match item.ref_name() {
        "Atziri's Splendour" => return 6,
        "Runeseeker's Call" => return 5,
        "Greymake" | "Morior Invictus" | "The Bringer of Rain" => return 4,
        "Serle's Grit" => return 3,
        "Darkness Enthroned" | "Mahuxotl's Machination" => return 2,
        "Grasping Ring" | "Corona Amulet" | "Stalking Belt" => return 1,
        _ => {}
    }
    match item.category.as_deref() {
        Some(
            CAT_BODY_ARMOUR | CAT_TWO_HANDED_AXE | CAT_TWO_HANDED_MACE | CAT_TWO_HANDED_SWORD
            | CAT_CROSSBOW | CAT_BOW | CAT_WARSTAFF | CAT_STAFF | CAT_TALISMAN | CAT_TRAP,
        ) => 2,
        Some(
            CAT_HELMET | CAT_SHIELD | CAT_GLOVES | CAT_BOOTS | CAT_ONE_HANDED_AXE
            | CAT_ONE_HANDED_MACE | CAT_ONE_HANDED_SWORD | CAT_CLAW | CAT_DAGGER | CAT_FOCUS
            | CAT_SPEAR | CAT_FLAIL | CAT_WAND | CAT_BUCKLER | CAT_SCEPTRE | CAT_TOWER_SHIELD
            | CAT_TARGE | CAT_CREST_SHIELD,
        ) => 1,
        _ => 0,
    }
}

fn sort_descending(values: &mut [f64]) {
    values.sort_by(|a, b| b.partial_cmp(a).unwrap_or(Ordering::Equal));
}

fn most_repeats(values: &[f64]) -> f64 {
    values
        .iter()
        .map(|v| values.iter().filter(|x| *x == v).count() as f64)
        .fold(f64::NEG_INFINITY, f64::max)
}

fn distinct_count(values: &[f64]) -> usize {
    let mut seen: Vec<f64> = Vec::new();
    for v in values {
        if !seen.iter().any(|s| s == v || (s.is_nan() && v.is_nan())) {
            seen.push(*v);
        }
    }
    seen.len()
}

/// `modifiedBfs`: the fewest augment values that add up to `remaining`.
fn modified_bfs(remaining: f64, combo: &mut Vec<f64>, available: &[f64]) -> Option<Vec<f64>> {
    if remaining == 0.0 {
        return Some(combo.clone());
    }
    if combo.len() >= 7 || available.len() > 8 {
        return Some(Vec::new());
    }

    let mut best: Option<Vec<f64>> = None;
    for &aug_value in available {
        if aug_value > remaining {
            // overflow
            continue;
        }
        combo.push(aug_value);
        let result = modified_bfs(remaining - aug_value, combo, available);
        combo.pop();
        let Some(result) = result else {
            continue;
        };
        match &best {
            None => best = Some(result),
            Some(b) if result.len() < b.len() => best = Some(result),
            Some(b) if result.len() == b.len() => {
                let result_max = most_repeats(&result);
                let best_max = most_repeats(b);
                if result_max > best_max
                    || (result_max == best_max && distinct_count(&result) < distinct_count(b))
                {
                    // use one with more duplicates
                    best = Some(result);
                }
            }
            Some(_) => {}
        }
    }
    best.map(|mut b| {
        sort_descending(&mut b);
        b
    })
}

/// `determineAugments`: which augments produce the given rune stats.
fn determine_augments(ctx: &Ctx, stat_calcs: &[&StatCalculated]) -> R<Vec<Value>> {
    let data = ctx.data;
    let mut applied: Vec<f64> = Vec::new();
    for calc in stat_calcs {
        if let Some(c) = &calc.sources.first().ok_or(Thrown)?.contributes {
            applied.push(c.value);
        }
    }

    let mut all_possible: Vec<&Vec<AugmentData>> = Vec::new();
    for calc in stat_calcs {
        // `c.stat.trade.ids[ModifierType.Augment][0]`
        let ids = calc
            .stat
            .pointer("/trade/ids")
            .and_then(Value::as_object)
            .ok_or(Thrown)?
            .get(MOD_AUGMENT)
            .and_then(Value::as_array)
            .ok_or(Thrown)?;
        let id = ids.first().and_then(Value::as_str).unwrap_or("undefined");
        if let Some(group) = data.augment_data_by_trade_id.get(id) {
            all_possible.push(group);
        }
    }

    // intersect all possible augments
    let in_every_group = |ref_name: &str| {
        all_possible
            .iter()
            .all(|group| group.iter().any(|a| a.ref_name == ref_name))
    };
    let possible: Option<Vec<&AugmentData>> = all_possible
        .iter()
        .map(|group| {
            group
                .iter()
                .filter(|aug| in_every_group(&aug.ref_name))
                .collect::<Vec<_>>()
        })
        .find(|f| !f.is_empty());
    let Some(possible) = possible else {
        return Ok(Vec::new());
    };

    let base_item = |ref_name: &str| -> R<Value> {
        data.item_by_ref("ITEM", ref_name)
            .and_then(|found| found.into_iter().next())
            .ok_or(Thrown)
    };

    // something like "Raven-Touched"
    if applied.is_empty() {
        return Ok(vec![base_item(&possible[0].ref_name)?]);
    }

    if applied.len() > 1 {
        let likely = possible.iter().find(|aug| {
            let mut common: Vec<f64> = Vec::new();
            for v in &aug.values {
                if applied.contains(v) && !common.contains(v) {
                    common.push(*v);
                }
            }
            common.len() == applied.len()
        });
        return match likely {
            Some(aug) => Ok(vec![base_item(&aug.ref_name)?]),
            None => Ok(Vec::new()),
        };
    }

    // Calculate how many of this augment are in the item
    let mut available: Vec<f64> = possible
        .iter()
        .map(|augment| {
            let first = augment.values.first().copied().unwrap_or(f64::NAN);
            if augment.values.len() == 1 {
                return first;
            }
            // stats like "# to # added Lightning Damage"
            if augment.base_stat.matches('#').count() > 1 {
                let avg = augment.values.iter().sum::<f64>() / augment.values.len() as f64;
                return if avg == 0.0 || avg.is_nan() { 0.0 } else { avg };
            }
            // everything else
            first
        })
        .collect();
    sort_descending(&mut available);

    // BFS to find all combinations with minimum count
    let likely_values = modified_bfs(applied[0], &mut Vec::new(), &available).unwrap_or_default();

    likely_values
        .into_iter()
        .map(|v| {
            let augment = possible
                .iter()
                .find(|aug| {
                    aug.values.contains(&v)
                        || aug.values.iter().sum::<f64>() / aug.values.len() as f64 == v
                })
                .ok_or(Thrown)?;
            base_item(&augment.ref_name)
        })
        .collect()
}
