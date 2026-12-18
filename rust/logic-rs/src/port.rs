//! The Rust port of `renderer/rust-harness/logic.ts`: the price-check logic as plain
//! functions, put together from the three stage crates.
//!
//! The harness loads the English game data and the trade-site data of the original's own
//! tests when it is imported; this module loads the same files on first use.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

struct Loaded {
    parser: poe_parser::Data,
    filters: poe_filters::Data,
    trade: poe_trade::Data,
    config: Value,
}

fn read(relative: &str) -> Result<String, String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../renderer")
        .join(relative);
    std::fs::read_to_string(&path).map_err(|e| format!("Error: {}: {e}", path.display()))
}

fn load() -> Result<Loaded, String> {
    let items = read("public/data/en/items.ndjson")?;
    let stats = read("public/data/en/stats.ndjson")?;
    let strings = read("public/data/en/client_strings.json")?;
    let item_drop = read("public/data/item-drop.json")?;
    let patrons = read("public/data/patrons.json")?;
    let trade_stats = read("specs/data/stats.json")?;
    let trade_items = read("specs/data/items.json")?;
    macro_rules! sources {
        ($krate:ident) => {
            $krate::Sources {
                items_ndjson: &items,
                stats_ndjson: &stats,
                client_strings_json: &strings,
                client_strings_ref_json: &strings,
                item_drop_json: &item_drop,
                patrons_json: &patrons,
                trade_stats_json: &trade_stats,
                trade_items_json: &trade_items,
            }
        };
    }
    Ok(Loaded {
        parser: poe_parser::Data::new(&sources!(poe_parser))?,
        filters: poe_filters::Data::new(&sources!(poe_filters))?,
        trade: poe_trade::Data::new(&sources!(poe_trade))?,
        // `defaultHarnessConfig()` of the harness.
        config: json!({
            "language": "en",
            "realm": "pc-ggg",
            "preferredTradeSite": "default",
            "widgets": [{
                "wmId": 2,
                "wmType": "price-check",
                "savedAugments": {},
                "searchStatRange": 10,
                "apiLatencySeconds": 2,
            }],
        }),
    })
}

fn loaded() -> Result<&'static Loaded, String> {
    static LOADED: OnceLock<Result<Loaded, String>> = OnceLock::new();
    LOADED.get_or_init(load).as_ref().map_err(Clone::clone)
}

fn ok(value: Value) -> Value {
    let mut result = Map::new();
    result.insert("ok".to_owned(), value);
    Value::Object(result)
}

/// The parsed item, or the `{ err }` answer to return as it is.
fn parsed(loaded: &Loaded, clipboard: &str) -> Result<Value, Value> {
    let mut result = poe_parser::parse_item(&loaded.parser, &loaded.config, clipboard);
    match result.get_mut("ok").map(Value::take) {
        Some(item) => Ok(item),
        None => Err(result),
    }
}

fn presets(loaded: &Loaded, item: &Value, opts: &Value) -> Result<Value, String> {
    poe_filters::create_presets(&loaded.filters, &loaded.config, item, opts)
}

/// `applyTweak` of the harness: the changes the UI makes to a preset before searching.
fn apply_tweak(preset: &mut Value, tweak: &Value) {
    let stats_mode = tweak.get("stats").and_then(Value::as_str);
    let clear_max = truthy(tweak.get("clearMax"));
    if let Some(stats) = preset.get_mut("stats").and_then(Value::as_array_mut) {
        for stat in stats {
            let Some(stat) = stat.as_object_mut() else {
                continue;
            };
            match stats_mode {
                Some("all") => {
                    stat.insert("disabled".to_owned(), Value::Bool(false));
                }
                Some("none") => {
                    stat.insert("disabled".to_owned(), Value::Bool(true));
                }
                _ => {}
            }
            if clear_max && let Some(roll) = stat.get_mut("roll").and_then(Value::as_object_mut) {
                roll.insert("max".to_owned(), Value::String(String::new()));
            }
        }
    }
    if truthy(tweak.get("enableItemFilters"))
        && let Some(filters) = preset.get_mut("filters").and_then(Value::as_object_mut)
    {
        for filter in filters.values_mut() {
            if let Some(filter) = filter.as_object_mut()
                && filter.contains_key("disabled")
            {
                filter.insert("disabled".to_owned(), Value::Bool(false));
            }
        }
    }
}

