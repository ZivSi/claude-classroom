//! Whether the boosts that are offered fit the moment: made-up work in `boost_cases.txt`, played as hooks. No model is asked.

use crate::hook_translator::translate;
use crate::json::Json;
use classroom_core::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

const CASES: &str = include_str!("boost_cases.txt");

struct Case {
    name: &'static str,
    /// Kept aside until the end.
    aside: bool,
    lines: Vec<(&'static str, &'static str)>,
}

impl Case {
    fn words(&self, name: &str) -> Vec<&'static str> {
        self.lines.iter().filter(|(n, _)| *n == name).flat_map(|(_, words)| words.split(' ')).filter(|w| *w != "-").collect()
    }
}

fn cases() -> Vec<Case> {
    CASES.split("\n= ").skip(1).enumerate().map(|(i, text)| {
        let (name, rest) = text.split_once('\n').unwrap();
        let lines = rest.lines().filter(|l| !l.trim().is_empty()).map(|l| l.split_once(": ").unwrap_or_else(|| panic!("{l}"))).collect();
        Case { name, aside: i % 3 == 2, lines }
    }).collect()
}

struct Play {
    clock: Arc<FakeClock>,
    store: SessionStore,
    plans: bool,
    cut_off: Option<Time>,
}

impl Play {
    fn new() -> Self {
        let clock = Arc::new(FakeClock::new(1_767_268_800_000));
        Play { store: SessionStore::new(clock.clone()), clock, plans: false, cut_off: None }
    }

    fn hook(&self, event: &str, more: Value, change: impl FnOnce(&mut SessionReport)) {
        let mut hook = json!({ "session_id": "s", "hook_event_name": event, "cwd": "/home/me/work", "permission_mode": if self.plans { "plan" } else { "default" } });
        more.as_object().unwrap().iter().for_each(|(name, value)| hook[name] = value.clone());
        let mut report = translate(&Json::parse(&hook.to_string()).unwrap(), self.clock.now(), "PC", true).unwrap();
        // What `main.rs` adds from the transcript.
        report.t3_environment = Some("e".into());
        report.t3_thread = Some("t".into());
        change(&mut report);
        self.store.apply(&serde_json::from_str(&serde_json::to_string(&report).unwrap()).unwrap());
    }

    fn step(&self, tool: &str, input: Value, seconds: i64, error: Option<&str>, answer: Value) {
        self.clock.add(SECOND);
        self.hook("PreToolUse", json!({ "tool_name": tool, "tool_input": input }), |_| ());
        self.clock.add(seconds * SECOND);
        let more = json!({ "tool_name": tool, "tool_input": input });
        match error {
            Some(error) => self.hook("PostToolUseFailure", json!({ "tool_name": tool, "tool_input": input, "error": error }), |_| ()),
            None => self.hook("PostToolUse", { let mut more = more; more["tool_response"] = answer; more }, |_| ()),
        }
    }

