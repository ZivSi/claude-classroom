//! Finds out whether Claude ended its turn with a question, written as ordinary text. No hook says so.

use crate::hook_translator::without_bullet;
use classroom_core::text;
use std::borrow::Cow;

/// How much may follow the question, such as "Tell me and I will start."
const AFTER: usize = 100;

/// The question that a last message ends with. The options may be listed below it.
pub fn question_of(message: &str) -> Option<String> {
    let mut code = false;
    let mut lines: Vec<&str> = Vec::new();
    for line in message.lines().map(str::trim) {
        // A block can begin right behind the bullet of a list, and ends alone.
        if (if code { line } else { without_bullet(line) }).starts_with("```") {
            code = !code;
        } else if !code && !line.is_empty() {
            lines.push(line);
        }
    }
    // What follows the question: a list of options, and a few words before or after it.
    let mut after = 0;
    let at = lines.iter().rposition(|line| {
        let found = end_of_question(line).is_some();
        if !found && !is_option(line) {
            after += text::len(line) + 1;
        }
        found || after > AFTER
    })?;
    let line = lines[at];
    let end = end_of_question(line)?;
    if after + text::len(line[end..].trim_matches(is_mark)) > AFTER {
        return None;
    }
    // Only the sentence itself
    let before = &line[..end];
    let start = before.char_indices().rev().skip(1).find(|(i, c)| is_end(*c) && before[i + c.len_utf8()..].starts_with([' ', '*', '"'])).map_or(0, |(i, c)| i + c.len_utf8());
    let question = before[start..].trim_start_matches(|c| is_mark(c) || c == '#' || c == '>' || c == '-').trim();
    let small = question.to_lowercase();
    // Good manners after the work is done.
    let is_polite = ["anything else", "something else i can", "how can i help", "what else can i"].iter().any(|p| small.contains(p));
    (question.chars().any(char::is_alphabetic) && !is_polite).then(|| question.to_owned())
}

/// Where the last question mark that ends a sentence stands, not one inside of code or a link.
fn end_of_question(line: &str) -> Option<usize> {
    let line: Cow<str> = if line.contains('`') { without_code(line).into() } else { line.into() };
    let ends = |rest: &str| rest.trim_start_matches(is_mark).chars().next().is_none_or(char::is_whitespace);
    line.char_indices().rev().find(|(i, c)| matches!(c, '?' | '？' | '؟') && ends(&line[i + c.len_utf8()..])).map(|(i, c)| i + c.len_utf8())
}

/// As long as before, so that positions stay right.
fn without_code(line: &str) -> String {
    let mut inside = false;
    let mut hide = |c: char| {
        inside ^= c == '`';
        inside && c.is_ascii()
    };
    line.chars().map(|c| if hide(c) { '_' } else { c }).collect()
}

fn is_option(line: &str) -> bool {
    let number = line.trim_start_matches(is_mark).trim_start_matches(|c: char| c.is_ascii_alphanumeric());
    let short = line.len() - number.len() <= 5;
    line.starts_with(['-', '*', '•', '|', '+']) && !line.starts_with("**") || (short && number.starts_with(['.', ')', ':']) && number.len() > 1)
}

fn is_mark(c: char) -> bool {
    matches!(c, '*' | '_' | '"' | '\'' | ')' | '(' | '”' | '“' | '’' | '»' | '`')
}

fn is_end(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | ':' | '…' | '。' | '？')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_at_the_end_is_found() {
        for (message, question) in [
            ("Sure! What is your favourite colour?", "What is your favourite colour?"),
            ("I looked at it.\n\n**Which one do you want?**\n\n1. Red\n2. Blue\n", "Which one do you want?"),
            ("Which one?\n- a.rs (new)\n- b.rs\n\nTell me the number and I will start.", "Which one?"),
            ("Should I delete `a?b.txt`? Just say yes or no.", "Should I delete `a?b.txt`?"),
            ("Done.\n\nDo you want me to push it? 🙂", "Do you want me to push it?"),
            ("Quelle couleur veux-tu ?", "Quelle couleur veux-tu ?"),
            ("どちらにしますか？", "どちらにしますか？"),
            ("## Which name (short)?", "Which name (short)?"),
            ("Two steps:\n1. ```sh\n   npm i\n   ```\n\nShall I run it?", "Shall I run it?"),
        ] {
            assert_eq!(Some(question), question_of(message).as_deref(), "{message}");
        }
    }

    #[test]
    fn anything_else_is_the_end_of_the_work() {
        for message in [
            "", "?", "Done.", "All tests pass.", "Done! Is there anything else you need?", "The link is https://a.b/c?d=e", "```\nwhat?\n```", "I replaced `a ? b : c`.",
            "Why did it fail? The cache was still full of old files from the build of yesterday. I emptied it, ran every test again, and all of them pass now.",
            "Why?\n\nBecause the old version kept the file open for the whole time.\nThe new one closes it at once, and I also added a test for exactly this.",
        ] {
            assert_eq!(None, question_of(message), "{message}");
        }
    }
}
