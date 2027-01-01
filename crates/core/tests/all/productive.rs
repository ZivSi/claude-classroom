//! Who needs the person most.

use crate::*;
use SessionStatus::*;

fn session(t: &Test, id: &str, status: SessionStatus, tip: Option<&str>) {
    t.clock.add(SECOND);
    let report = t.report(Some(status), 0);
    t.store.apply(&SessionReport { session_id: id.into(), task: some("Fix it"), ..t.report(Some(Working), 0) });
    t.store.apply(&SessionReport { session_id: id.into(), tip: tip.map(Into::into), action: some("read a.rs"), action_done: status == Working, ..report });
}

fn next(t: &Test, mode: &mut Productive) -> String {
    let all = t.store.snapshot();
    let key = mode.next(&all, t.now());
    key.and_then(|key| all.iter().find(|s| s.key() == key).map(|s| s.session_id.clone())).unwrap_or_default()
}

fn leave(t: &Test, mode: &mut Productive, id: &str) {
    mode.left(t.store.snapshot().iter().find(|s| s.session_id == id).unwrap(), false);
}

#[test]
fn whoever_needs_the_person_most_comes_first() {
    let t = test();
    session(&t, "fine", Working, Some("nothing, I'm good"));
    session(&t, "done", Finished, None);
    session(&t, "wish", Working, Some("Give me the login of the test server."));
    session(&t, "ask", NeedsYou, None);
    session(&t, "ask2", NeedsYou, None);
    let mut mode = Productive::default();
    for id in ["ask", "ask2", "wish", "done"] {
        assert_eq!(id, next(&t, &mut mode));
        assert_eq!(id, next(&t, &mut mode), "it stays until it is left");
        leave(&t, &mut mode, id);
    }
    assert_eq!("", next(&t, &mut mode), "the rest needs nobody");
    // It goes on only when asked to. Whoever still needs something comes again, the one they left first before the others, but not a finished one.
    let all = t.store.snapshot();
    let find = |key: Option<String>| key.and_then(|key| all.iter().find(|s| s.key() == key)).map(|s| s.session_id.as_str());
    assert!(mode.go(&all, t.now()).is_some() && mode.go(&all, t.now()).is_none());
    for id in ["ask", "ask2", "wish", "ask"] {
        t.clock.add(SECOND);
        assert_eq!(NextStep::Go, mode.next_step(None, false, &all, t.now()), "somebody still needs help");
        assert!(mode.nobody(&all, t.now()).starts_with("Somebody needs you."));
        mode.step("");
        assert_eq!((Some(id), None), (find(mode.go(&all, t.now())), mode.go(&all, t.now())));
        leave(&t, &mut mode, id);
        mode.next(&all, t.now());
    }
    // Who still waits comes back after a while, whoever was left first before the others. A finished one does not.
    t.clock.add(2 * MINUTE + SECOND);
    assert_eq!("ask2", next(&t, &mut mode));
    session(&t, "done", Working, None);
    session(&t, "done", NeedsYou, None);
    leave(&t, &mut mode, "ask");
    leave(&t, &mut mode, "ask2");
    assert_eq!("done", next(&t, &mut mode), "it has news");
}

#[test]
fn advice() {
    let t = test();
    let of = |id: &str| t.store.snapshot().iter().find(|s| s.session_id == id).unwrap().advice(t.now());
    session(&t, "a", Working, Some("Give me the login."));
    assert_eq!("Give it what it asks for.", of("a"));
    session(&t, "a", Working, Some("Nothing, I'm good"));
    assert_eq!("All good. Let it work.", of("a"));
    session(&t, "a", Working, None);
    session(&t, "a", NeedsYou, None);
    assert_eq!("Allow or deny it.", of("a"));
    let ask = |action: &str| {
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { session_id: "a".into(), action: some(action), call: some(action), ..t.report(Some(NeedsYou), 0) });
        of("a")
    };
    assert_eq!("Allow or deny it.", ask("rm"));
    assert_eq!("Answer its question.", ask("question"));
    assert!(ask("plan").starts_with("Read its plan."));
    session(&t, "a", Finished, None);
    assert_eq!("It is done. Read its answer.", of("a"));
    // Changes without a test, and with one
    let work = |action: &str| t.store.apply(&SessionReport { session_id: "a".into(), action: some(action), action_done: true, ..t.report(Some(Working), 0) });
    session(&t, "a", Working, None);
    work("edit a.rs");
    t.store.apply(&SessionReport { session_id: "a".into(), ..t.report(Some(Finished), 1) });
    assert_eq!("It ran no tests. Ask it to test its work.", of("a"));
    session(&t, "a", Working, None);
    work("edit a.rs");
    work("cargo test");
    t.store.apply(&SessionReport { session_id: "a".into(), ..t.report(Some(Finished), 1) });
    assert_eq!("It is done. Look at its changes.", of("a"));
}

