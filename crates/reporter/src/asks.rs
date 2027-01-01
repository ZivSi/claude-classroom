//! Finds out whether Claude ended its turn with a question, written as ordinary text. No hook says so.

use crate::hook_translator::without_bullet;
use classroom_core::{text, MAX_ABOUT};
use std::borrow::Cow;

/// How much may follow the question, such as "Tell me and I will start."
const AFTER: usize = 100;

/// So much of the end of a message can hold a question to the person that is followed by more, and so much what Claude wants to know.
const END: usize = 700;
const LAST: usize = 260;

/// What a last message wants to know from the person.
pub fn question_of(message: &str) -> Option<String> {
    question_at_end(message).or_else(|| question_to_person(message))
}

/// The last sentence of a message that waits for an answer, however it says so. A list of options is not it, but what stands above.
pub fn last_line(message: &str) -> String {
    let lines = text_lines(message);
    let line = lines.iter().rfind(|line| !is_option(line)).or(lines.last()).copied().unwrap_or_default();
    trimmed(sentences(line).last().map_or(line, |(from, until)| &line[*from..*until]))
}

/// What a message says besides its question, as much of it as fits the card: what stands right before the question matters most.
/// None: there is nothing but the question.
pub fn around(message: &str, question: &str) -> Option<String> {
    let rest = message.rfind(question).map_or_else(|| message.to_owned(), |at| format!("{}{}", &message[..at], &message[at + question.len()..]));
    // What is left of "**Shall I?**" is no line.
    let mut lines: Vec<&str> = rest.lines().map(str::trim_end).filter(|line| line.is_empty() || line.chars().any(char::is_alphanumeric) || line.trim_start().starts_with("```")).collect();
    lines.dedup_by(|line, before| line.is_empty() && before.is_empty());
    let rest = lines.join("\n");
    let mut rest = rest.trim();
    while text::len(rest) > MAX_ABOUT {
        // From the start of a line, or else of a word.
        let cut = rest.find('\n').or_else(|| rest.find(' ')).unwrap_or(rest.len());
        rest = rest[cut..].trim_start();
    }
    rest.chars().any(char::is_alphabetic).then(|| rest.to_owned())
}

/// A question that is plainly for the person, although Claude has written more after it, or none that has a question mark.
fn question_to_person(message: &str) -> Option<String> {
    const TO_PERSON: [&str; 21] = ["do you want", "would you like", "would you prefer", "do you prefer", "should i ", "shall i ", "should we ", "shall we ", "may i ", "can you ", "could you ", "want me to",
        "do you have", "which one", "which of", "are you ok", "is that ok", "is this ok", "ok to proceed", "ok for you", "how would you"];
    const WANTS: [&str; 28] = ["let me know which", "let me know whether", "let me know how you want", "let me know how you'd", "let me know what you want", "let me know what you'd", "tell me which",
        "tell me whether", "tell me what you want", "tell me how you want", "please confirm", "please choose", "please pick", "please decide", "please provide", "please tell me", "waiting for your",
        "wait for your", "i need your", "i need you to", "need your decision", "need your approval", "needs your decision", "needs your approval", "is your decision", "once you confirm", "it's your decision", "awaiting your"];
    let mut later = 0;
    for line in text_lines(message).into_iter().rev() {
        let plain = if line.contains('`') { without_code(line) } else { line.to_owned() };
        for (from, until) in sentences(&plain).into_iter().rev() {
            let (small, words) = (plain[from..until].to_lowercase().replace('’', "'"), &line[from..until]);
            let is_question = small.trim_end_matches(is_mark).ends_with('?') && TO_PERSON.iter().any(|p| small.contains(p));
            let is_wish = later < LAST && (WANTS.iter().any(|p| small.contains(p)) || small.trim_start_matches(is_mark).starts_with("your decision:")) && !is_no_wish(&small);
            if (is_question && !is_retold(&small) || is_wish) && !is_polite(&small) {
                return Some(trimmed(words)).filter(|q| !q.is_empty());
            }
            later += text::len(words);
            if later > END {
                return None;
            }
        }
    }
    None
}

/// Where each sentence of a line begins and ends.
fn sentences(line: &str) -> Vec<(usize, usize)> {
    let mut all = Vec::new();
    let mut from = 0;
    for (at, c) in line.char_indices() {
        let end = at + c.len_utf8();
        if matches!(c, '.' | '!' | '?' | '。' | '？') && line[end..].trim_start_matches(is_mark).chars().next().is_none_or(char::is_whitespace) {
            all.push((from, end));
            from = end;
        }
    }
    if !line[from..].trim_matches(|c: char| is_mark(c) || c.is_whitespace()).is_empty() {
        all.push((from, line.len()));
    }
    all
}

/// The words of a wish, in a sentence that asks for nothing: "I no longer need your approval", or an offer such as "If you meant another one, tell me which".
fn is_no_wish(small: &str) -> bool {
    const NOT: [&str; 10] = ["n't need you", "not need you", "no longer need you", "not waiting", "nothing is waiting", "no longer waiting", "without waiting", "n't wait for your", "not wait for your", "nothing needs"];
    let start = small.trim_start_matches(|c: char| !c.is_alphanumeric());
    NOT.iter().any(|p| small.contains(p)) || start.starts_with("if ") && ["tell me wh", "let me know"].iter().any(|p| small.contains(p)) && !small.contains("want me to")
}

