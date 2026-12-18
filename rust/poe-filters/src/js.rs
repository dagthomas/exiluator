//! A small model of JavaScript values: enough to port the filter code with the same
//! property order, `undefined` handling, truthiness and number semantics as the original.
use indexmap::IndexMap;
use serde_json::Value;
use std::sync::Arc;

/// `Err` carries `"ClassName: message"` of the error the original would throw.
pub type R<T> = Result<T, String>;
pub type Obj = IndexMap<String, Js>;

#[derive(Clone, Debug)]
pub enum Js {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(Arc<str>),
    Arr(Arc<Vec<Js>>),
    Obj(Arc<Obj>),
}

impl From<f64> for Js {
    fn from(v: f64) -> Js {
        Js::Num(v)
    }
}
impl From<bool> for Js {
    fn from(v: bool) -> Js {
        Js::Bool(v)
    }
}
impl From<&str> for Js {
    fn from(v: &str) -> Js {
        Js::Str(Arc::from(v))
    }
}
impl From<String> for Js {
    fn from(v: String) -> Js {
        Js::Str(Arc::from(v))
    }
}
impl From<Vec<Js>> for Js {
    fn from(v: Vec<Js>) -> Js {
        Js::Arr(Arc::new(v))
    }
}
impl From<Obj> for Js {
    fn from(v: Obj) -> Js {
        Js::Obj(Arc::new(v))
    }
}

/// Object literal: `obj! { "a" => 1.0, "b" => Js::Undef }`.
#[macro_export]
macro_rules! obj {
    ($($k:expr => $v:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut o = $crate::js::Obj::new();
        $( o.insert(String::from($k), $crate::js::Js::from($v)); )*
        o
    }};
}

/// Object literal as a value.
#[macro_export]
macro_rules! jsobj {
    ($($t:tt)*) => { $crate::js::Js::from($crate::obj!{$($t)*}) };
}

fn read_error(of: &str, key: &str) -> String {
    format!("TypeError: Cannot read properties of {of} (reading '{key}')")
}

impl Js {
    pub fn from_json(v: &Value) -> Js {
        match v {
            Value::Null => Js::Null,
            Value::Bool(b) => Js::Bool(*b),
            Value::Number(n) => Js::Num(n.as_f64().unwrap_or(f64::NAN)),
            Value::String(s) => Js::Str(Arc::from(s.as_str())),
            Value::Array(a) => Js::Arr(Arc::new(a.iter().map(Js::from_json).collect())),
            Value::Object(o) => Js::Obj(Arc::new(
                o.iter()
                    .map(|(k, v)| (k.clone(), Js::from_json(v)))
                    .collect(),
            )),
        }
    }

    /// What `JSON.parse(JSON.stringify(value))` gives, as a JSON value.
    /// `None` stands for a top-level `undefined`.
    pub fn to_json(&self) -> Option<Value> {
        Some(match self {
            Js::Undef => return None,
            Js::Null => Value::Null,
            Js::Bool(b) => Value::Bool(*b),
            Js::Num(n) => num_to_json(*n),
            Js::Str(s) => Value::String(s.to_string()),
            Js::Arr(a) => Value::Array(
                a.iter()
                    .map(|v| v.to_json().unwrap_or(Value::Null))
                    .collect(),
            ),
            Js::Obj(o) => {
                let mut out = serde_json::Map::new();
                for (k, v) in int_keys_first(o) {
                    if let Some(v) = v.to_json() {
                        out.insert(k.clone(), v);
                    }
                }
                Value::Object(out)
            }
        })
    }

    /// `JSON.parse(JSON.stringify(value))` as a value of this model.
    pub fn json_roundtrip(&self) -> Js {
        match self.to_json() {
            Some(v) => Js::from_json(&v),
            None => Js::Undef,
        }
    }

    /// Property read `value.key`.
    pub fn get(&self, key: &str) -> R<Js> {
        match self {
            Js::Undef => Err(read_error("undefined", key)),
            Js::Null => Err(read_error("null", key)),
            Js::Obj(o) => Ok(o.get(key).cloned().unwrap_or(Js::Undef)),
            Js::Arr(a) => Ok(if key == "length" {
                Js::Num(a.len() as f64)
            } else {
                match array_index(key) {
                    Some(i) => a.get(i).cloned().unwrap_or(Js::Undef),
                    None => Js::Undef,
                }
            }),
            Js::Str(s) => Ok(if key == "length" {
                Js::Num(s.encode_utf16().count() as f64)
            } else {
                Js::Undef
            }),
            _ => Ok(Js::Undef),
        }
    }