#[test]
fn whoever_says_that_a_check_is_missing_is_asked_for_it() {
    let end = |steps: &[&str], said: &str| {
        let t = test();
        session(&t, "a", Working, None);
        for action in steps {
            t.clock.add(SECOND);
            t.store.apply(&SessionReport { session_id: "a".into(), action: some(action), action_done: true, ..t.report(Some(Working), 0) });
        }
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { session_id: "a".into(), said: some("Done."), proof: proof(said), ..t.report(Some(Finished), 0) });
        t
    };
    let advice = |steps: &[&str], said: &str| find(&end(steps, said), "a").advice(NOON);
    let made = &["edit a.rs", "cargo test"][..];
    for (steps, said, expected) in [
        (made, "The setup is ready. All 12 tests pass. I haven't run the setup yet.", "It says itself that it did not run this. Ask it to run it now."),
        (&["cargo build"], "The setup is ready, but I couldn't open it here.", "It says itself that it could not open this. Ask it what it needs for that."),
        (&["write a.rs"], "I didn't change the colours. The list is new. Not tested on Windows, so please try it there.", "It says itself that it did not test this. Ask it to test it now."),
        (made, "All tests pass.", "It is done. Look at its changes."),
        (made, "The label is new.\n\n> I haven't run it.\n\n```\nI haven't run it.\n```", "It is done. Look at its changes."),
        (&["read a.rs"], "The list is sorted twice. I haven't run it.", "It is done. Read its answer."),
        (&["edit guide.md"], "The guide is shorter. I haven't run the tests.", "It ran no tests. Ask it to test its work."),
    ] {
        assert_eq!(expected, advice(steps, said), "{said}");
    }
    // A long message keeps that sentence, and a check of the teacher knows more.
    let long = format!("{}. {} I haven't run the setup.", "The list is new ".repeat(18), "I checked the list. ".repeat(900));
    let t = end(made, &long);
    assert!(find(&t, "a").advice(t.now()).starts_with("It says itself"), "{}", find(&t, "a").proof);
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!(find(&t, "a").advice(t.now()), other.snapshot()[0].advice(t.now()), "also after a restart");
    let points = vec![DonePoint { words: "The setup runs".into(), proof: Proof::Met, seen: "Step 4".into() }];
    t.store.set_verdict("a", Some(Verdict { points, completed_at: find(&t, "a").completed_at.unwrap(), ..Default::default() }));
    assert_eq!("What you asked for is there. Look at its changes.", find(&t, "a").advice(t.now()));
}

fn find(t: &Test, id: &str) -> Arc<Session> {
    t.store.look().tables.iter().find(|s| s.session_id == id).unwrap().clone()
}

#[test]
fn a_session_that_finished_once_more_is_shown_again() {
    let t = test();
    let mut mode = Productive::default();
    session(&t, "a", Finished, None);
    assert_eq!("a", next(&t, &mut mode));
    leave(&t, &mut mode, "a");
    assert_eq!("", next(&t, &mut mode));
    t.clock.add(HOUR);
    session(&t, "a", Working, None);
    session(&t, "a", Finished, None);
    assert_eq!("a", next(&t, &mut mode), "another task is done");
}

#[test]
fn a_motivation_boost_is_only_offered_while_nobody_needs_help() {
    let t = test();
    let mut mode = Productive::default();
    let offers = |mode: &Productive, shown: Option<&str>| mode.offers(shown.map(|id| find(&t, id)).as_deref(), &t.store.look().tables, t.now());
    assert!(offers(&mode, None), "nobody is there");
    session(&t, "a", Working, None);
    session(&t, "b", Working, None);
    assert!(offers(&mode, None) && offers(&mode, Some("a")));
    session(&t, "b", NeedsYou, None);
    assert!(!offers(&mode, None) && !offers(&mode, Some("a")) && !offers(&mode, Some("b")));
    leave(&t, &mut mode, "b");
    assert!(!offers(&mode, None), "it still waits");
    session(&t, "b", Finished, None);
    assert!(!offers(&mode, None), "its work was not seen yet");
    leave(&t, &mut mode, "b");
    assert!(offers(&mode, None) && offers(&mode, Some("a")) && !offers(&mode, Some("b")), "for that one there is advice");
}

