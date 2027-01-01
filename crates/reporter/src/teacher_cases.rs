//! How often the rules of the teacher are right: made-up work in `teacher_cases.txt`, as real hooks tell it, and what the person reads then.
//! All of it: cargo test -p claude-reporter teacher_cases -- --nocapture

use crate::hook_translator::translate;
use crate::json::Json;
use classroom_core::*;
use serde_json::{json, Value};
use std::sync::Arc;

struct Work {
    clock: Arc<FakeClock>,
    store: SessionStore,
    calls: u32,
    /// What alarmed the person, and what was only mentioned, each once.
    alarms: Vec<String>,
    notes: Vec<String>,
}

impl Work {
    fn tell(&mut self, mut hook: Value, change: impl FnOnce(&mut SessionReport)) {
        self.clock.add(SECOND);
        (hook["session_id"], hook["cwd"]) = ("a".into(), "/home/me/app".into());
        let mut report = translate(&Json::parse(&hook.to_string()).unwrap(), self.clock.now(), "pc", true).unwrap();
        change(&mut report);
        self.store.apply(&serde_json::from_str(&serde_json::to_string(&report).unwrap()).unwrap());
        self.look();
    }

    fn look(&mut self) {
        let now = self.clock.now();
        let Some(session) = self.store.snapshot().pop() else { return };
        let Some(insight) = session.insight(now) else { return };
        let words = format!("{} / {} | {}", insight.head, insight.hint, session.advice(now));
        let is_alarm = insight.mood == Mood::Stuck || words.contains("It says itself");
        let is_note = ["Repeats", "takes long", "No result", "It guesses", "a while ago"].iter().any(|some| insight.head.contains(some));
        let all = if is_alarm { &mut self.alarms } else { &mut self.notes };
        if (is_alarm || is_note) && !all.contains(&words) {
            all.push(words);
        }
    }

    fn step(&mut self, line: &str) {
        let (what, end) = line.split_once(" => ").unwrap_or_else(|| panic!("{line}"));
        let (what, minutes) = took(what);
        let (tool, about) = what.split_once(": ").unwrap();
        let input = match tool {
            "Bash" | "PowerShell" => json!({ "command": about, "description": "Run a command" }),
            "Grep" => json!({ "pattern": about }),
            "WebFetch" => json!({ "url": about, "prompt": "What is new?" }),
            "WebSearch" => json!({ "query": about }),
            _ => json!({ "file_path": format!("/home/me/app/{about}") }),
        };
        self.calls += 1;
        let hook = |event: &str| json!({ "hook_event_name": event, "tool_name": tool, "tool_use_id": format!("t{}", self.calls), "tool_input": input });
        let (before, mut after, mut failed) = (hook("PreToolUse"), hook("PostToolUse"), hook("PostToolUseFailure"));
        self.tell(before, |_| {});
        for _ in 0..minutes {
            self.clock.add(MINUTE);
            self.look();
        }
        self.clock.add(5 * SECOND);
        let (how, said) = end.split_once(':').unwrap_or((end, ""));
        let said = said.trim_start_matches(' ').replace("\\n", "\n").replace("\\t", "\t");
        match how {
            "ok" => {
                after["tool_response"] = json!({ "stdout": said, "stderr": "", "interrupted": false });
                self.tell(after, |_| {});
            }
            _ => {
                let code: Result<u8, _> = how.parse();
                failed["error"] = code.map_or(said.clone(), |code| format!("Exit code {code}\n{said}")).trim_end().into();
                self.tell(failed, |_| {});
            }
        }
    }

    fn play(case: &str) -> Work {
        let clock = Arc::new(FakeClock::new(1_790_000_000_000));
        let mut work = Work { store: SessionStore::new(clock.clone()), clock, calls: 0, alarms: Vec::new(), notes: Vec::new() };
        for line in case.lines().skip(1).filter(|line| !line.is_empty()) {
            let (what, rest) = line.split_once(": ").unwrap_or_else(|| panic!("{line}"));
            match what {
                "task" => work.tell(json!({ "hook_event_name": "UserPromptSubmit", "prompt": rest }), |_| {}),
                "said" => {
                    // The words come from the transcript, with the next step.
                    work.tell(json!({ "hook_event_name": "PreToolUse", "tool_name": "Read", "tool_input": { "file_path": "/home/me/app/a" } }), |r| (r.said, r.doubt) = (Some(rest.into()), doubt(rest)));
                }
                "still" => {
                    let (command, minutes) = took(rest);
                    work.tell(json!({ "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": { "command": command } }), |_| {});
                    (0..minutes).for_each(|_| work.pass());
                }
                "pass" => (0..rest.parse().unwrap()).for_each(|_| work.pass()),
                "background" => work.tell(json!({ "hook_event_name": "Stop", "last_assistant_message": rest, "background_tasks": [{ "id": "b", "type": "shell", "status": "running", "command": "python train.py", "description": "Train" }] }), |_| {}),
                "end" => work.tell(json!({ "hook_event_name": "Stop", "last_assistant_message": rest }), |_| {}),
                _ => work.step(line),
            }
        }
        work
    }

    /// Its program is there.
    fn pass(&mut self) {
        self.clock.add(MINUTE);
        let now = self.clock.now();
        self.store.apply(&SessionReport { sent_at: now, machine: "pc".into(), session_id: "a".into(), beat: true, happened_at: Some(now), ..Default::default() });
        self.look();
    }
}

/// "npm test (3m)"
fn took(what: &str) -> (&str, i64) {
    what.strip_suffix("m)").and_then(|rest| rest.rsplit_once(" (")).and_then(|(what, minutes)| Some((what, minutes.parse().ok()?))).unwrap_or((what, 0))
}

#[test]
fn the_rules_find_what_is_wrong_and_are_silent_else() {
    let mut wrong = Vec::new();
    let mut counts = [[0; 5]; 2];
    for case in include_str!("teacher_cases.txt").split("\n= ").skip(1) {
        let work = Work::play(case);
        let mut title = case.lines().next().unwrap().split(" | ");
        let (kind, name, wanted) = (title.next().unwrap(), title.next().unwrap(), title.next().unwrap_or_default());
        let kept = name.starts_with("kept: ");
        let shown = [&work.alarms[..], &work.notes[..]].concat();
        let has = |words: &str| words.split('/').any(|one| shown.iter().any(|said| said.contains(one)));
        let (place, how) = match kind {
            "issue" if wanted == "none" => (if work.alarms.is_empty() { 2 } else { 0 }, if work.alarms.is_empty() { "only for the model" } else { "found" }),
            "issue" if has(wanted) => (0, "found"),
            "issue" => (1, "MISSED"),
            _ if work.alarms.is_empty() => (3, "silent"),
            _ => (4, "FALSE ALARM"),
        };
        counts[usize::from(kept)][place] += 1;
        println!("{how} | {name}\n      {}", shown.join("\n      "));
        if place == 1 || place == 4 {
            wrong.push(format!("{how}: {name}: {shown:?}"));
        }
    }
    println!("found, missed, only for the model, silent, false alarms: {:?}, kept aside {:?}", counts[0], counts[1]);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