    /// Property read `value?.key`.
    pub fn opt(&self, key: &str) -> Js {
        match self {
            Js::Undef | Js::Null => Js::Undef,
            _ => self.get(key).unwrap_or(Js::Undef),
        }
    }

    /// `value.a.b.c`.
    pub fn path(&self, keys: &[&str]) -> R<Js> {
        let mut cur = self.clone();
        for key in keys {
            cur = cur.get(key)?;
        }
        Ok(cur)
    }

    /// `array[index]`.
    pub fn at(&self, index: usize) -> R<Js> {
        match self {
            Js::Arr(a) => Ok(a.get(index).cloned().unwrap_or(Js::Undef)),
            _ => self.get(&index.to_string()),
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            Js::Undef | Js::Null => false,
            Js::Bool(b) => *b,
            Js::Num(n) => !(*n == 0.0 || n.is_nan()),
            Js::Str(s) => !s.is_empty(),
            Js::Arr(_) | Js::Obj(_) => true,
        }
    }

    /// `value == null`.
    pub fn is_nullish(&self) -> bool {
        matches!(self, Js::Undef | Js::Null)
    }

    pub fn is_undef(&self) -> bool {
        matches!(self, Js::Undef)
    }

    /// `a ?? b`.
    pub fn or_nullish(self, other: Js) -> Js {
        if self.is_nullish() { other } else { self }
    }

    /// `a || b`.
    pub fn or(self, other: Js) -> Js {
        if self.truthy() { self } else { other }
    }

