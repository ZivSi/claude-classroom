//! Small helpers for texts. Lengths count in UTF-16 units, because the limits of messages and files do.

/// The length in UTF-16 units.
pub fn len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// The longest start of a text with at most that many UTF-16 units. Never cuts a character in half.
pub fn head(text: &str, max: usize) -> &str {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units > max {
            return text.get(..at).unwrap_or("");
        }
    }
    text
}

/// These turn the order of the letters around, so that something else is read than what is there, or begin a new line.
fn misleads(c: char) -> bool {
    matches!(c, '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Nobody sees these in a line that they write or paste, but Claude would read them: whole sentences can hide like that in text that was
/// copied. Marks that languages and emoji need are not among them.
pub fn is_unseen(c: char) -> bool {
    misleads(c)
        || matches!(c, '\u{AD}' | '\u{34F}' | '\u{115F}' | '\u{1160}' | '\u{200B}' | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0D}' | '\u{FEFF}' | '\u{FFA0}')
        || matches!(c, '\u{FFF9}'..='\u{FFFB}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}')
}

/// Flattens control characters and shortens, because report text is shown on screen.
pub fn clean(text: &str, max: usize) -> String {
    let start = head(text, max + 1);
    // What does not fit was cut off in the middle of a character.
    let cut = start.len() < text.len() && len(start) <= max;
    let flat: String = start.chars().map(|c| if c.is_control() || misleads(c) { ' ' } else { c }).collect();
    let trimmed = if cut { flat.trim_start() } else { flat.trim() };
    if len(trimmed) + usize::from(cut) <= max {
        return trimmed.into();
    }
    let mut result = String::from(head(trimmed, max.saturating_sub(1)));
    result.push('…');
    result
}

/// 1234 is "1.2K".
pub fn short_number(n: i64) -> String {
    // What would be rounded to "1000K" is a million.
    match n {
        ..1000 => n.to_string(),
        1000..999_950 => format!("{}K", (n as f64 / 100.0).round() / 10.0),
        999_950..999_995_000 => format!("{}M", (n as f64 / 10_000.0).round() / 100.0),
        _ => format!("{}B", (n as f64 / 10_000_000.0).round() / 100.0),
    }
}
