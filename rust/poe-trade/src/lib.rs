//! The trade-site query logic of the price check, ported from the renderer's TypeScript:
//! the search body (`createTradeRequest` of `pathofexile-trade.ts`), the bulk-exchange body
//! (`createTradeRequest` of `pathofexile-bulk.ts`) and the display item of one listing
//! (`parseFetchResult`).
//!
//! Every function takes and returns JSON, and returns what the original returns after
//! `JSON.parse(JSON.stringify(x))`. Where the original throws, the error is
//! `"ClassName: message"`.
#![forbid(unsafe_code)]

mod js;
mod listing;
mod request;

use serde_json::Value;
use std::collections::HashMap;

/// The text of the data files the original loads at startup.
pub struct Sources<'a> {
    pub items_ndjson: &'a str,
    pub stats_ndjson: &'a str,
    /// The client strings of the configured language.
    pub client_strings_json: &'a str,
    /// The client strings in English.
    pub client_strings_ref_json: &'a str,
    pub item_drop_json: &'a str,
    pub patrons_json: &'a str,
    /// Body of `api/trade2/data/stats`.
    pub trade_stats_json: &'a str,
    /// Body of `api/trade2/data/items`.
    pub trade_items_json: &'a str,
}

/// The game data the trade logic looks things up in.
pub struct Data {
    /// The lines of `stats.ndjson`: a stat, or a group of stats under `stats`.
    stats: Vec<Value>,
    /// `STAT_BY_REF_V2`: the first line that has a stat with the `ref`.
    stat_line_by_ref: HashMap<String, usize>,
    /// `CLIENT_STRINGS`, of the configured language.
    client_strings: Value,
}

impl Data {
    /// Loads and indexes the sources. Only the stats and the client strings of the
    /// configured language are read: nothing else is reached by the trade logic.
    pub fn new(sources: &Sources) -> Result<Data, String> {
        let mut stats = Vec::new();
        let mut stat_line_by_ref = HashMap::new();
        for (number, line) in sources.stats_ndjson.split('\n').enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let stat: Value = serde_json::from_str(line)
                .map_err(|e| format!("stats.ndjson line {}: {e}", number + 1))?;
            let index = stats.len();
            let mut add = |stat: &Value| {
                if let Some(reference) = stat.get("ref").and_then(Value::as_str) {
                    stat_line_by_ref
                        .entry(reference.to_owned())
                        .or_insert(index);
                }
            };
            add(&stat);
            if let Some(Value::Array(group)) = stat.get("stats") {
                group.iter().for_each(&mut add);
            }
            stats.push(stat);
        }
        let client_strings: Value = serde_json::from_str(sources.client_strings_json)
            .map_err(|e| format!("client_strings.json: {e}"))?;
        Ok(Data {
            stats,
            stat_line_by_ref,
            client_strings,
        })
    }

    fn stat_by_ref(&self, reference: &str) -> Option<&Value> {
        self.stat_line_by_ref
            .get(reference)
            .map(|index| &self.stats[*index])
    }

    /// `CLIENT_STRINGS[key]`.
    fn client_string(&self, key: &str) -> js::Js {
        js::js(self.client_strings.get(key))
    }
}

/// The search body the trade site receives for the filters and stats of a price check.
///
/// `config` has the shape of the app's config; the search body does not depend on it.
pub fn create_trade_request(
    data: &Data,
    config: &Value,
    filters: &Value,
    stats: &Value,
    item: &Value,
) -> Result<Value, String> {
    let _ = config;
    request::create_trade_request(data, filters, stats, item)
}

/// The bulk-exchange body for an item that is traded for the `have` currencies.
pub fn create_bulk_request(
    data: &Data,
    config: &Value,
    filters: &Value,
    item: &Value,
    have: &[String],
) -> Result<Value, String> {
    let _ = (data, config);
    request::create_bulk_request(filters, item, have)
}

/// One listing of the trade site's fetch API as the item the UI shows.
pub fn parse_fetch_result(data: &Data, config: &Value, listing: &Value) -> Result<Value, String> {
    let _ = config;
    listing::parse_fetch_result(data, listing)
}
