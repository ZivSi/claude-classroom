//! Reads the files that Claude Code and T3 Code keep on this computer. Never writes to them.

use crate::files::{paths_equal, text_of};
use crate::json::Json;
use classroom_core::{time, ReadDoc, Time, TokenTotals};
use memchr::memmem;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What a transcript says about a session.
#[derive(Default)]
pub struct TranscriptFacts {
    pub started_at: Option<Time>,
    pub model: Option<String>,
    pub tokens: Option<TokenTotals>,
    pub docs: Vec<ReadDoc>,
    pub context: Option<i64>,
}

pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

pub fn default_config_dir() -> String {
    home().join(".claude").to_string_lossy().into_owned()
}

/// An environment variable, unless it is empty.
pub fn variable(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned()).filter(|v| !v.is_empty())
}

/// The signed-in account, as id and name. Claude Code keeps it in .claude.json: in the home folder normally, or inside
/// the config folder when CLAUDE_CONFIG_DIR is used. Only names and ids are read, never credentials.
pub fn read_account(config_dir: &str, machine: &str) -> Option<(String, String)> {
    // With the variable set to the default folder, the file is inside it as well.
    let mut path = Path::new(config_dir).join(".claude.json");
    if paths_equal(config_dir, &default_config_dir()) && (variable("CLAUDE_CONFIG_DIR").is_none() || !path.exists()) {
        path = home().join(".claude.json");
    }
    for _ in 0..3 {
        let text = std::fs::read(&path);
        // Nobody has signed in here, so there is nothing to wait for.
        if matches!(&text, Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            return None;
        }
        let text = text.unwrap_or_default();
        if let Ok(root) = Json::parse_only(text_of(&text).trim_start_matches('\u{feff}'), "oauthAccount") {
            if !root.is_object() {
                return None;
            }
            let Some(account) = root.get("oauthAccount").filter(|a| a.is_object()) else {
                return Some((format!("local/{machine}"), format!("API key · {machine}")));
            };
            let email = account.text("emailAddress");
            let id = account.text("accountUuid").or(email.clone())?;
            // The same person can be signed in to several organizations: keep those apart.
            let id = format!("{id}/{}", account.text("organizationUuid").unwrap_or_default());
            return Some((id, email.map_or("Claude account".into(), |e| e.into_owned())));
        }
        // Claude Code may be rewriting the file right now.
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}

pub fn is_small(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() < 5_000_000)
}

fn has(line: &[u8], part: &str) -> bool {
    memmem::find(line, part.as_bytes()).is_some()
}

/// The next line, with its end. False if there is none. `read_until` of the standard library looks for the end several times slower.
fn next_line(reader: &mut impl BufRead, line: &mut Vec<u8>) -> std::io::Result<bool> {
    line.clear();
    loop {
        let part = reader.fill_buf()?;
        let end = memchr::memchr(b'\n', part).map(|at| at + 1);
        let count = end.unwrap_or(part.len());
        line.extend_from_slice(&part[..count]);
        reader.consume(count);
        if end.is_some() || count == 0 {
            return Ok(!line.is_empty());
        }
    }
}

/// Adds up a transcript (one JSON object per line). Returns None if it cannot be read. `with_docs`: also the files that were read.
pub fn read_transcript(path: &str, with_docs: bool) -> Option<TranscriptFacts> {
    let mut reader = BufReader::with_capacity(1 << 16, std::fs::File::open(path).ok()?);
    let mut facts = TranscriptFacts::default();
    // One reply can span several lines that repeat its usage, so keep the last one per message.
    let mut usage: BTreeMap<String, TokenTotals> = BTreeMap::new();
    // By the id of the call, because some fail.
    let mut docs: BTreeMap<String, ReadDoc> = BTreeMap::new();
    let mut line = Vec::new();
    while next_line(&mut reader, &mut line).ok()? {
        let about_docs = with_docs && (may_read_doc(&line) || (!docs.is_empty() && has(&line, "\"is_error\":true")));
        let needs_start = facts.started_at.is_none() && has(&line, "\"timestamp\"");
        let has_usage = has(&line, "\"usage\"");
        if !about_docs && !needs_start && !has_usage {
            continue;
        }
        let text = text_of(&line);
        // The last line may be half written.
        let Ok(root) = Json::parse(&text) else { continue };
        if about_docs {
            find_docs(&root, &mut docs);
        }
        if needs_start {
            facts.started_at = root.text("timestamp").and_then(|t| time::parse(&t));
        }
        if has_usage {
            add_usage(&root, &mut usage, &mut facts);
        }
    }
    facts.tokens = usage.into_values().reduce(|a, b| TokenTotals {
        input: a.input.saturating_add(b.input),
        output: a.output.saturating_add(b.output),
        cache_read: a.cache_read.saturating_add(b.cache_read),
        cache_write: a.cache_write.saturating_add(b.cache_write),
    });
    let docs: Vec<ReadDoc> = docs.into_values().collect();
    facts.docs = ReadDoc::after(&[], &docs).into_owned();
    Some(facts)
}

