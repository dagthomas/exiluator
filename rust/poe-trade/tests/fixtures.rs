//! Runs every row recorded from the original TypeScript (`rust/fixtures/*.jsonl`) and
//! compares the results: key order and absence of keys included, numbers by value.
//!
//! `POE_TRADE_EXTRA_FIXTURES` may name a directory with more `trade.jsonl`, `bulk.jsonl`
//! and `listing.jsonl` files of the same format, which are run too.
use poe_trade::{Data, Sources, create_bulk_request, create_trade_request, parse_fetch_result};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(relative: &str) -> String {
    let path = repo().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn load_data() -> Data {
    let client_strings = read("renderer/public/data/en/client_strings.json");
    Data::new(&Sources {
        items_ndjson: &read("renderer/public/data/en/items.ndjson"),
        stats_ndjson: &read("renderer/public/data/en/stats.ndjson"),
        client_strings_json: &client_strings,
        client_strings_ref_json: &client_strings,
        item_drop_json: &read("renderer/public/data/item-drop.json"),
        patrons_json: &read("renderer/public/data/patrons.json"),
        trade_stats_json: &read("renderer/specs/data/stats.json"),
        trade_items_json: &read("renderer/specs/data/items.json"),
    })
    .expect("the data loads")
}

/// `defaultHarnessConfig()` of the recording harness.
fn config() -> Value {
    json!({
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
    })
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 300 {
        format!("{}…", text.chars().take(300).collect::<String>())
    } else {
        text
    }
}

/// The first path at which the two differ, with both values.
fn first_difference(path: &str, expected: &Value, actual: &Value) -> Option<String> {
    let differs = || {
        Some(format!(
            "at {}: expected {}, got {}",
            if path.is_empty() { "$" } else { path },
            short(expected),
            short(actual)
        ))
    };
    match (expected, actual) {
        (Value::Number(a), Value::Number(b)) => {
            let same = match (a.as_i64(), b.as_i64(), a.as_u64(), b.as_u64()) {
                (Some(a), Some(b), _, _) => a == b,
                (_, _, Some(a), Some(b)) => a == b,
                _ => a.as_f64() == b.as_f64(),
            };
            if same { None } else { differs() }
        }
        (Value::Array(a), Value::Array(b)) => {
            for (index, (a, b)) in a.iter().zip(b).enumerate() {
                let found = first_difference(&format!("{path}[{index}]"), a, b);
                if found.is_some() {
                    return found;
                }
            }
            if a.len() == b.len() {
                None
            } else {
                Some(format!(
                    "at {path}: expected {} elements, got {}",
                    a.len(),
                    b.len()
                ))
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for ((key_a, a), (key_b, b)) in a.iter().zip(b) {
                if key_a != key_b {
                    return Some(format!(
                        "at {path}: expected key {key_a:?} here, got {key_b:?} (expected keys {:?}, got {:?})",
                        a_keys(expected),
                        a_keys(actual)
                    ));
                }
                let found = first_difference(&format!("{path}.{key_a}"), a, b);
                if found.is_some() {
                    return found;
                }
            }
            if a.len() == b.len() {
                None
            } else {
                Some(format!(
                    "at {path}: expected keys {:?}, got {:?}",
                    a_keys(expected),
                    a_keys(actual)
                ))
            }
        }
        _ if expected == actual => None,
        _ => differs(),
    }
}

fn a_keys(value: &Value) -> Vec<&String> {
    value
        .as_object()
        .map(|map| map.keys().collect())
        .unwrap_or_default()
}

/// Runs every row of a fixture file; returns (matched, total).
fn run_file(
    path: &Path,
    label: &str,
    failures: &mut Vec<String>,
    run: impl Fn(&Value) -> Result<Value, String>,
) -> (usize, usize) {
    let file = fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (mut matched, mut total) = (0, 0);
    for (index, line) in BufReader::new(file).lines().enumerate() {
        let line = line.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if line.trim().is_empty() {
            continue;
        }
        total += 1;
        let line_number = index + 1;
        let row: Value = serde_json::from_str(&line)
            .unwrap_or_else(|e| panic!("{label} line {line_number}: {e}"));
        let name = row["name"].as_str().unwrap_or("?");
        let actual = run(&row);
        let difference = match (row.get("error"), row.get("expected"), &actual) {
            (Some(error), _, Err(message)) if error.as_str() == Some(message) => None,
            (Some(error), _, Err(message)) => {
                Some(format!("expected error {error}, got error {message:?}"))
            }
            (Some(error), _, Ok(value)) => {
                Some(format!("expected error {error}, got {}", short(value)))
            }
            (None, expected, Err(message)) => Some(format!(
                "expected {}, got error {message:?}",
                expected.map_or("nothing (undefined)".to_owned(), short)
            )),
            (None, Some(expected), Ok(value)) => first_difference("", expected, value),
            (None, None, Ok(value)) => Some(format!(
                "expected nothing (undefined), got {}",
                short(value)
            )),
        };
        match difference {
            None => matched += 1,
            Some(difference) => {
                failures.push(format!("{label} line {line_number} ({name}): {difference}"));
            }
        }
    }
    println!("{label}: matched {matched}/{total}");
    (matched, total)
}

fn have(row: &Value) -> Vec<String> {
    row["have"]
        .as_array()
        .map(|tags| {
            tags.iter()
                .map(|tag| tag.as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Runs the three fixture files of a directory; returns the mismatches.
fn run_directory(directory: &Path, data: &Data, required: bool) -> Vec<String> {
    let config = config();
    let mut failures = Vec::new();
    let mut total = 0;

    let mut file = |name: &str, run: &dyn Fn(&Value) -> Result<Value, String>| {
        let path = directory.join(name);
        if !required && !path.exists() {
            return;
        }
        total += run_file(&path, name, &mut failures, run).1;
    };
    file("trade.jsonl", &|row| {
        create_trade_request(data, &config, &row["filters"], &row["stats"], &row["item"])
    });
    file("bulk.jsonl", &|row| {
        create_bulk_request(data, &config, &row["filters"], &row["item"], &have(row))
    });
    file("listing.jsonl", &|row| {
        parse_fetch_result(data, &config, &row["listing"])
    });
    if required {
        assert!(total > 0, "no fixture rows in {}", directory.display());
    }
    failures
}

fn report(failures: Vec<String>) {
    if !failures.is_empty() {
        panic!(
            "{} rows differ from the original:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

#[test]
fn fixtures_match_the_original() {
    let data = load_data();
    report(run_directory(&repo().join("rust/fixtures"), &data, true));
}

#[test]
fn extra_fixtures_match_the_original() {
    let Ok(directory) = std::env::var("POE_TRADE_EXTRA_FIXTURES") else {
        return;
    };
    let data = load_data();
    report(run_directory(Path::new(&directory), &data, false));
}
