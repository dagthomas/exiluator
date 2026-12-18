//! Key names used in the config and their Windows virtual-key codes.
//!
//! The table is `KeyToCode` from `ipc/KeyToCode.ts`; its values are Windows virtual-key codes.

pub const VK_SHIFT: u16 = 16;
pub const VK_CONTROL: u16 = 17;
pub const VK_ALT: u16 = 18;

pub const VK_BACKSPACE: u16 = 8;
pub const VK_ENTER: u16 = 13;
pub const VK_ESCAPE: u16 = 27;
pub const VK_HOME: u16 = 36;
pub const VK_ARROW_LEFT: u16 = 37;
pub const VK_ARROW_UP: u16 = 38;
pub const VK_ARROW_RIGHT: u16 = 39;
pub const VK_DELETE: u16 = 46;
pub const VK_A: u16 = 65;
pub const VK_C: u16 = 67;
pub const VK_F: u16 = 70;
pub const VK_V: u16 = 86;

const KEY_TO_CODE: &[(&str, u16)] = &[
    ("Backspace", VK_BACKSPACE),
    ("Tab", 9),
    ("Enter", VK_ENTER),
    ("Shift", VK_SHIFT),
    ("Ctrl", VK_CONTROL),
    ("Alt", VK_ALT),
    ("CapsLock", 20),
    ("Escape", VK_ESCAPE),
    ("Space", 32),
    ("PageUp", 33),
    ("PageDown", 34),
    ("End", 35),
    ("Home", VK_HOME),
    ("ArrowLeft", VK_ARROW_LEFT),
    ("ArrowUp", VK_ARROW_UP),
    ("ArrowRight", VK_ARROW_RIGHT),
    ("ArrowDown", 40),
    ("Insert", 45),
    ("Delete", VK_DELETE),
    ("0", 48),
    ("1", 49),
    ("2", 50),
    ("3", 51),
    ("4", 52),
    ("5", 53),
    ("6", 54),
    ("7", 55),
    ("8", 56),
    ("9", 57),
    ("A", VK_A),
    ("B", 66),
    ("C", VK_C),
    ("D", 68),
    ("E", 69),
    ("F", VK_F),
    ("G", 71),
    ("H", 72),
    ("I", 73),
    ("J", 74),
    ("K", 75),
    ("L", 76),
    ("M", 77),
    ("N", 78),
    ("O", 79),
    ("P", 80),
    ("Q", 81),
    ("R", 82),
    ("S", 83),
    ("T", 84),
    ("U", 85),
    ("V", VK_V),
    ("W", 87),
    ("X", 88),
    ("Y", 89),
    ("Z", 90),
    ("Numpad0", 96),
    ("Numpad1", 97),
    ("Numpad2", 98),
    ("Numpad3", 99),
    ("Numpad4", 100),
    ("Numpad5", 101),
    ("Numpad6", 102),
    ("Numpad7", 103),
    ("Numpad8", 104),
    ("Numpad9", 105),
    ("NumpadMultiply", 106),
    ("NumpadAdd", 107),
    ("NumpadSubtract", 109),
    ("NumpadDecimal", 110),
    ("NumpadDivide", 111),
    ("F1", 112),
    ("F2", 113),
    ("F3", 114),
    ("F4", 115),
    ("F5", 116),
    ("F6", 117),
    ("F7", 118),
    ("F8", 119),
    ("F9", 120),
    ("F10", 121),
    ("F11", 122),
    ("F12", 123),
    ("F13", 124),
    ("F14", 125),
    ("F15", 126),
    ("F16", 127),
    ("F17", 128),
    ("F18", 129),
    ("F19", 130),
    ("F20", 131),
    ("F21", 132),
    ("F22", 133),
    ("F23", 134),
    ("F24", 135),
    ("Semicolon", 186),
    ("Equal", 187),
    ("Comma", 188),
    ("Minus", 189),
    ("Period", 190),
    ("Slash", 191),
    ("Backquote", 192),
    ("BracketLeft", 219),
    ("Backslash", 220),
    ("BracketRight", 221),
    ("Quote", 222),
];

/// Virtual-key code of a key name from the config (`KeyToCode[name]`).
pub fn code_of(name: &str) -> Option<u16> {
    KEY_TO_CODE
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, code)| *code)
}

/// Key name of a virtual-key code (`CodeToKey[code]`).
pub fn name_of(code: u16) -> Option<&'static str> {
    KEY_TO_CODE
        .iter()
        .find(|(_, c)| *c == code)
        .map(|(key, _)| *key)
}

/// Name of a virtual-key code as the low-level keyboard hook reports it, where the left and
/// right modifier keys have codes of their own.
pub fn hook_name_of(code: u16) -> Option<&'static str> {
    match code {
        160 => Some("Shift"),
        161 => Some("ShiftRight"),
        162 => Some("Ctrl"),
        163 => Some("CtrlRight"),
        164 => Some("Alt"),
        165 => Some("AltRight"),
        _ => name_of(code),
    }
}

/// Keys that need the "extended key" flag when they are synthesized.
pub fn is_extended(code: u16) -> bool {
    matches!(code, 33..=40 | 45 | 46 | 111)
}

/// Splits a shortcut such as `Ctrl + Shift + D` into modifier flags and the main key's code.
/// `None` when a key is unknown or there is not exactly one non-modifier key.
pub fn parse_shortcut(shortcut: &str) -> Option<ParsedShortcut> {
    let mut parsed = ParsedShortcut::default();
    let mut main = None;
    for key in shortcut.split(" + ") {
        match key {
            "Ctrl" => parsed.ctrl = true,
            "Shift" => parsed.shift = true,
            "Alt" => parsed.alt = true,
            other => {
                if main.is_some() {
                    return None;
                }
                main = Some(code_of(other)?);
            }
        }
    }
    parsed.code = main?;
    Some(parsed)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ParsedShortcut {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub code: u16,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        assert_eq!(
            parse_shortcut("Ctrl + Shift + D"),
            Some(ParsedShortcut {
                ctrl: true,
                shift: true,
                alt: false,
                code: 68
            })
        );
        assert_eq!(parse_shortcut("F5").map(|p| p.code), Some(116));
        assert_eq!(parse_shortcut("Ctrl"), None);
        assert_eq!(parse_shortcut("Ctrl + Nope"), None);
    }

    #[test]
    fn names_round_trip() {
        assert_eq!(name_of(code_of("NumpadAdd").unwrap()), Some("NumpadAdd"));
        assert_eq!(hook_name_of(164), Some("Alt"));
    }
}
