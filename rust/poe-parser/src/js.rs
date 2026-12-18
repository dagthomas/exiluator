//! JavaScript semantics the original parser relies on: whitespace, number
//! parsing and formatting, UTF-16 lengths and regular expressions.

use fancy_regex::Regex;
use serde_json::Value;
use std::collections::HashMap;

/// `WhiteSpace` + `LineTerminator` of ECMAScript (what `trim` and `\s` use).
pub fn is_js_ws(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

pub fn trim(s: &str) -> &str {
    s.trim_matches(is_js_ws)
}

pub fn trim_start(s: &str) -> &str {
    s.trim_start_matches(is_js_ws)
}

pub fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_js_ws)
}

/// `String.prototype.length`.
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn decimal_prefix_len(s: &str, allow_infinity: bool) -> usize {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if allow_infinity && s[i..].starts_with("Infinity") {
        return i + "Infinity".len();
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        frac_digits = j - (i + 1);
        if int_digits > 0 || frac_digits > 0 {
            i = j;
        }
    }
    if int_digits == 0 && frac_digits == 0 {
        return 0;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    i
}

fn parse_decimal(s: &str) -> f64 {
    let (neg, rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let v = if rest == "Infinity" {
        f64::INFINITY
    } else {
        rest.parse::<f64>().unwrap_or(f64::NAN)
    };
    if neg { -v } else { v }
}

fn parse_radix(digits: &str, radix: u32) -> f64 {
    if digits.is_empty() {
        return f64::NAN;
    }
    let mut v = 0f64;
    for c in digits.chars() {
        match c.to_digit(radix) {
            Some(d) => v = v * radix as f64 + d as f64,
            None => return f64::NAN,
        }
    }
    v
}

/// `Number(string)`.
pub fn number(s: &str) -> f64 {
    let t = trim(s);
    if t.is_empty() {
        return 0.0;
    }
    let lower2 = t.get(..2).map(|p| p.to_ascii_lowercase());
    match lower2.as_deref() {
        Some("0x") => return parse_radix(&t[2..], 16),
        Some("0o") => return parse_radix(&t[2..], 8),
        Some("0b") => return parse_radix(&t[2..], 2),
        _ => {}
    }
    if decimal_prefix_len(t, true) == t.len() {
        parse_decimal(t)
    } else {
        f64::NAN
    }
}

/// `Number(value)` where `None` is `undefined`.
pub fn number_opt(s: Option<&str>) -> f64 {
    s.map_or(f64::NAN, number)
}

/// `parseInt(string, 10)`.
pub fn parse_int(s: &str) -> f64 {
    let t = trim_start(s);
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return f64::NAN;
    }
    let v = t[start..i].parse::<f64>().unwrap_or(f64::NAN);
    if b[0] == b'-' { -v } else { v }
}

/// `parseFloat(string)`.
pub fn parse_float(s: &str) -> f64 {
    let t = trim_start(s);
    let len = decimal_prefix_len(t, true);
    if len == 0 {
        return f64::NAN;
    }
    parse_decimal(&t[..len])
}

/// A number as `JSON.stringify` writes it (`NaN` and infinities become `null`).
pub fn num(v: f64) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    if v == v.trunc() && v.abs() < 9_007_199_254_740_992.0 {
        return Value::from(v as i64);
    }
    serde_json::Number::from_f64(v).map_or(Value::Null, Value::Number)
}

/// `Number.prototype.toString()` for the magnitudes game data uses.
pub fn num_to_string(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if v == v.trunc() && v.abs() < 1e21 {
        return format!("{}", v as i128);
    }
    format!("{v}")
}

/// `Math.round`.
pub fn math_round(v: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    let f = v.floor();
    if v - f >= 0.5 { f + 1.0 } else { f }
}

