//! The game-data layer: items, stats, client strings and trade-site data, with
//! the same lookups (and the same winners) as the original's index files.

use crate::js::{self, JsRegex};
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

/// The raw documents everything is loaded from.
pub struct Sources<'a> {
    pub items_ndjson: &'a str,
    pub stats_ndjson: &'a str,
    /// The configured language.
    pub client_strings_json: &'a str,
    /// Always English.
    pub client_strings_ref_json: &'a str,
    pub item_drop_json: &'a str,
    pub patrons_json: &'a str,
    /// Body of `api/trade2/data/stats`.
    pub trade_stats_json: &'a str,
    /// Body of `api/trade2/data/items`.
    pub trade_items_json: &'a str,
}

/// `CLIENT_STRINGS`: plain strings, string lists and regular expressions.
#[derive(Debug, Clone)]
pub struct ClientStrings {
    strings: HashMap<String, String>,
    lists: HashMap<String, Vec<String>>,
    regexes: HashMap<String, JsRegex>,
}

const REQUIRED_STRINGS: &[&str] = &[
    "RARITY_NORMAL",
    "RARITY_MAGIC",
    "RARITY_RARE",
    "RARITY_UNIQUE",
    "RARITY_GEM",
    "RARITY_CURRENCY",
    "RARITY_DIVCARD",
    "RARITY_QUEST",
    "MAP_TIER",
    "RARITY",
    "ITEM_CLASS",
    "ITEM_LEVEL",
    "CORPSE_LEVEL",
    "TALISMAN_TIER",
    "GEM_LEVEL",
    "STACK_SIZE",
    "SOCKETS",
    "QUALITY",
    "PHYSICAL_DAMAGE",
    "ELEMENTAL_DAMAGE",
    "LIGHTNING_DAMAGE",
    "COLD_DAMAGE",
    "FIRE_DAMAGE",
    "CRIT_CHANCE",
    "ATTACK_SPEED",
    "ARMOUR",
    "EVASION",
    "ENERGY_SHIELD",
    "RUNIC_WARD",
    "BLOCK_CHANCE",
    "CORRUPTED",
    "INFLUENCE_SHAPER",
    "INFLUENCE_ELDER",
    "INFLUENCE_CRUSADER",
    "INFLUENCE_HUNTER",
    "INFLUENCE_REDEEMER",
    "INFLUENCE_WARLORD",
    "SECTION_SYNTHESISED",
    "VEILED_PREFIX",
    "VEILED_SUFFIX",
    "METAMORPH_HELP",
    "BEAST_HELP",
    "VOIDSTONE_HELP",
    "CANNOT_USE_ITEM",
    "AREA_LEVEL",
    "HEIST_WINGS_REVEALED",
    "HEIST_TARGET",
    "HEIST_BLUEPRINT_ENCHANTS",
    "HEIST_BLUEPRINT_TRINKETS",
    "HEIST_BLUEPRINT_GEMS",
    "HEIST_BLUEPRINT_REPLICAS",
    "MIRRORED",
    "PREFIX_MODIFIER",
    "SUFFIX_MODIFIER",
    "IMPLICIT_MODIFIER",
    "ENCHANT_MODIFIER",
    "CORRUPTED_MODIFIER",
    "CRAFTED_MODIFIER",
    "FRACTURED_MODIFIER",
    "DESECRATED_MODIFIER",
    "UNSCALABLE_VALUE",
    "CORRUPTED_IMPLICIT",
    "INCURSION_OPEN",
    "INCURSION_OBSTRUCTED",
    "ELDRITCH_MOD_R1",
    "ELDRITCH_MOD_R2",
    "ELDRITCH_MOD_R3",
    "ELDRITCH_MOD_R4",
    "ELDRITCH_MOD_R5",
    "ELDRITCH_MOD_R6",
    "SENTINEL_CHARGE",
    "FOIL_UNIQUE",
    "UNMODIFIABLE",
    "CHARM_SLOTS",
    "BASE_SPIRIT",
    "PRICE_NOTE",
    "TIMELESS_RADIUS",
    "REQUIRES",
    "GRANTS_SKILL",
    "RELOAD_SPEED",
    "SANCTIFIED",
    "HYPHEN",
    "WAYSTONE_MONSTER_LEVEL",
    "WAYSTONE_REVIVES",
    "WAYSTONE_PACK_SIZE",
    "WAYSTONE_MAGIC_MONSTERS",
    "WAYSTONE_RARE_MONSTERS",
    "WAYSTONE_DROP_CHANCE",
    "WAYSTONE_RARITY",
    "WAYSTONE_MONSTER_RARITY",
    "WAYSTONE_EFFECTIVENESS",
    "DOUBLE_CORRUPTED",
    "VAAL_UNIQUE_MODIFIER",
    "TRIAL_COUNT",
    "ULTIMATUM_VICTORIOUS",
    "ULTIMATUM_COWARDLY",
    "ULTIMATUM_DEADLY",
    "LIFE_TAG",
    "MANA_TAG",
    "ARMOUR_TAG",
    "EVASION_TAG",
    "ENERGY_SHIELD_TAG",
    "PHYSICAL_TAG",
    "FIRE_TAG",
    "COLD_TAG",
    "LIGHTNING_TAG",
    "CHAOS_TAG",
    "ATTACK_TAG",
    "CASTER_TAG",
    "SPEED_TAG",
    "ATTRIBUTE_TAG",
    "MINION_TAG",
];

