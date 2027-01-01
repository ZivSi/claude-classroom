//! What is known of the agents of a session: their real names, tasks, steps, and when they are done.

use crate::*;
use classroom_core::room_state::RoomState;
use SessionStatus::*;

impl Test {
    /// A hook of the agent "x", with what its own files tell.
    fn aide(&self, status: Option<SessionStatus>, add: impl Fn(&mut SessionReport)) -> SessionReport {
        let mut report = SessionReport { agent: some("x"), agent_name: some("general-purpose"), ..self.report(status, 0) };
        let mut own = report.of_agent();
        add(&mut own);
        report.own = Some(Box::new(own));
        report
    }

    fn one_aide(&self) -> Arc<Session> {
        let session = self.only();
        assert_eq!(1, session.aides.len());
        session.aides[0].clone()
    }
}

fn told(steps: &[&str]) -> Option<Todo> {
    Some(Todo { all: true, told: true, steps: steps.iter().map(|words| TodoStep { words: (*words).into(), ..Default::default() }).collect(), ..Default::default() })
}

#[test]
fn the_real_name_of_an_agent_stays() {
    let t = test();
    let name = || t.only().agents[0].name.clone();
    let plain = || SessionReport { agent: some("x"), agent_name: some("general-purpose"), ..t.report(Some(Working), 0) };
    t.apply(Some(Working), 0);
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { status: None, ..plain() });
    assert_eq!("general-purpose", name());
    t.clock.add(SECOND);
    t.store.apply(&t.aide(Some(Working), |own| own.t3_title = some("Review the parser")));
    assert_eq!("Review the parser", name());
    // Not every hook can read its files.
    t.clock.add(SECOND);
    t.store.apply(&plain());
    assert_eq!("Review the parser", name());
    let aide = t.one_aide();
    assert_eq!(("Review the parser", "general-purpose"), (aide.name(), &*aide.folder));
    t.clock.add(SECOND);
    t.store.apply(&t.aide(Some(Working), |own| own.t3_title = some("Review the lexer")));
    assert_eq!("Review the lexer", name(), "T3 Code can give another title");
}

#[test]
fn an_agent_has_a_task_steps_and_an_end_of_its_own() {
    let t = test();
    t.store.apply(&SessionReport { task: some("Clean up"), ..t.report(Some(Working), 0) });
    t.clock.add(SECOND);
    t.store.apply(&t.aide(Some(Working), |own| (own.task, own.dod, own.activity, own.todo) = (some("Read the parser"), some("All bugs are listed"), some("Read: a.rs"), told(&["Read code", "List bugs"]))));
    let aide = t.one_aide();
    assert_eq!(("Read the parser", "All bugs are listed", "Read: a.rs"), (&*aide.task, &*aide.dod, &*aide.activity));
    let states = || t.one_aide().steps(t.now()).iter().map(|s| s.state).collect::<Vec<_>>();
    assert_eq!([StepState::Now, StepState::Next], *states());
    // The same task again is no new one, and nothing of it is about its session.
    t.clock.add(SECOND);
    t.store.apply(&t.aide(Some(Working), |own| (own.task, own.todo) = (some("Read the parser"), Some(Todo { now: some("List bugs"), ..Default::default() }))));
    assert_eq!([StepState::Done, StepState::Now], *states());
    let session = t.only();
    assert_eq!(("Clean up", "", false), (&*session.task, &*session.dod, session.has_plan()));

    t.clock.add(SECOND);
    let mut end = SessionReport { agent_done: true, ..t.aide(None, |_| ()) };
    end.own = Some(Box::new(SessionReport { said: some("Two bugs."), ..end.of_agent() }));
    t.store.apply(&end);
    let aide = t.one_aide();
    assert_eq!((Finished, "Two bugs.", "All bugs are listed", true), (aide.status, &*aide.said, &*aide.dod, aide.is_done()));
    assert_eq!([StepState::Done, StepState::Done], *states());
    assert_eq!(Working, t.status(), "its session goes on");
}

#[test]
fn what_a_late_report_tells_only_fills_gaps() {
    let t = test();
    t.apply(Some(Working), 0);
    let late = SessionReport { agent_done: false, ..t.aide(None, |own| (own.status, own.task, own.t3_title, own.dod) = (None, some("Task"), some("Name"), some("Of the prompt"))) };
    t.clock.add(SECOND);
    t.store.apply(&t.aide(Some(Working), |own| (own.activity, own.dod) = (some("Bash: ls"), some("Of the agent"))));
    assert!(t.store.apply(&late));
    let aide = t.one_aide();
    assert_eq!(("Task", "Name", "Of the agent", "Bash: ls"), (&*aide.task, aide.name(), &*aide.dod, &*aide.activity));
}