/// JavaScript truthiness of a JSON value; a missing one is `undefined`.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// Port of `parseItem` (`renderer/rust-harness/logic.ts:90`).
pub fn parse_item(clipboard: String) -> Result<serde_json::Value, String> {
    let loaded = loaded()?;
    Ok(poe_parser::parse_item(
        &loaded.parser,
        &loaded.config,
        &clipboard,
    ))
}

/// Port of `itemPresets` (`renderer/rust-harness/logic.ts:96`).
pub fn item_presets(
    clipboard: String,
    opts: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let loaded = loaded()?;
    let item = match parsed(loaded, &clipboard) {
        Ok(item) => item,
        Err(answer) => return Ok(answer),
    };
    Ok(ok(presets(loaded, &item, &opts)?))
}

/// Port of `tradeRequest` (`renderer/rust-harness/logic.ts:103`).
pub fn trade_request(
    clipboard: String,
    opts: serde_json::Value,
    preset_index: f64,
    tweak: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let loaded = loaded()?;
    let item = match parsed(loaded, &clipboard) {
        Ok(item) => item,
        Err(answer) => return Ok(answer),
    };
    let mut created = presets(loaded, &item, &opts)?;
    let list = created
        .get_mut("presets")
        .and_then(Value::as_array_mut)
        .ok_or("TypeError: Cannot read properties of undefined (reading 'length')")?;
    // `Math.abs(Math.trunc(presetIndex) || 0) % presets.length`: NaN for an infinite
    // index or an empty list, and then there is no preset to change.
    let wanted = preset_index.trunc();
    let wanted = if wanted.is_nan() { 0.0 } else { wanted.abs() };
    let index = wanted % list.len() as f64;
    if index.is_nan() {
        return Err("TypeError: Cannot read properties of undefined (reading 'stats')".to_owned());
    }
    let preset = &mut list[index as usize];
    apply_tweak(preset, &tweak);
    let null = Value::Null;
    let request = poe_trade::create_trade_request(
        &loaded.trade,
        &loaded.config,
        preset.get("filters").unwrap_or(&null),
        preset.get("stats").unwrap_or(&null),
        &item,
    )?;
    Ok(ok(request))
}

/// Port of `bulkTradeRequest` (`renderer/rust-harness/logic.ts:118`).
pub fn bulk_trade_request(
    clipboard: String,
    opts: serde_json::Value,
    have: Vec<String>,
) -> Result<serde_json::Value, String> {
    let loaded = loaded()?;
    let item = match parsed(loaded, &clipboard) {
        Ok(item) => item,
        Err(answer) => return Ok(answer),
    };
    let created = presets(loaded, &item, &opts)?;
    let filters = created
        .get("presets")
        .and_then(|presets| presets.get(0))
        .and_then(|preset| preset.get("filters"))
        .ok_or("TypeError: Cannot read properties of undefined (reading 'filters')")?;
    let request =
        poe_trade::create_bulk_request(&loaded.trade, &loaded.config, filters, &item, &have)?;
    Ok(ok(request))
}

/// Port of `listingDisplayItem` (`renderer/rust-harness/logic.ts:130`).
pub fn listing_display_item(listing_json: String) -> Result<serde_json::Value, String> {
    let loaded = loaded()?;
    let Ok(listing) = serde_json::from_str::<Value>(&listing_json) else {
        return Ok(json!({ "err": "not json" }));
    };
    if !listing.as_object().is_some_and(|o| o.contains_key("item")) {
        return Ok(json!({ "err": "not a listing" }));
    }
    let shown = poe_trade::parse_fetch_result(&loaded.trade, &loaded.config, &listing)?;
    // `undefined` has no JSON form: the harness returns `{}` then.
    Ok(if shown.is_null() {
        json!({})
    } else {
        ok(shown)
    })
}
