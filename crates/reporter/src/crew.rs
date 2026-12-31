//! What an agent of Claude is there for: its real name, its task, its steps, and what must be true when it is done. Its hooks only tell its type. The rest
//! stands in its own files beside the transcript of its Claude: `<session>/subagents/agent-<id>.meta.json`, and `.jsonl` with its prompt and its words.

use crate::hook_translator::{in_short, sort_out, without_bullet};
use crate::json::Json;
use crate::local_files::{LastWords, Transcript};
use classroom_core::{plain_task, text, SessionReport, SessionStatus};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

/// What Claude Code gives an agent when it starts, only while "Advanced monitoring" is on. It costs about 160 tokens.
pub const ASK_AGENT: &str = "The user watches your work in Claude Classroom, and sees only these lines of it. Before your first tool call, write two lines of their own: \
    \"DOD: \" with what must be true when you are done, only from your task and in at most 25 words, and \"STEPS: \" with your steps, each in at most three words, \
    with \" > \" between them. Before the first tool call of each later step, write a line \"FOUND: \" with the most interesting thing that came out of the one before in at most 20 words, if there is one, and a line \"STEP: \" with the words of the next. Leave these lines out of your last message.";

/// A longer first line is no prompt that anybody has to see.
const MOST: u64 = 1024 * 1024;

/// Its files, without their ends. None for an id that is no plain name: nothing outside of that folder is ever opened.
fn files(hook: &Json) -> Option<String> {
    let id = hook.text("agent_id").filter(|id| (1..=100).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)))?;
    Some(format!("{}/subagents/agent-{id}", hook.text("transcript_path")?.strip_suffix(".jsonl")?))
}

/// Opening something that is no file could wait for ever.
fn open(path: &str) -> Option<File> {
    std::fs::metadata(path).ok().filter(|m| m.is_file()).and_then(|_| File::open(path).ok())
}

/// The words with which its Claude has started it, such as "Review the parser". None: the file is not there yet, or half written. Empty: it has no name.
fn name_in(files: &str) -> Option<String> {
    let mut about = Vec::new();
    open(&format!("{files}.meta.json"))?.take(64 * 1024).read_to_end(&mut about).ok()?;
    let about = String::from_utf8_lossy(&about);
    let about = Json::parse(&about).ok().filter(Json::is_object)?;
    Some(about.text("description").map(|name| clean_name(&name)).unwrap_or_default())
}

fn clean_name(name: &str) -> String {
    text::clean(name, 60)
}

/// It is the first line of its transcript, and nothing behind it is read. A fork begins with what its Claude has talked about, which is not its task.
fn prompt_in(files: &str, hook: &Json) -> Option<String> {
    if hook.text("agent_type").as_deref() == Some("fork") {
        return None;
    }
    let mut line = Vec::new();
    BufReader::new(open(&format!("{files}.jsonl"))?.take(MOST)).read_until(b'\n', &mut line).ok()?;
    let line = String::from_utf8_lossy(&line);
    let line = Json::parse(&line).ok().filter(|line| line.text("type").as_deref() == Some("user"))?;
    let message = line.get("message")?;
    let prompt = message.text("content").or_else(|| message.list("content")?.iter().find_map(|part| part.text("text")))?;
    Some(prompt.into_owned()).filter(|prompt| !prompt.trim().is_empty())
}

/// How a line begins that says what must be true at the end. An agent itself is asked for the first one, and can talk about the others for another reason.
const MARKS: [&str; 5] = ["dod", "definition of done", "acceptance criteria", "success criteria", "done when"];
const OWN_MARKS: usize = 2;

/// What stands behind such a mark. Empty: it is a title.
fn after_mark<'a>(words: &'a str, marks: &[&str]) -> Option<&'a str> {
    marks.iter().find_map(|mark| {
        let rest = words.get(..mark.len()).filter(|start| start.eq_ignore_ascii_case(mark)).and_then(|_| words.get(mark.len()..))?;
        let rest = rest.trim_start_matches(['*', '_']);
        // "Definition of done (DoD): ..."
        let rest = rest.trim_start().strip_prefix('(').and_then(|more| more.split_once(')')).map_or(rest, |(_, more)| more.trim_start_matches(['*', '_']));
        let is_mark = rest.trim().is_empty() || rest.trim_start().starts_with(':') || *mark == "done when" && rest.starts_with(' ');
        is_mark.then(|| rest.trim_matches([' ', ':', '*', '_', '`']))
    })
}