fn add_usage(root: &Json, usage: &mut BTreeMap<String, TokenTotals>, facts: &mut TranscriptFacts) {
    let Some(message) = root.get("message") else { return };
    let (Some(u), Some(id)) = (message.get("usage").filter(|u| u.is_object()), message.text("id")) else { return };
    let number = |name: &str| u.integer(name).unwrap_or(0);
    let used = TokenTotals {
        input: number("input_tokens"),
        output: number("output_tokens"),
        cache_read: number("cache_read_input_tokens"),
        cache_write: number("cache_creation_input_tokens"),
    };
    usage.insert(id.into_owned(), used);
    // Every reply reads the whole conversation. Subagents have their own.
    let read = used.input.saturating_add(used.cache_read).saturating_add(used.cache_write);
    if !root.is_true("isSidechain") && read > 0 {
        facts.context = Some(read.saturating_add(used.output));
    }
    if let Some(name) = message.text("model").filter(|m| !m.starts_with('<')) {
        facts.model = Some(name.into_owned());
    }
}

/// The end of a turn so far.
#[derive(Debug, Default, PartialEq)]
pub struct LastWords {
    /// What Claude has written last in this turn.
    pub said: Option<String>,
    /// The call that was asked for is there. What Claude says in front of a call stands before it.
    pub has_call: bool,
}

/// Only the end of the transcript is read, because this happens at every step. `tool_use` is the id of a call, or empty.
pub fn last_words(path: &str, tool_use: &str) -> LastWords {
    let mut has_call = false;
    let said = read_end(path).and_then(|end| words_in(&end, tool_use, &mut has_call));
    LastWords { said, has_call }
}

/// The tool and its input (JSON) of a call that waits. Claude Code writes it down before it asks. `folders`: its config folders.
pub fn tool_input(folders: &[PathBuf], session: &str, call: &str) -> Option<(String, String)> {
    let is_id = |id: &str| !id.is_empty() && id.len() <= 200 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    if !is_id(session) || !is_id(call) {
        return None;
    }
    let find = |path: &Path| input_in(&read_end(path.to_str()?)?, call);
    let projects = folders.iter().filter_map(|folder| std::fs::read_dir(folder.join("projects")).ok()).flatten().flatten().take(5000);
    projects.map(|project| project.path()).find_map(|project| {
        let own = project.join(format!("{session}.jsonl"));
        // Its agents have files of their own.
        let agents = || std::fs::read_dir(project.join(session).join("subagents")).ok()?.flatten().take(500).find_map(|agent| find(&agent.path()));
        if own.is_file() { find(&own).or_else(agents) } else { None }
    })
}

fn input_in(end: &[u8], call: &str) -> Option<(String, String)> {
    end.rsplit(|b| *b == b'\n').filter(|line| has(line, "\"tool_use\"") && has(line, call)).find_map(|line| {
        let text = text_of(line);
        let root = Json::parse(&text).ok()?;
        let parts = root.get("message")?.list("content")?;
        let part = parts.iter().find(|p| p.text("type").as_deref() == Some("tool_use") && p.text("id").as_deref() == Some(call))?;
        Some((part.text("name")?.into_owned(), part.get("input")?.compact()))
    })
}

fn read_end(path: &str) -> Option<Vec<u8>> {
    const END: u64 = 96 * 1024;
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok().filter(|m| m.is_file())?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(END))).ok()?;
    let mut end = Vec::with_capacity(size.min(END) as usize + 1);
    file.take(END).read_to_end(&mut end).ok()?;
    Some(end)
}

