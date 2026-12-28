//! Why Claude thinks that its work is right: the sentences of its last message that say how it has checked, or else what its steps show. Nobody
//! is asked, so it costs no tokens.

use crate::markdown::{parts, Block};
use crate::{text, Session, SessionStatus, Time};

/// The words for a check begin like this.
const CHECKS: [&str; 17] = ["test", "pass", "verif", "confirm", "check", "ran", "tried", "build", "built", "compil", "measur", "reproduc", "clippy", "lint", "screenshot",
    "validat", "benchmark"];
/// Weaker, for when nothing was checked.
const REASONS: [&str; 5] = ["because", "works", "worked", "ensures", "guarantees"];
/// These are for the person: what they can do, and no reason.
const FOR_YOU: [&str; 14] = ["if you", "you can", "you could", "you may", "you should", "you'll", "want me", "let me know", "i can ", "should i", "shall i", "please", "next step", "to run"];
const MOST: usize = 320;
const SENTENCES: usize = 3;

/// From the whole last message, or None if it says nothing about that.
pub fn proof(said: &str) -> Option<String> {
    let all = parts(text::head(said, 20_000));
    let sentences: Vec<&str> = all.iter().filter(|p| !matches!(p.block, Block::Heading(_) | Block::Code)).flat_map(|p| sentences(&p.text)).filter(|s| is_told(s)).collect();
    let with = |signs: &[&str]| {
        let mut found = String::new();
        for sentence in sentences.iter().filter(|s| has(s, signs)).take(SENTENCES) {
            // Better one whole sentence than half of the next.
            if !found.is_empty() && text::len(&found) + text::len(sentence) + 2 > MOST {
                break;
            }
            if !found.is_empty() {
                found.push(' ');
            }
            found += sentence.trim_end_matches([':', ';', ',']);
            if !found.ends_with(['.', '!', ')']) {
                found.push('.');
            }
        }
        (!found.is_empty()).then(|| text::clean(&found, MOST))
    };
    with(&CHECKS).or_else(|| with(&REASONS))
}

fn sentences(words: &str) -> impl Iterator<Item = &str> {
    let mut rest = words;
    std::iter::from_fn(move || {
        rest = rest.trim_start();
        // "0.5" and "a.rs" go on.
        let end = rest.char_indices().find(|(i, c)| matches!(c, '.' | '!' | '?') && rest[i + 1..].starts_with(' ')).map_or(rest.len(), |(i, _)| i + 1);
        let sentence;
        (sentence, rest) = rest.split_at(end);
        (!sentence.is_empty()).then_some(sentence)
    })
}

fn is_told(sentence: &str) -> bool {
    let small = sentence.to_lowercase();
    // One word, such as "Tests", is a title.
    small.contains(' ') && !small.ends_with('?') && !small.starts_with("run ") && !FOR_YOU.iter().any(|w| small.contains(w))
}

fn has(sentence: &str, signs: &[&str]) -> bool {
    let small = sentence.to_lowercase();
    // "ran" is no "range".
    let is_sign = |word: &str| signs.iter().any(|sign| word == *sign || sign.len() > 3 && word.starts_with(sign));
    small.split(|c: char| !c.is_alphanumeric()).any(is_sign)
}

impl Session {
    /// Its work is done, also if that was a while ago. Then only the reason counts, and no longer what it wrote on the way.
    pub fn is_done(&self) -> bool {
        self.completed_at.is_some() && matches!(self.status, SessionStatus::Finished | SessionStatus::Idle)
    }

    /// For one that is done. None: nothing is known.
    pub fn why_it_works(&self, now: Time) -> Option<&str> {
        if !self.is_done() || self.status_at(now) == SessionStatus::Failed {
            return None;
        }
        if !self.proof.is_empty() {
            return Some(&self.proof);
        }
        match self.plan.is_tested() {
            Some(true) => Some("It ran a test or a build after its last change."),
            Some(false) => Some("It ran no tests after its last change."),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_what_claude_says_about_its_checks() {
        for (said, why) in [
            ("The parser now skips empty lines.\n\nI ran `cargo test`: all 31 tests pass. I also opened a file with **empty lines**. Want me to test the other one?",
                Some("I ran cargo test: all 31 tests pass.")),
            ("## Tests\n\nFixed it.\n\n- All 12 tests pass\n- The build is clean\n\n```\ncargo test\n```\nYou can test it with x.", Some("All 12 tests pass. The build is clean.")),
            ("Done. I have not run the tests, because there is no database here.", Some("I have not run the tests, because there is no database here.")),
            ("I changed the range. It works because the last line is now part of it.", Some("It works because the last line is now part of it.")),
            ("I changed the range of the latest file.", None),
            ("Run `npm test` to see it.", None),
            ("Tests", None),
            ("", None),
        ] {
            assert_eq!(why, proof(said).as_deref(), "{said}");
        }
    }

    #[test]
    fn it_stays_short() {
        let long = "I checked this very long thing with a test that takes some words to describe properly. ".repeat(50);
        let why = proof(&long).unwrap();
        assert!(why.ends_with("properly.") && why.matches("I checked").count() == 3, "{why}");
        assert!(text::len(&proof(&format!("I checked {}", "é ".repeat(20_000))).unwrap()) <= MOST);
    }
}