/// A line without the signs of Markdown around it.
fn plain(line: &str) -> &str {
    let line = without_bullet(line);
    let line = ["[ ]", "[x]", "[X]"].iter().find_map(|check| line.strip_prefix(check)).unwrap_or(line);
    line.trim_matches(['#', '*', '_', '`', ' '])
}

/// "met", "Not yet done.": how it stands, and not what must be true.
fn is_only_state(dod: &str) -> bool {
    const STATES: [&str; 25] = ["met", "not", "yet", "done", "all", "ok", "yes", "no", "none", "nothing", "unknown", "complete", "completed", "fulfilled", "reached",
        "is", "partly", "partially", "fully", "n", "a", "given", "specified", "pending", "open"];
    dod.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).all(|word| STATES.iter().any(|state| word.eq_ignore_ascii_case(state)))
}

fn is_fence(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("~~~") || line.strip_prefix("```").is_some_and(|rest| !rest.contains('`'))
}

/// What must be true at the end, if a prompt says so itself: "DoD: ...", or a title with a list below it. Never made up.
fn dod_in(prompt: &str) -> Option<String> {
    let mut is_code = false;
    let mut lines = prompt.lines();
    while let Some(line) = lines.next() {
        is_code ^= is_fence(line);
        // Behind a ">" stand the words of somebody else.
        if is_code || line.trim_start().starts_with('>') {
            continue;
        }
        let words = plain(line);
        // "Fix the search. Definition of done: all tests pass."
        let later = || words.match_indices(['.', '!', '?', ';']).filter_map(|(at, _)| after_mark(words.get(at + 1..)?.strip_prefix(' ')?.trim_start_matches(['*', '_', ' ']), &MARKS)).find(|rest| !rest.is_empty());
        let Some(rest) = after_mark(words, &MARKS).or_else(later) else { continue };
        let is_of_list = |l: &&str| !l.trim().is_empty() && !l.trim_start().starts_with(['#', '>']) && !is_fence(l);
        let below = || lines.clone().skip_while(|l| l.trim().is_empty()).take_while(is_of_list).take(5).map(plain).collect::<Vec<_>>().join("; ");
        let dod = text::clean(&if rest.is_empty() { below() } else { rest.to_owned() }, 240);
        if !is_only_state(&dod) {
            return Some(dod);
        }
    }
    None
}

fn hear(own: &mut SessionReport, said: &str) {
    let words = sort_out(said);
    let mut dod = None;
    let mut rest = String::new();
    for line in words.said.lines() {
        match after_mark(plain(line), &MARKS[..OWN_MARKS]).filter(|dod| !dod.is_empty()) {
            Some(told) => dod = dod.or(Some(text::clean(told, 240)).filter(|dod| !is_only_state(dod))),
            None => rest.extend([line, "\n"]),
        }
    }
    let rest = rest.trim();
    (own.said, own.doubt, own.blocker) = (in_short(rest), classroom_core::doubt(rest), words.blocker);
    own.todo = own.todo.take().or(words.todo);
    if own.status == Some(SessionStatus::Finished) {
        // What it reports at its end is about the work, and may name conditions of something else.
        own.proof = classroom_core::proof(rest);
    } else {
        // The words of its prompt come first.
        own.dod = own.dod.take().or(dod);
    }
}

/// The words of an agent whose steps T3 Code tells. `all`: also what is only for the moment.
pub fn heard(said: &str, all: bool) -> SessionReport {
    let mut own = SessionReport::default();
    hear(&mut own, said);
    if all { own } else { SessionReport { todo: own.todo, dod: own.dod, ..Default::default() } }
}

fn give_task(own: &mut SessionReport, prompt: &str) {
    if !prompt.trim().is_empty() {
        (own.task, own.dod) = (Some(text::head(&plain_task(prompt), 300).to_owned()), dod_in(prompt));
    }
}