    fn line(&mut self, name: &str, words: &str) {
        if let Some((count, name)) = name.split_once("x ") {
            return (0..count.parse::<usize>().unwrap()).for_each(|i| self.line(name, &words.replace('%', &i.to_string())));
        }
        let (words, seconds) = words.strip_suffix("s]").and_then(|w| w.rsplit_once(" [")).map_or((words, 2), |(w, s)| (w, s.parse().unwrap()));
        let (what, out) = words.split_once(" > ").unwrap_or((words, ""));
        let bash = json!({ "command": what });
        let file = || json!({ "file_path": format!("/home/me/work/{what}") });
        let fine = json!({ "stdout": out, "stderr": "" });
        match name {
            "best" | "wrong" | "need" => {}
            "plan" => self.plans = true,
            "idle" => self.hook("SessionStart", json!({ "source": "startup" }), |_| ()),
            "task" => { self.clock.add(SECOND); self.hook("UserPromptSubmit", json!({ "prompt": words }), |_| ()) }
            // T3 Code puts it into the turn that goes on.
            "boost" => {
                let all = self.session().boosts(self.clock.now());
                let chosen: Vec<_> = all.all().filter(|b| words.split(' ').any(|id| id == b.id)).collect();
                assert!(!chosen.is_empty(), "{words}");
                self.clock.add(SECOND);
                self.hook("UserPromptSubmit", json!({ "prompt": Boosts::text(&chosen) }), |r| r.steers = true);
            }
            "read" => self.step("Read", file(), seconds, None, json!({ "type": "text" })),
            "grep" => self.step("Grep", json!({ "pattern": what }), seconds, None, json!({ "numFiles": 3 })),
            "web" => self.step("WebFetch", json!({ "url": what, "prompt": "prices" }), seconds, None, json!({ "code": 200 })),
            // Each change is another one.
            "edit" => self.step("Edit", { let mut f = file(); f["new_string"] = self.clock.now().into(); f }, seconds, None, json!({ "filePath": what })),
            "write" => self.step("Write", file(), seconds, None, json!({ "filePath": what })),
            "editfail" => self.step("Edit", file(), seconds, Some(out), Value::Null),
            "run" => self.step("Bash", bash, seconds, None, fine),
            "fail" => self.step("Bash", bash, seconds, Some(&if out.starts_with("Exit code") { out.to_owned() } else { format!("Exit code 2\n{out}") }), Value::Null),
            "start" => { self.clock.add(SECOND); self.hook("PreToolUse", json!({ "tool_name": "Bash", "tool_input": bash }), |_| ()) }
            "bg" => self.step("Bash", bash, seconds, None, json!({ "backgroundTaskId": "b1" })),
            "waits" => self.hook("Stop", json!({ "last_assistant_message": words, "background_tasks": [{ "id": "b1", "type": "shell", "status": "running", "command": "python train.py", "description": "Train" }] }), |_| ()),
            "ask" => { self.clock.add(SECOND); self.hook("PermissionRequest", json!({ "tool_name": "Bash", "tool_input": bash }), |_| ()) }
            "said" => self.store.apply(&SessionReport { sent_at: self.clock.now(), machine: "PC".into(), session_id: "s".into(), said: Some(words.into()), doubt: doubt(words), ..Default::default() }).then_some(()).unwrap(),
            "tip" => self.store.apply(&SessionReport { sent_at: self.clock.now(), machine: "PC".into(), session_id: "s".into(), tip: Some(words.into()), ..Default::default() }).then_some(()).unwrap(),
            "context" => {
                self.clock.add(SECOND);
                let used = words.parse::<i64>().unwrap() * 2000;
                self.store.apply(&SessionReport { sent_at: self.clock.now(), machine: "PC".into(), session_id: "s".into(), status: Some(SessionStatus::Working), context: Some(used), context_size: Some(200_000), ..Default::default() });
            }
            "todo" => {
                let one = |s: &str| {
                    let s = s.trim();
                    let status = if s.starts_with('+') { "completed" } else if s.starts_with('*') { "in_progress" } else { "pending" };
                    json!({ "content": s.trim_start_matches(['+', '*']), "status": status })
                };
                self.step("TodoWrite", json!({ "todos": words.split(';').map(one).collect::<Vec<_>>() }), 1, None, json!({}));
            }
            "agent+" => { self.clock.add(SECOND); self.hook("SubagentStart", json!({ "agent_id": words, "agent_type": "general-purpose" }), |_| ()) }
            "agent-" => { self.clock.add(SECOND); self.hook("SubagentStop", json!({ "agent_id": words, "agent_type": "general-purpose" }), |_| ()) }
            "stop" => { self.clock.add(SECOND); self.hook("Stop", json!({ "last_assistant_message": words }), |_| ()) }
            "error" => { self.clock.add(SECOND); self.hook("StopFailure", json!({ "error": "server_error", "last_assistant_message": words }), |_| ()) }
            "interrupt" => { self.clock.add(SECOND); self.hook("Interrupt", json!({}), |_| ()) }
            "offline" => { self.cut_off = Some(self.clock.now()); self.clock.add(time_of(words)) }
            "wait" => self.clock.add(time_of(words)),
            _ => panic!("{name}"),
        }
    }

    fn session(&self) -> Session {
        Session { cut_off: self.cut_off, ..Session::clone(&self.store.snapshot()[0]) }
    }

    /// As `help` of the card shows them: whether one lights up, and all that are offered.
    fn offered(&self) -> (Vec<&'static str>, usize) {
        let (one, now) = (self.session(), self.clock.now());
        if one.is_waiting(now) {
            return (Vec::new(), 0);
        }
        let boosts = one.boosts(now);
        (boosts.all().map(|b| b.id).collect(), boosts.fits)
    }
}

fn time_of(words: &str) -> Time {
    let (count, unit) = words.split_at(words.len() - 1);
    count.parse::<i64>().unwrap() * if unit == "m" { MINUTE } else { SECOND }
}

fn play(case: &Case) -> Play {
    let mut play = Play::new();
    case.lines.iter().for_each(|(name, words)| play.line(name, words));
    play
}