#[test]
fn an_agent_that_was_stopped_has_not_finished() {
    let t = test();
    t.apply(Some(Working), 0);
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { agent_done: true, ..t.aide(None, |own| own.fail("Overloaded".into())) });
    assert_eq!((Some("Overloaded"), false), (t.one_aide().failure(), t.one_aide().is_done()));
    assert_eq!(Working, t.status(), "its Claude hears of it");

    let t = test();
    t.apply(Some(Working), 0);
    t.clock.add(SECOND);
    t.store.apply(&t.aide(Some(Working), |own| own.todo = told(&["Read", "Write"])));
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { rank: 2, ..t.report(Some(Idle), 0) });
    let aide = t.one_aide();
    assert_eq!((Idle, false), (aide.status, aide.is_done()));
    assert!(aide.steps(t.now()).iter().all(|s| s.state != StepState::Done), "nobody said so");
}

#[test]
fn agents_stay_small_whatever_is_told() {
    let t = test();
    t.apply(Some(Working), 0);
    let long = "\u{1F600}x\0".repeat(3000);
    for i in 0..120 {
        t.clock.add(SECOND);
        let words = || Some(long.clone());
        let mut report = t.aide(Some(Working), |own| {
            (own.task, own.dod, own.t3_title, own.said, own.activity, own.folder) = (words(), words(), words(), words(), words(), words());
            own.todo = told(&vec![&*long; 300]);
            own.agents = Some(vec![SubAgent { id: "y".into(), name: String::new(), at: 0, done: false }; 300]);
            own.own = Some(Box::default());
        });
        report.agent = Some(format!("a{i}"));
        t.store.apply(&report);
    }
    let session = t.only();
    assert_eq!((50, "a119"), (session.aides.len(), &*session.aides[49].session_id));
    for aide in &session.aides {
        assert!(aide.agents.is_empty() && aide.aides.is_empty());
        let most = [(&aide.task, 300), (&aide.dod, 240), (&aide.t3_title, 200), (&aide.said, 240), (&aide.activity, 200), (&aide.folder, 400)];
        assert!(most.iter().all(|(text, most)| text::len(text) <= *most) && aide.steps(t.now()).len() <= 100);
    }
}

#[test]
fn an_old_state_and_a_restart_do_no_harm() {
    let t = test();
    t.apply(Some(Working), 0);
    t.clock.add(SECOND);
    let report = |t: &Test| t.aide(Some(Working), |own| (own.task, own.t3_title) = (some("Read it"), some("Reader")));
    t.store.apply(&report(&t));
    let look = t.store.look();
    let sent = serde_json::to_string(&RoomState::new(&look, Vec::new(), String::new())).unwrap();
    let state: RoomState = serde_json::from_str(&sent).unwrap();
    assert_eq!(("x", "Read it"), (&*state.aides[0].session_id, &*state.aides[0].task));
    assert_eq!(1, sent.matches("Read it").count(), "only once");
    // From an older helper.
    assert!(serde_json::from_str::<RoomState>(r#"{"tables":[{"sessionId":"a"},null]}"#).unwrap().aides.is_empty());
    assert!(serde_json::from_str::<RoomState>(r#"{"tables":[["a"]]}"#).is_err());

    // It is still known after a restart.
    let after = t.another();
    after.load(&t.store.save());
    let session = after.snapshot().remove(0);
    assert_eq!(("Reader", "Read it"), (&*session.agents[0].name, &*session.aides[0].task));
    t.clock.add(SECOND);
    after.apply(&report(&t));
    assert_eq!("Read it", after.snapshot()[0].aides[0].task);
    // Nobody is left at the end.
    t.clock.add(SECOND);
    after.apply(&SessionReport { ended: true, ..t.report(None, 0) });
    assert!(after.snapshot().iter().all(|s| s.aides.is_empty()));
}

/// Its question is over, and its Claude waits for it as before.
#[test]
fn an_answered_agent_leaves_its_claude_as_it_was() {
    let t = test();
    t.store.apply(&SessionReport { task: some("Clean up"), ..t.report(Some(Working), 0) });
    let ask = |status, activity: &str, action: &str| SessionReport { agent: some("x"), call: some("c"), activity: some(activity), action: some(action), ..t.report(Some(status), 0) };
    let answer = || {
        t.clock.add(SECOND);
        t.store.apply(&ask(NeedsYou, "Allow Bash: rm?", "rm"));
        assert_eq!("Allow Bash: rm?", t.only().activity);
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { action_done: true, ..ask(Working, "Bash: rm", "rm") });
        (t.only().status, t.only().activity.clone())
    };
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { blocker: some("No key"), ..t.report(Some(Working), 0) });
    assert_eq!((Working, "Thinking".to_owned()), answer());
    assert_eq!("No key", t.only().blocker, "a permission does not end that");
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { activity: some("Waiting for 1 agent"), ..t.report(Some(Working), 0) });
    assert_eq!((Working, "Waiting for 1 agent".to_owned()), answer());
    assert!(t.only().waits_for_others());
}

#[test]
fn a_message_in_the_middle_of_the_work_is_no_new_task() {
    let t = test();
    let say = |task: &str, steers| {
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { task: some(task), steers, ..t.report(Some(Working), 0) });
        t.only().task.clone()
    };
    say("Clean up the parser", false);
    assert_eq!("Clean up the parser", say("Please also look at the lexer in that folder", true));
    assert_eq!("Now write the docs for all of it", say("Now write the docs for all of it", false));
}
