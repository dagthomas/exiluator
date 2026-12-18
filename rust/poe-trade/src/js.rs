//! The small part of JavaScript's value semantics the port relies on.
//!
//! Inputs are JSON, so a value read from them is `Some(&Value)`, and `None` stands for
//! `undefined`. Values built for the output are [`Js`], which keeps `undefined` apart from
//! "absent" until the end, because an object key assigned `undefined` still holds its place
//! in the key order when it is assigned a value later.
use serde_json::{Map, Number, Value};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// A value read from the inputs; `None` is `undefined`.
pub type V<'a> = Option<&'a Value>;

/// A value under construction for the output.
#[derive(Debug, Clone)]
pub enum Js {
    Undef,
    Val(Value),
    Obj(Vec<(String, Js)>),
    Arr(Vec<Js>),
}

impl Js {
    pub fn str(s: impl Into<String>) -> Js {
        Js::Val(Value::String(s.into()))
    }

    pub fn bool(b: bool) -> Js {
        Js::Val(Value::Bool(b))
    }

    pub fn num(n: f64) -> Js {
        Js::Val(number(n))
    }

    pub fn obj<const N: usize>(entries: [(&str, Js); N]) -> Js {
        Js::Obj(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect(),
        )
    }

    /// Assigns a key of an object: an existing key keeps its position.
    pub fn set(&mut self, key: &str, value: Js) {
        if let Js::Obj(entries) = self {
            match entries.iter_mut().find(|(k, _)| k == key) {
                Some(entry) => entry.1 = value,
                None => entries.push((key.to_owned(), value)),
            }
        }
    }

    /// What `JSON.parse(JSON.stringify(value))` gives; `None` when the value is `undefined`.
    pub fn into_json(self) -> Option<Value> {
        match self {
            Js::Undef => None,
            Js::Val(v) => Some(v),
            Js::Obj(entries) => {
                let mut map = Map::new();
                for (k, v) in entries {
                    if let Some(v) = v.into_json() {
                        map.insert(k, v);
                    }
                }
                Some(Value::Object(map))
            }
            Js::Arr(items) => Some(Value::Array(
                items
                    .into_iter()
                    .map(|v| v.into_json().unwrap_or(Value::Null))
                    .collect(),
            )),
        }
    }
}

/// Copies an input value into the output.
pub fn js(v: V) -> Js {
    match v {
        None => Js::Undef,
        Some(v) => Js::Val(v.clone()),
    }
}

/// A JS number as JSON: `NaN` and the infinities become `null`, `-0` becomes `0`.
pub fn number(n: f64) -> Value {
    if !n.is_finite() {
        return Value::Null;
    }
    if n == n.trunc() && n.abs() < 9_007_199_254_740_992.0 {
        return Value::Number(Number::from(n as i64));
    }
    Number::from_f64(n).map_or(Value::Null, Value::Number)
}

/// `dot-prop`'s `setProperty` for a dotted path without array indexes: objects on the way
/// are created (or replace whatever is not an object) in call order.
pub fn prop_set(root: &mut Js, path: &str, value: Js) {
    let mut current = root;
    let mut parts = path.split('.').peekable();
    while let Some(part) = parts.next() {
        if !matches!(current, Js::Obj(_)) {
            *current = Js::Obj(Vec::new());
        }
        let Js::Obj(entries) = current else {
            unreachable!()
        };
        let index = match entries.iter().position(|(k, _)| k == part) {
            Some(index) => index,
            None => {
                entries.push((part.to_owned(), Js::Undef));
                entries.len() - 1
            }
        };
        if parts.peek().is_none() {
            entries[index].1 = value;
            return;
        }
        let next = &mut entries[index].1;
        let is_object = match next {
            Js::Obj(_) | Js::Arr(_) => true,
            Js::Val(v) => v.is_object() || v.is_array(),
            Js::Undef => false,
        };
        if !is_object {
            *next = Js::Obj(Vec::new());
        } else if let Js::Val(Value::Object(map)) = next {
            let converted = map
                .iter()
                .map(|(k, v)| (k.clone(), Js::Val(v.clone())))
                .collect();
            *next = Js::Obj(converted);
        }
        current = next;
    }
}

fn read_error(of: &str, key: &str) -> String {
    format!("TypeError: Cannot read properties of {of} (reading '{key}')")
}

/// `value.key`: throws on `undefined` and `null` as JavaScript does.
pub fn get<'a>(v: V<'a>, key: &str) -> Result<V<'a>, String> {
    match v {
        None => Err(read_error("undefined", key)),
        Some(Value::Null) => Err(read_error("null", key)),
        Some(Value::Object(map)) => Ok(map.get(key)),
        Some(Value::Array(items)) => Ok(array_index(key).and_then(|i| items.get(i))),
        Some(Value::String(s)) => Ok(array_index(key).and_then(|i| code_unit(s, i))),
        Some(_) => Ok(None),
    }
}