/// Right, harmless, wrong and, for the best pick, missed. With all that is wrong, in words.
fn count(aside: bool) -> (BTreeMap<&'static str, [usize; 4]>, Vec<String>) {
    let (mut counts, mut wrong) = (BTreeMap::from([("best", [0; 4]), ("offered", [0; 4])]), Vec::new());
    for case in cases().iter().filter(|c| c.aside == aside) {
        let (all, fits) = play(case).offered();
        let (best, need, bad) = (case.words("best"), case.words("need"), case.words("wrong"));
        let is_bad = |id: &str| bad.contains(&"all") || bad.contains(&id);
        let how = match all.first().filter(|_| fits > 0) {
            Some(id) if best.contains(id) => 0,
            None if best.is_empty() => 0,
            Some(id) if !is_bad(id) => 1,
            Some(_) => 2,
            None => 3,
        };
        counts.get_mut("best").unwrap()[how] += 1;
        let offered = counts.get_mut("offered").unwrap();
        for id in &all {
            offered[if is_bad(id) { 2 } else if best.contains(id) || need.contains(id) { 0 } else { 1 }] += 1;
        }
        let missing: Vec<_> = need.iter().filter(|id| !all.contains(id)).collect();
        offered[3] += missing.len();
        let bad: Vec<_> = all.iter().filter(|id| is_bad(id)).collect();
        if how != 0 || !bad.is_empty() || !missing.is_empty() {
            wrong.push(format!("{}: first {:?}, best {best:?}; wrong {bad:?}, missing {missing:?}", case.name, all.first().filter(|_| fits > 0)));
        }
    }
    (counts, wrong)
}

/// Run it with `--nocapture` for the numbers.
#[test]
fn how_well_the_boosts_fit() {
    for (aside, most) in [(false, 2), (true, 1)] {
        let (counts, wrong) = count(aside);
        println!("aside {aside} [right, harmless, wrong, missed] {counts:?}\n  {}", wrong.join("\n  "));
        assert!(counts["best"][2] == 0 && counts["offered"][2] <= most, "{wrong:?}");
    }
}

/// The one that lights up, or nothing.
fn lit(play: &Play) -> &'static str {
    let (all, fits) = play.offered();
    all.first().filter(|_| fits > 0).copied().unwrap_or_default()
}

#[test]
fn a_boost_comes_with_the_step_that_shows_it_and_goes_with_the_one_that_ends_it() {
    let mut play = Play::new();
    play.line("task", "Fix the parser");
    play.line("edit", "src/p.rs");
    let fails = "cargo test > test result: FAILED. 3 passed; 1 failed";
    let seen: Vec<_> = (0..6).map(|_| { play.line("fail", fails); lit(&play) }).collect();
    assert_eq!(["", "", "", "cause", "cause", "cause"], *seen, "a build that fails once is normal");
    play.line("read", "src/q.rs");
    play.line("edit", "src/q.rs");
    assert_eq!("cause", lit(&play), "no flicker in between");
    play.line("run", "cargo test > test result: ok. 4 passed; 0 failed");
    assert_eq!("", lit(&play));
    // A long command: after three minutes, and nothing once it is over or may hang.
    play.line("start", "make release");
    play.line("wait", "179s");
    assert_eq!("", lit(&play));
    play.line("wait", "1s");
    assert_eq!("wait", lit(&play));
    play.line("wait", "7m");
    assert!(play.offered().0.is_empty());
    play.line("wait", "6m");
    assert!(play.offered().0.is_empty(), "also once nothing was heard for long");
}

#[test]
fn what_was_sent_is_not_offered_again_at_once() {
    let mut play = Play::new();
    play.line("task", "Fix the parser");
    play.line("edit", "src/p.rs");
    let fails = "cargo test > test result: FAILED. 3 passed; 1 failed";
    play.line("4x fail", fails);
    // The first two fill all that a report tells of a prompt, so only its detail has the third.
    play.line("boost", "cause rethink notes");
    let offers = |play: &Play, id: &str| play.offered().0.contains(&id);
    assert!(["cause", "rethink", "notes"].iter().all(|id| !offers(&play, id)) && offers(&play, "think"));
    play.line("5x fail", fails);
    assert_eq!("", lit(&play), "it needs some steps to follow them");
    play.line("15x fail", fails);
    assert_eq!("cause", lit(&play), "that did not help, and it was long ago");
    // Another task begins anew.
    play.line("boost", "cause");
    play.line("stop", "I stopped.");
    play.line("task", "Now fix the shop");
    play.line("4x fail", fails);
    assert_eq!("cause", lit(&play));
}

#[test]
#[ignore = "only prints the numbers"]
fn how_often_the_light_flickers() {
    let (mut steps, mut back) = (0, Vec::new());
    for case in cases() {
        let (mut play, mut seen) = (Play::new(), vec![""]);
        for (name, words) in &case.lines {
            let (times, name) = name.split_once("x ").map_or((1, *name), |(count, name)| (count.parse::<usize>().unwrap(), name));
            for i in 0..times {
                play.line(name, &words.replace('%', &i.to_string()));
                if play.store.snapshot().is_empty() { continue }
                steps += 1;
                let now = lit(&play);
                if seen.last() != Some(&now) { seen.push(now) }
            }
        }
        if (1..seen.len()).any(|i| !seen[i].is_empty() && seen[..i].contains(&seen[i])) { back.push(format!("{}: {seen:?}", case.name)) }
    }
    println!("{steps} moments, a light that came back: {} {back:?}", back.len());
}
