//! Runs every row recorded from the original (`rust/fixtures/presets.jsonl`) and compares.
use poe_filters::{Data, Sources, create_presets};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn read(root: &Path, rel: &str) -> String {
    let path = root.join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The first place two JSON values differ, with both values. Numbers compare numerically,
/// objects also by the order of their keys.
fn first_diff(path: &str, got: &Value, want: &Value) -> Option<String> {
    let show = |v: &Value| {
        let text = v.to_string();
        if text.chars().count() > 300 {
            format!("{}…", text.chars().take(300).collect::<String>())
        } else {
            text
        }
    };
    let differ = || Some(format!("{path}: got {} expected {}", show(got), show(want)));
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            if a.as_f64() == b.as_f64() {
                None
            } else {
                differ()
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                if let Some(diff) = first_diff(&format!("{path}[{i}]"), x, y) {
                    return Some(diff);
                }
            }
            if a.len() != b.len() {
                return Some(format!(
                    "{path}: got {} elements, expected {}",
                    a.len(),
                    b.len()
                ));
            }
            None
        }
        (Value::Object(a), Value::Object(b)) => {
            let keys_a: Vec<&String> = a.keys().collect();
            let keys_b: Vec<&String> = b.keys().collect();
            for (key, x) in a {
                if let Some(y) = b.get(key)
                    && let Some(diff) = first_diff(&format!("{path}.{key}"), x, y)
                {
                    return Some(diff);
                }
            }
            if keys_a != keys_b {
                return Some(format!(
                    "{path}: got keys {keys_a:?}, expected keys {keys_b:?}"
                ));
            }
            None
        }
        _ => {
            if got == want {
                None
            } else {
                differ()
            }
        }
    }
}

#[test]
fn presets_match_the_original() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let renderer = manifest.join("../../renderer");
    // PRESETS_LANG: the language the rows were recorded with.
    let lang = std::env::var("PRESETS_LANG").unwrap_or_else(|_| "en".to_string());
    let lang = lang.as_str();
    let items = read(&renderer, &format!("public/data/{lang}/items.ndjson"));
    let stats = read(&renderer, &format!("public/data/{lang}/stats.ndjson"));
    let client_strings = read(
        &renderer,
        &format!("public/data/{lang}/client_strings.json"),
    );
    let client_strings_ref = read(&renderer, "public/data/en/client_strings.json");
    let item_drop = read(&renderer, "public/data/item-drop.json");
    let patrons = read(&renderer, "public/data/patrons.json");
    let trade_stats = read(&renderer, "specs/data/stats.json");
    let trade_items = read(&renderer, "specs/data/items.json");
    let data = Data::new(&Sources {
        items_ndjson: &items,
        stats_ndjson: &stats,
        client_strings_json: &client_strings,
        client_strings_ref_json: &client_strings_ref,
        item_drop_json: &item_drop,
        patrons_json: &patrons,
        trade_stats_json: &trade_stats,
        trade_items_json: &trade_items,
    })
    .expect("game data loads");

    // defaultHarnessConfig() of renderer/rust-harness/stubs/config.ts
    let config = serde_json::json!({
        "language": lang,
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

    // PRESETS_FIXTURES names another file of rows in the same format, to check more cases.
    let fixtures = match std::env::var("PRESETS_FIXTURES") {
        Ok(path) => std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")),
        Err(_) => read(&manifest, "../fixtures/presets.jsonl"),
    };
    let mut opts_index: HashMap<String, usize> = HashMap::new();
    let mut total = 0;
    let mut failures = Vec::new();
    for (line_no, line) in fixtures.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let row: Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("presets.jsonl line {}: {e}", line_no + 1));
        let name = row["name"].as_str().unwrap_or("?").to_string();
        // rows of one item differ by their options: number them per item
        let index = opts_index.entry(name.clone()).or_insert(0);
        let label = format!("{name} (opts #{index})");
        *index += 1;
        total += 1;

        let result = create_presets(&data, &config, &row["item"], &row["opts"]);
        let problem = match (&result, row.get("error"), row.get("expected")) {
            (Err(got), Some(Value::String(want)), _) => {
                (got != want).then(|| format!("error: got {got:?} expected {want:?}"))
            }
            (Err(got), _, _) => Some(format!("threw {got:?}, expected a result")),
            (Ok(_), Some(Value::String(want)), _) => {
                Some(format!("returned a result, expected error {want:?}"))
            }
            (Ok(got), _, Some(want)) => first_diff("$", got, want),
            (Ok(_), _, None) => Some("row has neither `expected` nor `error`".to_string()),
        };
        if let Some(problem) = problem {
            failures.push(format!("{label}: {problem}"));
        }
    }

    println!("matched {}/{}", total - failures.len(), total);
    assert!(total > 0, "no fixture rows");
    assert!(
        failures.is_empty(),
        "{} of {} rows differ:\n{}",
        failures.len(),
        total,
        failures.join("\n")
    );
}
