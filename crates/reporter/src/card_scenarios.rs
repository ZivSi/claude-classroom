//! Real hook input up to the card: what stands there after every single event, and not only at the end. What the watcher repeats must fit as well.

use crate::card::{self, Switches};
use crate::scenarios::*;
use crate::testing::TempDir;
use crate::watcher::Watcher;
use classroom_core::room_state::RoomState;
use classroom_core::*;
use classroom_scene::label;
use serde_json::{json, Value};
use std::path::Path;

const ON: Switches = Switches { monitoring: true, suggests: true, watches: false, is_bare: false, files: true };

/// The store of the helper, and what the hooks leave for the watcher.
struct Desk {
    room: Room,
    watcher: Watcher,
    _temp: TempDir,
}

/// What a page shows of the only session, and of its agents.
fn cards(store: &SessionStore, now: Time) -> (Value, Vec<Value>) {
    let sent = serde_json::to_string(&RoomState::new(&store.look(), Vec::new(), String::new())).unwrap();
    let state: RoomState = serde_json::from_str(&sent).unwrap();
    let Some((s, rests)) = state.tables.first().map(|s| (s, false)).or(state.sofa.first().map(|s| (s, true))) else { return Default::default() };
    let mut card = json!(card::session(s, rests, false, true, ON, now));
    // Whoever rests or has a pull request has no words there.
    card["label"] = if rests || s.pull_for_you(now).is_some() { card["status"].clone() } else { label::says(s, now).into() };
    let nobody = Session::default();
    let of = |a: &SubAgent| {
        let own = state.aides.iter().find(|s| s.session_id == a.id).unwrap_or(&nobody);
        json!(card::session(own, false, false, false, ON, now).of_agent(s, a, own, now))
    };
    (card, s.agents.iter().filter(|a| a.id != "*").map(of).collect())
}

fn text<'a>(card: &'a Value, name: &str) -> &'a str {
    card[name].as_str().unwrap_or_default()
}

fn fact<'a>(card: &'a Value, name: &str) -> Option<&'a str> {
    card["facts"].as_array()?.iter().find(|f| f[0].as_str().is_some_and(|f| f.contains(name)))?[1].as_str()
}

/// Its status, and what it does, wants or has asked.
fn in_short(card: &Value) -> String {
    let words = ["doing", "wants", "question"].map(|name| text(card, name)).concat();
    if words.is_empty() { text(card, "status").into() } else { format!("{}: {words}", text(card, "status")) }
}

/// No two places of a card may say different things.
fn check(at: &str, card: &Value, agents: &[Value]) {
    if card.is_null() {
        return;
    }
    let (status, doing) = (text(card, "status"), text(card, "doing"));
    let crew = fact(card, "agent").map_or(0, |names| names.lines().count());
    match status {
        "Working" => assert!(!["Needs", "Stopped", "Finished", "Idle", "Gone"].iter().any(|other| text(card, "label").starts_with(other)), "{at}: {card}"),
        "Stopped" => assert!(["Stopped", "It can go on"].contains(&text(card, "label")), "{at}: {card}"),
        _ => assert_eq!(status, text(card, "label"), "{at}"),
    }
    assert_eq!(matches!(status, "Needs you" | label::ASKS), card["urgent"] == true, "{at}");
    assert!(status == "Gone" || text(card, "wants").is_empty() || card["urgent"] == true, "{at}: {card}");
    assert!(!doing.starts_with("Subagent"), "{at}: that is on another card: {doing}");
    if matches!(status, "Working" | "Waiting") {
        assert!(!["Allow ", "Interrupted", "Asked ", "Plan ready", "Needs "].iter().any(|old| doing.starts_with(old)), "{at}: old: {doing}");
        assert_eq!(("", None, ""), (text(card, "works"), fact(card, "Finished"), text(card, "leave")), "{at}: it works, and is not done");
        if let Some(count) = doing.strip_prefix("Waiting for ").filter(|rest| rest.contains("agent")).and_then(|rest| rest.split(' ').next()) {
            assert_eq!(crew.to_string(), count, "{at}: {doing}");
        }
    }
    for agent in agents {
        let (status, doing) = (text(agent, "status"), text(agent, "doing"));
        assert!(!matches!(status, "Done" | "Ended") || doing.is_empty(), "{at}: a done agent does {doing}");
        assert!(status != "Working" || !doing.starts_with("Allow "), "{at}: {doing}");
    }
}