fn call_it(report: &mut SessionReport, own: &mut SessionReport, name: String) {
    if !name.is_empty() {
        report.docs.iter_mut().flatten().for_each(|doc| doc.agent_name.clone_from(&name));
        report.agent_name = Some(name.clone());
        own.t3_title = Some(name);
    }
}

fn words_of(files: &str, tool_use: &str) -> LastWords {
    Transcript::open(&format!("{files}.jsonl")).map(|transcript| transcript.words_of_agent(tool_use)).unwrap_or_default()
}

/// Adds what the hook of an agent does not say itself. Without texts, only that it was stopped by an error.
pub fn add(report: &mut SessionReport, hook: &Json, include_text: bool) {
    let event = hook.text("hook_event_name").unwrap_or_default();
    let mut own = report.of_agent();
    let last = hook.text("last_assistant_message").filter(|said| include_text && !said.trim().is_empty());
    let is_failed = event == "StopFailure";
    // Claude Code only writes its files after its start, see `wait`.
    if let Some(files) = files(hook).filter(|_| include_text && event != "SubagentStart") {
        call_it(report, &mut own, name_in(&files).unwrap_or_default());
        // Again each time, because nobody may have heard it at the start.
        give_task(&mut own, &prompt_in(&files, hook).unwrap_or_default());
        own.todo = report.todo.take();
        if let Some(said) = last.as_deref().map(str::to_owned).or_else(|| words_of(&files, "").said).filter(|_| !is_failed) {
            hear(&mut own, &said);
        }
    }
    if is_failed {
        let kind = || hook.text("error").filter(|e| e != "unknown").map_or("API error".into(), |e| e.replace('_', " "));
        own.fail(last.as_deref().map_or_else(kind, |said| text::head(said, 400).to_owned()));
    }
    report.own = Some(Box::new(own));
}

/// Its files come a moment after the hook of its start. `late`: from the same moment. True if there is something to tell.
pub fn wait(late: &mut SessionReport, hook: &Json) -> bool {
    let Some(files) = files(hook) else { return false };
    let (mut name, mut prompt) = (None, None);
    let is_fork = hook.text("agent_type").as_deref() == Some("fork");
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        (name, prompt) = (name.or_else(|| name_in(&files)), prompt.or_else(|| prompt_in(&files, hook)));
        if name.is_some() && (prompt.is_some() || is_fork) {
            break;
        }
    }
    late.agent_name = hook.text("agent_type").map(|kind| kind.into_owned());
    let mut own = SessionReport { status: None, ..late.of_agent() };
    call_it(late, &mut own, name.unwrap_or_default());
    give_task(&mut own, &prompt.unwrap_or_default());
    let has_news = own.t3_title.is_some() || own.task.is_some();
    late.own = Some(Box::new(own));
    has_news
}

