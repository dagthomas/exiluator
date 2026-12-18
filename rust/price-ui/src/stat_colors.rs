//! Game colours for modifier text: each damage type, defence and attribute in its own colour,
//! as players know them. Red is fire, armour, strength and life. Green is evasion and dexterity;
//! purple is chaos. Blue is cold, energy shield, intelligence and mana. Yellow is lightning.
//! Numbers are set in bold. The rest of the text stays a soft white, so the colours stand out.

use std::ops::Range;

use gpui::{FontWeight, HighlightStyle, StyledText, rgb};

pub const FIRE: u32 = 0xff6a55;
pub const COLD: u32 = 0x5fb4ff;
pub const LIGHTNING: u32 = 0xffd54a;
pub const CHAOS: u32 = 0xd070ff;
pub const EVASION: u32 = 0x7bdc6e;
pub const PHYSICAL: u32 = 0xd2b48c;
pub const LIFE: u32 = 0xff5f7e;
pub const MANA: u32 = 0x4f8dff;
pub const SPIRIT: u32 = 0xe9d8a6;
pub const ELEMENTAL: u32 = 0xffa64d;
/// The text around the coloured words.
pub const SOFT: u32 = 0xc4c8d4;

/// Longer phrases first: "Energy Shield" before "Shield", "Fire Resistance" before "Fire".
const WORDS: &[(&str, u32)] = &[
    ("all Elemental Resistances", ELEMENTAL),
    ("Elemental Resistances", ELEMENTAL),
    ("Elemental Damage", ELEMENTAL),
    ("Fire Resistance", FIRE),
    ("Cold Resistance", COLD),
    ("Lightning Resistance", LIGHTNING),
    ("Chaos Resistance", CHAOS),
    ("Energy Shield", COLD),
    ("Physical Damage", PHYSICAL),
    ("all Attributes", ELEMENTAL),
    ("Strength", FIRE),
    ("Dexterity", EVASION),
    ("Intelligence", COLD),
    ("Armour", FIRE),
    ("Evasion Rating", EVASION),
    ("Evasion", EVASION),
    ("maximum Life", LIFE),
    ("Life", LIFE),
    ("maximum Mana", MANA),
    ("Mana", MANA),
    ("Spirit", SPIRIT),
    ("Fire", FIRE),
    ("Ignite", FIRE),
    ("Cold", COLD),
    ("Freeze", COLD),
    ("Chill", COLD),
    ("Lightning", LIGHTNING),
    ("Shock", LIGHTNING),
    ("Chaos", CHAOS),
    ("Poison", CHAOS),
    ("Physical", PHYSICAL),
    ("Bleeding", PHYSICAL),
    ("Elemental", ELEMENTAL),
];

fn is_word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '\'')
}

/// The coloured words of `text`, in order, never overlapping.
fn words(text: &str) -> Vec<(Range<usize>, u32)> {
    let mut found: Vec<(Range<usize>, u32)> = Vec::new();
    for (word, color) in WORDS {
        for (at, _) in text.match_indices(word) {
            let end = at + word.len();
            // Whole words only ("Life" not in "Lifeline"; a plural "s" allowed).
            let after = text[end..].chars().next();
            let end = if after == Some('s') && !is_word(text[end + 1..].chars().next()) { end + 1 } else { end };
            if is_word(text[..at].chars().next_back()) || is_word(text[end..].chars().next()) {
                continue;
            }
            if found.iter().any(|(r, _)| r.start < end && at < r.end) {
                continue;
            }
            found.push((at..end, *color));
        }
    }
    found.sort_by_key(|(r, _)| r.start);
    found
}

/// The numbers of `text`: "+125(120-139)", "43%", "1.5".
fn numbers(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    let mut chars = text.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        let next_digit = chars.peek().is_some_and(|(_, n)| n.is_ascii_digit());
        let part = ch.is_ascii_digit()
            || (start.is_some() && matches!(ch, '.' | '%' | '(' | ')' | '-' | '–'))
            || (start.is_none() && matches!(ch, '+' | '-' | '(') && next_digit);
        match (part, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(s..text.len());
    }
    out
}

/// `text` with its coloured words and bold numbers. Give the element `SOFT` as its colour.
pub fn tinted(text: impl Into<String>) -> StyledText {
    let text: String = text.into();
    let mut runs: Vec<(Range<usize>, HighlightStyle)> = words(&text)
        .into_iter()
        .map(|(r, color)| (r, HighlightStyle { color: Some(rgb(color).into()), ..Default::default() }))
        .collect();
    for r in numbers(&text) {
        if !runs.iter().any(|(w, _)| w.start < r.end && r.start < w.end) {
            let style = HighlightStyle { color: Some(rgb(0xffffff).into()), font_weight: Some(FontWeight::BOLD), ..Default::default() };
            runs.push((r, style));
        }
    }
    runs.sort_by_key(|(r, _)| r.start);
    StyledText::new(text).with_highlights(runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_whole_words_longest_first() {
        let text = "+43(41-45)% to Fire Resistance";
        let w = words(text);
        assert_eq!(w.len(), 1);
        assert_eq!(&text[w[0].0.clone()], "Fire Resistance");
        assert_eq!(w[0].1, FIRE);
        let es = words("+50 to maximum Energy Shield");
        assert_eq!(es[0].1, COLD);
        assert!(words("Lifeline").is_empty());
        assert_eq!(words("+6(5-8) to Strength")[0].1, FIRE);
        assert_eq!(words("+210 to Evasion Rating")[0].1, EVASION);
        assert_eq!(words("+12% to Chaos Resistance")[0].1, CHAOS);
    }

    #[test]
    fn finds_the_numbers() {
        let text = "+125(120-139) to maximum Life, 1.5% more";
        let n: Vec<&str> = numbers(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(n, ["+125(120-139)", "1.5%"]);
    }
}