impl Desk {
    fn new() -> Desk {
        let temp = TempDir::new();
        Desk { room: Room::new(), watcher: Watcher::new(Path::new(&temp.path("state"))), _temp: temp }
    }

    /// What the watcher tells again and again, or nothing.
    fn repeat(&self, store: &SessionStore) {
        if let Some(state) = self.watcher.state_for_test("s") {
            store.apply(&SessionReport { beat: !state.ended, happened_at: Some(state.sent_at), sent_at: self.room.clock.now(), ..state });
        }
    }

    fn tell(&self, hook: &str, ms: i64) {
        let Some(report) = self.room.try_hook(hook, ms, "s") else { return };
        let report = SessionReport { t3_environment: Some("e".into()), t3_thread: Some("t".into()), ..report };
        self.room.store.apply(&report);
        self.watcher.note_for_test(&report);
    }

    /// One line of a story: a time in seconds if it is not one, "late" for half a second too late, and what happens.
    fn live(&mut self, line: &str) -> (Value, Vec<Value>) {
        let (seconds, line) = line.split_once(' ').and_then(|(n, rest)| Some((n.parse::<i64>().ok()?, rest))).unwrap_or((1, line));
        let (ms, line) = line.strip_prefix("late ").map_or((0, line), |rest| (-1500, rest));
        for left in (0..seconds).step_by(10) {
            self.room.wait((seconds - left).min(10) * SECOND);
            self.room.store.snapshot();
        }
        let (what, more) = line.split_once(' ').unwrap_or((line, ""));
        let (who, rest) = more.split_once(' ').unwrap_or((more, ""));
        let said = |tasks: &str, words: &str| e("Stop", &format!(r#""last_assistant_message":"{words}","background_tasks":[{tasks}]"#));
        let running = |kind: &str, ids: &str| ids.split(',').map(|id| format!(r#"{{"id":"{id}","type":"{kind}","status":"running"}}"#)).collect::<Vec<_>>().join(",");
        let tool = |event: &str, tool: &str| e(event, &format!(r#""tool_name":"{tool}","tool_input":{{}}"#));
        let hook = match what {
            "prompt" => e("UserPromptSubmit", &format!(r#""prompt":"{more}""#)),
            "news" => e("UserPromptSubmit", &format!(r#""prompt":"<task-notification>\n<task-id>{more}</task-id>\n<status>completed</status>""#)),
            "begin" => t("PreToolUse", more),
            "end" => t("PostToolUse", more),
            "ask" => t("PermissionRequest", more),
            "question" => tool("PreToolUse", "AskUserQuestion"),
            "chosen" => tool("PostToolUse", "AskUserQuestion"),
            "load" => e("PostToolUse", &format!(r#""tool_name":"Bash","tool_input":{{"command":"{rest}"}},"tool_response":{{"backgroundTaskId":"{who}"}}"#)),
            "join" => agent("SubagentStart", who),
            "leave" => agent("SubagentStop", who),
            "a-begin" => ta("PreToolUse", rest, who),
            "a-end" => ta("PostToolUse", rest, who),
            "a-ask" => ta("PermissionRequest", rest, who),
            "stop" => said("", more),
            "stop-agents" => said(&running("subagent", who), rest),
            "stop-command" => said(&running("shell", who), rest),
            "stop-workflow" => said(&running("workflow", "w"), more),
            "error" => e("StopFailure", &format!(r#""error":"server_error","last_assistant_message":"{more}""#)),
            "interrupt" => e("Interrupt", ""),
            "notice" => notice(more),
            "open" => e("SessionStart", &format!(r#""source":"{more}""#)),
            "close" => e("SessionEnd", &format!(r#""reason":"{more}""#)),
            _ => String::new(),
        };
        match what {
            _ if !hook.is_empty() => self.tell(&hook, ms),
            "allowed" => self.room.store.answered_there("s", false, self.room.clock.now()),
            "beat" => self.repeat(&self.room.store),
            "restart" => self.room.restart(),
            "sofa" => drop(self.room.store.dismiss("s")),
            "silence" => {}
            _ => panic!("{what}?"),
        }
        let now = self.room.clock.now();
        let (card, agents) = cards(&self.room.store, now);
        check(line, &card, &agents);
        // An answer in T3 Code is told to the store alone, and a goodbye is no news for one that starts later.
        if what != "allowed" && !matches!(text(&card, "status"), "Gone" | "Settled" | "") {
            let known = Room::new();
            known.store.load(&self.room.store.save());
            self.repeat(&known.store);
            let same = |card: &Value| ["status", "doing", "wants", "question", "said", "works", "blocked", "task", "rows", "jobs", "urgent"].map(|name| card[name].clone());
            let store = SessionStore::new(self.room.clock.clone());
            store.load(&self.room.store.save());
            self.repeat(&store);
            assert_eq!(same(&card), same(&cards(&store, now).0), "{line}: and the watcher says");
            if text(&card, "status") != "Finished" && !text(&card, "leave").is_empty() {
                return (card, agents);
            }
            // The helper starts now and knows nothing else.
            let store = SessionStore::new(self.room.clock.clone());
            self.repeat(&store);
            let (fresh, crew) = cards(&store, now);
            if !fresh.is_null() {
                check(&format!("{line}, for a new helper"), &fresh, &crew);
                assert_eq!(["status", "wants", "question"].map(|name| &card[name]), ["status", "wants", "question"].map(|name| &fresh[name]), "{line}: a new helper");
            }
        }
        (card, agents)
    }

    /// Each line: what happens, and what the card says then.
    fn play(story: &str) -> Desk {
        let mut desk = Desk::new();
        for line in story.lines().map(str::trim).filter(|line| !line.is_empty()) {
            let (event, expected) = line.split_once(" => ").unwrap_or_else(|| panic!("{line}"));
            let (card, _) = desk.live(event.trim());
            assert_eq!(expected.trim(), in_short(&card), "{event}");
        }
        desk
    }
}

#[test]
fn who_waits_for_agents_says_for_how_many() {
    Desk::play("
        prompt Fix it                => Working
        join x                       => Working
        join y                       => Working
        stop-agents x,y I wait.      => Working: Waiting for 2 agents
        a-begin x ls                 => Working: Waiting for 2 agents
        leave x                      => Working: Waiting for 1 agent
        a-ask y rm                   => Needs you: Allow Bash: rm?
        5 a-end y rm                 => Working: Waiting for 1 agent
        70 notice idle_prompt        => Working: Waiting for 1 agent
        a-begin y ls                 => Working: Waiting for 1 agent
        leave y                      => Working
        news y                       => Working
        begin ls                     => Working: Bash: ls
        stop Both agents agree.      => Finished");
}

#[test]
fn the_question_of_an_agent_that_has_left_is_over() {
    Desk::play("
        prompt Fix it                => Working
        join x                       => Working
        a-ask x rm                   => Needs you: Allow Bash: rm?
        leave x                      => Working
        join y                       => Working
        a-ask y rm                   => Needs you: Allow Bash: rm?
        a-begin x ls                 => Needs you: Allow Bash: rm?
        late leave y                 => Working
        stop It was denied.          => Finished");
}

#[test]
fn an_agent_that_does_not_run_any_more_asks_nothing() {
    Desk::play("
        prompt Fix it                => Working
        join x                       => Working
        a-ask x rm                   => Needs you: Allow Bash: rm?
        begin ls                     => Needs you: Allow Bash: rm?
        stop-agents x I wait.        => Needs you: Allow Bash: rm?
        stop It is done without it.  => Finished");
}

#[test]
fn a_notice_about_a_question_is_no_second_question() {
    Desk::play("
        prompt Fix it                => Working
        join x                       => Working
        begin ls                     => Working: Bash: ls
        a-ask x rm                   => Needs you: Allow Bash: rm?
        6 notice agent_needs_input   => Needs you: Allow Bash: rm?
        a-end x rm                   => Working: Read the project
        notice agent_needs_input     => Needs you: Needs your input
        prompt Do this               => Working
        begin ls                     => Working: Bash: ls
        notice permission_prompt     => Needs you: Needs your input
        end ls                       => Working: Read the project");
}

#[test]
fn an_agent_goes_on_after_an_interruption() {
    Desk::play("
        prompt Fix it                => Working
        join x                       => Working
        a-begin x ls                 => Working
        interrupt                    => Idle: Interrupted
        a-end x ls                   => Working: Waiting for 1 agent
        leave x                      => Working
        news x                       => Working
        stop It is done.             => Finished");
}

#[test]
fn a_workflow_goes_on_after_a_question() {
    Desk::play("
        prompt Fix it                => Working
        stop-workflow It runs.       => Working: Waiting for a workflow
        join x                       => Working: Waiting for a workflow
        60 notice idle_prompt        => Working: Waiting for a workflow
        a-ask x rm                   => Needs you: Allow Bash: rm?
        a-end x rm                   => Working: Waiting for a workflow
        leave x                      => Working: Waiting for a workflow
        60 notice idle_prompt        => Working: Waiting for a workflow
        news w                       => Working
        stop Done with it.           => Finished");
}

#[test]
fn a_question_survives_a_restart_of_claude_code() {
    Desk::play("
        prompt Fix it                => Working
        stop Which one?              => Needs acknowledgement: Which one?
        close other                  => Needs acknowledgement: Which one?
        open resume                  => Needs acknowledgement: Which one?
        prompt The blue one          => Working
        question                     => Needs you: Asked you a question
        close other                  => Needs acknowledgement: Asked you a question
        open resume                  => Needs acknowledgement: Asked you a question
        prompt Blue                  => Working
        stop And which size?         => Needs acknowledgement: And which size?
        interrupt                    => Idle: Interrupted
        prompt Large                 => Working
        stop Done with it.           => Finished
        open resume                  => Idle");
}

#[test]
fn whoever_is_lost_asks_nothing() {
    Desk::play("
        prompt Fix it                => Working
        stop Which one?              => Needs acknowledgement: Which one?
        beat                         => Needs acknowledgement: Which one?
        130 silence                  => Gone: Which one?
        beat                         => Needs acknowledgement: Which one?
        error API Error: Overloaded  => Stopped
        beat                         => Stopped
        130 silence                  => Gone: Stopped: server error
        beat                         => Stopped");
}

#[test]
fn commands_errors_and_restarts() {
    Desk::play("
        prompt Load it               => Working
        begin curl                   => Working: Bash: curl
        load b curl                  => Working: Look online
        stop-command b I wait for it.  => Waiting
        60 notice idle_prompt        => Waiting
        restart                      => Waiting
        900 beat                     => Waiting
        ask rm                       => Needs you: Allow Bash: rm?
        end rm                       => Working: Run commands
        stop-command b I wait.       => Waiting
        0 late ask cp                => Waiting
        news b                       => Working: Run commands
        ask rm                       => Needs you: Allow Bash: rm?
        restart                      => Needs you: Allow Bash: rm?
        3 allowed                    => Working: Run commands
        3 end rm                     => Working: Run commands
        open compact                 => Working: Run commands
        error API Error: Overloaded  => Stopped
        notice idle_prompt           => Stopped
        prompt continue              => Working
        question                     => Needs you: Asked you a question
        chosen                       => Working
        ask ls                       => Needs you: Allow Bash: ls?
        5 begin cat                  => Working: Bash: cat
        stop Done with it.           => Finished
        late end cat                 => Finished
        0 late begin cat             => Finished
        sofa                         => Settled
        prompt Now the docs please   => Working
        interrupt                    => Idle: Interrupted
        close other                  => Gone");
}

/// Whatever comes in whatever order, no card contradicts itself, and the watcher agrees.
#[test]
fn no_order_of_events_makes_a_card_that_contradicts_itself() {
    const EVENTS: [&str; 37] = ["prompt Fix it", "prompt Go on", "begin ls", "end ls", "begin cargo test", "end cargo test", "ask rm", "end rm", "5 begin cat", "late end cat", "question", "chosen",
        "load b curl", "news b", "stop-command b I wait.", "join x", "join y", "leave x", "leave y", "late leave x", "a-begin x ls", "a-end x ls", "a-ask x rm", "a-end x rm", "a-ask y cp", "a-end y cp", "late a-ask y cp",
        "stop-agents x,y I wait.", "stop-agents y I wait.", "stop Done with it.", "stop Which one?", "error API Error: Overloaded", "60 notice idle_prompt", "interrupt", "restart", "20 beat", "notice agent_needs_input"];
    let mut seed = 7_u64;
    for _ in 0..std::env::var("WALKS").ok().and_then(|n| n.parse().ok()).unwrap_or(20) {
        let mut desk = Desk::new();
        let mut story: Vec<&str> = Vec::new();
        for _ in 0..25 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let event = EVENTS[(seed % EVENTS.len() as u64) as usize];
            // Nobody begins twice.
            if event.strip_prefix("join").is_some_and(|who| story.iter().any(|old| old.contains(who))) {
                continue;
            }
            story.push(event);
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| desk.live(event))).is_err() {
                panic!("{}", story.join("\n"));
            }
        }
    }
}