const REQUIRED_REGEXES: &[&str] = &[
    "UNIDENTIFIED",
    "ITEM_SUPERIOR",
    "ITEM_EXCEPTIONAL",
    "MAP_BLIGHTED",
    "MAP_BLIGHT_RAVAGED",
    "ITEM_SYNTHESISED",
    "FLASK_CHARGES",
    "METAMORPH_BRAIN",
    "METAMORPH_EYE",
    "METAMORPH_LUNG",
    "METAMORPH_HEART",
    "METAMORPH_LIVER",
    "MODIFIER_LINE",
    "MODIFIER_INCREASED",
    "EATER_IMPLICIT",
    "EXARCH_IMPLICIT",
    "REQUIRES_LINE",
];

impl ClientStrings {
    pub fn new(json: &str) -> Result<ClientStrings, String> {
        let doc: Value = serde_json::from_str(json).map_err(|e| format!("client strings: {e}"))?;
        let obj = doc.as_object().ok_or("client strings: not an object")?;
        let mut out = ClientStrings {
            strings: HashMap::new(),
            lists: HashMap::new(),
            regexes: HashMap::new(),
        };
        for (key, value) in obj {
            match value {
                Value::String(s) => {
                    out.strings.insert(key.clone(), s.clone());
                }
                Value::Array(a) => {
                    out.lists.insert(
                        key.clone(),
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect(),
                    );
                }
                Value::Object(o) => {
                    if let Some(source) = o.get("regex").and_then(Value::as_str) {
                        let flags = o.get("flags").and_then(Value::as_str).unwrap_or("");
                        if flags.contains('g') || flags.contains('y') {
                            return Err(format!(
                                "client strings: {key} has a stateful flag ({flags})"
                            ));
                        }
                        out.regexes
                            .insert(key.clone(), JsRegex::new(source, flags)?);
                    }
                }
                _ => {}
            }
        }
        for key in REQUIRED_STRINGS {
            if !out.strings.contains_key(*key) {
                return Err(format!("client strings: {key} is missing"));
            }
        }
        for key in REQUIRED_REGEXES {
            if !out.regexes.contains_key(*key) {
                return Err(format!("client strings: {key} is missing"));
            }
        }
        Ok(out)
    }

    /// A plain string (every one the parser reads is checked on load).
    pub fn s(&self, key: &str) -> &str {
        self.strings.get(key).map_or("", String::as_str)
    }

    pub fn list(&self, key: &str) -> &[String] {
        self.lists.get(key).map_or(&[], Vec::as_slice)
    }

    /// A regular expression the parser needs (checked on load).
    pub fn re(&self, key: &str) -> &JsRegex {
        &self.regexes[key]
    }

    pub fn try_re(&self, key: &str) -> Option<&JsRegex> {
        self.regexes.get(key)
    }
}

/// One stat an augment (rune, soul core, ...) grants, by trade id.
#[derive(Debug, Clone)]
pub struct AugmentData {
    pub augment: String,
    pub ref_name: String,
    pub base_stat: String,
    pub values: Vec<f64>,
    pub id: String,
    pub categories: Vec<String>,
    pub icon: String,
}