fn words_in(end: &[u8], tool_use: &str, has_call: &mut bool) -> Option<String> {
    for line in end.rsplit(|b| *b == b'\n') {
        let is_of_claude = has(line, "\"assistant\"");
        *has_call |= is_of_claude && !tool_use.is_empty() && has(line, "\"tool_use\"") && has(line, tool_use);
        let is_reply = is_of_claude && has(line, "\"text\"");
        // What the person writes while Claude works stands there in another way.
        let is_prompt = has(line, "\"user\"") && !has(line, "\"tool_result\"") || has(line, "\"queued_command\"");
        if !is_reply && !is_prompt {
            continue;
        }
        let text = text_of(line);
        let Ok(root) = Json::parse(&text) else { continue };
        let is_of_person = |a: &Json| a.text("commandMode").as_deref() == Some("prompt") && !a.is_true("isMeta");
        if root.is_true("isSidechain") || root.is_true("isMeta") {
            continue;
        }
        match root.text("type").as_deref() {
            Some("user") => return None,
            // Not the news of a background task or an agent.
            Some("attachment") if root.get("attachment").is_some_and(is_of_person) => return None,
            Some("assistant") => {}
            _ => continue,
        }
        let parts = root.get("message").and_then(|m| m.list("content")).unwrap_or_default();
        let said = parts.iter().rev().filter(|p| p.text("type").as_deref() == Some("text")).find_map(|p| p.text("text"));
        if let Some(said) = said.filter(|s| !s.trim().is_empty()) {
            return Some(said.into_owned());
        }
    }
    None
}

/// A cheap look, because lines can be long.
fn may_read_doc(line: &[u8]) -> bool {
    has(line, "\"Read\"")
        && memchr::memchr_iter(b'.', line).any(|at| {
            let end = line.get(at + 1..).unwrap_or_default();
            ["md", "markdown"].iter().any(|kind| end.get(..kind.len()).is_some_and(|e| e.eq_ignore_ascii_case(kind.as_bytes())))
        })
}

/// Markdown files that the main Claude has read, also before the app or the reporter was there.
fn find_docs(root: &Json, docs: &mut BTreeMap<String, ReadDoc>) {
    let Some(parts) = root.get("message").and_then(|m| m.list("content")) else { return };
    if root.is_true("isSidechain") {
        return;
    }
    for part in parts {
        let kind = part.text("type");
        if kind.as_deref() == Some("tool_result") && part.is_true("is_error") {
            docs.remove(&*part.text("tool_use_id").unwrap_or_default());
        }
        if kind.as_deref() == Some("tool_use") && part.text("name").as_deref() == Some("Read") {
            let path = part.get("input").and_then(|i| i.text("file_path")).filter(|p| ReadDoc::is_doc(p));
            let at = root.text("timestamp").and_then(|t| time::parse(&t));
            if let (Some(id), Some(path), Some(at)) = (part.text("id"), path, at) {
                docs.insert(id.into_owned(), ReadDoc { path: path.into_owned(), at, agent: String::new(), agent_name: String::new() });
            }
        }
    }
}

/// Where T3 Code shows this session: the id of its computer and of the thread. None outside of T3 Code.
pub fn t3_place() -> Option<(String, String)> {
    t3_place_in(&t3_home(), &variable("T3CODE_THREAD_ID")?)
}

/// The same for another thread.
pub fn t3_place_of(thread: &str) -> Option<(String, String)> {
    t3_place_in(&t3_home(), thread)
}