#[test]
fn a_green_button_always_goes_somewhere() {
    let t = test();
    let mut mode = Productive::default();
    session(&t, "ask", NeedsYou, None);
    session(&t, "fine", Working, None);
    // The person clicks from the one who asks to the other one.
    leave(&t, &mut mode, "ask");
    let tables = t.store.look().tables;
    let fine = find(&t, "fine");
    assert_eq!(NextStep::Go, mode.next_step(Some(&fine), false, &tables, t.now()), "they have just seen it, but it still waits");
    mode.left(&fine, false);
    mode.step(fine.key());
    assert_eq!(Some("ask"), mode.go(&tables, t.now()).as_deref());
    // A clock that is set back hides nobody for longer.
    leave(&t, &mut mode, "ask");
    assert_eq!("", next(&t, &mut mode));
    t.clock.add(-HOUR);
    assert_eq!("ask", next(&t, &mut mode));
}

#[test]
fn whoever_is_left_in_need_is_still_the_next() {
    let t = test();
    let mut mode = Productive::default();
    session(&t, "ask", NeedsYou, None);
    let (tables, ask) = (t.store.look().tables, find(&t, "ask"));
    assert!(mode.go(&tables, t.now()).is_some());
    assert_eq!(NextStep::Nobody, mode.next_step(Some(&ask), false, &tables, t.now()), "nobody else");
    // The person closes its card without an answer.
    mode.left(&ask, false);
    assert_eq!(NextStep::Go, mode.next_step(None, false, &tables, t.now()));
    mode.step("");
    assert_eq!(Some(ask.key()), mode.go(&tables, t.now()).as_deref());
    // They have answered, and it has not read that yet.
    mode.left(&ask, true);
    assert_eq!(NextStep::Later, mode.next_step(None, false, &tables, t.now()));
    // Whoever is only finished does not come twice.
    session(&t, "ask", Finished, None);
    let (tables, done) = (t.store.look().tables, find(&t, "ask"));
    assert_eq!(NextStep::Go, mode.next_step(None, false, &tables, t.now()));
    mode.left(&done, false);
    assert_eq!(NextStep::Later, mode.next_step(None, false, &tables, t.now()));
    assert!(mode.nobody(&tables, t.now()).starts_with("Nobody needs you."));
}

#[test]
fn a_finished_one_only_has_to_be_seen() {
    let t = test();
    session(&t, "done", Finished, None);
    session(&t, "wish", Finished, Some("Shall I delete the old import?"));
    let mode = Productive::default();
    let (tables, now) = (t.store.look().tables, t.now());
    assert_eq!(NextStep::Later, mode.next_step(Some(&find(&t, "done")), false, &tables, now), "its result was not looked at yet");
    assert_eq!(NextStep::Go, mode.next_step(Some(&find(&t, "done")), true, &tables, now), "it got a new message");
    assert_eq!(NextStep::Later, mode.next_step(Some(&find(&t, "wish")), false, &tables, now), "it asks for something");
    assert_eq!("It is done. Read its answer.", find(&t, "done").advice(now));
}

#[test]
fn a_pull_request_waits_for_the_person() {
    const LINK: &str = "https://github.com/me/blog/pull/12";
    let t = test();
    let does = |task: Option<&str>, pull: Option<PullNews>, status: SessionStatus| {
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { session_id: "a".into(), task: task.and_then(some), pull, action_done: status == Working, ..t.report(Some(status), 0) });
    };
    let shown = || find(&t, "a").pull_for_you(t.now()).map(|p| p.link.clone());
    does(Some("Fix the login"), None, Working);
    does(None, Some(PullNews::Pushed), Working);
    does(None, None, Finished);
    assert_eq!(None, shown(), "a push alone is no pull request");
    does(Some("Open a pull request for the login"), None, Working);
    does(None, Some(PullNews::Opened(String::new())), Working);
    assert_eq!(None, shown(), "it still works");
    does(None, Some(PullNews::Opened(LINK.into())), Finished);
    assert_eq!(some(LINK), shown());
    let done = find(&t, "a");
    assert_eq!("It opened a pull request. Review it.", done.advice(t.now()));
    // Another task has nothing to do with it, until something is pushed again.
    does(Some("Explain the parser to me in detail"), None, Working);
    does(None, None, Finished);
    assert_eq!(None, shown());
    does(Some("Fix the comments in the review"), None, Working);
    does(None, Some(PullNews::Pushed), Working);
    does(None, None, Finished);
    assert_eq!(some(LINK), shown());
    does(Some("Merge it into the main branch"), None, Working);
    does(None, Some(PullNews::Over), Working);
    does(None, None, Finished);
    assert_eq!(None, shown());
}

