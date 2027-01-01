//! Whether Claude itself says at the end that it has not checked its work: "I haven't run the setup." Only its own words about its own work count,
//! and in doubt nothing is said.

use crate::{proof, Session};

/// What it has not done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Unchecked {
    /// "run", "test", "try", "open", "check" or "build".
    pub does: &'static str,
    /// It wanted to, and could not.
    pub could_not: bool,
}

/// With one of these, it was so only for a while, nobody wants it, or it is better not done without the person.
const FINE: [&str; 31] = ["again", "first", "initially", "earlier", "previously", "before", "until", "now", "then", "why", "nothing", "needed", "necessary", "asked", "told", "want",
    "wanted", "instead", "installed", "used", "cover", "covers", "covered", "delete", "deletes", "deploy", "production", "push", "migration", "migrations", "commit"];
/// Such words can stand between "not" and what it has not done.
const BETWEEN: [&str; 11] = ["yet", "been", "able", "to", "actually", "even", "also", "really", "fully", "properly", "personally"];
const ADVERBS: [&str; 7] = ["also", "still", "just", "however", "actually", "really", "though"];
/// Its own work.
const THIS: [&str; 11] = ["it", "this", "code", "change", "changes", "fix", "setup", "installer", "app", "page", "script"];
/// "Ran into", "try to", "check for", "open a pull request" and "your files" are something else.
const OTHER: [&str; 13] = ["into", "out", "to", "for", "by", "a", "an", "another", "other", "others", "new", "your", "whose"];

fn does(word: &str) -> Option<&'static str> {
    Some(match word {
        "run" | "ran" => "run",
        "test" | "tested" => "test",
        "try" | "tried" | "see" | "seen" => "try",
        "open" | "opened" => "open",
        "check" | "checked" | "verify" | "verified" | "confirm" | "confirmed" => "check",
        "compile" | "compiled" | "build" | "built" => "build",
        _ => return None,
    })
}

/// What one sentence of Claude says about that.
pub(crate) fn unchecked(sentence: &str) -> Option<Unchecked> {
    if sentence.trim_end().ends_with('?') {
        return None;
    }
    let small = sentence.to_lowercase().replace('’', "'").replace(['“', '”'], "\"").replace([';', '(', '—', '–'], " . ").replace(':', " : ");
    // What stands in quotes is not said by itself. With only one end of them, nobody knows what does.
    if small.matches('"').count() % 2 == 1 || small.contains("no need") {
        return None;
    }
    let words: Vec<&str> = small.split('"').step_by(2).flat_map(|part| part.split(|c: char| !(c.is_alphanumeric() || matches!(c, '\'' | '.' | ':')))).map(|w| if w == "." { w } else { w.trim_matches(['.', '\'']) })
        .filter(|w| !w.is_empty()).collect();
    if words.iter().any(|w| FINE.contains(w)) {
        return None;
    }
    let is_live = words.iter().any(|w| matches!(*w, "browser" | "screen" | "live" | "real" | "running"));
    let word = |at: usize| words.get(at).copied().unwrap_or_default();
    let mut has_i = false;
    (0..words.len()).find_map(|at| {
        has_i |= matches!(word(at), "i" | "i've" | "i'm");
        let (long, could_not) = match (word(at), word(at + 1)) {
            ("haven't" | "didn't" | "hasn't" | "isn't", _) | ("not", _) => (1, false),
            ("have" | "did" | "has" | "is", "not") => (2, false),
            ("couldn't" | "can't" | "cannot" | "wasn't" | "unable", _) => (1, true),
            ("could" | "was", "not" | "unable") => (2, true),
            _ => return None,
        };
        // "Was not" and "unable" only with "able to".
        let after = (at + long..at + long + 4).find(|i| !BETWEEN.contains(&word(*i)))?;
        let passed = |what: &str| (at..after).any(|i| word(i) == what);
        if matches!(word(at), "was" | "wasn't") && !passed("able") && !passed("unable") || word(at) == "unable" && !passed("to") {
            return None;
        }
        let what = does(word(after))?;
        let before = (at.saturating_sub(3)..at).rev().find(|i| !ADVERBS.contains(&word(*i)));
        let who = before.map_or(".", word);
        let is_past = word(after).ends_with("ed") || matches!(word(after), "run" | "seen");
        let is_own = match who {
            "i" => !matches!(before.and_then(|i| i.checked_sub(1)).map_or("", word), "if" | "when" | "unless"),
            "i've" | "i'm" => true,
            // "Couldn't open the settings on a phone" stands in a list of what is mended now.
            "." => is_past && matches!(word(at), "not" | "have" | "haven't"),
            "but" | "and" | "yet" => if word(at) == "not" { matches!(word(after), "tested" | "tried" | "compiled") } else { has_i && !matches!(word(at), "has" | "hasn't" | "is" | "isn't") },
            // "The code has not been run", but not "It is not run at night".
            _ => THIS.contains(&who) && is_past && match word(at) {
                "has" | "hasn't" | "have" | "haven't" => passed("been") && matches!(what, "run" | "test" | "try" | "build"),
                "is" | "isn't" => matches!(what, "test" | "try"),
                _ => false,
            },
        };
        let next = word(after + 1);
        let has_tests = (after + 1..after + 5).any(|i| matches!(word(i), "test" | "tests"));
        let is_check = match word(after) {
            // "Not checked: a real phone". Alone it is a title.
            _ if word(at) == "not" && who == "." => !next.is_empty() && !matches!(next, "by" | "to" | "for") && !(what == "check" && next == "in"),
            _ if OTHER.contains(&next) => false,
            _ if matches!(next, "any" | "anything") => what == "run" && has_tests || what == "test",
            "see" | "seen" => is_live,
            // "I haven't built the page for that" tells what is not made.
            "build" | "built" => matches!(next, "it" | "or" | "and"),
            "check" | "checked" => next != "in",
            _ => true,
        };
        // It found another way: "so I ran them with yarn", "but Chrome shows it right and all tests pass".
        let rest = &words[after + 1..words.len().min(after + 40)];
        let has = |from: &str, is_it: fn(&str) -> bool| rest.iter().position(|w| *w == from).is_some_and(|at| rest[at..].iter().any(|w| is_it(w)));
        let is_done = matches!(next, "all" | "every") && rest.contains(&"only") || rest.windows(3).any(|w| w[..2] == ["so", "i"] && does(w[2]).is_some())
            || could_not && has("but", |w| matches!(w, "pass" | "passes" | "passed" | "works" | "worked"));
        (is_own && is_check && !is_done).then(|| Unchecked { does: if what == "run" && has_tests { "test" } else { what }, could_not: could_not || passed("able") })
    })
}