/// What somebody else wanted to know: an agent asked: "Which one?"
fn is_retold(small: &str) -> bool {
    ["asked: \"", "asked \"", "asked: “", "asked “"].iter().any(|p| small.contains(p))
}

/// Good manners after the work is done.
fn is_polite(small: &str) -> bool {
    ["anything else", "something else i can", "how can i help", "what else can i", "if you need", "if you have any"].iter().any(|p| small.contains(p))
}

fn trimmed(question: &str) -> String {
    question.trim_start_matches(|c| is_mark(c) || c == '#' || c == '>' || c == '-' || c == ' ').trim().to_owned()
}

/// All lines with words, without blocks of code.
fn text_lines(message: &str) -> Vec<&str> {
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
    lines
}

/// The question that a last message ends with. The options may be listed below it.
fn question_at_end(message: &str) -> Option<String> {
    let lines = text_lines(message);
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
    let question = trimmed(&before[start..]);
    (question.chars().any(char::is_alphabetic) && !is_polite(&question.to_lowercase())).then_some(question)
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
    fn so_is_one_with_more_behind_it_and_a_wish() {
        let long = "The first one is faster, and the second one needs less memory. Both of them pass all of the tests, and both can be changed later without much work.";
        for (message, question) in [
            (format!("Two ways are possible. Should I use a cache here? {long}"), "Should I use a cache here?"),
            (format!("**Which one do you want?**\n\n1. Fast\n2. Small\n\n{long}"), "Which one do you want?"),
            ("I found two files. Let me know which one is the right one.".into(), "Let me know which one is the right one."),
            ("The plan is ready.\n\nPlease confirm before I delete the old table.".into(), "Please confirm before I delete the old table."),
            ("I'm waiting for your decision on the name.".into(), "I'm waiting for your decision on the name."),
        ] {
            assert_eq!(Some(question), question_of(&message).as_deref(), "{message}");
        }
        for message in ["All done. Let me know if you want more tests.", "Fixed. Let me know what you think.", "I added the page. Tell me if something looks wrong.",
            "The form now asks \"`Do you want to leave?`\" before it closes. I also added a test for that, and all of the tests pass now, on both of the systems."] {
            assert_eq!(None, question_of(message), "{message}");
        }
        let far = format!("Should I use a cache here? {}", long.repeat(6));
        assert_eq!(None, question_of(&far), "that was long ago");
    }

    #[test]
    fn a_statement_with_the_words_of_a_wish_asks_nothing() {
        for message in ["Nothing has to change. I noted your decision in `progress.md`.", "That was your decision, so I kept it.", "Everything is merged. I no longer need your approval for that.",
            "The build runs without waiting for your answer.", "This is the account here. If you meant a different one, such as GitHub, tell me which one and I'll check it.",
            "Both agents are done. **Agent 2** asked: \"Which one should I use for the check?\" It took the first one, and all of the checks passed with that, on both of the systems that we have here."] {
            assert_eq!(None, question_of(message), "{message}");
        }
        for (message, question) in [
            ("Both ways work. It is your decision.", "It is your decision."),
            ("The release needs your approval.", "The release needs your approval."),
            ("If you want me to delete it, please confirm.", "If you want me to delete it, please confirm."),
            ("Both work. It’s your decision.", "It’s your decision."),
            ("Both work.\n\n**Your decision: keep it or delete it.**", "Your decision: keep it or delete it."),
            ("The plan is there. Awaiting your decision.", "Awaiting your decision."),
            ("Here is the plan. If that looks right, please confirm.", "If that looks right, please confirm."),
            ("If we keep both, I need your approval for the cost.", "If we keep both, I need your approval for the cost."),
            ("Please confirm the name, so that we don't need to do it twice.", "Please confirm the name, so that we don't need to do it twice."),
            ("Do you want a chart? If so, tell me which one.", "Do you want a chart?"),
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

    #[test]
    fn what_stands_around_a_question_goes_along() {
        let of = |message: &str| around(message, &question_of(message).unwrap());
        assert_eq!(None, of("**Shall I push it?**"));
        let said = "The mails go out twice, because two jobs run.\n\nWhich way do you prefer?\n\n1. Remove the old job\n2. Add a lock";
        assert_eq!(Some("The mails go out twice, because two jobs run.\n\n1. Remove the old job\n2. Add a lock"), of(said).as_deref());
        assert_eq!(Some("It works now."), of("It works now. Shall I push it?").as_deref());
        let long = format!("Its start.\n{}The end of it.\nShall I push it?", "One more line of it.\n".repeat(100));
        let about = of(&long).unwrap();
        assert!(about.len() <= MAX_ABOUT && about.starts_with("One more line") && about.ends_with("The end of it."), "{about}");
        assert!(of(&format!("{}. Shall I push it?", "word ".repeat(900))).unwrap().starts_with("word word"));
    }
}
