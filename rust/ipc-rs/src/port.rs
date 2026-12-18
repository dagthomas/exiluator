//! The Rust port of `ipc/`.
//!
//! Replace each `unimplemented!` with the port of the source function. Return `Err` where
//! the source throws or raises: the caller gets an error there too. After changing a
//! signature, run `rust-anything refresh` to regenerate the bindings. `rust-anything diff` checks
//! behavior against what the source recorded.

#![forbid(unsafe_code)]

const SEP: &str = " + ";

fn is_mod(key: &str) -> bool {
    matches!(key, "Ctrl" | "Shift" | "Alt")
}

fn hotkey_string(keys: &[String], ctrl: bool, shift: bool, alt: bool) -> String {
    let ctrl = ctrl || keys.iter().any(|k| k == "Ctrl");
    let shift = shift || keys.iter().any(|k| k == "Shift");
    let alt = alt || keys.iter().any(|k| k == "Alt");
    let rest: Vec<&str> = keys
        .iter()
        .map(String::as_str)
        .filter(|k| !is_mod(k))
        .collect();

    let modifier = match (ctrl, shift, alt) {
        (true, true, true) => "Ctrl + Shift + Alt",
        (false, true, true) => "Shift + Alt",
        (true, true, false) => "Ctrl + Shift",
        (true, false, true) => "Ctrl + Alt",
        (false, false, true) => "Alt",
        (true, false, false) => "Ctrl",
        (false, true, false) => "Shift",
        (false, false, false) => "",
    };

    let joined = rest.join(SEP);
    if !modifier.is_empty() && !rest.is_empty() {
        format!("{modifier}{SEP}{joined}")
    } else if joined.is_empty() {
        // `keys.join(' + ') || mod`: an empty join is falsy, so the modifier wins.
        modifier.to_owned()
    } else {
        joined
    }
}

/// Port of `hotkeyToString` (`ipc/KeyToCode.ts:227`).
pub fn hotkey_to_string(
    keys: Vec<String>,
    ctrl: Option<bool>,
    shift: Option<bool>,
    alt: Option<bool>,
) -> Result<String, String> {
    Ok(hotkey_string(
        &keys,
        ctrl.unwrap_or(false),
        shift.unwrap_or(false),
        alt.unwrap_or(false),
    ))
}

/// Port of `mergeTwoHotkeys` (`ipc/KeyToCode.ts:247`).
pub fn merge_two_hotkeys(str1: String, str2: String) -> Result<String, String> {
    // `new Set([...])` keeps the first occurrence of each key, in insertion order.
    let mut keys: Vec<String> = Vec::new();
    for key in str1.split(SEP).chain(str2.split(SEP)) {
        if !keys.iter().any(|k| k == key) {
            keys.push(key.to_owned());
        }
    }
    Ok(hotkey_string(&keys, false, false, false))
}

/// Port of `isModKey` (`ipc/KeyToCode.ts:254`).
pub fn is_mod_key(key: String) -> Result<serde_json::Value, String> {
    Ok(serde_json::Value::Bool(is_mod(&key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn modifiers_come_first_in_fixed_order() {
        assert_eq!(
            hotkey_string(&keys(&["D", "Alt", "Ctrl"]), false, false, false),
            "Ctrl + Alt + D"
        );
        assert_eq!(
            hotkey_string(&keys(&["F5"]), false, true, false),
            "Shift + F5"
        );
    }

    #[test]
    fn only_modifiers_or_nothing() {
        assert_eq!(
            hotkey_string(&keys(&["Shift"]), false, false, false),
            "Shift"
        );
        assert_eq!(hotkey_string(&[], false, false, false), "");
        // One empty key still counts as a key (`keys.length` is 1), as in the original.
        assert_eq!(hotkey_string(&keys(&[""]), true, false, false), "Ctrl + ");
        // Without a modifier the empty join is falsy and the (empty) modifier is returned.
        assert_eq!(hotkey_string(&keys(&[""]), false, false, false), "");
    }

    #[test]
    fn merge_dedupes_keeping_first() {
        assert_eq!(
            merge_two_hotkeys("Ctrl + D".into(), "Shift + D".into()).unwrap(),
            "Ctrl + Shift + D"
        );
        assert_eq!(merge_two_hotkeys(String::new(), String::new()).unwrap(), "");
    }
}