impl Session {
    /// Reads its last words again. Only where the reports arrive: the page has little room for code, and gets what came out.
    pub(crate) fn note_unchecked(&mut self) {
        #[cfg(not(target_family = "wasm"))]
        {
            self.unchecked = proof::sentences(&self.proof).find_map(unchecked).map(|u| format!("{} {}", if u.could_not { "could" } else { "did" }, u.does)).unwrap_or_default();
        }
    }

    /// For one that has finished: "did" or "could", and what it has not done with its work, as it says itself. Whoever has looked at that work knows more.
    pub(crate) fn unchecked(&self) -> Option<(&str, &str)> {
        self.unchecked.split_once(' ').filter(|_| self.trail.has_made() && self.verdict().is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_what_it_has_not_checked() {
        for (said, does, could_not) in [
            ("I haven't run the installer.", "run", false),
            ("The menu is there, but I have not opened it yet.", "open", false),
            ("I\u{2019}ve not tried it with a real printer.", "try", false),
            ("I fixed the clock but haven't tested it on a phone.", "test", false),
            ("I also didn't run the slow tests.", "test", false),
            ("I couldn't open it, because there is no display here.", "open", true),
            ("I was not able to compile or start it.", "build", true),
            ("I wasn't able to verify the colours.", "check", true),
            ("I was unable to run it here.", "run", true),
            ("I have not been able to test the sound.", "test", true),
            ("Not tested on Windows.", "test", false),
            ("Not checked: a page in Safari.", "check", false),
            ("Both need a linker, so I couldn't run them.", "run", true),
            ("Not tried in a real car yet.", "try", false),
            ("Added the Linux build (not tested).", "test", false),
            ("The parser is written, but not yet tested.", "test", false),
            ("The code has not been compiled or run.", "build", false),
            ("It is not tested with old files.", "test", false),
            ("I haven't seen the card in a real browser.", "try", false),
            ("Haven't tested it on a Mac.", "test", false),
            ("I couldn't run the setup, so I only read it.", "run", true),
            ("I haven't run the setup, but all tests pass.", "run", false),
        ] {
            assert_eq!(Some(Unchecked { does, could_not }), unchecked(said), "{said}");
        }
    }

    #[test]
    fn other_words_with_not_mean_nothing() {
        for said in ["", "No need to test this.", "I didn't need to run the tests.", "All 12 tests pass.", "I did not run the tests again, since only a comment changed.",
            "I couldn't open it at first, but a restart helped.", "I haven't run the tests, as you asked.", "The badge now says \"Not tested\".", "It says \u{201C}I haven't run it\u{201D} there.",
            "You haven't run the setup.", "The author did not test this.", "They couldn't open the door.", "The server could not open the port, so I changed it.",
            "Users who have not been verified are hidden.", "Rows that are not checked stay.", "The token was read but not verified.", "I haven't seen any errors.", "I haven't seen this before.",
            "I didn't run into problems.", "I didn't try to change the colours.", "I did not open a pull request.", "I haven't built the settings page.", "I did not check in the lock file.",
            "I have not run the migration.", "If I can't test it, I say so.", "I haven't tested it, have I?", "Haven't you tested it?", "Not verified", "Not checked in yet.", "I changed nothing, and I did not test it.", "No need here, so I did not test it.", "Not checked\", never \"Yes\", stands there.", "State: not tested yet.", "I didn't touch the tests.", "It cannot run twice.",
            "The state is one of these: new, not tested, done.", "It was not tested by the old suite.", "I haven't opened your files.", "Couldn't open the settings on a phone.", "Didn't run on Windows 10.",
            "I couldn't run the tests with npm, so I ran them with yarn: all 40 pass.", "I could not open the page in Firefox, but Chrome shows it right and all tests pass.", "I did not run all tests, only the new one.", "The test does not run on Sundays."] {
            assert_eq!(None, unchecked(said), "{said}");
        }
    }

    #[test]
    fn odd_and_very_long_text_is_quick() {
        let start = std::time::Instant::now();
        for odd in ["i haven't ", "not ", "i was not able to to to ", "\"", "“", "’", "'", ".", ";(", "İ’ß\u{1F600}", "\u{0}", "and could not run into "] {
            let _ = unchecked(&odd.repeat(100_000));
        }
        assert!(start.elapsed().as_secs() < 20);
    }
}
