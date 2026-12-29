//! Whether Claude guesses, does not know what is wanted, or has no idea any more, from what it writes while it works. Only well-known words
//! of its own count, so no model is asked. The reporter sends only which words these were.

use crate::markdown::{parts, Block};
use crate::text;
use serde::{Deserialize, Serialize};

/// What one message of Claude shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Doubt {
    /// One of the names below. A newer reporter can know more of them.
    pub kind: String,
    /// The words that show it, such as "i assume".
    pub words: String,
}

/// It has found out what it did not know, so earlier doubts are over.
pub(crate) const SURE: &str = "sure";
/// It does not know what the person wants.
pub(crate) const UNCLEAR: &str = "unclear";
/// What it tried did not help.
pub(crate) const LOST: &str = "lost";
pub(crate) const GUESS: &str = "guess";
/// Only a small word. One of them means nothing.
pub(crate) const MAYBE: &str = "maybe";

/// In small letters. The first that fits counts.
const SIGNS: [(&str, &[&str]); 5] = [
    (SURE, &["found it", "found the cause", "found the problem", "found the bug", "found the issue", "that's the cause", "that is the cause", "root cause is", "the cause is",
        "that explains", "confirmed", "now i see", "now i understand", "tests pass", "tests passed", "it works now"]),
    (LOST, &["don't understand why", "do not understand why", "not sure why", "unclear why", "not clear why", "don't know why", "no idea why", "still fails", "still failing",
        "still broken", "still not working", "still doesn't work", "still does not work", "same error", "didn't work", "did not work", "didn't help", "did not help",
        "different approach", "another approach", "try something else", "i'm stuck", "going in circles"]),
    (UNCLEAR, &["i don't understand", "i do not understand", "i'm confused", "ambiguous", "not clear what", "not clear which", "not clear whether", "not clear if", "unclear what",
        "unclear which", "unclear whether", "unclear if", "not sure what you", "not sure which", "not sure whether you", "not sure if you", "don't know what you",
        "don't know which"]),
    (GUESS, &["i assume", "i'll assume", "i will assume", "i'm assuming", "i am assuming", "let's assume", "assuming that", "my guess", "best guess", "i guess", "i'm guessing",
        "i'll guess", "educated guess", "without checking", "haven't checked", "have not checked", "haven't verified", "have not verified"]),
    (MAYBE, &["probably", "presumably", "perhaps", "maybe", "might be", "could be", "should work", "should be fine", "not sure", "i think"]),
];
const NOT: [&str; 9] = ["not", "never", "no", "cannot", "can't", "isn't", "haven't", "wasn't", "without"];

/// What a message shows, or None. Code, headings and what it quotes are not its own thoughts.
pub fn doubt(said: &str) -> Option<Doubt> {
    let all = parts(text::head(said, 20_000));
    let own = all.iter().filter(|p| !matches!(p.block, Block::Heading(_) | Block::Code | Block::Quote));
    let sentences: Vec<String> = own.flat_map(|p| p.text.split(['.', '!', ';', '\n'])).map(plain).collect();
    SIGNS.iter().find_map(|(kind, signs)| {
        let words = signs.iter().find(|sign| sentences.iter().any(|s| has(s, sign, *kind == SURE)))?;
        Some(Doubt { kind: (*kind).into(), words: (*words).into() })
    })
}

/// " i assume it works ": small letters, and one space around each word.
fn plain(sentence: &str) -> String {
    let small = sentence.to_lowercase().replace('’', "'");
    let mut plain = String::from(" ");
    for word in small.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()) {
        plain.push_str(word);
        plain.push(' ');
    }
    plain
}

/// `is_sure`: "not confirmed", "the cause is not" and "see whether the tests pass" say the opposite.
fn has(sentence: &str, sign: &str, is_sure: bool) -> bool {
    let Some((before, after)) = sentence.split_once(&format!(" {sign} ")) else { return false };
    !is_sure || !after.split(' ').take(1).any(|word| NOT.contains(&word)) && !before.rsplit(' ').take(3).any(|word| NOT.contains(&word) || matches!(word, "if" | "until" | "whether" | "when" | "once"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_own_words_show_what_it_thinks() {
        for (said, kind) in [
            ("I’ll assume the port is 8080.", GUESS),
            ("The config is missing. My guess: it was renamed.", GUESS),
            ("It is not clear which of the two pages you mean, so I look at both.", UNCLEAR),
            ("The test still fails. Let me try a different approach.", LOST),
            ("I don't understand why this is empty.", LOST),
            ("This is probably the cache.", MAYBE),
            ("Found it: an empty line probably ends the loop.", SURE),
            ("The cause is not confirmed yet, but I assume it is the cache.", GUESS),
            ("Let me see whether all tests pass.", ""),
            ("I read the parser now.", ""),
            ("The assumption holds.", ""),
            ("```\nI assume nothing\n```", ""),
            ("> maybe later", ""),
            ("Let me run `cargo test` again.", ""),
            ("", ""),
        ] {
            assert_eq!(kind, doubt(said).map_or(String::new(), |d| d.kind), "{said}");
        }
        assert_eq!("i assume", doubt("Well, I assume so.").unwrap().words);
        for odd in ["İ’ß\u{1F600}", "'", "\u{0}", "``` "] {
            let _ = doubt(&odd.repeat(9000));
        }
    }
}