impl AugmentData {
    pub fn to_value(&self) -> Value {
        json!({
            "augment": self.augment,
            "refName": self.ref_name,
            "baseStat": self.base_stat,
            "values": self.values.iter().map(|v| js::num(*v)).collect::<Vec<_>>(),
            "id": self.id,
            "categories": self.categories,
            "icon": self.icon,
        })
    }
}

/// `GROUPED_AUGMENTS`.
#[derive(Debug, Clone, Default)]
pub struct GroupedAugments {
    pub rune_lesser: Vec<Value>,
    pub rune_normal: Vec<Value>,
    pub rune_greater: Vec<Value>,
    pub rune_perfect: Vec<Value>,
    pub rune_other: Vec<Value>,
    pub legacy: Vec<Value>,
    pub soul_core_normal: Vec<Value>,
    pub soul_core_special: Vec<Value>,
    pub idol: Vec<Value>,
    pub other: Vec<Value>,
}

/// What `TRADE_ITEM_BY_REF` is asked.
#[derive(Debug, Clone, Default)]
pub struct TradeItemQuery<'a> {
    pub base_type: Option<&'a str>,
    pub name: Option<&'a str>,
    pub rarity: Option<&'a str>,
    pub category: Option<&'a str>,
}

struct ItemLine {
    raw: String,
    value: Value,
    namespace: String,
    name: String,
    ref_name: String,
    /// `record.disc || record.unique`
    multi: bool,
}

struct StatLine {
    raw: String,
    value: Value,
}

/// Everything loaded and indexed.
pub struct Data {
    items: Vec<ItemLine>,
    items_by_name: Vec<(u32, usize)>,
    items_by_ref: Vec<(u32, usize)>,
    stats: Vec<StatLine>,
    stats_by_ref: Vec<(u32, usize)>,
    stats_by_matcher: Vec<(u32, usize)>,
    /// `CLIENT_STRINGS`
    pub strings: ClientStrings,
    /// `CLIENT_STRINGS_REF`
    pub strings_ref: ClientStrings,
    /// `ITEM_DROP`
    pub item_drop: Value,
    /// `APP_PATRONS`
    pub patrons: Value,
    /// `TRADE_TAG_TO_REF`, in file order.
    pub trade_tag_to_ref: IndexMap<String, String>,
    /// Names the trade site knows (`type` and `text` of every entry).
    pub trade_items: HashSet<String>,
    /// Trade stat text to its ids by mod type.
    pub trade_stats: HashMap<String, Map<String, Value>>,
    /// Every trade stat id.
    pub trade_stat_ids: HashSet<String>,
    /// `AUGMENT_DATA_BY_AUGMENT`, by refName.
    pub augment_data_by_augment: IndexMap<String, Vec<AugmentData>>,
    /// `AUGMENT_DATA_BY_TRADE_ID`
    pub augment_data_by_trade_id: IndexMap<String, Vec<AugmentData>>,
    /// `GROUPED_AUGMENTS`
    pub grouped_augments: GroupedAugments,
    /// `CATALYST_TYPES.Normal`
    pub catalysts_normal: Vec<Value>,
    /// `CATALYST_TYPES.Refined`
    pub catalysts_refined: Vec<Value>,
    /// `CATALYST_TO_TAG`
    pub catalyst_to_tag: IndexMap<String, Vec<String>>,
    /// `TAG_TO_CATALYST`
    pub tag_to_catalyst: IndexMap<String, String>,
}

/// 32-bit FNV-1a over the UTF-8 bytes, as `@sindresorhus/fnv1a` computes it.
pub fn fnv1a32(text: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for byte in text.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}

