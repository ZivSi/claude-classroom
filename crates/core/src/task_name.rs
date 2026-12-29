//! A short name for the task, from Claude itself: the line "TASK: ..." that it was asked for, or else what it says that it will do.
//! "I'll add an index to the table, so that it is faster" is "Add an index to the table". Nobody is asked for the second one, so it costs no tokens.

use crate::text;

/// So long a name can be.
pub const MAX_NAME: usize = 48;
const MOST_WORDS: usize = 6;

const WILL: [&str; 7] = ["i'll ", "i will ", "i'm going to ", "i am going to ", "let me ", "let's ", "i'm now going to "];
/// Only what changes or makes something names a task. "Let me look at the code" is only its first step.
const DOES: [&str; 58] = ["fix", "add", "make", "build", "create", "write", "update", "change", "remove", "delete", "implement", "refactor", "rename", "move", "improve",
    "speed", "set", "replace", "clean", "convert", "merge", "split", "upgrade", "install", "migrate", "design", "draw", "simplify", "rework", "rewrite", "document",
    "explain", "compare", "translate", "restore", "repair", "connect", "extend", "turn", "optimize", "reduce", "prepare", "port", "support", "handle", "debug",
    "summarize", "hide", "disable", "enable", "configure", "adjust", "correct", "redesign", "switch", "plan", "shorten", "tidy"];
/// They can stand in front of that.
const BEFORE: [&str; 7] = ["now", "just", "also", "first", "then", "quickly", "next"];
/// Another thought begins here.
const ENDS: [&str; 15] = ["so", "then", "because", "which", "that", "while", "before", "after", "since", "but", "if", "when", "by", "and", "until"];
/// Here a long one can end.
const CAN_END: [&str; 10] = ["to", "with", "in", "for", "from", "on", "at", "using", "instead", "into"];
/// That says nothing without the sentence before.
const EMPTY: [&str; 21] = ["now", "for", "you", "out", "on", "carefully", "first", "it", "this", "that", "them", "these", "those", "sure", "one", "both", "all", "everything", "a", "the", "up"];
const FOR_YOU: [&str; 5] = ["if you", "once you", "when you", "want me", "before i"];

/// What Claude has written says what it will do.
pub fn task_name(said: &str) -> Option<String> {
    let said = text::head(said, 2000).replace('’', "'");
    said.lines().find_map(|line| {
        let mut from = 0;
        // "parse.rs" goes on.
        let ends = line.char_indices().filter(|(i, c)| matches!(c, '.' | '!' | '?' | ';') && line[i + 1..].chars().next().is_none_or(char::is_whitespace)).map(|(i, _)| i + 1);
        ends.chain([line.len()]).find_map(|end| of_sentence(&line[std::mem::replace(&mut from, end)..end]))
    })
}

fn of_sentence(sentence: &str) -> Option<String> {
    let small = sentence.to_ascii_lowercase();
    if small.ends_with('?') || FOR_YOU.iter().any(|words| small.contains(words)) {
        return None;
    }
    let is_start = |at: usize| small[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
    let from = WILL.iter().filter_map(|will| small.find(will).filter(|at| is_start(*at)).map(|at| at + will.len())).min()?;
    let mut words: Vec<&str> = Vec::new();
    for word in sentence[from..].split_whitespace() {
        let bare = word.trim_matches(['*', '`', '_', '"', '(', ')', '.', '!', ':', ',', ';']);
        let low = bare.to_ascii_lowercase();
        if words.is_empty() && BEFORE.contains(&&*low) {
            continue;
        }
        // Also a dash.
        if !bare.contains(char::is_alphanumeric) || ENDS.contains(&&*low) {
            break;
        }
        words.push(bare);
        if word.ends_with([',', ':', ';', ')']) {
            break;
        }
    }
    if words.len() > MOST_WORDS {
        let end = (2..=MOST_WORDS).rev().find(|i| CAN_END.contains(&&*words[*i].to_ascii_lowercase()))?;
        words.truncate(end);
    }
    let (does, what) = words.split_first()?;
    let is_next = does.eq_ignore_ascii_case("move") && what.first().is_some_and(|word| word.eq_ignore_ascii_case("on"));
    if is_next || !DOES.contains(&&*does.to_ascii_lowercase()) || what.iter().all(|word| EMPTY.contains(&&*word.to_ascii_lowercase())) {
        return None;
    }
    Some(clean_name(&words.join(" "))).filter(|name| !name.is_empty())
}

/// With a capital letter in front and no full stop.
pub fn clean_name(name: &str) -> String {
    let name = text::clean(name, MAX_NAME);
    let name = name.trim_end_matches(['.', ' ']);
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, SessionReport, SessionStatus};

    #[test]
    fn a_name_lasts_as_long_as_its_task() {
        let mut s = Session::default();
        let mut tell = |report: SessionReport| {
            s.update(&SessionReport { status: Some(SessionStatus::Working), ..report }, 1, 1);
            s.task_name.clone()
        };
        let task = |words: &str| SessionReport { task: Some(words.into()), ..Default::default() };
        let said = |words: &str| SessionReport { said: Some(words.into()), ..Default::default() };
        assert_eq!("", tell(task("make it fast")));
        assert_eq!("Add an index", tell(said("I'll add an index.")));
        assert_eq!("Add an index", tell(said("Now I'll fix the page.")), "the first one stays");
        assert_eq!("Faster search", tell(SessionReport { task_name: Some("Faster search".into()), ..said("I'll fix the page.") }), "Claude gave it this name");
        assert_eq!("", tell(task("Now make the page blue")));
    }

    #[test]
    fn names_a_task_after_what_claude_will_do() {
        for (said, name) in [
            ("I'll add an index to the table, so that it is faster.", "Add an index to the table"),
            ("Good idea. Let me fix the **login page** and run the tests.", "Fix the login page"),
            ("Now I’ll make the search in the big list much faster for everybody.", "Make the search"),
            ("Let me look at the code first.\n\nI will rename `parse.rs` to `read.rs`.", "Rename parse.rs to read.rs"),
            ("I'm going to just rewrite the notes — they are old", "Rewrite the notes"),
        ] {
            assert_eq!(Some(name), task_name(said).as_deref(), "{said}");
        }
        for said in ["", "Let me look at the code.", "I'll fix it.", "Let me make sure that it works.", "If you want, I'll add a test.", "Shall I say that I'll add a test?", "All 12 tests pass.",
            "Wifi'll fix the page", "I'll ", "I'll fix", "İ I'll ", "I'll add one two three four five six seven eight"] {
            assert_eq!(None, task_name(said), "{said}");
        }
        assert_eq!(("Éa".into(), String::new()), (clean_name(" éa. "), clean_name(" . ")));
    }
}
