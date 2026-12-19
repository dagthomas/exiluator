//! Game data: the lookups of `renderer/src/assets/data/index.ts` the filter code reaches.
//!
//! The original finds lines of the ndjson files through index files (`*.index.bin`) made by
//! `make-index-files.mjs`: rows of (FNV-1a hash, line start) sorted by hash, searched with a
//! binary search. The same rows are built here and searched the same way, so that a lookup
//! lands on the line the original lands on, also when several lines share a key or a hash.
use crate::js::{Js, R};
use serde_json::Value;

/// The inputs of [`Data::new`].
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

/// Game data, loaded and indexed.
pub struct Data {
    items: Vec<Js>,
    /// (hash of `namespace::refName`, line), in the order of `items-ref.index.bin`.
    items_by_ref: Vec<(u32, usize)>,
    stats: Vec<Js>,
    /// (hash of ref, line), in the order of `stats-ref.index.bin`.
    stats_by_ref: Vec<(u32, usize)>,
    pub(crate) client_strings: Js,
    /// `CATALYST_TYPES.Normal`.
    pub(crate) catalysts_normal: Js,
    /// `CATALYST_TYPES.Refined`.
    pub(crate) catalysts_refined: Js,
}

fn fnv1a32(text: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}

/// `dataBinarySearch` over rows of (hash, line): the position of some row with that hash.
fn binary_search(index: &[(u32, usize)], value: u32) -> Option<usize> {
    let mut left: i64 = 0;
    let mut right: i64 = index.len() as i64 - 1;
    while left <= right {
        let mid = (left + right) / 2;
        let mid_value = index[mid as usize].0;
        if mid_value < value {
            left = mid + 1;
        } else if mid_value > value {
            right = mid - 1;
        } else {
            return Some(mid as usize);
        }
    }
    None
}

fn parse_lines<'a>(ndjson: &'a str, what: &str) -> Result<Vec<(Value, &'a str)>, String> {
    let mut out = Vec::new();
    for (number, line) in ndjson.split('\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        let value: Value =
            serde_json::from_str(line).map_err(|e| format!("{what}: line {}: {e}", number + 1))?;
        out.push((value, line));
    }
    Ok(out)
}

fn parse_json(text: &str, what: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| format!("{what}: {e}"))
}

impl Data {
    pub fn new(sources: &Sources) -> Result<Data, String> {
        let client_strings = Js::from_json(&parse_json(
            sources.client_strings_json,
            "client_strings_json",
        )?);
        parse_json(sources.client_strings_ref_json, "client_strings_ref_json")?;
        parse_json(sources.item_drop_json, "item_drop_json")?;
        parse_json(sources.patrons_json, "patrons_json")?;

        // items
        let item_lines = parse_lines(sources.items_ndjson, "items_ndjson")?;
        let mut items = Vec::with_capacity(item_lines.len());
        let mut seen = std::collections::HashSet::new();
        // (hash of namespace::name, hash of namespace::refName, line)
        let mut starts: Vec<(u32, u32, usize)> = Vec::new();
        let mut catalysts_normal = Vec::new();
        let mut catalysts_refined = Vec::new();
        for (line_no, (value, line)) in item_lines.iter().enumerate() {
            let item = Js::from_json(value);
            let namespace = item.opt("namespace").to_js_string();
            let key = format!("{namespace}::{}", item.opt("refName").to_js_string());
            if seen.insert(key.clone()) {
                let name_key = format!("{namespace}::{}", item.opt("name").to_js_string());
                starts.push((fnv1a32(&name_key), fnv1a32(&key), line_no));
            }
            if line.contains("\"tags\": [\"catalyst\"") {
                catalysts_normal.push(item.clone());
            }
            if line.contains("\"tags\": [\"jewel_catalyst\"") {
                catalysts_refined.push(item.clone());
            }
            items.push(item);
        }
        // the index of names is sorted first, the one of refs from that order (both stable)
        starts.sort_by_key(|row| row.0);
        starts.sort_by_key(|row| row.1);
        let items_by_ref = starts.iter().map(|row| (row.1, row.2)).collect();

        // stats
        let stat_lines = parse_lines(sources.stats_ndjson, "stats_ndjson")?;
        let mut stats = Vec::with_capacity(stat_lines.len());
        let mut stats_by_ref: Vec<(u32, usize)> = Vec::new();
        for (line_no, (value, _)) in stat_lines.iter().enumerate() {
            let stat_or_group = Js::from_json(value);
            let members: Vec<Js> = match value.get("stats") {
                Some(_) => match stat_or_group.opt("stats") {
                    Js::Arr(list) => list.to_vec(),
                    _ => return Err(format!("stats_ndjson: line {}: bad group", line_no + 1)),
                },
                None => vec![stat_or_group.clone()],
            };
            for stat in &members {
                stats_by_ref.push((fnv1a32(&stat.opt("ref").to_js_string()), line_no));
            }
            stats.push(stat_or_group);
        }
        stats_by_ref.sort_by_key(|row| row.0);

        Ok(Data {
            items,
            items_by_ref,
            stats,
            stats_by_ref,
            client_strings,
            catalysts_normal: Js::from(catalysts_normal),
            catalysts_refined: Js::from(catalysts_refined),
        })
    }

