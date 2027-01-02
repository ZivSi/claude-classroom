//! Why Claude thinks that it is done, from its last message: what it has finished, what it has left out or could not do, and how it has checked
//! that. Without such words, what its steps show. Nobody is asked, so it costs no tokens.

use crate::markdown::{parts, Block};
use crate::unchecked::unchecked;
use crate::{text, Session, SessionStatus, Time};
use std::borrow::Cow;

/// The words for a check begin like this.
const CHECKS: [&str; 17] = ["test", "pass", "verif", "confirm", "check", "ran", "tried", "build", "built", "compil", "measur", "reproduc", "clippy", "lint", "screenshot",
    "validat", "benchmark"];
/// Weaker, for when nothing was checked.
const REASONS: [&str; 5] = ["because", "works", "worked", "ensures", "guarantees"];
/// It stopped here, and something is left.
const LEFT: [&str; 14] = ["stopped", "blocked", "remain", "remains", "remaining", "couldn't", "could not", "can't", "cannot", "didn't", "did not", "haven't", "have not", "left out"];
/// What only leads to something else.
const LEADS: [&str; 18] = ["here's ", "here is ", "here are ", "summary", "what changed", "you're right", "you are right", "you're absolutely", "good catch", "good question",
    "great question", "good point", "good idea", "great idea", "all done", "all set", "sorry", "thank"];
/// These are for the person: what they can do, and no reason.
const FOR_YOU: [&str; 14] = ["if you", "you can", "you could", "you may", "you should", "you'll", "want me", "let me know", "i can ", "should i", "shall i", "please", "next step", "to run"];
const MOST: usize = 320;

/// From the whole last message, or None if it says nothing about that.
pub fn proof(said: &str) -> Option<String> {
    let all = parts(text::head(said, 20_000));
    let sentences: Vec<&str> = all.iter().filter(|p| !matches!(p.block, Block::Heading(_) | Block::Code | Block::Quote)).flat_map(|p| sentences(&p.text))
        .filter(|s| is_told(s) || unchecked(s).is_some()).collect();
    let find = |is_it: &dyn Fn(&str) -> bool| sentences.iter().position(|s| is_it(s));
    let done = find(&|s| !s.ends_with(':') && !LEADS.iter().any(|w| s.to_lowercase().replace('’', "'").starts_with(w)));
    // The teacher speaks about that one, so it must not be lost.
    let open = find(&|s| unchecked(s).is_some());
    let left = find(&|s| is_left(s)).filter(|_| open.is_none());
    let checked = find(&|s| has(s, &CHECKS)).or_else(|| find(&|s| has(s, &REASONS)));
    // The most important first, in case that not all of it fits, and then in the order of Claude.
    let mut taken: Vec<usize> = Vec::new();
    let mut size = 0;
    for at in [open, done, left, checked].into_iter().flatten() {
        let more = text::len(sentences[at]) + 2;
        if !taken.contains(&at) && (taken.is_empty() || size + more <= MOST) {
            taken.push(at);
            size += more;
        }
    }
    taken.sort_unstable();
    let mut found = String::new();
    for at in taken {
        if !found.is_empty() {
            found.push(' ');
        }
        found += sentences[at].trim_end_matches([':', ';', ',']);
        if !found.ends_with(['.', '!', ')']) {
            found.push('.');
        }
    }
    (!found.is_empty()).then(|| text::clean(&found, MOST))
}

fn is_left(sentence: &str) -> bool {
    let small = format!(" {} ", sentence.to_lowercase().replace('’', "'").replace([',', '.', ':', ';'], " "));
    LEFT.iter().any(|sign| small.contains(&format!(" {sign} ")))
}

pub(crate) fn sentences(words: &str) -> impl Iterator<Item = &str> {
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

    /// For one that is done. None: nothing is known, or its agents go on.
    pub fn why_it_is_done(&self, now: Time) -> Option<Cow<'_, str>> {
        if !self.is_done() || matches!(self.status_at(now), SessionStatus::Failed | SessionStatus::Working | SessionStatus::Quiet) {
            return None;
        }
        let words = if self.proof.is_empty() { &self.said } else { &self.proof };
        let steps = self.plan.is_tested().filter(|_| !has(words, &CHECKS)).map(|is_tested| match is_tested {
            true => "It ran a test or a build after its last change.",
            false => "It ran no tests after its last change.",
        });
        match (words.is_empty(), steps) {
            (true, steps) => steps.map(Cow::Borrowed),
            (false, None) => Some(Cow::Borrowed(words)),
            (false, Some(steps)) => Some(Cow::Owned(format!("{words} {steps}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_words_are_no_reason() {
        for (said, why) in [("You’re absolutely right. I moved the button to the left.", "I moved the button to the left."),
            ("Great question! The port is 4242.", "The port is 4242."), ("All done! The page is blue.", "The page is blue.")] {
            assert_eq!(Some(why), proof(said).as_deref());
        }
    }

    #[test]
    fn it_says_what_is_done_what_is_left_and_how_it_was_checked() {
        for (said, why) in [
            ("The parser now skips empty lines.\n\nI ran `cargo test`: all 31 tests pass. I also opened a file with **empty lines**. Want me to test the other one?",
                Some("The parser now skips empty lines. I ran cargo test: all 31 tests pass.")),
            ("## Tests\n\nHere's what I did:\n\n- Moved the button\n- All 12 tests pass\n- The build is clean\n\n```\ncargo test\n```\nYou can test it with x.",
                Some("Moved the button. All 12 tests pass.")),
            ("Done. The page is blue. It has a border too. I could not try it in Safari, because there is none here. All tests pass.",
                Some("The page is blue. I could not try it in Safari, because there is none here. All tests pass.")),
            ("Done. I have not run the tests, because there is no database here.", Some("I have not run the tests, because there is no database here.")),
            ("I changed the range. It works because the last line is now part of it.", Some("I changed the range. It works because the last line is now part of it.")),
            ("I changed the range of the latest file.", Some("I changed the range of the latest file.")),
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
        assert!(why.ends_with("properly.") && why.matches("I checked").count() == 1, "{why}");
        assert!(text::len(&proof(&format!("I checked {}", "é ".repeat(20_000))).unwrap()) <= MOST);
    }
}