#[test]
fn whoever_asked_first_comes_first_also_when_its_agents_go_on() {
    let t = test();
    session(&t, "first", NeedsYou, None);
    t.clock.add(5 * MINUTE);
    session(&t, "second", NeedsYou, None);
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { session_id: "first".into(), agent: some("x"), call: some("c"), action: some("grep"), ..t.report(Some(Working), 0) });
    assert_eq!(NeedsYou, find(&t, "first").status_at(t.now()));
    assert_eq!("first", next(&t, &mut Productive::default()));
}

#[test]
fn an_agent_in_view_and_its_leader_are_one() {
    let t = test();
    let of = |id: &str, status, parent: Option<&str>| SessionReport {
        session_id: id.into(), t3_environment: some("e"), t3_thread: some(id), t3_parent: parent.map(Into::into), action: some("rm"), call: some("c"), ..t.report(Some(status), 0)
    };
    t.store.apply(&of("lead", Working, None));
    t.clock.add(20 * MINUTE);
    t.store.apply(&of("helper", NeedsYou, Some("lead")));
    t.clock.add(5 * MINUTE);
    let look = t.store.look();
    assert_eq!((NeedsYou, 1), (look.tables[0].status_at(t.now()), look.helpers.len()));
    let mode = Productive::default();
    assert_eq!(NextStep::Nobody, mode.next_step(Some(&look.helpers[0]), false, &look.tables, t.now()), "it is the same question");
    t.store.apply(&of("other", NeedsYou, Some("lead")));
    assert_eq!(NextStep::Later, mode.next_step(Some(&look.helpers[0]), false, &t.store.look().tables, t.now()));
}

#[test]
fn a_tip_that_begins_with_no() {
    let t = test();
    for (tip, wish) in [("No access to the test database.", true), ("No, all good.", false), ("no", false), ("No help needed", false), ("No problems here", false), ("None", false), ("Nothing.", false)] {
        session(&t, "a", Working, Some(tip));
        assert_eq!(wish, find(&t, "a").wish().is_some(), "{tip}");
    }
}

/// A person who clicks around, like in the app and on the page.
#[test]
fn next_step_always_does_what_its_colour_says() {
    let mut seed = 7u32;
    let mut any = |n: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % n
    };
    let (mut went, mut rested) = (0, 0);
    for _ in 0..60 {
        let t = test();
        let mut mode = Productive::default();
        let mut shown: Option<String> = None;
        for _ in 0..80 {
            t.clock.add(i64::from(any(50)) * SECOND);
            let (id, parent) = (format!("s{}", any(6)), any(6));
            let status = [Working, Working, NeedsYou, Finished, Idle][any(5) as usize];
            let is_agent = id == "s5" && parent > 0;
            t.store.apply(&SessionReport {
                session_id: id.clone(), t3_environment: some("e"), t3_thread: some(&id), t3_parent: is_agent.then(|| "s0".into()), action: some("rm"),
                task: (any(4) == 0).then(|| "More".into()), tip: (any(4) == 0).then(|| "Give me the key".into()), reply: status == NeedsYou && any(2) == 0,
                error: (status == NeedsYou && any(3) == 0).then(|| "Overloaded".into()), ended: any(12) == 0, ..t.report(Some(status), 0)
            });
            if any(6) == 0 {
                t.store.dismiss(&id);
            }
            let look = t.store.look();
            let find = |key: &str| look.tables.iter().chain(&look.sofa).chain(&look.helpers).find(|s| s.key() == key).cloned();
            let leave = |mode: &mut Productive, shown: &Option<String>| shown.as_deref().and_then(find).iter().for_each(|s| mode.left(s, false));
            shown = shown.filter(|key| find(key).is_some());
            if any(3) == 0 {
                leave(&mut mode, &shown);
                mode.stay();
                shown = Some(format!("s{}", any(6))).filter(|key| find(key).is_some());
            }
            let now = t.now();
            let session = shown.as_deref().and_then(find);
            let how = mode.next_step(session.as_deref(), false, &look.tables, now);
            assert_eq!(how, mode.next_step(session.as_deref(), false, &look.tables, now), "it does not flicker");
            rested += usize::from(how == NextStep::Later);
            if how == NextStep::Go && any(2) == 0 {
                leave(&mut mode, &shown);
                mode.step(shown.as_deref().unwrap_or_default());
                let to = mode.go(&look.tables, now);
                assert!(to.is_some() && to != shown, "green, from {shown:?} to {to:?}");
                went += 1;
                shown = to;
            }
        }
    }
    assert!(went > 100 && rested > 100, "{went} {rested}");
}