/// The original's `dataBinarySearch`, which decides the winner among equal hashes.
fn binary_search(rows: &[(u32, usize)], value: u32) -> Option<usize> {
    let mut left: isize = 0;
    let mut right: isize = rows.len() as isize - 1;
    while left <= right {
        let mid = (left + right) / 2;
        let mid_value = rows[mid as usize].0;
        if mid_value < value {
            left = mid + 1;
        } else if mid_value > value {
            right = mid - 1;
        } else {
            return Some(rows[mid as usize].1);
        }
    }
    None
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The stats of a stats.ndjson line: the line itself, or the members of a group.
pub fn stats_of(stat_or_group: &Value) -> Vec<&Value> {
    match stat_or_group.get("stats") {
        Some(Value::Array(stats)) => stats.iter().collect(),
        Some(_) => Vec::new(),
        None => vec![stat_or_group],
    }
}

/// `"stats" in statOrGroup`
pub fn is_stat_group(stat_or_group: &Value) -> bool {
    stat_or_group.get("stats").is_some()
}

/// `stat.matchers.some(m => m.string === matchStr || m.advanced === matchStr)`
pub fn stat_has_matcher(stat: &Value, match_str: &str) -> bool {
    find_matcher(stat, match_str).is_some()
}

/// `stat.matchers.find(m => m.string === matchStr || m.advanced === matchStr)`
pub fn find_matcher<'a>(stat: &'a Value, match_str: &str) -> Option<&'a Value> {
    stat.get("matchers")?.as_array()?.iter().find(|m| {
        m.get("string").and_then(Value::as_str) == Some(match_str)
            || m.get("advanced").and_then(Value::as_str) == Some(match_str)
    })
}

fn parse_lines(ndjson: &str, what: &str) -> Result<Vec<(String, Value)>, String> {
    let mut out = Vec::new();
    for (index, line) in ndjson.split('\n').enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let mut value: Value =
            serde_json::from_str(line).map_err(|e| format!("{what} line {}: {e}", index + 1))?;
        js::normalize_key_order(&mut value);
        out.push((line.to_string(), value));
    }
    Ok(out)
}

impl Data {
    pub fn new(sources: &Sources) -> Result<Data, String> {
        let strings = ClientStrings::new(sources.client_strings_json)?;
        let strings_ref = ClientStrings::new(sources.client_strings_ref_json)?;
        let item_drop: Value =
            serde_json::from_str(sources.item_drop_json).map_err(|e| format!("item-drop: {e}"))?;
        let patrons: Value =
            serde_json::from_str(sources.patrons_json).map_err(|e| format!("patrons: {e}"))?;

        // items
        let items: Vec<ItemLine> = parse_lines(sources.items_ndjson, "items")?
            .into_iter()
            .map(|(raw, value)| ItemLine {
                namespace: str_of(&value, "namespace").to_string(),
                name: str_of(&value, "name").to_string(),
                ref_name: str_of(&value, "refName").to_string(),
                multi: value.get("disc").is_some_and(js::truthy)
                    || value.get("unique").is_some_and(js::truthy),
                raw,
                value,
            })
            .collect();
        // One row per first line of a `namespace::refName`; the name index hashes the
        // translated name of that same line. Rows are sorted by hash, ties keep file order.
        let mut items_by_name = Vec::new();
        let mut items_by_ref = Vec::new();
        let mut seen = HashSet::new();
        for (index, item) in items.iter().enumerate() {
            let ref_key = format!("{}::{}", item.namespace, item.ref_name);
            if seen.contains(&ref_key) {
                continue;
            }
            items_by_ref.push((fnv1a32(&ref_key), index));
            items_by_name.push((
                fnv1a32(&format!("{}::{}", item.namespace, item.name)),
                index,
            ));
            seen.insert(ref_key);
        }
        items_by_name.sort_by_key(|row| row.0);
        items_by_ref.sort_by_key(|row| row.0);

        // stats: one row per stat ref, and one per matcher (`advanced ?? string`)
        let stats: Vec<StatLine> = parse_lines(sources.stats_ndjson, "stats")?
            .into_iter()
            .map(|(raw, value)| StatLine { raw, value })
            .collect();
        let mut stats_by_ref = Vec::new();
        let mut stats_by_matcher = Vec::new();
        for (index, line) in stats.iter().enumerate() {
            for stat in stats_of(&line.value) {
                stats_by_ref.push((fnv1a32(str_of(stat, "ref")), index));
                if let Some(matchers) = stat.get("matchers").and_then(Value::as_array) {
                    for matcher in matchers {
                        let key = matcher
                            .get("advanced")
                            .and_then(Value::as_str)
                            .unwrap_or_else(|| str_of(matcher, "string"));
                        stats_by_matcher.push((fnv1a32(key), index));
                    }
                }
            }
        }
        stats_by_ref.sort_by_key(|row| row.0);
        stats_by_matcher.sort_by_key(|row| row.0);

        let mut data = Data {
            items,
            items_by_name,
            items_by_ref,
            stats,
            stats_by_ref,
            stats_by_matcher,
            strings,
            strings_ref,
            item_drop,
            patrons,
            trade_tag_to_ref: IndexMap::new(),
            trade_items: HashSet::new(),
            trade_stats: HashMap::new(),
            trade_stat_ids: HashSet::new(),
            augment_data_by_augment: IndexMap::new(),
            augment_data_by_trade_id: IndexMap::new(),
            grouped_augments: GroupedAugments::default(),
            catalysts_normal: Vec::new(),
            catalysts_refined: Vec::new(),
            catalyst_to_tag: IndexMap::new(),
            tag_to_catalyst: IndexMap::new(),
        };

        for item in data.items_iterator("\"tradeTag\":", &[]) {
            data.trade_tag_to_ref.insert(
                str_of(&item, "tradeTag").to_string(),
                str_of(&item, "refName").to_string(),
            );
        }
        data.load_ultra_late_items();
        data.load_trade_data(sources)?;
        Ok(data)
    }

