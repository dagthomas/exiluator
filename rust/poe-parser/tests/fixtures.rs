//! Runs every recorded row of rust/fixtures/parse.jsonl through the port.

use poe_parser::{Data, Sources, parse_item};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(relative: &str) -> String {
    let path = repo().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The first path at which two JSON documents differ: numbers by value, object
/// keys in order, everything else exactly.
fn first_diff(path: &str, expected: &Value, actual: &Value) -> Option<String> {
    match (expected, actual) {
        (Value::Number(a), Value::Number(b)) => {
            (a.as_f64() != b.as_f64()).then(|| format!("{path}: expected {a}, got {b}"))
        }
        (Value::Array(a), Value::Array(b)) => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                if let Some(diff) = first_diff(&format!("{path}[{i}]"), x, y) {
                    return Some(diff);
                }
            }
            (a.len() != b.len())
                .then(|| format!("{path}: expected {} elements, got {}", a.len(), b.len()))
        }
        (Value::Object(a), Value::Object(b)) => {
            for (key, x) in a {
                match b.get(key) {
                    Some(y) => {
                        if let Some(diff) = first_diff(&format!("{path}.{key}"), x, y) {
                            return Some(diff);
                        }
                    }
                    None => return Some(format!("{path}.{key}: missing")),
                }
            }
            if let Some(extra) = b.keys().find(|key| !a.contains_key(*key)) {
                return Some(format!("{path}.{extra}: unexpected"));
            }
            let (ka, kb): (Vec<_>, Vec<_>) = (a.keys().collect(), b.keys().collect());
            (ka != kb).then(|| format!("{path}: key order, expected {ka:?}, got {kb:?}"))
        }
        _ => (expected != actual).then(|| {
            let short = |v: &Value| v.to_string().chars().take(160).collect::<String>();
            format!(
                "{path}: expected {}, got {}",
                short(expected),
                short(actual)
            )
        }),
    }
}

#[test]
fn parse_fixtures() {
    let english = read("renderer/public/data/en/client_strings.json");
    let data = Data::new(&Sources {
        items_ndjson: &read("renderer/public/data/en/items.ndjson"),
        stats_ndjson: &read("renderer/public/data/en/stats.ndjson"),
        client_strings_json: &english,
        client_strings_ref_json: &english,
        item_drop_json: &read("renderer/public/data/item-drop.json"),
        patrons_json: &read("renderer/public/data/patrons.json"),
        trade_stats_json: &read("renderer/specs/data/stats.json"),
        trade_items_json: &read("renderer/specs/data/items.json"),
    })
    .expect("data loads");
    let config = json!({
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
    });

    let fixtures = read("rust/fixtures/parse.jsonl");
    let mut total = 0;
    let mut failures = Vec::new();
    for line in fixtures.lines().filter(|l| !l.trim().is_empty()) {
        total += 1;
        let row: Value = serde_json::from_str(line).expect("fixture row");
        let name = row["name"].as_str().unwrap_or("?").to_string();
        let clipboard = row["clipboard"].as_str().expect("clipboard");
        let Some(expected) = row.get("expected") else {
            failures.push(format!("{name}: the original threw ({})", row["error"]));
            continue;
        };
        let actual = parse_item(&data, &config, clipboard);
        if let Some(diff) = first_diff("$", expected, &actual) {
            failures.push(format!("{name}: {diff}"));
        }
    }
    println!("matched {}/{}", total - failures.len(), total);
    assert!(
        failures.is_empty(),
        "{} of {} rows differ:\n{}",
        failures.len(),
        total,
        failures.join("\n")
    );
}
