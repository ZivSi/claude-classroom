//! The latest messages of a chat in T3 Code, for the small chat beside the card of a Claude. Each message of Claude is shown with two lines at
//! most, so here is made what fits there. The whole text goes along, for whoever clicks on it.

use super::remote::{is_from_t3, list, string, words};
use crate::asks::question_of;
use crate::hook_translator;
use classroom_core::{plain_task, text, time, Ask};
use serde_json::{json, Value};

/// The latest ones are enough: T3 Code has all of them.
const KEEP: usize = 40;
/// Two lines on the card.
const SHORT: usize = 96;
const MAX_WHOLE: usize = 6000;

/// Who has written it, and what the page shows of it.
fn message(id: &str, who: &str, at: &Value, said: &str, asks: Option<String>) -> Value {
    let whole = Ask::visible(text::head(said.trim(), MAX_WHOLE));
    let words = if who == "you" { text::clean(&whole, 200) } else { short(&whole) };
    let mut new = json!({ "id": id, "who": who, "at": at.as_str().and_then(time::parse), "words": words });
    if who != "you" {
        new["asks"] = asks.map(|q| plain(&Ask::visible(text::head(&q, 500)))).filter(|q| !q.is_empty() && *q != words).into();
    }
    if whole != words {
        new["whole"] = whole.into();
    }
    new
}

/// T3 Code still holds this message: Claude takes it after its present command, or in its next turn.
fn is_unseen(item: &Value) -> bool {
    string(item, "type") == "user_message" && string(item, "status") == "pending"
}

/// What waits for the next turn is not among the visible items yet.
fn for_next_turn(projection: &Value) -> impl Iterator<Item = &Value> {
    let is_queued = |item: &Value| list(projection, "runs").iter().any(|r| r["id"] == item["runId"] && string(r, "status") == "queued");
    let is_visible = |item: &Value| list(projection, "visibleTurnItems").iter().any(|v| v["item"]["id"] == item["id"]);
    list(projection, "turnItems").iter().filter(move |item| is_unseen(item) && is_queued(item) && !is_visible(item))
}

pub fn messages(projection: &Value) -> Vec<Value> {
    let mut all = Vec::new();
    for item in list(projection, "visibleTurnItems").iter().map(|v| &v["item"]).chain(for_next_turn(projection)) {
        let id = string(item, "id");
        let at = ["startedAt", "updatedAt", "completedAt"].iter().map(|name| &item[*name]).find(|at| at.is_string()).unwrap_or(&Value::Null);
        let mut add = |who: &str, said: &str, asks: Option<String>| if !said.trim().is_empty() { all.push(message(id, who, at, said, asks)) };
        match string(item, "type") {
            "user_message" if item["idleCompaction"].is_null() && !is_from_t3(item) => {
                let said = words(projection, item);
                // What a program tells it is nothing that the person wrote.
                let plain = plain_task(said);
                if !classroom_core::is_automatic(&plain) && !said.trim_start().starts_with("<task-notification>") {
                    add("you", &plain, None);
                    if let Some(new) = all.last_mut().filter(|_| is_unseen(item) && !plain.trim().is_empty()) {
                        new["unseen"] = true.into();
                    }
                }
            }
            "assistant_message" => {
                let said = words(projection, item);
                let words = hook_translator::sort_out(if item["streaming"] == true { hook_translator::without_begun(said) } else { said });
                add("claude", &words.said, words.question());
            }
            "user_input_request" if string(item, "status") == "completed" => {
                for question in list(item, "questions") {
                    let asked = string(question, "question");
                    add("claude", asked, question_of(asked));
                    let answer = &item["questionAnswer"]["answers"][string(question, "id")];
                    let all: Vec<&str> = answer.as_str().into_iter().chain(answer.as_array().into_iter().flatten().filter_map(Value::as_str)).collect();
                    add("you", &all.join(", "), None);
                }
            }
            _ => {}
        }
    }
    all.drain(..all.len().saturating_sub(KEEP));
    all
}

/// Without the signs of Markdown: nothing here is bold or a link.
fn plain(line: &str) -> String {
    let line = line.trim_start_matches(['#', '>', ' ']);
    let mut line = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).unwrap_or(line).replace("**", "").replace('`', "");
    // "[name](address)": only its name.
    while let Some((start, middle, end)) = link(&line) {
        line = format!("{}{}{}", &line[..start], &line[start + 1..middle], &line[end + 1..]);
    }
    text::clean(&line, MAX_WHOLE)
}

/// Where the first link begins, its name ends, and its address ends.
fn link(line: &str) -> Option<(usize, usize, usize)> {
    let middle = line.find("](")?;
    Some((line[..middle].rfind('[')?, middle, middle + line[middle..].find(')')?))
}

