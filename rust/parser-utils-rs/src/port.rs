//! The Rust port of `renderer/src/parser/utils.ts`.

#![forbid(unsafe_code)]

/// Port of `combinations` (`renderer/src/parser/utils.ts:1`).
///
/// Every subset of `arr`, in the order the source builds them: each element doubles the
/// list by appending itself to a copy of every subset so far.
pub fn combinations(arr: Vec<serde_json::Value>) -> Result<Vec<Vec<serde_json::Value>>, String> {
    let mut subsets: Vec<Vec<serde_json::Value>> = vec![Vec::new()];
    for item in arr {
        let mut with_item = subsets.clone();
        for subset in &mut with_item {
            subset.push(item.clone());
        }
        subsets.append(&mut with_item);
    }
    Ok(subsets)
}

/// Port of `avg` (`renderer/src/parser/utils.ts:8`).
///
/// Sums left to right from zero, as the source does; an empty list gives NaN.
pub fn avg(arr: Vec<f64>) -> Result<f64, String> {
    let sum = arr.iter().fold(0.0, |total, value| total + value);
    Ok(sum / arr.len() as f64)
}