/// Claude Code writes the words in front of a step a moment after its hook has started, and the step can take long. True if `late` has some that `first` did not have.
pub fn wait_for_words(late: &mut SessionReport, first: &SessionReport, hook: &Json) -> bool {
    let (Some(files), Some(first_own)) = (files(hook), &first.own) else { return false };
    let tool_use = hook.text("tool_use_id").unwrap_or_default();
    late.agent_name.clone_from(&first.agent_name);
    let told = |own: &SessionReport| (own.said.clone(), own.todo.clone(), own.blocker.clone());
    let mut seen = None;
    for _ in 0..12 {
        let size = std::fs::metadata(format!("{files}.jsonl")).ok().map(|m| m.len());
        if size != seen {
            seen = size;
            let last = words_of(&files, &tool_use);
            // Its folder is only told by the first one.
            let mut own = SessionReport { status: None, t3_title: first_own.t3_title.clone(), dod: first_own.dod.clone(), ..late.of_agent() };
            hear(&mut own, last.said.as_deref().unwrap_or_default());
            let is_news = told(&own) != told(first_own) || own.dod != first_own.dod;
            if last.said.is_some() && is_news {
                late.own = Some(Box::new(own));
                return true;
            }
            // The words stand in front of their call, so nothing comes any more.
            if last.has_call {
                return false;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// What T3 Code on another computer tells about an agent. There, its title is its real name.
#[derive(Default)]
pub struct Told<'a> {
    pub name: &'a str,
    pub prompt: &'a str,
    pub said: &'a str,
    pub failed: bool,
    /// Somebody has stopped it.
    pub stopped: bool,
}

pub fn add_told(report: &mut SessionReport, told: &Told) {
    let mut own = SessionReport { folder: None, ..report.of_agent() };
    call_it(report, &mut own, clean_name(told.name));
    give_task(&mut own, told.prompt);
    if told.failed {
        own.fail(text::head(if told.said.trim().is_empty() { "It has failed" } else { told.said }, 400).to_owned());
    } else if told.stopped {
        own.status = Some(SessionStatus::Idle);
    } else if !told.said.trim().is_empty() {
        hear(&mut own, told.said);
    }
    report.own = Some(Box::new(own));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook_translator::translate;
    use crate::testing::TempDir;

    const PROMPT: &str = "Review the parser in src/parse.rs.\n\n## Definition of done\n- [ ] Every finding has a line\n- No file is changed\n\n## Notes\nBe quick";

    struct Agent(TempDir);

    impl Agent {
        fn new() -> Agent {
            let temp = TempDir::new();
            std::fs::create_dir_all(temp.path("s/subagents")).unwrap();
            Agent(temp)
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.0.path(&format!("s/subagents/{name}")), text).unwrap();
        }

        /// One that has begun to work and has said this.
        fn at_work(said: &[&str]) -> Agent {
            let agent = Agent::new();
            agent.write("agent-a1.meta.json", r#"{"agentType":"general-purpose","description":" Review the\nparser "}"#);
            agent.write("agent-a1.jsonl", &[vec![user(PROMPT)], said.iter().map(|said| says(said)).collect()].concat().join("\n"));
            agent
        }

        fn hook(&self, event: &str, more: serde_json::Value) -> String {
            let mut hook = serde_json::json!({ "session_id": "s", "hook_event_name": event, "agent_id": "a1", "agent_type": "general-purpose", "transcript_path": self.0.path("s.jsonl") });
            hook.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            hook.to_string()
        }

        fn report(&self, event: &str, more: serde_json::Value, include_text: bool) -> (SessionReport, SessionReport) {
            let hook = self.hook(event, more);
            let hook = Json::parse(&hook).unwrap();
            let mut report = translate(&hook, 5, "PC", include_text).unwrap();
            add(&mut report, &hook, include_text);
            let own = *report.own.take().unwrap();
            (report, own)
        }
    }

    fn user(prompt: &str) -> String {
        serde_json::json!({ "type": "user", "isSidechain": true, "message": { "role": "user", "content": prompt } }).to_string()
    }

    fn says(said: &str) -> String {
        serde_json::json!({ "type": "assistant", "isSidechain": true, "message": { "content": [{ "type": "text", "text": said }] } }).to_string()
    }

    fn calls(id: &str) -> String {
        serde_json::json!({ "type": "assistant", "isSidechain": true, "message": { "content": [{ "type": "tool_use", "id": id, "name": "Bash", "input": {} }] } }).to_string()
    }

    fn bash() -> serde_json::Value {
        serde_json::json!({ "tool_name": "Bash", "tool_input": { "command": "ls secret" }, "tool_use_id": "toolu_1" })
    }

    fn words(report: &SessionReport) -> Vec<&str> {
        report.todo.iter().flat_map(|todo| todo.steps.iter().map(|step| &*step.words)).collect()
    }

    #[test]
    fn its_files_tell_what_its_hooks_do_not() {
        let agent = Agent::at_work(&["I start with the parser.\nDOD: Every finding is proven\nSTEPS: Read parser > Write findings"]);
        for event in ["PreToolUse", "PostToolUse"] {
            let (report, own) = agent.report(event, bash(), true);
            assert_eq!((Some("Review the parser"), Some("Review the parser")), (report.agent_name.as_deref(), own.t3_title.as_deref()));
            assert_eq!((Some("general-purpose"), Some(SessionStatus::Working)), (own.folder.as_deref(), own.status), "its type stays");
            assert!(own.task.as_deref().unwrap().starts_with("Review the parser in src/parse.rs."));
            assert_eq!(Some("Every finding has a line; No file is changed"), own.dod.as_deref(), "the words of the prompt come first");
            assert_eq!((Some("I start with the parser."), vec!["Read parser", "Write findings"]), (own.said.as_deref(), words(&own)));
            assert!(report.todo.is_none() && report.said.is_none(), "its Claude did not say that");
        }
        let read = serde_json::json!({ "tool_name": "Read", "tool_input": { "file_path": "/a/README.md" } });
        assert_eq!("Review the parser", agent.report("PostToolUse", read, true).0.docs.unwrap()[0].agent_name);
        let list = serde_json::json!({ "tool_name": "TodoWrite", "tool_input": { "todos": [{ "content": "Read parser", "status": "in_progress" }] } });
        let (report, own) = agent.report("PostToolUse", list, true);
        assert_eq!((true, vec!["Read parser"]), (report.todo.is_none(), words(&own)), "a list that it keeps counts more than one that it told");
    }

    #[test]
    fn the_end_of_an_agent() {
        let agent = Agent::at_work(&["STEP: Write findings"]);
        let last = serde_json::json!({ "last_assistant_message": "Found two bugs. All 12 tests pass.\nDoD: met" });
        let (report, own) = agent.report("SubagentStop", last, true);
        assert_eq!((true, Some("Review the parser")), (report.agent_done, report.agent_name.as_deref()));
        assert_eq!((Some(SessionStatus::Finished), Some("Found two bugs. All 12 tests pass.")), (own.status, own.said.as_deref()));
        assert_eq!(Some("Every finding has a line; No file is changed"), own.dod.as_deref(), "nobody has checked that, and nobody says so");
        assert!(own.proof.is_some());
        let (_, own) = agent.report("SubagentStop", serde_json::json!({ "last_assistant_message": "Done.\nDOD: The website looks nice" }), true);
        assert_ne!(Some("The website looks nice"), own.dod.as_deref());
        let (report, own) = agent.report("StopFailure", serde_json::json!({ "error": "rate_limit", "last_assistant_message": "API Error: 429" }), true);
        assert_eq!((Some("Review the parser"), Some(SessionStatus::NeedsYou), Some("API Error: 429")), (report.agent_name.as_deref(), own.status, own.error.as_deref()));
        assert!(report.agent_done);
        let (_, own) = agent.report("StopFailure", serde_json::json!({ "error": "unknown" }), true);
        assert_eq!(Some("API error"), own.error.as_deref());
    }

    #[test]
    fn without_texts_nothing_of_it_leaves_the_computer() {
        let agent = Agent::at_work(&["The secret plan.\nSTEPS: Secret one > Secret two"]);
        for (event, more) in [("SubagentStart", serde_json::json!({})), ("PreToolUse", bash()), ("PostToolUse", bash()), ("SubagentStop", serde_json::json!({ "last_assistant_message": "A secret" })),
            ("StopFailure", serde_json::json!({ "error": "rate_limit", "last_assistant_message": "A secret" }))] {
            let (report, own) = agent.report(event, more, false);
            let all = serde_json::to_string(&(&report, &own)).unwrap();
            assert!(!["ecret", "Review", "parser", "finding"].iter().any(|word| all.contains(word)), "{event}: {all}");
            assert_eq!(Some("general-purpose"), report.agent_name.as_deref());
        }
    }

    #[test]
    fn damaged_files_tell_nothing_and_harm_nobody() {
        let huge = format!("{}\n", user(&"x".repeat(2 * 1024 * 1024)));
        for (meta, transcript) in [("", ""), ("{\"description\":\"Rev", &user(PROMPT)[..60]), ("[]", "[]\n"), ("7", "\n\n"), (r#"{"description":7}"#, r#"{"type":"user","message":{"content":[7,{"text":8}]}}"#),
            (r#"{"description":"  "}"#, r#"{"type":"assistant","message":{"content":"Fix it"}}"#), ("{}", &huge)] {
            let agent = Agent::new();
            agent.write("agent-a1.meta.json", meta);
            agent.write("agent-a1.jsonl", transcript);
            let (report, own) = agent.report("PreToolUse", bash(), true);
            assert_eq!((Some("general-purpose"), None, None, None), (report.agent_name.as_deref(), own.t3_title, own.task, own.dod), "{meta}");
        }
        let agent = Agent::new();
        std::fs::create_dir(agent.0.path("s/subagents/agent-a1.jsonl")).unwrap();
        assert_eq!(None, agent.report("PreToolUse", bash(), true).1.task);
    }

    #[test]
    fn an_odd_id_opens_nothing_else() {
        let agent = Agent::at_work(&[]);
        std::fs::write(agent.0.path("s/x.meta.json"), r#"{"description":"Not for you"}"#).unwrap();
        for id in ["", "../x", "a1/../../x", "..\\x", "a1.meta", "a 1", "a1\0", "C:x", &"a".repeat(101)] {
            let hook = agent.hook("PreToolUse", serde_json::json!({ "agent_id": id }));
            assert_eq!(None, files(&Json::parse(&hook).unwrap()), "{id}");
        }
        for path in ["", "/a/s.json", "s"] {
            let hook = agent.hook("PreToolUse", serde_json::json!({ "transcript_path": path }));
            assert_eq!(None, files(&Json::parse(&hook).unwrap()), "{path}");
        }
        let fork = agent.report("PreToolUse", serde_json::json!({ "agent_type": "fork", "tool_name": "Bash" }), true).1;
        assert_eq!((Some("Review the parser"), None), (fork.t3_title.as_deref(), fork.task), "it begins with the words of somebody else");
    }

    #[test]
    fn what_must_be_true_is_only_what_a_prompt_says() {
        for (prompt, dod) in [
            ("Fix it. DoD: all tests pass.", Some("all tests pass.")),
            ("**DoD:** The page is blue", Some("The page is blue")),
            ("- **Definition of Done (DoD)**: it runs", Some("it runs")),
            ("Fix the search. Done when the list is sorted.", Some("the list is sorted.")),
            ("Acceptance criteria:\n\n1. One\n2. Two\n\nThree", Some("One; Two")),
            ("## Success criteria\n## Files\nsrc", None),
            ("Tell me when you are done.", None),
            ("The dodge is slow. Dodo: no", None),
            ("Is the DoD met?", None),
            ("DoD: none given", None),
            ("> DoD: from a mail", None),
            ("```\nDoD: in a file\n```\nFix it", None),
            ("```\nDoD: in a file\n```\nDoD: it is fixed", Some("it is fixed")),
            ("Done ẞ when é. DoD", None),
            ("", None),
        ] {
            assert_eq!(dod, dod_in(prompt).as_deref(), "{prompt}");
        }
        let heard = |said: &str| {
            let mut own = SessionReport { status: Some(SessionStatus::Working), ..Default::default() };
            hear(&mut own, said);
            (own.dod, own.said)
        };
        assert_eq!((Some("All tests pass".into()), Some("First I look.".into())), heard("First I look.\n**DOD:** All tests pass"));
        assert_eq!((None, Some("Success criteria: of their page".into())), heard("Success criteria: of their page"), "that is about something else");
        assert_eq!((None, Some("DODGE is a car.".into())), heard("DODGE is a car.\nDOD: met ✅"));
    }

    #[test]
    fn its_start_is_told_once_its_files_are_there() {
        let agent = Agent::new();
        let hook = agent.hook("SubagentStart", serde_json::json!({}));
        let hook = Json::parse(&hook).unwrap();
        let mut late = SessionReport { sent_at: 6, session_id: "s".into(), agent: Some("a1".into()), ..Default::default() };
        let is_told = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(250));
                agent.write("agent-a1.meta.json", "{\"descri");
                agent.write("agent-a1.jsonl", &user(PROMPT)[..80]);
                std::thread::sleep(Duration::from_millis(250));
                agent.write("agent-a1.meta.json", r#"{"description":"Review the parser"}"#);
                agent.write("agent-a1.jsonl", &user(PROMPT));
            });
            wait(&mut late, &hook)
        });
        let own = late.own.unwrap();
        assert_eq!((true, Some("Review the parser"), None), (is_told, late.agent_name.as_deref(), late.status), "its Claude is as it was");
        assert_eq!((Some("Every finding has a line; No file is changed"), None, 6), (own.dod.as_deref(), own.status, own.sent_at));
        // Nobody has given it a name: that is no reason to wait.
        agent.write("agent-a1.meta.json", "{}");
        let start = std::time::Instant::now();
        let mut late = SessionReport { agent: Some("a1".into()), ..Default::default() };
        assert!(wait(&mut late, &hook) && start.elapsed() < Duration::from_secs(2));
        assert_eq!((Some("general-purpose"), None), (late.agent_name.as_deref(), late.own.unwrap().t3_title));
        let odd = agent.hook("SubagentStart", serde_json::json!({ "agent_id": "../a" }));
        assert!(!wait(&mut late_of("../a"), &Json::parse(&odd).unwrap()));
    }

    fn late_of(agent: &str) -> SessionReport {
        SessionReport { agent: Some(agent.into()), ..Default::default() }
    }

    /// A step can take ten minutes, and its words come a moment after its hook.
    #[test]
    fn the_words_before_a_step_do_not_wait_for_its_end() {
        let agent = Agent::at_work(&["STEPS: Read parser > Run tests"]);
        let hook = agent.hook("PreToolUse", bash());
        let hook = Json::parse(&hook).unwrap();
        let first = || {
            let mut first = translate(&hook, 5, "PC", true).unwrap();
            add(&mut first, &hook, true);
            first
        };
        let before = first();
        let mut late = late_of("a1");
        let more = |lines: &[String]| agent.write("agent-a1.jsonl", &[&[user(PROMPT), says("STEPS: Read parser > Run tests")], lines].concat().join("\n"));
        let is_told = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(120));
                more(&[says("STEP: Run tests"), calls("toolu_1")]);
            });
            wait_for_words(&mut late, &before, &hook)
        });
        let own = late.own.unwrap();
        assert_eq!((true, Some("Run tests"), Some("Review the parser")), (is_told, own.todo.unwrap().now.as_deref(), late.agent_name.as_deref()));
        assert_eq!((None, None), (late.status, own.status));
        // The same again is no news, and the call shows that nothing comes any more.
        let start = std::time::Instant::now();
        assert!(!wait_for_words(&mut late_of("a1"), &first(), &hook) && start.elapsed() < Duration::from_millis(300));
    }

    #[test]
    fn an_agent_on_another_computer_is_told_by_t3_code() {
        let told = |done: bool, told: Told| {
            let mut report = SessionReport { agent: Some("x".into()), agent_name: Some("Agent".into()), agent_done: done, ..Default::default() };
            add_told(&mut report, &told);
            (report.agent_name.clone(), *report.own.unwrap())
        };
        let (name, own) = told(false, Told { name: "Check the levels", prompt: "Look at them.\nDoD: a list", ..Default::default() });
        assert_eq!((Some("Check the levels"), Some("Check the levels"), None), (name.as_deref(), own.t3_title.as_deref(), own.folder));
        assert_eq!((Some("a list"), Some(SessionStatus::Working)), (own.dod.as_deref(), own.status));
        let (name, own) = told(true, Told { said: "All is fine.", ..Default::default() });
        assert_eq!((Some("Agent"), None, None), (name.as_deref(), own.t3_title, own.task), "nobody knows its name");
        assert_eq!((Some(SessionStatus::Finished), Some("All is fine.")), (own.status, own.said.as_deref()));
        assert_eq!(Some("It has failed"), told(true, Told { failed: true, ..Default::default() }).1.error.as_deref());
        assert_eq!(Some(SessionStatus::Idle), told(true, Told { stopped: true, said: "Half", ..Default::default() }).1.status);
    }

    #[test]
    fn it_is_asked_in_the_words_that_are_read() {
        assert!(["\"DOD: \"", "\"STEPS: \"", "\"STEP: \"", "\" > \""].iter().all(|mark| ASK_AGENT.contains(mark)));
        assert!(ASK_AGENT.len() < 640, "each agent pays for it");
    }
}