/// `string[index]`: the UTF-16 code unit there, as a string.
///
/// The one-unit strings are kept for the life of the process (there are at most 65536),
/// so that they can be handed out like the values of the input. Half of a surrogate pair
/// has no Rust string: it comes out as U+FFFD.
fn code_unit(s: &str, index: usize) -> Option<&'static Value> {
    static UNITS: LazyLock<Mutex<HashMap<u16, &'static Value>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let unit = s.encode_utf16().nth(index)?;
    let mut units = UNITS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Some(*units.entry(unit).or_insert_with(|| {
        let text = String::from_utf16_lossy(&[unit]);
        Box::leak(Box::new(Value::String(text)))
    }))
}

/// `value?.key`.
pub fn opt<'a>(v: V<'a>, key: &str) -> V<'a> {
    match v {
        None | Some(Value::Null) => None,
        _ => get(v, key).unwrap_or(None),
    }
}

/// `value[index]`.
pub fn at(v: V<'_>, index: usize) -> Result<V<'_>, String> {
    match v {
        Some(Value::Array(items)) => Ok(items.get(index)),
        Some(Value::String(s)) => Ok(code_unit(s, index)),
        _ => get(v, &index.to_string()),
    }
}

/// `value[key]` where the key is itself a value.
pub fn at_key<'a>(v: V<'a>, key: V) -> Result<V<'a>, String> {
    get(v, &to_string(key))
}

fn array_index(key: &str) -> Option<usize> {
    let canonical = key == "0" || (!key.starts_with('0') && !key.is_empty());
    if canonical && key.bytes().all(|b| b.is_ascii_digit()) {
        key.parse().ok()
    } else {
        None
    }
}

/// `value.length`, read as a number where it is one.
pub fn length(v: V) -> Result<Option<f64>, String> {
    match v {
        Some(Value::Array(items)) => Ok(Some(items.len() as f64)),
        Some(Value::String(s)) => Ok(Some(s.encode_utf16().count() as f64)),
        _ => Ok(get(v, "length")?.and_then(as_num)),
    }
}

/// Whether `value.length` is truthy.
pub fn has_length(v: V) -> Result<bool, String> {
    match v {
        Some(Value::Array(_) | Value::String(_)) => Ok(length(v)?.is_some_and(|n| n != 0.0)),
        _ => Ok(truthy(get(v, "length")?)),
    }
}

pub fn truthy(v: V) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

pub fn nullish(v: V) -> bool {
    matches!(v, None | Some(Value::Null))
}

/// The number, when `typeof value === "number"`.
pub fn as_num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

pub fn is_str(v: V, expected: &str) -> bool {
    matches!(v, Some(Value::String(s)) if s == expected)
}

pub fn is_bool(v: V, expected: bool) -> bool {
    matches!(v, Some(Value::Bool(b)) if *b == expected)
}

/// `value === n` for a number `n`.
pub fn is_num(v: V, expected: f64) -> bool {
    v.and_then(as_num) == Some(expected)
}

/// `value`, if `typeof value === "number"`, else `undefined`.
pub fn if_number(v: V) -> Js {
    match v {
        Some(n @ Value::Number(_)) => Js::Val(n.clone()),
        _ => Js::Undef,
    }
}

/// `String(value)`.
pub fn to_string(v: V) -> String {
    match v {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => match (n.as_i64(), n.as_u64()) {
            (Some(i), _) if i.unsigned_abs() < 1 << 53 => i.to_string(),
            (_, Some(u)) if u < 1 << 53 => u.to_string(),
            _ => number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        },
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => to_string(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

/// `Number.prototype.toString()`.
pub fn number_to_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_owned();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if n == 0.0 {
        return "0".to_owned();
    }
    let sign = if n < 0.0 { "-" } else { "" };
    // Rust prints the shortest digits that round-trip, as JavaScript does.
    let scientific = format!("{:e}", n.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .unwrap_or((scientific.as_str(), "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let point = exponent.parse::<i32>().unwrap_or(0) + 1;
    let body = if k <= point && point <= 21 {
        format!("{digits}{}", "0".repeat((point - k) as usize))
    } else if 0 < point && point <= 21 {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat((-point) as usize))
    } else {
        let e = point - 1;
        let e_sign = if e < 0 { '-' } else { '+' };
        if k == 1 {
            format!("{digits}e{e_sign}{}", e.abs())
        } else {
            format!("{}.{}e{e_sign}{}", &digits[..1], &digits[1..], e.abs())
        }
    };
    format!("{sign}{body}")
}

/// `Number(value)`.
pub fn to_number(v: V) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => string_to_number(s),
        Some(Value::Array(items)) => match items.as_slice() {
            [] => 0.0,
            [one] if !one.is_object() && !one.is_array() => to_number(Some(one)),
            _ => string_to_number(&to_string(v)),
        },
        Some(Value::Object(_)) => f64::NAN,
    }
}

fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// `Number(string)`.
pub fn string_to_number(s: &str) -> f64 {
    let s = s.trim_matches(is_js_whitespace);
    if s.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(digits) = s.strip_prefix(prefix) {
            if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return digits.chars().fold(0.0, |acc, c| {
                acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
            });
        }
    }
    let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
    if unsigned == "Infinity" {
        return if s.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let decimal = unsigned
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
        && unsigned.bytes().any(|b| b.is_ascii_digit());
    if !decimal {
        return f64::NAN;
    }
    s.parse().unwrap_or(f64::NAN)
}