    /// `a === b`.
    pub fn seq(&self, other: &Js) -> bool {
        match (self, other) {
            (Js::Undef, Js::Undef) | (Js::Null, Js::Null) => true,
            (Js::Bool(a), Js::Bool(b)) => a == b,
            (Js::Num(a), Js::Num(b)) => a == b,
            (Js::Str(a), Js::Str(b)) => a == b,
            (Js::Arr(a), Js::Arr(b)) => Arc::ptr_eq(a, b),
            (Js::Obj(a), Js::Obj(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// `value === "text"`.
    pub fn is(&self, text: &str) -> bool {
        matches!(self, Js::Str(s) if &**s == text)
    }

    /// `value === number`.
    pub fn is_num(&self, n: f64) -> bool {
        matches!(self, Js::Num(v) if *v == n)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Js::Str(s) => Some(s),
            _ => None,
        }
    }

    /// `Number(value)`.
    pub fn num(&self) -> f64 {
        match self {
            Js::Undef => f64::NAN,
            Js::Null => 0.0,
            Js::Bool(b) => f64::from(u8::from(*b)),
            Js::Num(n) => *n,
            Js::Str(s) => str_to_number(s),
            Js::Arr(a) => match a.len() {
                0 => 0.0,
                1 => match &a[0] {
                    Js::Undef | Js::Null => 0.0,
                    Js::Arr(_) | Js::Obj(_) => f64::NAN,
                    v => str_to_number(&v.to_js_string()),
                },
                _ => f64::NAN,
            },
            Js::Obj(_) => f64::NAN,
        }
    }

    /// `String(value)`, for the values that reach string contexts here.
    pub fn to_js_string(&self) -> String {
        match self {
            Js::Undef => "undefined".into(),
            Js::Null => "null".into(),
            Js::Bool(b) => b.to_string(),
            Js::Num(n) => num_to_js_string(*n),
            Js::Str(s) => s.to_string(),
            Js::Arr(a) => a
                .iter()
                .map(|v| {
                    if v.is_nullish() {
                        String::new()
                    } else {
                        v.to_js_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(","),
            Js::Obj(_) => "[object Object]".into(),
        }
    }

    /// The elements, for `value.method(...)` where `method` is an array method.
    pub fn list(&self, expr: &str, method: &str) -> R<&[Js]> {
        match self {
            Js::Arr(a) => Ok(a),
            Js::Undef => Err(read_error("undefined", method)),
            Js::Null => Err(read_error("null", method)),
            _ => Err(format!("TypeError: {expr}.{method} is not a function")),
        }
    }

    /// `array.includes(value)` / `string.includes(value)`.
    pub fn includes(&self, expr: &str, value: &Js) -> R<bool> {
        match self {
            Js::Str(s) => Ok(s.contains(&value.to_js_string())),
            _ => Ok(self.list(expr, "includes")?.iter().any(|v| {
                v.seq(value)
                    || matches!((v, value), (Js::Num(a), Js::Num(b)) if a.is_nan() && b.is_nan())
            })),
        }
    }

    /// `object.key = value` on a value known to be held uniquely enough to copy on write.
    pub fn set(&mut self, key: &str, value: Js) -> R<()> {
        match self {
            Js::Obj(o) => {
                Arc::make_mut(o).insert(key.to_string(), value);
                Ok(())
            }
            Js::Undef => Err(set_error("undefined", key)),
            Js::Null => Err(set_error("null", key)),
            _ => Ok(()),
        }
    }
}

fn set_error(of: &str, key: &str) -> String {
    format!("TypeError: Cannot set properties of {of} (setting '{key}')")
}

/// `object.p1.p2.key = value`.
pub fn set_in(object: &mut Obj, path: &[&str], key: &str, value: Js) -> R<()> {
    let Some((first, rest)) = path.split_first() else {
        object.insert(key.to_string(), value);
        return Ok(());
    };
    let next_key = rest.first().copied();
    match object.get_mut(*first) {
        Some(Js::Obj(inner)) => set_in(Arc::make_mut(inner), rest, key, value),
        Some(Js::Null) => Err(match next_key {
            Some(next) => read_error("null", next),
            None => set_error("null", key),
        }),
        None | Some(Js::Undef) => Err(match next_key {
            Some(next) => read_error("undefined", next),
            None => set_error("undefined", key),
        }),
        Some(_) => Ok(()),
    }
}

/// An object's own keys in JavaScript order: array indices ascending, then the rest as inserted.
fn int_keys_first(o: &Obj) -> Vec<(&String, &Js)> {
    if !o.keys().any(|k| array_index(k).is_some()) {
        return o.iter().collect();
    }
    let mut ints: Vec<(usize, (&String, &Js))> = Vec::new();
    let mut rest = Vec::new();
    for entry in o.iter() {
        match array_index(entry.0) {
            Some(i) => ints.push((i, entry)),
            None => rest.push(entry),
        }
    }
    ints.sort_by_key(|(i, _)| *i);
    ints.into_iter().map(|(_, e)| e).chain(rest).collect()
}

/// A canonical array index (`"0"`, `"12"`, not `"01"`).
fn array_index(key: &str) -> Option<usize> {
    if key.is_empty() || key.len() > 10 || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if key.len() > 1 && key.starts_with('0') {
        return None;
    }
    key.parse::<u64>()
        .ok()
        .filter(|n| *n < 4_294_967_295)
        .map(|n| n as usize)
}

fn num_to_json(n: f64) -> Value {
    if !n.is_finite() {
        return Value::Null;
    }
    if n == n.trunc() && n.abs() < 9_007_199_254_740_992.0 {
        return Value::from(n as i64);
    }
    serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
}

fn num_to_js_string(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else if n == n.trunc() && n.abs() < 1e21 {
        format!("{}", n as i128)
    } else {
        // Shortest round-trip digits, as JavaScript prints them for the magnitudes seen here.
        format!("{n}")
    }
}

/// `Number(string)`.
pub fn str_to_number(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let lower = t.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = lower.strip_prefix(prefix) {
            if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return digits.chars().fold(0.0, |acc, c| {
                acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
            });
        }
    }
    let decimal = t
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    if !decimal || !t.bytes().any(|b| b.is_ascii_digit()) {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `Math.max(a, b)`.
pub fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() { b } else { a }
    } else if a > b {
        a
    } else {
        b
    }
}

/// `Math.min(a, b)`.
pub fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() { a } else { b }
    } else if a < b {
        a
    } else {
        b
    }
}

/// `Math.sign(x)`.
pub fn js_sign(x: f64) -> f64 {
    if x.is_nan() || x == 0.0 {
        x
    } else if x > 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// `Math.pow(10, places)` for the decimal places used here.
pub fn pow10(places: f64) -> f64 {
    if (0.0..=22.0).contains(&places) && places == places.trunc() {
        let mut out = 1.0;
        for _ in 0..(places as u32) {
            out *= 10.0;
        }
        out
    } else {
        10f64.powf(places)
    }
}