/// `Math.max` of two values (NaN wins).
pub fn math_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Math.min` of two values (NaN wins).
pub fn math_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// JS truthiness of a JSON value.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Reorders object keys the way a JS engine enumerates them: integer-like keys
/// first in ascending order, then the rest in insertion order.
pub fn normalize_key_order(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(normalize_key_order),
        Value::Object(m) => {
            for (_, child) in m.iter_mut() {
                normalize_key_order(child);
            }
            if m.keys().any(|k| array_index(k).is_some()) {
                let old = std::mem::take(m);
                let (mut ints, rest): (Vec<_>, Vec<_>) =
                    old.into_iter().partition(|(k, _)| array_index(k).is_some());
                ints.sort_by_key(|(k, _)| array_index(k));
                m.extend(ints);
                m.extend(rest);
            }
        }
        _ => {}
    }
}

fn array_index(k: &str) -> Option<u32> {
    if k.is_empty() || (k.len() > 1 && k.starts_with('0')) || !k.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    k.parse::<u32>().ok().filter(|n| *n != u32::MAX)
}

const WS_CLASS: &str = r"\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}";

/// Rewrites a JavaScript regular expression source so the Rust engines give it
/// the JavaScript meaning (ASCII `\d`/`\w`, JS `\s`, `.` without line terminators).
pub fn translate_regex(source: &str, flags: &str) -> String {
    let dot_all = flags.contains('s');
    let mut out = String::new();
    let mut inline = String::new();
    if flags.contains('i') {
        inline.push('i');
    }
    if flags.contains('m') {
        inline.push('m');
    }
    if !inline.is_empty() {
        out.push_str(&format!("(?{inline})"));
    }
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0;
    let mut in_class = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            let n = chars[i + 1];
            i += 2;
            match (n, in_class) {
                ('d', false) => out.push_str("[0-9]"),
                ('d', true) => out.push_str("0-9"),
                ('D', false) => out.push_str("[^0-9]"),
                ('w', false) => out.push_str("[A-Za-z0-9_]"),
                ('w', true) => out.push_str("A-Za-z0-9_"),
                ('W', false) => out.push_str("[^A-Za-z0-9_]"),
                ('s', false) => out.push_str(&format!("[{WS_CLASS}]")),
                ('s', true) => out.push_str(WS_CLASS),
                ('S', false) => out.push_str(&format!("[^{WS_CLASS}]")),
                ('b', false) => out.push_str(r"(?-u:\b)"),
                ('B', false) => out.push_str(r"(?-u:\B)"),
                ('/', _) => out.push('/'),
                ('u', _)
                    if i + 4 <= chars.len()
                        && chars[i..i + 4].iter().all(|c| c.is_ascii_hexdigit()) =>
                {
                    let hex: String = chars[i..i + 4].iter().collect();
                    out.push_str(&format!(r"\x{{{hex}}}"));
                    i += 4;
                }
                _ => {
                    out.push('\\');
                    out.push(n);
                }
            }
            continue;
        }
        i += 1;
        if in_class {
            match c {
                ']' => {
                    in_class = false;
                    out.push(']');
                }
                '[' => out.push_str(r"\["),
                '&' => out.push_str(r"\&"),
                '~' => out.push_str(r"\~"),
                _ => out.push(c),
            }
            continue;
        }
        match c {
            '[' => {
                in_class = true;
                out.push('[');
                if i < chars.len() && chars[i] == '^' {
                    out.push('^');
                    i += 1;
                }
            }
            '.' if !dot_all => out.push_str(r"[^\n\r\x{2028}\x{2029}]"),
            '.' => out.push_str(r"(?s:.)"),
            '{' => {
                // a literal brace unless it is a quantifier
                let rest: String = chars[i..].iter().take(24).collect();
                let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
                let after = &rest[digits..];
                let quant = digits > 0
                    && (after.starts_with('}')
                        || (after.starts_with(',')
                            && after[1..]
                                .trim_start_matches(|c: char| c.is_ascii_digit())
                                .starts_with('}')));
                if quant {
                    out.push('{');
                    // copy through the closing brace
                    while i < chars.len() {
                        let q = chars[i];
                        out.push(q);
                        i += 1;
                        if q == '}' {
                            break;
                        }
                    }
                } else {
                    out.push_str(r"\{");
                }
            }
            '}' => out.push_str(r"\}"),
            _ => out.push(c),
        }
    }
    out
}

/// The result of `RegExp.prototype.exec`.
#[derive(Debug, Clone)]
pub struct JsMatch {
    /// Positional groups, index 0 is the whole match.
    pub groups: Vec<Option<String>>,
    /// `match.groups`; `None` when the expression has no named groups.
    pub named: Option<HashMap<String, Option<String>>>,
}

impl JsMatch {
    pub fn get(&self, index: usize) -> Option<&str> {
        self.groups.get(index).and_then(|g| g.as_deref())
    }

    /// `match.groups[name]` (`None` is `undefined`).
    pub fn name(&self, name: &str) -> Option<&str> {
        self.named.as_ref()?.get(name)?.as_deref()
    }
}

/// A JavaScript regular expression without the `g`/`y` flags.
#[derive(Debug, Clone)]
pub struct JsRegex {
    re: Regex,
    names: Vec<Option<String>>,
}

impl JsRegex {
    pub fn new(source: &str, flags: &str) -> Result<JsRegex, String> {
        let re = Regex::new(&translate_regex(source, flags))
            .map_err(|e| format!("regex /{source}/{flags}: {e}"))?;
        let names = re.capture_names().map(|n| n.map(str::to_string)).collect();
        Ok(JsRegex { re, names })
    }

    pub fn test(&self, text: &str) -> bool {
        self.re.is_match(text).unwrap_or(false)
    }

    pub fn exec(&self, text: &str) -> Option<JsMatch> {
        let caps = self.re.captures(text).ok()??;
        let groups: Vec<Option<String>> = (0..caps.len())
            .map(|i| caps.get(i).map(|m| m.as_str().to_string()))
            .collect();
        let named = if self.names.iter().any(Option::is_some) {
            Some(
                self.names
                    .iter()
                    .enumerate()
                    .filter_map(|(i, n)| n.clone().map(|n| (n, groups[i].clone())))
                    .collect(),
            )
        } else {
            None
        };
        Some(JsMatch { groups, named })
    }
}
