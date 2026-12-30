//! Prompts that a program wrote and not a person, in words that a person can read.

use std::borrow::Cow;

/// What a prompt is about. A prompt of a person stays as it is.
pub fn plain_task(prompt: &str) -> Cow<'_, str> {
    let prompt = prompt.trim_end().strip_suffix(SMALL_CHAT.trim_start()).map_or(prompt, str::trim_end);
    let prompt = without_t3_note(prompt);
    delegated(prompt).or_else(|| notification(prompt)).or_else(|| resumed(prompt)).map_or(Cow::Borrowed(prompt), Cow::Owned)
}

/// Goes along with what the person writes in the small chat, where a message has room for two lines.
const SMALL_CHAT: &str = "\n\n(I read this in a very small chat. Do all of the work as always, but keep each message to me to two short lines, with the answer first.)";

pub fn small_chat(words: &str) -> String {
    [words, SMALL_CHAT].concat()
}

/// T3 Code puts a line of its own, "[T3 Code: …]" and an empty line, before a prompt that nobody typed (`orchestrationV2.ts`).
/// It would hide what the session is about.
fn without_t3_note(prompt: &str) -> &str {
    let rest = prompt.strip_prefix("[T3 Code: ").and_then(|p| p.split_once("]\n\n")).map_or("", |(_, rest)| rest.trim_start());
    if rest.is_empty() { prompt } else { rest }
}

/// T3 Code tells a session about each agent that is done: `Delegated task "Title" [completed] in child thread …: result`
/// (`delegatedCompletionWakeDetail`). Of all that, the titles say enough.
fn delegated(prompt: &str) -> Option<String> {
    const START: &str = "Delegated task ";
    prompt.starts_with(START).then_some(())?;
    let mut titles = Vec::new();
    for line in prompt.lines() {
        let Some(rest) = line.strip_prefix(START) else { continue };
        // A title can have quotation marks of its own.
        let title = rest.strip_prefix('"').and_then(|t| t.find("\" [").and_then(|end| t.get(..end)));
        if title.is_some() || rest.starts_with('[') || rest.contains(" reached a terminal state") {
            titles.push(title);
        }
    }
    let named: Vec<String> = titles.iter().flatten().map(|t| format!("\"{t}\"")).collect();
    match titles.len() {
        0 => None,
        1 => Some(named.first().map_or("Delegated task".into(), |t| format!("{START}{t}"))),
        count => Some(if named.is_empty() { format!("{count} delegated tasks") } else { format!("Delegated tasks {}", named.join(", ")) }),
    }
}

/// Claude Code tells a session the same way that its agent or command is done.
fn notification(prompt: &str) -> Option<String> {
    let rest = prompt.trim_start().strip_prefix("<task-notification>")?;
    let summary = rest.split_once("<summary>").and_then(|(_, s)| s.split("</summary>").next()).map(str::trim).filter(|s| !s.is_empty());
    Some(summary.unwrap_or("Background task finished").into())
}

/// Whether these words, which `plain_task` has made shorter, come from a program and not from the person.
pub fn is_automatic(task: &str) -> bool {
    let ends = |all: &[&str]| all.iter().any(|end| task.ends_with(end));
    task.starts_with("Delegated task \"") || task.starts_with("Delegated tasks \"") || task == "Delegated task" || task == "Background task finished" || task == GO_ON
        || task.ends_with(" delegated tasks") && task.starts_with(|c: char| c.is_ascii_digit())
        || ["Agent \"", "Background command \"", "Monitor \"", "Task \""].iter().any(|start| task.starts_with(start))
            && (ends(&["finished", "completed", "failed", "stopped", "killed", "ended"]) || task.contains("\" completed (") || task.contains("\" failed with"))
}

/// Says nothing about the task, so the one before is still the task.
pub(crate) const GO_ON: &str = "Continue where you left off";

/// After a restart, T3 Code tells a session that was at work to go on, with a paragraph of advice. After a limit, it says only these words.
fn resumed(prompt: &str) -> Option<String> {
    let rest = prompt.strip_prefix(GO_ON)?;
    (rest.trim() == "." || rest.starts_with(". Your last turn was cut short")).then(|| GO_ON.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_prompts_become_short() {
        let id = "thread:delegated-task:command%3Amcp%3A74429934%3Adelegate-task%3A35609888";
        let one = format!("Delegated task \"Review primes.py\" [completed] in child thread {id} (…67d3):\n**Result:** I reproduced two real bugs.");
        for (prompt, plain) in [
            (one.clone(), "Delegated task \"Review primes.py\""),
            (format!("{one}\n\nDelegated task \"Say \"hi\"\" [failed] (…1234). Use task_status with taskId x to read the result."), "Delegated tasks \"Review primes.py\", \"Say \"hi\"\""),
            ("Delegated task [completed] (…67d3):\nDone".into(), "Delegated task"),
            // Cut off by an older reporter
            (format!("Delegated task \"Review primes.py\" [completed] in child thread {id} (…67d3): **Result:** I"), "Delegated task \"Review primes.py\""),
            ("<task-notification>\n<task-id>a43</task-id>\n<summary>Agent \"Check part 1\" finished</summary>\n<result>x</result>".into(), "Agent \"Check part 1\" finished"),
            ("<task-notification>\n<task-id>a43".into(), "Background task finished"),
            ("[T3 Code: Another agent wrote this.]\n\nFix the login".into(), "Fix the login"),
            ("[T3 Code: only this]\n\n".into(), "[T3 Code: only this]\n\n"),
            ("Delegated task lists are slow, fix them".into(), "Delegated task lists are slow, fix them"),
            ("Continue where you left off. Your last turn was cut short, so a command may still be running.".into(), "Continue where you left off"),
            ("Continue where you left off.".into(), "Continue where you left off"),
            ("Continue where you left off. Then fix the tests".into(), "Continue where you left off. Then fix the tests"),
            ("Fix the login".into(), "Fix the login"),
        ] {
            assert_eq!(plain, plain_task(&prompt));
            assert_eq!(plain, plain_task(plain), "once more changes nothing");
            assert_eq!(plain.trim_end(), plain_task(&small_chat(&prompt)).trim_end());
            let is_typed = ["Fix", "[T3", "Delegated task lists", "Continue where you left off. Then"].iter().any(|start| plain.starts_with(start));
            assert_eq!(!is_typed, is_automatic(plain), "{plain}");
        }
    }
}
