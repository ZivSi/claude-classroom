//! What `claude-reporter hook --tip` gives Claude together with a prompt, as Claude Code runs it: once, and only when somebody can see the answer.
#![cfg(target_os = "linux")] // The notes about sessions name processes as Linux does.

use classroom_core::{envelope, Clock, SessionStatus, SessionStore, StepState, SystemClock};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Home {
    fn new(name: &str) -> Home {
        let home = Home(std::env::temp_dir().join(format!("classroom-tip-{name}-{}", std::process::id())));
        let key = "ab".repeat(32);
        home.write(".claude/settings.json", "{}");
        home.write(".claude/claude-classroom.json", r#"{"hub":"","key":"","plugin":true}"#);
        home.write(".claude-classroom/plugin/settings.json", &format!(r#"{{"port":9,"secret":"{key}","key":"{key}"}}"#));
        home.write(".t3/userdata/environment-id", "e");
        home.monitor(true);
        home
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn monitor(&self, on: bool) {
        self.write(".claude-classroom/plugin/monitoring", "");
        if !on {
            std::fs::remove_file(self.0.join(".claude-classroom/plugin/monitoring")).unwrap();
        }
    }

    /// What the hooks have noted about a session. `file`: the start of the SHA-256 of its id.
    fn know(&self, file: &str, session: &str, more: serde_json::Value, process: u32) {
        let id = std::process::id();
        let stat = std::fs::read_to_string(format!("/proc/{id}/stat")).unwrap();
        let start: i64 = stat.rsplit(')').next().unwrap().split_whitespace().nth(19).unwrap().parse().unwrap();
        let name = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap();
        let name: String = name.trim().split('.').next().unwrap().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let space = std::fs::read_link("/proc/self/ns/pid").unwrap().to_string_lossy().chars().filter(char::is_ascii_digit).collect::<String>();
        let mut state = serde_json::json!({"sentAt": "2026-01-01T12:00:00Z", "machine": "a", "sessionId": session});
        state.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let note = serde_json::json!({"state": state, "configDir": "", "processId": process, "processStarted": start});
        self.write(&format!(".claude-classroom/sessions/{name}{space}/{file}.json"), &note.to_string());
    }

    /// An app that is connected, and what it knows.
    fn app(&self) -> Arc<SessionStore> {
        let app = TcpListener::bind("127.0.0.1:0").unwrap();
        let key = "ab".repeat(32);
        self.write(".claude/claude-classroom.json", &format!(r#"{{"hub":"http://127.0.0.1:{}","key":"{key}"}}"#, app.local_addr().unwrap().port()));
        let store = Arc::new(SessionStore::new(Arc::new(SystemClock)));
        let room = store.clone();
        std::thread::spawn(move || {
            let key = envelope::parse_key(&key).unwrap();
            for mut stream in app.incoming().flatten() {
                let (mut got, mut part) = (Vec::new(), [0; 4096]);
                let report = loop {
                    let count = stream.read(&mut part).unwrap();
                    got.extend_from_slice(&part[..count]);
                    let start = got.windows(4).position(|w| w == b"\r\n\r\n").map(|at| at + 4);
                    if let Some(report) = start.and_then(|at| envelope::open_report(&got[at..], &key).ok()) {
                        break report;
                    }
                };
                room.apply(&report);
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\n\r\n");
            }
        });
        store
    }

    /// What Claude would get.
    fn tip(&self, session: &str, prompt: &str, variables: &[(&str, &str)]) -> String {
        self.hook(&["--tip"], serde_json::json!({"session_id": session, "hook_event_name": "UserPromptSubmit", "prompt": prompt}), variables)
    }

    fn hook(&self, more: &[&str], input: serde_json::Value, variables: &[(&str, &str)]) -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_claude-reporter"));
        for name in ["CLAUDE_CONFIG_DIR", "T3CODE_HOME", "T3CODE_THREAD_ID", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CLASSROOM_PROMPT"] {
            command.env_remove(name);
        }
        command.args(["hook", "--config-dir"]).arg(self.0.join(".claude")).args(more).env("HOME", &self.0).envs(variables.iter().copied());
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    }
}

const IN_T3: [(&str, &str); 2] = [("CLAUDE_CODE_ENTRYPOINT", "sdk-ts"), ("T3CODE_THREAD_ID", "t")];

#[test]
fn claude_is_only_asked_while_the_switch_is_on() {
    let home = Home::new("switch");
    let asked = home.tip("a", "Fix it", &[]);
    let json: serde_json::Value = serde_json::from_str(&asked).unwrap();
    assert_eq!("UserPromptSubmit", json["hookSpecificOutput"]["hookEventName"]);
    assert_eq!((1, 1), (asked.lines().count(), asked.matches("TIP: nothing").count()));
    assert_eq!(1, asked.matches("TASK:").count());
    // Newer models have no to-do list in Claude Code, and older ones only outside of T3 Code.
    home.know("11507A0E2F5E69D5DFA40A62", "new", serde_json::json!({"model": "claude-opus-5-6"}), 0);
    home.know("CBA06B5736FAF67E54B07B56", "old", serde_json::json!({"model": "claude-opus-4-6"}), 0);
    let is_asked = |id: &str, variables: &[(&str, &str)]| home.tip(id, "Fix it", variables).contains("STEPS:");
    assert_eq!([true, true, false], [is_asked("a", &[]), is_asked("new", &[]), is_asked("old", &[])]);
    assert_eq!([true, false], [is_asked("old", &IN_T3), is_asked("new", &[("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1")])]);
    assert_eq!("", home.tip("a", "<task-notification>done</task-notification>", &[]));
    assert_eq!("", home.tip("a", "Fix it", &[("CLAUDE_CODE_ENTRYPOINT", "sdk-cli")]));
    home.monitor(false);
    assert_eq!(["", ""], [home.tip("a", "Fix it", &[]), home.tip("a", "Fix it", &IN_T3)]);
}

#[test]
fn an_agent_is_asked_once_when_it_starts() {
    let home = Home::new("agent");
    let start = |more: serde_json::Value, variables: &[(&str, &str)]| {
        let mut input = serde_json::json!({"session_id": "a", "hook_event_name": "SubagentStart", "agent_id": "a1", "agent_type": "Explore"});
        input.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        home.hook(&["--tip"], input, variables)
    };
    let none = serde_json::json!({});
    let asked = start(none.clone(), &[]);
    let json: serde_json::Value = serde_json::from_str(&asked).unwrap();
    assert_eq!("SubagentStart", json["hookSpecificOutput"]["hookEventName"]);
    assert!(asked.lines().count() == 1 && asked.contains("DOD: ") && asked.contains("STEPS: ") && !asked.contains("TIP"));
    assert_eq!(asked, start(none.clone(), &IN_T3));
    assert_eq!("", start(none.clone(), &[("CLAUDE_CODE_ENTRYPOINT", "sdk-cli")]), "the output of a script is for a program");
    for id in [serde_json::json!({"agent_id": null}), serde_json::json!({"agent_type": ""})] {
        assert_eq!("", start(id, &[]), "it is nobody that the person sees");
    }
    home.write(".claude/claude-classroom.json", r#"{"hub":"","key":"","plugin":true,"includeText":false}"#);
    assert_eq!("", start(none.clone(), &[]), "nobody would see the answer");
    home.write(".claude/claude-classroom.json", r#"{"hub":"","key":"","plugin":true}"#);
    assert_ne!("", start(none.clone(), &[]));
    home.monitor(false);
    assert_eq!(["", ""], [start(none.clone(), &[]), start(none, &IN_T3)]);
}

/// Its files come after the hook of its start, and its steps after that. The hook itself says nothing to Claude Code.
#[test]
fn the_card_of_an_agent_has_its_name_and_what_it_does() {
    let home = Home::new("crew");
    let store = home.app();
    let transcript = home.0.join("t.jsonl");
    home.write("t.jsonl", "{\"type\":\"user\",\"message\":{\"content\":\"Fix it\"}}\n");
    let hook = |event: &str, more: serde_json::Value| {
        let mut input = serde_json::json!({"session_id": "a", "hook_event_name": event, "agent_id": "a1", "agent_type": "general-purpose", "transcript_path": transcript});
        input.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        assert_eq!("", home.hook(&[], input, &[]));
    };
    let bash = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_use_id": "toolu_1"});
    let line = |kind: &str, content: serde_json::Value| serde_json::json!({"type": kind, "isSidechain": true, "message": {"content": content}}).to_string() + "\n";
    let first = line("user", "Review the parser.\nDoD: every finding has a line".into());
    let look = || store.look().tables[0].clone();
    assert_eq!("", home.hook(&[], serde_json::json!({"session_id": "a", "hook_event_name": "UserPromptSubmit", "prompt": "Fix it", "transcript_path": transcript}), &[]));
    std::thread::scope(|s| {
        s.spawn(|| hook("SubagentStart", serde_json::json!({})));
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!("general-purpose", look().agents[0].name, "nobody waits for the files");
        // A step of its Claude is newer than the start of the agent.
        home.hook(&[], serde_json::json!({"session_id": "a", "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": "ls"}, "transcript_path": transcript}), &[]);
        home.write("t/subagents/agent-a1.jsonl", &first);
        home.write("t/subagents/agent-a1.meta.json", r#"{"agentType":"general-purpose","description":"Review the parser"}"#);
    });
    let session = look();
    let aide = &session.aides[0];
    assert_eq!(("Review the parser", "every finding has a line", SessionStatus::Working), (aide.name(), &*aide.dod, aide.status));
    assert_eq!("Fix it", session.task);
    let said = line("assistant", serde_json::json!([{"type": "text", "text": "I read it.\nSTEPS: Read parser > Write findings"}])) + &line("assistant", serde_json::json!([{"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {}}]));
    std::thread::scope(|s| {
        s.spawn(|| hook("PreToolUse", bash.clone()));
        std::thread::sleep(Duration::from_millis(250));
        home.write("t/subagents/agent-a1.jsonl", &(first.clone() + &said));
    });
    let session = look();
    assert_eq!("Review the parser", session.agents[0].name);
    let steps: Vec<_> = session.aides[0].steps(SystemClock.now()).into_iter().map(|s| s.words).collect();
    assert_eq!((vec!["Read parser".to_owned(), "Write findings".to_owned()], "I read it."), (steps, &*session.aides[0].said), "before the step has ended");
    hook("SubagentStop", serde_json::json!({"last_assistant_message": "Two findings."}));
    let session = look();
    assert_eq!((SessionStatus::Finished, "Two findings.", true), (session.aides[0].status, &*session.aides[0].said, session.agents[0].done));
    let log = std::fs::read_to_string(home.0.join(".claude-classroom/failures.txt")).unwrap_or_default();
    assert!(!["parser", "finding"].iter().any(|word| log.contains(word)), "{log}");
}

#[test]
fn claude_is_not_asked_while_the_switch_is_off_in_the_app() {
    let home = Home::new("app");
    home.monitor(false);
    let app = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = app.local_addr().unwrap().port();
    let answers = ["HTTP/1.1 202 Accepted\r\n\r\n", "HTTP/1.1 204 No Content\r\n\r\n", "HTTP/1.1 202 Accepted\r\n\r\n"];
    let app = std::thread::spawn(move || {
        for answer in answers {
            let (mut stream, _) = app.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    let connect = |plugin: bool| home.write(".claude/claude-classroom.json", &format!(r#"{{"hub":"http://127.0.0.1:{port}","key":"{}","plugin":{plugin}}}"#, "ab".repeat(32)));
    connect(false);
    assert_ne!("", home.tip("a", "Fix it", &[]), "the app has not said anything yet");
    for is_asked in [false, true, false] {
        assert_eq!("", home.hook(&[], serde_json::json!({"session_id": "a", "hook_event_name": "SessionStart"}), &[]));
        assert_eq!(is_asked, !home.tip("a", "Fix it", &[]).is_empty());
    }
    app.join().unwrap();
    home.monitor(true);
    assert_eq!("", home.tip("a", "Fix it", &[]), "T3 Code never hears of this account");
    connect(true);
    assert_ne!("", home.tip("a", "Fix it", &[]), "T3 Code shows it");
}

#[test]
fn a_script_of_a_session_in_t3_code_is_left_alone() {
    let home = Home::new("script");
    // This process plays the Claude Code of the session.
    let id = std::process::id();
    let note = |status: &str, process: u32| home.know("outer", "outer", serde_json::json!({"t3Thread": "t", "status": status}), process);
    note("Working", id);
    assert_eq!("", home.tip("script", "Answer with JSON", &IN_T3), "its output is for a program");
    assert_ne!("", home.tip("outer", "And the menu", &IN_T3), "a prompt while it works");
    note("Finished", id);
    assert_ne!("", home.tip("next", "Go on", &IN_T3), "T3 Code has begun a new session in this thread");
    note("Working", 0);
    assert_ne!("", home.tip("next", "Go on", &IN_T3), "the one before was killed");
}

/// Claude Code writes the words in front of a step a moment after the hooks have started, and asks at the same time whether it may do it.
#[test]
fn the_words_before_a_question_are_there_while_it_waits() {
    let home = Home::new("words");
    let store = home.app();
    let transcript = home.0.join("t.jsonl");
    home.write("t.jsonl", "{\"type\":\"user\",\"message\":{\"content\":\"Fix it\"}}\n");
    let hook = |event: &str| {
        let input = serde_json::json!({"session_id": "a", "hook_event_name": event, "tool_name": "Bash", "tool_input": {"command": "rm x"}, "transcript_path": transcript});
        home.hook(&[], input, &[])
    };
    let ask_and_say = |words: &str| {
        std::thread::scope(|s| {
            s.spawn(|| hook("PreToolUse"));
            std::thread::sleep(Duration::from_millis(80));
            s.spawn(|| hook("PermissionRequest"));
            std::thread::sleep(Duration::from_millis(200));
            let mut file = std::fs::OpenOptions::new().append(true).open(&transcript).unwrap();
            writeln!(file, r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{words}"}}]}}}}"#).unwrap();
        });
        store.look().tables[0].clone()
    };
    let session = ask_and_say("The old file has to go.\\nSTEPS: Find file > Delete it");
    assert_eq!((SessionStatus::NeedsYou, "The old file has to go."), (session.status, &*session.said));
    // Often there is nothing but a line for us.
    let session = ask_and_say("STEP: Delete it");
    let states: Vec<_> = session.steps(SystemClock.now()).into_iter().map(|s| s.state).collect();
    assert_eq!((vec![StepState::Done, StepState::Now], "The old file has to go."), (states, &*session.said));
}