    fn common_find(
        &self,
        index: &[(u32, usize)],
        by_ref: bool,
        ns: &str,
        name: &str,
    ) -> Option<Vec<Value>> {
        let mut line = binary_search(index, fnv1a32(&format!("{ns}::{name}")))?;
        let mut out = Vec::new();
        while line < self.items.len() {
            let record = &self.items[line];
            let prop = if by_ref {
                &record.ref_name
            } else {
                &record.name
            };
            if record.namespace == ns && prop == name {
                out.push(record.value.clone());
                if !record.multi {
                    break;
                }
            } else {
                break;
            }
            line += 1;
        }
        Some(out)
    }

    /// `ITEM_BY_TRANSLATED`: `None` is the original's `undefined`, which differs
    /// from an empty list (returned when the name's hash collides with another).
    pub fn item_by_translated(&self, ns: &str, name: &str) -> Option<Vec<Value>> {
        self.common_find(&self.items_by_name, false, ns, name)
    }

    /// `ITEM_BY_REF`, see [`Data::item_by_translated`] for `None` against empty.
    pub fn item_by_ref(&self, ns: &str, name: &str) -> Option<Vec<Value>> {
        self.common_find(&self.items_by_ref, true, ns, name)
    }

    /// `ITEMS_ITERATOR`: the lines whose text contains every given string, in file order.
    pub fn items_iterator(&self, includes: &str, and_includes: &[&str]) -> Vec<Value> {
        self.items
            .iter()
            .filter(|line| {
                line.raw.contains(includes) && and_includes.iter().all(|s| line.raw.contains(s))
            })
            .map(|line| line.value.clone())
            .collect()
    }

    /// `STATS_ITERATOR`
    pub fn stats_iterator(&self, includes: &str, and_includes: &[&str]) -> Vec<Value> {
        self.stats
            .iter()
            .filter(|line| {
                line.raw.contains(includes) && and_includes.iter().all(|s| line.raw.contains(s))
            })
            .map(|line| line.value.clone())
            .collect()
    }

    fn names_of(&self, namespace_marker: &str) -> Vec<String> {
        self.items
            .iter()
            .filter(|line| line.raw.contains(namespace_marker))
            .map(|line| line.name.clone())
            .collect()
    }

    /// `GEM_NS_NAMES`
    pub fn gem_ns_names(&self) -> Vec<String> {
        self.names_of("\": \"GEM\"")
    }

    /// `UNIQUE_NS_NAMES`
    pub fn unique_ns_names(&self) -> Vec<String> {
        self.names_of("\": \"UNIQUE\"")
    }

    /// `ITEM_NS_NAMES`
    pub fn item_ns_names(&self) -> Vec<String> {
        self.names_of("\": \"ITEM\"")
    }