#[test]
fn nobody_is_sent_to_a_ghost() {
    let t = test();
    let mut mode = Productive::default();
    session(&t, "a", Working, None);
    let error = SessionReport { session_id: "a".into(), error: some("API Error: 529 Overloaded"), rank: 2, ..t.report(Some(NeedsYou), 0) };
    t.store.apply(&error);
    t.store.apply(&SessionReport { beat: true, happened_at: Some(t.now()), ..error });
    assert_eq!((Failed, "a"), (find(&t, "a").status_at(t.now()), &*next(&t, &mut mode)));
    assert_eq!("The connection broke. Resume it.", find(&t, "a").advice(t.now()));
    // Its computer is off now, so nobody can resume it.
    t.pass(3 * MINUTE);
    let ghost = find(&t, "a");
    assert_eq!((Gone, ""), (ghost.status_at(t.now()), &*next(&t, &mut mode)));
    assert_eq!(NextStep::Nobody, mode.next_step(None, false, &t.store.look().tables, t.now()));
    assert_eq!("It is not connected. Go on in its chat, or press ×.", ghost.advice(t.now()));
}

/// Two who are looked at for long and get no help are not always before the others.
#[test]
fn everybody_gets_a_turn_however_long_the_person_looks() {
    let t = test();
    session(&t, "ask", NeedsYou, None);
    session(&t, "ask2", NeedsYou, None);
    session(&t, "wish", Working, Some("Give me the login"));
    session(&t, "done", Finished, None);
    let (mut mode, mut seen, mut from) = (Productive::default(), Vec::new(), String::new());
    let all = t.store.look().tables;
    for _ in 0..12 {
        mode.step(&from);
        from = mode.go(&all, t.now()).unwrap();
        t.clock.add(3 * MINUTE);
        let session = all.iter().find(|s| s.key() == from).unwrap();
        seen.push(session.session_id.clone());
        mode.left(session, false);
        assert_eq!(NextStep::Go, mode.next_step(None, false, &all, t.now()));
    }
    assert_eq!(["ask", "ask2", "wish", "done", "ask", "ask2", "wish", "ask"], seen[..8]);
}

#[test]
fn an_answer_counts_also_when_it_arrives_or_fails_later() {
    let t = test();
    let mut mode = Productive::default();
    session(&t, "wish", Working, Some("Give me the login"));
    leave(&t, &mut mode, "wish");
    let all = t.store.look().tables;
    let how = |mode: &Productive| mode.next_step(None, false, &all, t.now());
    assert_eq!(NextStep::Go, how(&mode));
    mode.answers(|_, _| true);
    assert_eq!(NextStep::Later, how(&mode), "it has its answer now");
    mode.answers(|_, was| !was);
    assert_eq!(NextStep::Go, how(&mode), "the answer did not arrive");
    // Nothing happened after the answer.
    mode.answers(|_, _| true);
    t.clock.add(3 * MINUTE);
    assert_eq!(NextStep::Go, how(&mode));
}

const PICK_UP: &str = "Go on where you stopped. First check what is already done.";

/// What its card offers to send.
fn offer(t: &Test) -> Option<String> {
    let one = t.only();
    one.worry(t.now()).map(|w| w.say.clone())
}

fn stop(t: &Test, error: &str) {
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { error: some(error), activity: some("Stopped"), ..t.report(Some(NeedsYou), 0) });
}