    /// `ITEM_BY_REF(ns, name)`: an array, or `undefined`.
    ///
    /// Only the first element is ever used by the filter code, so the following lines of the
    /// same name (variants of one item) are not collected.
    pub(crate) fn item_by_ref(&self, namespace: &str, name: &Js) -> Js {
        let key = format!("{namespace}::{}", name.to_js_string());
        let Some(pos) = binary_search(&self.items_by_ref, fnv1a32(&key)) else {
            return Js::Undef;
        };
        let record = &self.items[self.items_by_ref[pos].1];
        if record.opt("namespace").is(namespace) && record.opt("refName").seq(name) {
            Js::from(vec![record.clone()])
        } else {
            Js::from(Vec::new())
        }
    }

    /// `STAT_BY_REF_V2(ref)`.
    fn stat_by_ref(&self, stat_ref: &str) -> Js {
        match binary_search(&self.stats_by_ref, fnv1a32(stat_ref)) {
            Some(pos) => self.stats[self.stats_by_ref[pos].1].clone(),
            None => Js::Undef,
        }
    }

    /// `findAndResolveByRef(name, modType, …)` of `filters/pseudo/utils.ts`, for a stat
    /// that is alone under its ref or picked from its group by ref: the stat, when it has a
    /// trade id of `mod_type`. Groups that need a resolve hint are not supported.
    pub(crate) fn find_and_resolve_by_ref(&self, name: &str, mod_type: &str) -> R<Js> {
        let stat_or_group = self.stat_by_ref(name);
        let mut candidates = Vec::new();
        if let Js::Obj(o) = &stat_or_group
            && o.contains_key("stats")
        {
            candidates.extend(stat_or_group.get("stats")?.list("statOrGroup.stats", "find")?.iter().cloned());
        } else if !stat_or_group.is_nullish() {
            candidates.push(stat_or_group);
        }
        for stat in candidates {
            if !stat.get("ref")?.is(name) {
                continue;
            }
            if let Js::Obj(ids) = stat.path(&["trade", "ids"])?
                && ids.contains_key(mod_type)
            {
                return Ok(stat);
            }
        }
        Err(format!("Error: Unexpected stat shape: {name}"))
    }

    /// `pseudoStatByRef(ref)`.
    pub(crate) fn pseudo_stat_by_ref(&self, stat_ref: &str) -> R<Js> {
        let stat_or_group = self.stat_by_ref(stat_ref);
        if let Js::Obj(o) = &stat_or_group
            && o.contains_key("stats")
        {
            for stat in stat_or_group
                .get("stats")?
                .list("statOrGroup.stats", "find")?
            {
                if stat.get("ref")?.is(stat_ref) {
                    let ids = stat.path(&["trade", "ids"])?;
                    let has_pseudo = match &ids {
                        Js::Obj(ids) => ids.contains_key("pseudo"),
                        Js::Arr(_) => false,
                        Js::Undef | Js::Null => {
                            return Err(
                                "TypeError: Cannot use 'in' operator to search for 'pseudo' in undefined"
                                    .to_string(),
                            );
                        }
                        _ => false,
                    };
                    if has_pseudo {
                        return Ok(stat.clone());
                    }
                }
            }
            return Ok(Js::Undef);
        }
        Ok(stat_or_group)
    }
}