    /// `STAT_BY_REF_V2`: the stat or stat group line for a ref.
    pub fn stat_by_ref_v2(&self, reference: &str) -> Option<Value> {
        let line = binary_search(&self.stats_by_ref, fnv1a32(reference))?;
        Some(self.stats[line].value.clone())
    }

    /// `STAT_BY_MATCH_STR_V2`: the stat or stat group line for a matcher string.
    pub fn stat_by_match_str_v2(&self, match_str: &str) -> Option<Value> {
        let line = binary_search(&self.stats_by_matcher, fnv1a32(match_str))?;
        let stat_or_group = &self.stats[line].value;
        if !stats_of(stat_or_group)
            .iter()
            .any(|stat| stat_has_matcher(stat, match_str))
        {
            return None;
        }
        Some(stat_or_group.clone())
    }

    /// `STAT_BY_MATCH_STR`: `(stat, matcher)`.
    pub fn stat_by_match_str(&self, match_str: &str) -> Option<(Value, Value)> {
        let stat_or_group = self.stat_by_match_str_v2(match_str)?;
        let stat = if is_stat_group(&stat_or_group) {
            let stats: Vec<&Value> = stats_of(&stat_or_group)
                .into_iter()
                .filter(|stat| stat_has_matcher(stat, match_str))
                .collect();
            if stats.len() != 1 {
                return None;
            }
            stats[0].clone()
        } else {
            stat_or_group
        };
        let matcher = find_matcher(&stat, match_str)?.clone();
        Some((stat, matcher))
    }

    /// `pseudoStatByRef`
    pub fn pseudo_stat_by_ref(&self, reference: &str) -> Option<Value> {
        let stat_or_group = self.stat_by_ref_v2(reference)?;
        if is_stat_group(&stat_or_group) {
            return stats_of(&stat_or_group)
                .into_iter()
                .find(|stat| {
                    str_of(stat, "ref") == reference
                        && stat
                            .pointer("/trade/ids")
                            .and_then(Value::as_object)
                            .is_some_and(|ids| ids.contains_key("pseudo"))
                })
                .cloned();
        }
        Some(stat_or_group)
    }

    /// `resolveFirstStatRef`
    pub fn resolve_first_stat_ref(&self, reference: &str) -> Option<Value> {
        let stat_or_group = self.stat_by_ref_v2(reference)?;
        stats_of(&stat_or_group)
            .into_iter()
            .find(|stat| str_of(stat, "ref") == reference)
            .cloned()
    }

    /// `TRADE_ITEM_BY_REF`
    pub fn trade_item_by_ref(
        &self,
        query: &TradeItemQuery,
        force_craftable: bool,
    ) -> Option<Vec<Value>> {
        let items = &self.trade_items;
        let name = query.name.filter(|n| !n.is_empty());
        let base_type = query.base_type.filter(|b| !b.is_empty());
        let category = query.category.filter(|c| !c.is_empty());
        let mut base = None;
        if category.is_some_and(crate::meta::is_gem) {
            if let Some(name) = name.filter(|n| items.contains(*n)) {
                base = Some(json!({
                    "name": name, "refName": name, "namespace": "GEM",
                    "icon": "%NOT_FOUND%", "tags": [], "gem": {},
                }));
            }
        } else if query.rarity == Some(crate::meta::RARITY_UNIQUE) {
            // `${name} ${baseType}` of the original, "undefined" included
            let key = format!(
                "{} {}",
                name.unwrap_or(""),
                query.base_type.unwrap_or("undefined")
            );
            if let Some(name) = name.filter(|_| items.contains(&key)) {
                let mut unique = Map::new();
                if let Some(base_type) = query.base_type {
                    unique.insert("base".into(), Value::from(base_type));
                }
                base = Some(json!({
                    "name": name, "refName": name, "namespace": "UNIQUE",
                    "icon": "%NOT_FOUND%", "tags": [], "unique": unique,
                }));
            }
        } else if base_type.is_none() {
            if let Some(name) = name.filter(|n| items.contains(*n)) {
                let mut item = json!({
                    "name": name, "refName": name, "namespace": "ITEM",
                    "icon": "%NOT_FOUND%", "tags": [],
                });
                let craftable = match category {
                    Some(category) => Some(category),
                    None if force_craftable => Some(name),
                    None => None,
                };
                if let Some(category) = craftable {
                    item["craftable"] = json!({ "category": category });
                }
                base = Some(item);
            }
        } else if let Some(base_type) = base_type.filter(|b| items.contains(*b)) {
            base = Some(json!({
                "name": base_type, "refName": base_type, "namespace": "ITEM",
                "icon": "%NOT_FOUND%", "tags": [],
                "craftable": { "category": crate::meta::CAT_UNKNOWN },
            }));
        }
        base.map(|b| vec![b])
    }

