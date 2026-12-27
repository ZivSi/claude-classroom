//! Says in two words what a session was started for. Made from its first prompt, without asking any service.

use crate::{text, Session};

const FILLERS: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "my", "our", "your", "its", "it", "is", "are", "be", "i", "we", "you", "me", "us", "he", "she",
    "they", "please", "can", "could", "would", "should", "will", "want", "need", "to", "let", "lets", "let's", "s", "hi", "hey", "hello", "claude", "ok",
    "okay", "so", "now", "and", "or", "but", "of", "in", "on", "at", "for", "with", "from", "by", "as", "into", "some", "all", "any", "there", "here",
    "just", "also", "how", "do", "does", "what", "why", "when", "if", "help", "like", "i'd", "i'm", "have", "has", "new", "up", "out",
];

pub fn in_two_words(session: &Session) -> String {
    let words = in_words(&session.goal, 2);
    if words.is_empty() { session.project().into() } else { words }
}

/// The words that tell most, at most so many. Empty if there are none.
pub(crate) fn in_words(said: &str, most: usize) -> String {
    let words = || {
        said.split([' ', ',', ';', ':', '!', '?', '(', ')', '"', '`', '*', '#', '<', '>', '[', ']', '{', '}', '|', '='])
            .map(|w| w.trim_matches(['.', '\'', '-', '_', '/', '\\']))
            .filter(|w| w.chars().any(char::is_alphanumeric))
    };
    let mut telling: Vec<&str> = words().filter(|w| !FILLERS.iter().any(|f| f.eq_ignore_ascii_case(w))).take(most).collect();
    // A prompt of nothing but small words
    if telling.is_empty() {
        telling = words().take(most).collect();
    }
    let mut result = String::new();
    for word in telling {
        if !result.is_empty() {
            result.push(' ');
        }
        if text::len(word) > 16 {
            result.push_str(text::head(word, 15));
            result.push('…');
        } else {
            result.push_str(word);
        }
    }
    let mut rest = result.chars();
    let Some(first) = rest.next() else { return result };
    // Only when the capital letter is a single character: "ß" stays.
    let mut upper = first.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(capital), None) => std::iter::once(capital).chain(rest).collect(),
        _ => result,
    }
}
