//! Real hook input through the translator, the wire format and the store: what the person sees in the end.

use crate::hook_translator::translate;
use crate::json::Json;
use classroom_core::*;
use std::sync::{Arc, Mutex};
use SessionStatus::*;

pub const PROMPT: &str = r#"{"hook_event_name":"UserPromptSubmit","prompt":"go"}"#;

pub fn e(event: &str, extra: &str) -> String {
    let comma = if extra.is_empty() { "" } else { "," };
    format!(r#"{{"hook_event_name":"{event}"{comma}{extra}}}"#)
}

/// About a tool, in the main conversation.
pub fn t(event: &str, command: &str) -> String {
    e(event, &format!(r#""tool_name":"Bash","tool_input":{{"command":"{command}"}}"#))
}

/// About a tool of a subagent.
pub fn ta(event: &str, command: &str, agent: &str) -> String {
    e(event, &format!(r#""tool_name":"Bash","tool_input":{{"command":"{command}"}},"agent_id":"{agent}""#))
}

pub fn agent(event: &str, id: &str) -> String {
    e(event, &format!(r#""agent_id":"{id}","agent_type":"Explore""#))
}

pub fn notice(kind: &str) -> String {
    e("Notification", &format!(r#""notification_type":"{kind}""#))
}

pub struct Room {
    pub clock: Arc<FakeClock>,
    pub store: SessionStore,
}

impl Room {
    pub fn new() -> Self {
        let clock = Arc::new(FakeClock::new(1_767_268_800_000)); // 2026-01-01, 12:00
        Room { store: SessionStore::new(clock.clone()), clock }
    }

    /// After these hooks, one second apart.
    pub fn after(hooks: &[String]) -> Self {
        let mut room = Room::new();
        room.play(hooks);
        room
    }

    pub fn play(&mut self, hooks: &[String]) {
        for hook in hooks {
            self.go(hook);
        }
    }

    pub fn try_hook(&self, json: &str, ms: i64, id: &str) -> Option<SessionReport> {
        let json = json.replacen('{', &format!(r#"{{"session_id":"{id}","#), 1);
        let report = translate(&Json::parse(&json).unwrap(), self.clock.now() + ms, "PC", true)?;
        Some(serde_json::from_str(&serde_json::to_string(&report).unwrap()).unwrap())
    }

    /// The report of a hook that starts some milliseconds from now.
    pub fn hook(&self, json: &str, ms: i64) -> SessionReport {
        self.try_hook(json, ms, "s").unwrap()
    }

    pub fn at(&self, json: &str, ms: i64) -> bool {
        self.store.apply(&self.hook(json, ms))
    }

    pub fn go(&self, json: &str) -> bool {
        self.wait(SECOND);
        self.at(json, 0)
    }

    pub fn wait(&self, ms: i64) {
        self.clock.add(ms);
    }

    /// The app looks every ten seconds, the watcher reports every twenty.
    pub fn pass(&self, ms: i64, beating: Option<&SessionReport>) {
        for i in 0..ms / (10 * SECOND) {
            self.wait(10 * SECOND);
            if let Some(state) = beating.filter(|_| i % 2 == 0) {
                self.beat(state);
            }
            self.store.snapshot();
        }
    }

    /// What the watcher sends: the last state again.
    pub fn beat(&self, state: &SessionReport) {
        self.store.apply(&SessionReport {
            questions: Some(Question::after(None, &[], state, state.sent_at).1),
            beat: true,
            happened_at: Some(state.sent_at),
            sent_at: self.clock.now(),
            action: Some(String::new()),
            action_done: false,
            if_working: false,
            ..state.clone()
        });
    }

    pub fn restart(&mut self) {
        let saved = self.store.save();
        self.store = SessionStore::new(self.clock.clone());
        self.store.load(&saved);
    }

    pub fn only(&self) -> Arc<Session> {
        let mut all = self.store.snapshot();
        assert_eq!(1, all.len());
        all.remove(0)
    }

    fn is_empty(&self) -> bool {
        self.store.snapshot().is_empty()
    }

    pub fn status(&self) -> SessionStatus {
        self.only().status_at(self.clock.now())
    }

    pub fn crew(&self) -> String {
        self.only().crew_at(self.clock.now()).iter().map(|a| a.id.as_str()).collect::<Vec<_>>().join(",")
    }
}

#[test]
fn hooks_one_after_the_other_lead_to_this_status() {
    let question = |event: &str, more: &str| {
        e(event, &format!(r#""tool_name":"AskUserQuestion","tool_input":{{"questions":[{{"question":"A?"}}]{more}}}"#))
    };
    let plan = |event: &str, plan: &str| e(event, &format!(r#""tool_name":"ExitPlanMode","tool_input":{{"plan":"{plan}"}}"#));
    let ask = || t("PermissionRequest", "a");
    let mut refused = vec![ta("PermissionRequest", "a", "x"), agent("SubagentStop", "x"), t("PostToolUse", "explore")];
    for i in 0..20 {
        refused.extend([t("PreToolUse", &format!("m{i}")), t("PostToolUse", &format!("m{i}"))]);
    }
    let two = || vec![ta("PermissionRequest", "a", "x"), ta("PermissionRequest", "b", "y")];
    let and = |mut first: Vec<String>, more: &[String]| {
        first.extend_from_slice(more);
        first
    };
    let cases = [
        ("s01 asked", vec![PROMPT.into(), t("PreToolUse", "a"), ask()], NeedsYou),
        ("s01 answered", vec![PROMPT.into(), t("PreToolUse", "a"), ask(), t("PostToolUse", "a")], Working),
        ("s02 refused, next tool", vec![ask(), t("PreToolUse", "b")], Working),
        ("s03 refused, interrupted", vec![ask(), e("Interrupt", "")], Idle),
        ("s04 first of two answered", and(two(), &[ta("PostToolUse", "a", "x")]), NeedsYou),
        ("s04 both answered", and(two(), &[ta("PostToolUse", "a", "x"), ta("PostToolUse", "b", "y")]), Working),
        ("s05 newest answered first", and(two(), &[ta("PostToolUse", "b", "y")]), NeedsYou),
        ("s06 subagent asks, main works", vec![ta("PermissionRequest", "a", "x"), t("PreToolUse", "m"), t("PostToolUse", "m")], NeedsYou),
        (
            "s06 answered",
            vec![ta("PermissionRequest", "a", "x"), t("PreToolUse", "m"), t("PostToolUse", "m"), ta("PostToolUse", "a", "x")],
            Working,
        ),
        ("s07 subagent waits, main stops", vec![ta("PermissionRequest", "a", "x"), e("Stop", "")], NeedsYou),
        ("s08 same command in another agent", vec![ta("PermissionRequest", "npm test", "x"), ta("PreToolUse", "npm test", "y")], NeedsYou),
        ("s09 refused in a subagent that then ends", refused, Working),
        (
            "s10 question answered",
            vec![question("PreToolUse", ""), question("PermissionRequest", ""), question("PostToolUse", r#","answers":{"A?":"yes"}"#)],
            Working,
        ),
        ("s11 dialog while a subagent works", vec![t("PreToolUse", "a"), notice("elicitation_dialog"), ta("PostToolUse", "r", "x")], NeedsYou),
        ("s12 dialog answered", vec![notice("elicitation_dialog"), notice("elicitation_response")], Working),
        ("s13 failure, then a subagent", vec![e("StopFailure", r#""error":"rate_limit""#), ta("PostToolUse", "r", "x")], Failed),
        ("an error ends an agent", vec![PROMPT.into(), agent("SubagentStart", "x"), e("StopFailure", r#""error":"unknown","agent_id":"x""#)], Working),
        ("question as text", vec![PROMPT.into(), ask(), e("Stop", r#""last_assistant_message":"Which one?""#), notice("idle_prompt")], NeedsYou),
        ("question as text, answered", vec![e("Stop", r#""last_assistant_message":"Which one?""#), PROMPT.into()], Working),
        ("question as text, then closed by itself", vec![e("Stop", r#""last_assistant_message":"Which one?""#), e("SessionEnd", r#""reason":"other""#)], NeedsYou),
        ("s14 reminder of a question", vec![ask(), notice("permission_prompt"), ta("PostToolUse", "r", "x")], NeedsYou),
        ("s16 plan edited, then approved", vec![plan("PreToolUse", "1"), plan("PostToolUse", "2")], Working),
        ("s32 compaction keeps the status", vec![PROMPT.into(), e("SessionStart", r#""source":"compact""#)], Working),
        ("s33 compaction keeps the question", vec![ask(), e("SessionStart", r#""source":"compact""#), ta("PostToolUse", "r", "x")], NeedsYou),
        ("s36 open twice, one closes", vec![PROMPT.into(), e("SessionEnd", ""), t("PreToolUse", "b")], Working),
        ("s38 idle reminder repairs", vec![PROMPT.into(), notice("idle_prompt")], Finished),
        ("s38 but not a question", vec![PROMPT.into(), notice("idle_prompt"), ask(), notice("idle_prompt")], NeedsYou),
    ];
    for (name, hooks, status) in cases {
        assert_eq!(status, Room::after(&hooks).status(), "{name}");
    }
}

#[test]
fn questions_keep_their_text_and_each_one_notifies() {
    let r = Room::after(&[t("PermissionRequest", "a"), notice("permission_prompt")]);
    assert!(r.only().activity.starts_with("Allow Bash"));

    let r = Room::after(&[t("PermissionRequest", "a"), t("PostToolUse", "a")]);
    let changes = Arc::new(Mutex::new(0));
    let seen = changes.clone();
    r.store.on_status_changed(Box::new(move |_| *seen.lock().unwrap() += 1));
    r.go(&t("PermissionRequest", "b"));
    assert_eq!(1, *changes.lock().unwrap());
}

#[test]
fn s15_interrupt_then_failure_of_the_killed_tool() {
    let r = Room::after(&[t("PreToolUse", "sleep")]);
    r.wait(5 * SECOND);
    r.at(&e("Interrupt", ""), 0);
    let failure = e("PostToolUseFailure", r#""tool_name":"Bash","tool_input":{"command":"sleep"},"is_interrupt":true"#);
    assert!(r.try_hook(&failure, 80, "s").is_none());
    assert_eq!(Idle, r.status());
}

#[test]
fn hooks_from_nearly_the_same_moment_come_in_any_order() {
    // S18: a tool that runs next to the question.
    let r = Room::after(&[t("PermissionRequest", "a")]);
    r.at(&t("PreToolUse", "read"), 60);
    r.go(&t("PostToolUse", "read"));
    assert_eq!(NeedsYou, r.status());

    // S19
    let r = Room::new();
    r.at(&t("PermissionRequest", "a"), 0);
    r.at(&t("PreToolUse", "a"), 10);
    assert_eq!(NeedsYou, r.status());

    // S20 and S21: the same, and the watcher repeats the later report.
    for (first, then, status) in [("PermissionRequest", "PreToolUse", NeedsYou), ("Stop", "PostToolUse", Finished)] {
        let r = Room::after(&[PROMPT.into()]);
        r.beat(&r.hook(PROMPT, 0));
        r.wait(SECOND);
        r.at(&t(first, "a"), 0);
        let late = r.hook(&t(then, "a"), 15);
        r.store.apply(&late);
        r.pass(20 * MINUTE, Some(&late));
        assert_eq!(status, r.status());
    }

    // S22: a queued prompt.
    let r = Room::after(&[PROMPT.into(), e("Stop", "")]);
    r.at(PROMPT, 30);
    assert_eq!(Working, r.status());

    // S23
    let r = Room::after(&[e("Stop", "")]);
    assert!(!r.at(&t("PreToolUse", "a"), -500));
    assert_eq!(Finished, r.status());

    // S24
    let r = Room::new();
    let ask = r.hook(&t("PermissionRequest", "a"), 0);
    r.store.apply(&ask);
    let before = r.only();
    r.store.apply(&ask);
    assert_eq!(before, r.only());

    // S25
    let r = Room::after(&[PROMPT.into(), e("SessionEnd", "")]);
    for i in 1..10 {
        r.at(&t("PostToolUse", "a"), -i * 100);
    }
    assert_eq!(Gone, r.status());

    // S26
    let r = Room::new();
    r.at(&t("PostToolUse", "a"), 2000);
    r.at(&e("SessionEnd", ""), 0);
    r.at(&t("PostToolUse", "a"), 2000);
    assert_eq!(Gone, r.status());

    // S64: the prompt arrives after the question.
    let r = Room::after(&[t("PermissionRequest", "a")]);
    r.at(PROMPT, -3000);
    assert_eq!((NeedsYou, "go"), (r.status(), r.only().task.as_str()));
}

#[test]
fn sessions_end_and_come_back() {
    // S29
    let r = Room::after(&[PROMPT.into(), e("SessionEnd", r#""reason":"clear""#)]);
    r.wait(SECOND);
    r.store.apply(&r.try_hook(&e("SessionStart", r#""source":"clear""#), 0, "s2").unwrap());
    assert_eq!("s2", r.only().key());

    // S30
    let resume = e("SessionStart", r#""source":"resume""#);
    let r = Room::after(&[PROMPT.into(), e("SessionEnd", "")]);
    let seen = r.only().first_seen;
    r.pass(3 * MINUTE, None);
    r.go(&resume);
    let s = r.only();
    assert_eq!((Idle, seen, "go"), (r.status(), s.first_seen, s.task.as_str()));

    // S31: only the watcher tells it.
    let r = Room::after(&[PROMPT.into(), e("SessionEnd", "")]);
    r.wait(30 * SECOND);
    let start = r.hook(&resume, 0);
    r.pass(2 * MINUTE, Some(&start));
    assert_eq!(Idle, r.status());

    // S34: killed.
    let r = Room::after(&[PROMPT.into()]);
    r.beat(&r.hook(PROMPT, 0));
    let end = r.hook(&e("SessionEnd", ""), 0);
    r.store.apply(&SessionReport { happened_at: Some(end.sent_at), ..end });
    assert_eq!(Gone, r.status());
    r.pass(590 * SECOND, None);
    r.only();
    r.pass(30 * SECOND, None);
    assert!(r.is_empty());

    // S37: another account.
    let r = Room::new();
    for name in ["a", "b"] {
        r.wait(SECOND);
        r.store.apply(&SessionReport { account_id: Some(name.into()), account_name: Some(name.to_uppercase()), ..r.hook(PROMPT, 0) });
    }
    assert_eq!(("b", "B"), (r.only().account_id.as_str(), r.only().account_name.as_str()));
}

#[test]
fn a_removed_session_returns_only_with_news() {
    // S35: a ghost.
    let r = Room::after(&[PROMPT.into()]);
    let prompt = r.hook(PROMPT, 0);
    r.go(&e("SessionEnd", ""));
    r.store.remove("s");
    r.beat(&prompt);
    assert!(r.is_empty());

    // S39
    let r = Room::after(&[PROMPT.into()]);
    let prompt = r.hook(PROMPT, 0);
    r.store.remove("s");
    r.pass(HOUR, Some(&prompt));
    assert!(r.is_empty());

    // S40
    let mut r = Room::after(&[PROMPT.into()]);
    let prompt = r.hook(PROMPT, 0);
    r.store.remove("s");
    r.restart();
    r.beat(&prompt);
    assert!(r.is_empty());

    // S42
    let r = Room::after(&[PROMPT.into()]);
    r.store.remove("s");
    r.go(&t("PreToolUse", "a"));
    assert_eq!(Working, r.status());

    // S43: only the watcher tells the news.
    let r = Room::after(&[PROMPT.into()]);
    r.store.remove("s");
    r.wait(5 * SECOND);
    let news = r.hook(&t("PermissionRequest", "a"), 0);
    r.wait(10 * SECOND);
    r.beat(&news);
    assert_eq!(NeedsYou, r.status());
}

#[test]
fn silence_sleep_and_clocks() {
    // S44: a laptop sleeps.
    let r = Room::new();
    let ask = r.hook(&t("PermissionRequest", "a"), 0);
    r.store.apply(&ask);
    r.beat(&ask);
    r.pass(3 * MINUTE, None);
    assert_eq!(Gone, r.status());
    r.pass(HOUR, None);
    assert!(r.is_empty());
    r.beat(&ask);
    assert_eq!(NeedsYou, r.status());

    // S45: the app was off for hours.
    let mut r = Room::after(&[PROMPT.into()]);
    r.beat(&r.hook(PROMPT, 0));
    let saved = r.store.save();
    r.wait(5 * HOUR);
    let ask = r.hook(&t("PermissionRequest", "a"), 0);
    r.wait(HOUR);
    r.store = SessionStore::new(r.clock.clone());
    r.store.load(&saved);
    r.beat(&ask);
    assert_eq!(NeedsYou, r.status());

    // S46
    let mut r = Room::after(&[PROMPT.into()]);
    r.beat(&r.hook(PROMPT, 0));
    r.pass(5 * MINUTE, None);
    assert_eq!(Gone, r.status());
    r.restart();
    assert_eq!(Gone, r.status());

    // S47: a long command.
    let r = Room::new();
    let build = r.hook(&t("PreToolUse", "build"), 0);
    r.store.apply(&build);
    r.pass(20 * MINUTE, Some(&build));
    assert_eq!(Working, r.status());

    // S48
    let r = Room::new();
    r.store.set_ghosts_stay_for(None);
    r.go(PROMPT);
    r.go(&e("SessionEnd", ""));
    r.pass(2 * DAY, None);
    assert_eq!(Gone, r.status());

    // S50: the other clock was five minutes ahead, and the watcher still has the state of the "future".
    let r = Room::new();
    let ask = r.hook(&t("PermissionRequest", "a"), 5 * MINUTE);
    r.store.apply(&ask);
    r.wait(5 * SECOND);
    r.at(&t("PostToolUse", "a"), 0);
    assert_eq!(Working, r.status());
    r.wait(5 * SECOND);
    r.beat(&ask);
    assert_eq!(Working, r.status());

    // S55: the end arrives before the app has read its file.
    let mut r = Room::after(&[PROMPT.into()]);
    r.beat(&r.hook(PROMPT, 0));
    let saved = r.store.save();
    r.wait(100 * SECOND);
    let end = r.hook(&e("SessionEnd", ""), 0);
    r.store = SessionStore::new(r.clock.clone());
    r.store.apply(&SessionReport { happened_at: Some(end.sent_at), ..end });
    r.store.load(&saved);
    assert!(r.store.snapshot().iter().all(|s| s.status_at(r.clock.now()) == Gone));

    // S56: the app starts during a question while a subagent works. Merged like in `Watcher::note`.
    let mut r = Room::new();
    let (status, open) = Question::after(None, &[], &r.hook(&t("PermissionRequest", "a"), 0), r.clock.now());
    let sub = r.hook(&ta("PreToolUse", "r", "x"), 500);
    let (status, questions) = Question::after(status, &open, &sub, sub.sent_at);
    r.store = SessionStore::new(r.clock.clone());
    r.wait(SECOND);
    let (happened_at, sent_at) = (Some(sub.sent_at), r.clock.now());
    r.store.apply(&SessionReport { status, questions: Some(questions), beat: true, happened_at, sent_at, ..sub });
    assert_eq!(NeedsYou, r.status());

    // S63: the end of an action got lost.
    let r = Room::after(&[t("PreToolUse", "find")]);
    let post = r.hook(&t("PostToolUse", "find"), 100);
    r.wait(20 * SECOND);
    r.beat(&post);
    r.wait(MINUTE);
    assert_eq!("", r.only().action_at(r.clock.now()));
}

#[test]
fn everything_survives_a_restart() {
    // S57
    let mut r = Room::new();
    for (count, ms) in [(298, 0), (299, 100)] {
        let report = r.hook(&e("UserPromptSubmit", &format!(r#""prompt":"{}😀😀""#, "x".repeat(count))), ms);
        r.store.apply(&report);
        assert!(envelope::seal(&report, &[0; 32]).len() > 300);
    }
    r.restart();
    r.only();

    // S62
    let mut r = Room::after(&[ta("PermissionRequest", "a", "x")]);
    let tokens = Some(TokenTotals { input: 1, output: 2, cache_read: 3, cache_write: 4 });
    r.store.apply(&SessionReport { tokens, account_id: Some("q".into()), ..r.try_hook(PROMPT, 0, "t").unwrap() });
    let before = r.store.snapshot();
    r.restart();
    assert_eq!(before, r.store.snapshot());
    r.go(&ta("PostToolUse", "r", "y"));
    assert!(r.store.snapshot().iter().any(|s| s.status_at(r.clock.now()) == NeedsYou));
}

#[test]
fn subagents_arrive_and_leave() {
    let r = Room::after(&[PROMPT.into()]);
    r.wait(SECOND);
    for i in [3, 1, 4, 2] {
        r.at(&agent("SubagentStart", &format!("a{i}")), i * 10);
    }
    r.wait(SECOND);
    assert_eq!(("a3,a1,a4,a2".to_owned(), Working), (r.crew(), r.status()));
    assert_eq!("Explore", r.only().crew_at(r.clock.now())[0].name);

    // A late report does not bring one back.
    let r = Room::after(&[PROMPT.into(), agent("SubagentStart", "x"), agent("SubagentStart", "y"), agent("SubagentStop", "x")]);
    assert_eq!("y", r.crew());
    r.at(&ta("PostToolUse", "r", "x"), -500);
    assert_eq!("y", r.crew());

    // The question of one that was overtaken is not lost.
    let r = Room::after(&[PROMPT.into()]);
    r.wait(SECOND);
    r.at(&ta("PreToolUse", "b", "y"), 200);
    r.at(&ta("PermissionRequest", "a", "x"), 0);
    assert_eq!(NeedsYou, r.status());
    r.wait(SECOND);
    r.go(&ta("PostToolUse", "a", "x"));
    assert_eq!(Working, r.status());

    // An interruption or the end sends them home.
    let mut r = Room::after(&[agent("SubagentStart", "x")]);
    r.restart();
    assert_eq!("x", r.crew());
    r.go(&e("Interrupt", ""));
    assert_eq!("", r.crew());
    r.play(&[agent("SubagentStart", "z"), e("SessionEnd", "")]);
    assert_eq!("", r.crew());

    // The watcher brings those that the app missed.
    let r = Room::after(&[PROMPT.into()]);
    let start = r.hook(&agent("SubagentStart", "x"), 100);
    r.wait(5 * SECOND);
    r.store.apply(&SessionReport {
        status: Some(Working),
        beat: true,
        happened_at: Some(start.sent_at),
        sent_at: r.clock.now(),
        agent: None,
        questions: Some(vec![]),
        agents: Some(SubAgent::after(&[], &start, start.sent_at).into_owned()),
        ..start
    });
    assert_eq!("x", r.crew());
}

/// After a long conversation, what the transcript tells comes in a second report from the same moment.
#[test]
fn what_a_long_transcript_tells_changes_nothing_else() {
    let tokens = Some(TokenTotals { input: 1, output: 2, cache_read: 3, cache_write: 4 });
    let asks = e("Stop", r#""last_assistant_message":"Shall I push it?""#);
    for (hook, status) in [(PROMPT, Working), (&*e("Stop", ""), Finished), (&asks, NeedsYou)] {
        let r = Room::after(&[PROMPT.into(), t("PreToolUse", "ls"), t("PostToolUse", "ls")]);
        r.wait(SECOND);
        let first = r.hook(hook, 0);
        let (machine, session_id) = (first.machine.clone(), first.session_id.clone());
        let facts = SessionReport { sent_at: first.sent_at, rank: first.rank, session_id, machine, tokens, context: Some(5), ..Default::default() };
        r.store.apply(&first);
        let before = r.only();
        r.wait(200);
        assert!(r.store.apply(&facts));
        let after = r.only();
        assert_eq!((status, tokens, Some(5)), (after.status, after.tokens, after.context));
        let rest = |s: &Session| (s.completed_at, s.questions.clone(), s.activity.clone(), s.task.clone());
        assert_eq!(rest(&before), rest(&after));
        // Something newer was quicker.
        r.wait(SECOND);
        r.go(PROMPT);
        assert!(!r.store.apply(&facts));
        assert_eq!(Working, r.status());
    }
}

/// The page shows it in a laboratory.
#[test]
fn whoever_runs_tests_is_known_from_the_hooks() {
    let mut room = Room::after(&[PROMPT.into(), t("PreToolUse", "git commit -m 'test'"), t("PostToolUse", "git commit -m 'test'"), t("PreToolUse", "cat test.rs")]);
    let is_testing = |room: &Room| room.store.snapshot()[0].is_testing(room.clock.now());
    assert!(!is_testing(&room));
    for command in ["cd app && npm run test:unit | tail -5", "cargo nextest run", "./gradlew test", "npx playwright test", "timeout 100 python -m pytest"] {
        room.play(&[t("PreToolUse", command), t("PostToolUse", command)]);
        room.wait(15 * SECOND);
        assert!(is_testing(&room), "{command}: it looks at the result");
        room.go(&t("PreToolUse", "ls"));
        assert!(is_testing(&room), "{command}: no flicker");
        room.wait(20 * SECOND);
        assert!(!is_testing(&room), "{command}");
    }
    room.go(&t("PreToolUse", "npm test"));
    room.go(&t("PermissionRequest", "npm test"));
    assert!(!is_testing(&room), "it waits for the person");
    room.go(&t("PostToolUse", "npm test"));
    assert!(is_testing(&room));
    room.go(&e("Stop", ""));
    assert!(!is_testing(&room), "it has finished");
}

// Reports that overtake each other.

fn crew_room() -> Room {
    let mut r = Room::after(&[PROMPT.into(), agent("SubagentStart", "x"), agent("SubagentStart", "y"), t("PreToolUse", "a")]);
    r.wait(SECOND);
    r.play(&[]);
    r
}

fn overtaken(hook: &str, later: &str) -> SessionStatus {
    let r = crew_room();
    r.at(later, 80);
    r.at(hook, 0);
    r.wait(HOUR);
    r.store.apply(&SessionReport { beat: true, sent_at: r.clock.now(), happened_at: Some(r.only().last_sent_at), session_id: "s".into(), machine: "PC".into(), ..Default::default() });
    r.status()
}

#[test]
fn a_permission_of_main() {
    assert_eq!(NeedsYou, overtaken(&t("PermissionRequest", "a"), &ta("PreToolUse", "b", "x")));
}

#[test]
fn a_permission_of_main_after_its_own_other_tool() {
    assert_eq!(NeedsYou, overtaken(&t("PermissionRequest", "a"), &t("PostToolUse", "b")));
}

#[test]
fn an_interruption_after_an_agent() {
    assert_eq!(Idle, overtaken(&e("Interrupt", ""), &agent("SubagentStop", "x")));
}

#[test]
fn an_end_after_an_agent() {
    assert_eq!(Finished, overtaken(&e("Stop", r#""background_tasks":[]"#), &agent("SubagentStop", "x")));
}

#[test]
fn an_error_after_an_agent() {
    assert_eq!(Failed, overtaken(&e("StopFailure", r#""error":"rate_limit""#), &ta("PreToolUse", "b", "x")));
}

#[test]
fn news_of_one_agent_hides_the_question_of_another() {
    let two = r#""background_tasks":[{"id":"x","type":"subagent","status":"running"},{"id":"y","type":"subagent","status":"running"}]"#;
    let r = Room::after(&[PROMPT.into(), agent("SubagentStart", "x"), agent("SubagentStart", "y"), e("Stop", two), ta("PermissionRequest", "rm", "x"), agent("SubagentStop", "y")]);
    assert_eq!(NeedsYou, r.status());
    r.go(&e("UserPromptSubmit", r#""prompt":"<task-notification>\n<summary>Agent y finished</summary>""#));
    assert_eq!(NeedsYou, r.status());
}

#[test]
fn idle_prompt_in_a_workflow() {
    let r = Room::after(&[PROMPT.into(), e("Stop", r#""background_tasks":[{"id":"w","type":"workflow","status":"running"}]"#)]);
    r.wait(MINUTE);
    r.go(&notice("idle_prompt"));
    assert_eq!(Working, r.status());
}

#[test]
fn a_late_prompt_with_an_old_agent() {
    let r = Room::after(&[PROMPT.into(), agent("SubagentStart", "x"), agent("SubagentStop", "x"), e("Stop", "")]);
    r.wait(5 * MINUTE);
    r.at(&t("PreToolUse", "a"), 80);
    r.at(&e("UserPromptSubmit", r#""prompt":"Now build a new door for the house""#), 0);
    assert_eq!("Now build a new door for the house", r.only().task);
}

#[test]
fn a_goodbye_after_the_restart() {
    let r = Room::after(&[PROMPT.into(), e("Stop", "")]);
    r.wait(SECOND);
    r.at(&e("SessionStart", r#""source":"resume""#), 300);
    r.at(&e("UserPromptSubmit", r#""prompt":"Next""#), 400);
    r.at(&e("SessionEnd", r#""reason":"other""#), 0);
    assert_eq!(Working, r.status());
}