    /// `TRADE_STAT_BY_STAT_ID`
    pub fn trade_stat_by_stat_id(&self, trade_id: &str) -> bool {
        self.trade_stat_ids.contains(trade_id)
    }

    /// `TRADE_STAT_BY_MATCH_STR`: ids by mod type for a trade stat text.
    pub fn trade_stat_by_match_str(&self, name: &str) -> Option<&Map<String, Value>> {
        self.trade_stats.get(name)
    }

    fn load_ultra_late_items(&mut self) {
        let has_trade_id = |line: &Value| line.get("tradeId").is_some_and(js::truthy);
        let augment_list: Vec<Value> = self
            .items_iterator("\"craftable\": {\"category\": \"SoulCore\"}", &[])
            .into_iter()
            .filter(|r| {
                r.get("augment")
                    .and_then(Value::as_array)
                    .is_some_and(|lines| lines.iter().any(has_trade_id))
            })
            .map(|mut r| {
                if let Some(lines) = r.get_mut("augment").and_then(Value::as_array_mut) {
                    lines.retain(has_trade_id);
                }
                r
            })
            .collect();

        for augment in &augment_list {
            let Some(lines) = augment.get("augment").and_then(Value::as_array) else {
                continue;
            };
            for line in lines {
                let id = line
                    .pointer("/tradeId/0")
                    .and_then(Value::as_str)
                    .unwrap_or("undefined")
                    .to_string();
                let entry = AugmentData {
                    augment: str_of(augment, "name").to_string(),
                    ref_name: str_of(augment, "refName").to_string(),
                    base_stat: str_of(line, "string").to_string(),
                    values: line
                        .get("values")
                        .and_then(Value::as_array)
                        .map(|v| v.iter().map(|n| n.as_f64().unwrap_or(f64::NAN)).collect())
                        .unwrap_or_default(),
                    id: id.clone(),
                    categories: line
                        .get("categories")
                        .and_then(Value::as_array)
                        .map(|v| {
                            v.iter()
                                .filter_map(|c| c.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    icon: str_of(augment, "icon").to_string(),
                };
                self.augment_data_by_augment
                    .entry(entry.ref_name.clone())
                    .or_default()
                    .push(entry.clone());
                self.augment_data_by_trade_id
                    .entry(id)
                    .or_default()
                    .push(entry);
            }
        }
        self.grouped_augments = group_augments(&augment_list);

        self.catalysts_normal = self.items_iterator("\"tags\": [\"catalyst\"", &[]);
        self.catalysts_refined = self.items_iterator("\"tags\": [\"jewel_catalyst\"", &[]);

        let tags: [(&str, &[&str]); 13] = [
            ("life_catalyst", &["LIFE_TAG"]),
            ("mana_catalyst", &["MANA_TAG"]),
            (
                "defences_catalyst",
                &["ARMOUR_TAG", "EVASION_TAG", "ENERGY_SHIELD_TAG"],
            ),
            ("physical_catalyst", &["PHYSICAL_TAG"]),
            ("fire_catalyst", &["FIRE_TAG"]),
            ("cold_catalyst", &["COLD_TAG"]),
            ("lightning_catalyst", &["LIGHTNING_TAG"]),
            ("chaos_catalyst", &["CHAOS_TAG"]),
            ("attack_catalyst", &["ATTACK_TAG"]),
            ("caster_catalyst", &["CASTER_TAG"]),
            ("speed_catalyst", &["SPEED_TAG"]),
            ("attribute_catalyst", &["ATTRIBUTE_TAG"]),
            ("minion_catalyst", &["MINION_TAG"]),
        ];
        for (catalyst, keys) in tags {
            let translated: Vec<String> =
                keys.iter().map(|k| self.strings.s(k).to_string()).collect();
            for tag in &translated {
                self.tag_to_catalyst
                    .insert(tag.clone(), catalyst.to_string());
            }
            self.catalyst_to_tag
                .insert(catalyst.to_string(), translated);
        }
    }

    fn load_trade_data(&mut self, sources: &Sources) -> Result<(), String> {
        let raw_items: Value = serde_json::from_str(sources.trade_items_json)
            .map_err(|e| format!("trade items: {e}"))?;
        let raw_stats: Value = serde_json::from_str(sources.trade_stats_json)
            .map_err(|e| format!("trade stats: {e}"))?;

        let mut items = HashSet::new();
        for category in raw_items
            .get("result")
            .and_then(Value::as_array)
            .ok_or("trade items: no result")?
        {
            for entry in category
                .get("entries")
                .and_then(Value::as_array)
                .ok_or("trade items: no entries")?
            {
                for key in ["type", "text"] {
                    if let Some(text) = entry.get(key).and_then(Value::as_str)
                        && !text.is_empty()
                    {
                        items.insert(text.to_string());
                    }
                }
            }
        }

        let mut stats: HashMap<String, Map<String, Value>> = HashMap::new();
        let mut stat_ids = HashSet::new();
        for group in raw_stats
            .get("result")
            .and_then(Value::as_array)
            .ok_or("trade stats: no result")?
        {
            let mod_type = str_of(group, "id");
            for entry in group
                .get("entries")
                .and_then(Value::as_array)
                .ok_or("trade stats: no entries")?
            {
                let stat_id = str_of(entry, "id");
                let mod_map = stats.entry(str_of(entry, "text").to_string()).or_default();
                let ids = mod_map
                    .entry(mod_type.to_string())
                    .or_insert_with(|| Value::Array(Vec::new()));
                if let Value::Array(ids) = ids {
                    ids.push(Value::from(stat_id));
                }
                stat_ids.insert(stat_id.to_string());
            }
        }
        for mod_map in stats.values_mut() {
            let mut value = Value::Object(std::mem::take(mod_map));
            js::normalize_key_order(&mut value);
            if let Value::Object(map) = value {
                *mod_map = map;
            }
        }

        // "don't regress": the original keeps its (empty) data unless both grew
        if !items.is_empty() && !stat_ids.is_empty() {
            self.trade_items = items;
            self.trade_stats = stats;
            self.trade_stat_ids = stat_ids;
        }
        Ok(())
    }
}

fn group_augments(augment_list: &[Value]) -> GroupedAugments {
    let mut grouped = GroupedAugments::default();
    let normal_runes: HashSet<&str> = augment_list
        .iter()
        .map(|a| str_of(a, "refName"))
        .filter(|r| {
            if !r.contains("Rune") {
                return false;
            }
            if r.starts_with("Greater") || r.starts_with("Perfect") || r.starts_with("Lesser") {
                return false;
            }
            let split: Vec<&str> = r.split(' ').collect();
            split.len() == 2 && split[1] == "Rune"
        })
        .collect();

    for augment in augment_list {
        let r = str_of(augment, "refName");
        let augment = augment.clone();
        if r.contains("Rune") {
            let not_first = r.split(' ').skip(1).collect::<Vec<_>>().join(" ");
            if normal_runes.contains(not_first.as_str()) || normal_runes.contains(r) {
                if r.starts_with("Greater") {
                    grouped.rune_greater.push(augment);
                } else if r.starts_with("Perfect") {
                    grouped.rune_perfect.push(augment);
                } else if r.starts_with("Lesser") {
                    grouped.rune_lesser.push(augment);
                } else {
                    grouped.rune_normal.push(augment);
                }
            } else {
                grouped.rune_other.push(augment);
            }
        } else if r.starts_with("Legacy") {
            grouped.legacy.push(augment);
        } else if r.contains("Soul Core") {
            if r.starts_with("Soul Core") {
                grouped.soul_core_normal.push(augment);
            } else {
                grouped.soul_core_special.push(augment);
            }
        } else if r.contains("Thesis") {
            grouped.soul_core_special.push(augment);
        } else if r.contains("Idol") {
            grouped.idol.push(augment);
        } else {
            grouped.other.push(augment);
        }
    }
    grouped
}