/// As many of its first sentences as have room in two lines. What matters stands at the start: so it is asked in `SMALL_CHAT`.
fn short(said: &str) -> String {
    let mut is_code = false;
    let mut all = String::new();
    for line in said.lines().map(str::trim) {
        if line.starts_with("```") {
            is_code = !is_code;
            continue;
        }
        // A title says less than what comes below it.
        if is_code || line.is_empty() || line.starts_with(['#', '|']) || line.chars().all(|c| matches!(c, '-' | '*' | '_')) {
            continue;
        }
        if !all.is_empty() {
            all.push(' ');
        }
        all += &plain(line);
        if text::len(&all) > 2 * SHORT {
            break;
        }
    }
    if all.is_empty() {
        all = plain(said.lines().find(|l| l.chars().any(char::is_alphanumeric)).unwrap_or(said));
    }
    if text::len(&all) <= SHORT {
        return all;
    }
    let start = text::head(&all, SHORT);
    let ends = |(i, c): (usize, char)| (matches!(c, '.' | '!' | '?') && all[i + 1..].starts_with(' ')).then_some(i + 1).or((matches!(c, '。' | '！' | '？')).then_some(i + c.len_utf8()));
    let end = start.char_indices().filter_map(ends).next_back();
    match end {
        // "1." or "e.g." is no sentence.
        Some(end) if end >= 12 => all[..end].to_owned(),
        _ => format!("{}…", start.rsplit_once(' ').map_or(start, |(words, _)| words).trim_end_matches([',', ';', ':', ' '])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_lines_say_what_matters() {
        let long = "The tests pass now. ".repeat(12);
        for (said, wanted) in [
            ("Port 4242.", "Port 4242."),
            ("## Done\n\nThe **parser** now skips [empty lines](src/a.rs).\n\n```rust\nfn a() {}\n```\n- `a.rs`: changed", "The parser now skips empty lines. a.rs: changed"),
            (&long, "The tests pass now. The tests pass now. The tests pass now. The tests pass now."),
            ("```\nls\n```", "ls"),
            ("# Title", "Title"),
            ("", ""),
        ] {
            assert_eq!(wanted, short(said), "{said}");
        }
        for odd in ["é".repeat(300), "word ".repeat(80), "[a](b".into(), "](x)[".into(), "1. e.g. ".repeat(40), "。".repeat(200)] {
            assert!(text::len(&short(&odd)) <= SHORT + 1, "{odd}");
        }
    }

    #[test]
    fn a_chat_has_what_both_have_written() {
        let item = |id: &str, kind: &str, text: &str| json!({ "item": { "id": id, "type": kind, "messageId": id, "text": text, "startedAt": "2026-12-30T08:00:00.000Z" } });
        let asked = classroom_core::small_chat("Which port?");
        let mut question = item("5", "user_input_request", "");
        (question["item"]["status"], question["item"]["questions"]) = ("completed".into(), json!([{ "id": "q", "question": "Red or blue?" }]));
        question["item"]["questionAnswer"] = json!({ "answers": { "q": ["Red"] } });
        let chat = json!({ "messages": [{ "id": "2", "text": "Port 4242. Shall I change it?" }], "visibleTurnItems": [item("1", "user_message", &asked), item("2", "assistant_message", ""),
            item("async-answer:1", "user_message", "News"), item("3", "command_execution", "ls"), item("4", "user_message", "<task-notification><summary>Done</summary>"), question,
            item("6", "assistant_message", "TIP: Tell me the port."), null] });
        let all = messages(&chat);
        let of = |name: &str| all.iter().map(|m| m[name].clone()).collect::<Vec<_>>();
        assert_eq!(vec![json!("you"), json!("claude"), json!("claude"), json!("you")], of("who"));
        assert_eq!(vec![json!("Which port?"), json!("Port 4242. Shall I change it?"), json!("Red or blue?"), json!("Red")], of("words"));
        assert_eq!("Shall I change it?", all[1]["asks"]);
        for (end, asks) in [("No", json!(null)), ("Yes", json!("Shall I change it?"))] {
            let chat = json!({ "visibleTurnItems": [item("1", "assistant_message", &format!("Port 4242. Shall I change it?\nExpecting input: {end}"))] });
            assert_eq!((&json!("Port 4242. Shall I change it?"), &asks), (&messages(&chat)[0]["words"], &messages(&chat)[0]["asks"]));
        }
        // Nobody sees how that line is written.
        let mut begun = item("1", "assistant_message", "Port 4242.\nExpecting inp");
        begun["item"]["streaming"] = true.into();
        assert_eq!("Port 4242.", messages(&json!({ "visibleTurnItems": [begun] }))[0]["words"]);
        let many = json!({ "visibleTurnItems": (0..100).map(|i| item(&i.to_string(), "assistant_message", "Yes.")).collect::<Vec<_>>() });
        assert_eq!((KEEP, "99"), (messages(&many).len(), string(messages(&many).last().unwrap(), "id")));
        assert!(messages(&json!(null)).is_empty());
    }

    #[test]
    fn a_message_says_if_claude_has_not_seen_it() {
        let item = |id: &str, status: &str, text: &str| json!({ "id": id, "runId": format!("run-{id}"), "type": "user_message", "status": status, "text": text });
        let seen = |chat: &Value| messages(chat).iter().map(|m| (string(m, "words").to_owned(), m["unseen"] == true)).collect::<Vec<_>>();
        let of = |words: &str, unseen: bool| (words.to_owned(), unseen);
        let mut chat = json!({ "visibleTurnItems": [{ "item": item("1", "completed", "Fix it") }, { "item": item("2", "pending", "And the docs") }, { "item": item("3", "pending", " ") }] });
        assert_eq!(vec![of("Fix it", false), of("And the docs", true)], seen(&chat));
        // T3 Code keeps some for the next turn. One that was taken back never comes.
        chat["turnItems"] = json!([item("1", "completed", "Fix it"), item("2", "pending", "And the docs"), item("4", "pending", "Then the tests"), item("5", "pending", "Never mind")]);
        chat["runs"] = json!([{ "id": "run-2", "status": "queued" }, { "id": "run-4", "status": "queued" }, { "id": "run-5", "status": "cancelled" }]);
        assert_eq!(vec![of("Fix it", false), of("And the docs", true), of("Then the tests", true)], seen(&chat));
        chat["visibleTurnItems"][1]["item"]["status"] = "completed".into();
        assert_eq!(vec![of("Fix it", false), of("And the docs", false), of("Then the tests", true)], seen(&chat));
    }
}