pub fn t3_home() -> PathBuf {
    variable("T3CODE_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".t3"))
}

fn t3_place_in(home: &Path, thread: &str) -> Option<(String, String)> {
    let file = home.join("userdata").join("environment-id");
    // The file holds one short id. Whatever is larger is something else.
    if std::fs::metadata(&file).ok()?.len() > 1000 {
        return None;
    }
    let environment = std::fs::read_to_string(file).ok()?;
    let (environment, thread) = (environment.trim(), thread.trim());
    (!environment.is_empty() && !thread.is_empty()).then(|| (environment.into(), thread.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn transcript_counts_each_message_once() {
        let temp = TempDir::new();
        let path = temp.path("t.jsonl");
        let text = r#"{"type":"user","timestamp":"2026-01-01T10:00:00Z","message":{"content":"the word \"usage\" here"}}
{"timestamp":"2026-01-01T10:00:05Z","message":{"id":"m1","model":"model-a","usage":{"input_tokens":5,"output_tokens":1}}}
{"timestamp":"2026-01-01T10:00:06Z","message":{"id":"m1","model":"model-a","usage":{"input_tokens":5,"output_tokens":9,"cache_read_input_tokens":100}}}
{"message":{"id":"m2","model":"<synthetic>","usage":{"input_tokens":2,"output_tokens":3,"cache_creation_input_tokens":7}}}
{"message":{"id":"m3","usage":{"inp"#;
        std::fs::write(&path, text).unwrap();
        let facts = read_transcript(&path, true).unwrap();
        assert_eq!(Some(TokenTotals { input: 7, output: 12, cache_read: 100, cache_write: 7 }), facts.tokens);
        assert_eq!(Some("model-a"), facts.model.as_deref());
        assert_eq!(time::parse("2026-01-01T10:00:00Z"), facts.started_at);
        assert!(read_transcript(&temp.path("missing"), true).is_none());
        assert!(is_small(&path) && !is_small(&temp.path("missing")) && !is_small(""));
    }

    #[test]
    fn the_last_words_are_those_of_this_turn() {
        let last_words = |path: &str| last_words(path, "").said;
        let temp = TempDir::new();
        let path = temp.path("t.jsonl");
        let mut text = String::from(r#"{"type":"user","message":{"content":"Fix it"}}"#);
        std::fs::write(&path, &text).unwrap();
        assert_eq!(None, last_words(&path));
        text += r#"
{"type":"assistant","message":{"content":[{"type":"text","text":"I cannot find the repository."}]}}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Bash","input":{"command":"ls"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":"text"}]}}
{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"An agent"}]}}
{"type":"assistant","message":{"content":[{"type":"te"#;
        std::fs::write(&path, &text).unwrap();
        assert_eq!(Some("I cannot find the repository."), last_words(&path).as_deref());
        // Only the end of a long one is read.
        std::fs::write(&path, "x".repeat(200_000) + "\n" + &text).unwrap();
        assert_eq!(Some("I cannot find the repository."), last_words(&path).as_deref());
        std::fs::write(&path, text + "\n{\"type\":\"user\",\"message\":{\"content\":\"Now the menu\"}}").unwrap();
        assert_eq!(None, last_words(&path), "from before the new prompt");
        let queued = |more: &str| format!(r#"{{"type":"attachment","attachment":{{"type":"queued_command","prompt":"A \"text\""{more}}}}}"#);
        let said = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"TIP: a card"}]}}"#;
        let write = |more: &str| std::fs::write(&path, format!("{said}\n{}\n", queued(more))).unwrap();
        for news in [r#","commandMode":"task-notification""#, r#","commandMode":"prompt","isMeta":true"#] {
            write(news);
            assert_eq!(Some("TIP: a card"), last_words(&path).as_deref());
        }
        write(r#","commandMode":"prompt""#);
        assert_eq!(None, last_words(&path), "the person has answered while Claude works");
        assert_eq!(None, last_words(&temp.path("missing")));
    }

    #[test]
    fn a_call_is_found_where_claude_makes_it() {
        let temp = TempDir::new();
        let path = temp.path("t.jsonl");
        let said = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"I look."}]}}"#;
        let call = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_1","name":"Bash"}]}}"#;
        // Newer versions note the start of a call before what Claude said in front of it.
        let start = r#"{"type":"call-started","toolUseId":"toolu_1"}"#;
        let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_1"}]}}"#;
        for (lines, id, has_call) in [
            (vec![said], "toolu_1", false),
            (vec![start, said], "toolu_1", false),
            (vec![said, start, result], "toolu_1", false),
            (vec![said, call], "toolu_1", true),
            (vec![said, call, result], "toolu_1", true),
            (vec![said, call], "toolu_2", false),
            (vec![said, call], "", false),
        ] {
            std::fs::write(&path, lines.join("\n")).unwrap();
            assert_eq!(LastWords { said: Some("I look.".into()), has_call }, last_words(&path, id), "{lines:?}");
        }
    }

    #[test]
    fn transcript_knows_the_markdown_files_that_were_read() {
        let temp = TempDir::new();
        let path = temp.path("t.jsonl");
        let call = |id: &str, tool: &str, file: &str, more: &str| {
            format!(
                r#"{{"timestamp":"2026-01-01T10:00:0{id}Z"{more},"message":{{"content":[{{"type":"tool_use","id":"{id}","name":"{tool}","input":{{"file_path":"{file}"}}}}]}}}}"#
            )
        };
        let lines = [
            call("1", "Read", "/a/README.md", ""),
            call("2", "Read", "/a/code.cs", ""),
            call("3", "Edit", "/a/edited.md", ""),
            call("4", "Read", "/a/missing.md", ""),
            r#"{"message":{"content":[{"type":"tool_result","tool_use_id":"4","is_error":true,"content":"\"Read\" x.md"}]}}"#.into(),
            call("5", "Read", "/a/agent.md", ",\"isSidechain\":true"),
            call("6", "Read", "C:\\\\b\\\\PLAN.MD", ""),
            call("7", "Read", "/a/README.md", ""),
            r#"{"message":{"content":"\"Read\" .md"}}"#.into(),
            r#"{"message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"/a/half.md"#.into(),
        ];
        std::fs::write(&path, lines.join("\n")).unwrap();
        let docs = read_transcript(&path, true).unwrap().docs;
        assert_eq!(vec!["/a/README.md", "C:\\b\\PLAN.MD"], docs.iter().map(|d| &*d.path).collect::<Vec<_>>());
        assert_eq!(7, time::utc(docs[0].at).second);
    }

    #[test]
    fn context_is_what_the_last_reply_of_the_main_conversation_read() {
        let temp = TempDir::new();
        let path = temp.path("t.jsonl");
        let line = |id: &str, read: i64, side: bool| {
            format!(r#"{{"isSidechain":{side},"message":{{"id":"{id}","usage":{{"input_tokens":10,"cache_read_input_tokens":{read},"output_tokens":90}}}}}}"#)
        };
        std::fs::write(&path, [line("a", 50_000, false), line("b", 149_900, false), line("c", 700, true)].join("\n")).unwrap();
        assert_eq!(Some(150_000), read_transcript(&path, true).unwrap().context);
    }

    #[test]
    fn finds_what_a_waiting_call_wants_to_do() {
        let temp = TempDir::new();
        let folder = PathBuf::from(temp.path(""));
        let agents = folder.join("projects/-code-shop/s-1/subagents");
        std::fs::create_dir_all(&agents).unwrap();
        let line = |id: &str, input: &str| format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"x"}},{{"type":"tool_use","id":"{id}","name":"Write","input":{input}}}]}}}}"#);
        let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_1"}]}}"#;
        let long = format!(r#"{{"content":"{}"}}"#, "x".repeat(200_000));
        let lines = [&*line("toolu_9", &long), &line("toolu_1", r#"{"file_path":"/a","content":"1\n2"}"#), result, &line("toolu_2", "{}")[..60]];
        std::fs::write(folder.join("projects/-code-shop/s-1.jsonl"), lines.join("\n")).unwrap();
        std::fs::write(agents.join("agent-x.jsonl"), line("toolu_3", r#"{"command":"ls"}"#)).unwrap();
        let find = |session: &str, call: &str| tool_input(&["/missing".into(), folder.clone()], session, call);
        assert_eq!(Some(("Write".into(), r#"{"file_path":"/a","content":"1\n2"}"#.into())), find("s-1", "toolu_1"));
        assert_eq!(Some(("Write".into(), r#"{"command":"ls"}"#.into())), find("s-1", "toolu_3"), "one of its agents");
        for (session, call) in [("s-1", "toolu_9"), ("s-1", "toolu_2"), ("s-1", "toolu_"), ("s-1", ""), ("s-2", "toolu_1"), ("../s-1", "toolu_1"), ("", "toolu_1")] {
            assert_eq!(None, find(session, call), "{session} {call}");
        }
    }

    #[test]
    fn account_is_read_without_the_default_folder() {
        let temp = TempDir::new();
        let file = temp.path(".claude.json");
        std::fs::write(&file, r#"{"oauthAccount":{"accountUuid":"u","organizationUuid":"o","emailAddress":"jo@example.com"}}"#).unwrap();
        assert_eq!(Some(("u/o".into(), "jo@example.com".into())), read_account(&temp.path(""), "PC"));
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(Some(("local/PC".into(), "API key · PC".into())), read_account(&temp.path(""), "PC"));
    }

    #[test]
    fn t3_code_needs_both_ids() {
        let temp = TempDir::new();
        let home = PathBuf::from(temp.path(""));
        assert_eq!(None, t3_place_in(&home, "thread"));
        std::fs::create_dir(home.join("userdata")).unwrap();
        std::fs::write(home.join("userdata/environment-id"), "env-1\n").unwrap();
        assert_eq!(Some(("env-1".into(), "thread".into())), t3_place_in(&home, "thread"));
        assert_eq!(None, t3_place_in(&home, " "));
        std::fs::write(home.join("userdata/environment-id"), "x".repeat(2000)).unwrap();
        assert_eq!(None, t3_place_in(&home, "thread"));
    }
}