#[test]
fn whoever_was_stopped_can_pick_up_where_it_was() {
    let t = test();
    session(&t, "s1", Working, None);
    assert_eq!(None, offer(&t));
    // What the teacher saw before the stop does not come back.
    let old = Worry { head: "It is off track".into(), say: "Stop.".into(), task_sent_at: t.only().task_sent_at, ..Worry::default() };
    assert!(t.store.set_worry("s1", Some(old.clone())) && t.store.set_idea("s1", Some(old)));
    assert_eq!(some("Stop."), offer(&t));
    stop(&t, "API Error: 529 Overloaded.");
    assert_eq!((Failed, some(PICK_UP)), (t.status(), offer(&t)));
    assert!(t.only().idea(t.now()).is_none() && t.only().insight(t.now()).is_some_and(|i| i.head == "It can go on"));
    // "Send to Claude" ends the offer at once, and its words are no new task.
    assert!(t.store.end_worry("s1") && !t.store.end_worry("s1"));
    assert_eq!(None, offer(&t));
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { task: some(PICK_UP), ..t.report(Some(Working), 0) });
    assert_eq!((Working, "Fix it", None), (t.status(), &*t.only().task, offer(&t)));
    // Stopped once more, it is offered again. "No need" holds, also after a restart.
    stop(&t, "API Error: Connection error.");
    assert_eq!(some(PICK_UP), offer(&t));
    assert!(t.store.end_worry("s1"));
    let again = t.another();
    again.load(&t.store.save());
    assert!(again.snapshot()[0].worry(t.now()).is_none());
}

#[test]
fn a_limit_has_to_reset_first() {
    let t = test();
    session(&t, "s1", Working, None);
    stop(&t, "You've hit your session limit \u{b7} resets 2:30pm (UTC)");
    t.clock.set(NOON + 150 * MINUTE - SECOND);
    assert_eq!((None, "Its limit is used up. Resume it when it resets."), (offer(&t), &*t.only().advice(t.now())));
    t.clock.add(SECOND);
    assert_eq!((some(PICK_UP), "Its limit has reset. Resume it."), (offer(&t), &*t.only().advice(t.now())));
    // Without a time, nobody knows. And some errors need the person.
    for error in ["rate limit", "API Error: 401 Unauthorized", "Prompt is too long", "Credit balance is too low"] {
        stop(&t, error);
        t.clock.add(20 * HOUR);
        assert_eq!((Failed, None), (t.status(), offer(&t)), "{error}");
    }
}

#[test]
fn nobody_is_told_to_go_on_while_something_runs() {
    // Its computer slept: nothing runs, and nothing came for long.
    let t = test();
    session(&t, "s1", Working, None);
    t.clock.add(HOUR);
    assert_eq!((Quiet, None), (t.status(), offer(&t)));
    t.clock.add(SECOND);
    assert_eq!(some(PICK_UP), offer(&t));
    let silent = |change: fn(&mut SessionReport)| {
        let t = test();
        session(&t, "s1", Working, None);
        t.clock.add(SECOND);
        let mut report = t.report(Some(Working), 0);
        change(&mut report);
        t.store.apply(&report);
        t.clock.add(2 * HOUR);
        offer(&t)
    };
    assert_eq!(some(PICK_UP), silent(|_| {}));
    assert_eq!(None, silent(|r| r.action = some("cargo test")), "a long command");
    assert_eq!(None, silent(|r| r.waits = true), "a command in the background");
    assert_eq!(None, silent(|r| r.activity = some("Waiting for a workflow")));
    assert_eq!(None, silent(|r| r.status = Some(NeedsYou)), "a question");
    assert_eq!(None, silent(|r| r.status = Some(Finished)));
    assert_eq!(None, silent(|r| r.tip = some("Give me the password.")));
}

#[test]
fn a_tip_does_not_hide_that_it_is_stuck() {
    let t = test();
    session(&t, "s1", Working, None);
    let idea = Worry { head: "The old export is unchecked".into(), say: "Run it.".into(), task_sent_at: t.only().task_sent_at, ..Worry::default() };
    assert!(t.store.set_idea("s1", Some(idea)));
    assert_eq!("The old export is unchecked. Copy my message.", t.only().advice(t.now()));
    for _ in 0..4 {
        t.clock.add(SECOND);
        let trouble = Trouble::of_failed_step("cargo test", "Exit code 1\ntest result: FAILED. 3 passed; 1 failed");
        t.store.apply(&SessionReport { action: some("cargo test"), action_done: true, call: some(&t.now().to_string()), trouble, ..t.report(Some(Working), 0) });
    }
    assert!(t.only().idea(t.now()).is_some() && t.only().insight(t.now()).is_some_and(|i| i.mood == Mood::Stuck));
    let advice = t.only().advice(t.now());
    assert!(advice.contains("Send it \"No shortcuts\"."), "{advice}");
}
