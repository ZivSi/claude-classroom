//! Which message helps a session, and when none is offered.

use crate::*;
use classroom_core::Trouble;
use SessionStatus::*;

fn step(t: &Test, action: &str, trouble: Option<&str>) {
    t.clock.add(SECOND);
    let trouble = trouble.map(|kind| Trouble { kind: kind.into(), ..Default::default() });
    t.store.apply(&SessionReport { action: some(action), action_done: true, trouble, ..t.report(Some(Working), 0) });
}

fn start() -> Test {
    let t = test();
    t.store.apply(&SessionReport { task: some("Fix it"), ..t.report(Some(Working), 0) });
    t
}

fn finish(t: &Test) {
    t.clock.add(SECOND);
    t.apply(Some(Finished), 0);
}

fn first(t: &Test) -> &'static str {
    t.only().boosts(t.now()).first.map_or("", |b| b.id)
}

#[test]
fn nobody_who_does_well_gets_one_first() {
    let t = start();
    step(&t, "edit a.rs", None);
    assert_eq!("", first(&t));
    assert!(t.only().boosts(t.now()).more.len() > 5, "but the person can choose one");
    step(&t, "npm test", None);
    finish(&t);
    assert_eq!("", first(&t), "it has tested its work, and checking again would only cost time");
}

#[test]
fn what_failed_decides() {
    for (kind, id) in [("tests", "cause"), ("build", "rethink"), ("login", ""), ("gitRepo", ""), ("network", ""), ("internet", "offline"), ("package", "offline"), ("file", "look"), ("edit", "look"), ("time", "wait"), ("program", "")] {
        let t = start();
        for _ in 0..4 {
            step(&t, "npm run x", Some(kind));
        }
        assert_eq!(id, first(&t), "{kind}");
        assert_eq!(!id.is_empty(), t.only().advice(t.now()).contains("end it \""), "{kind}");
    }
}

#[test]
fn the_teacher_names_the_boost_of_the_card() {
    let t = start();
    for _ in 0..4 {
        step(&t, "curl x", Some("internet"));
    }
    assert_eq!("Can't reach a server. Send it \"Use what's here\".", t.only().advice(t.now()));
}

#[test]
fn a_step_that_hangs_needs_no_words() {
    let t = start();
    for _ in 0..4 {
        step(&t, "npm test", Some("tests"));
    }
    t.store.apply(&SessionReport { action: some("npm test"), ..t.report(Some(Working), 1000) });
    assert_eq!("cause", first(&t));
    t.clock.add(16 * MINUTE);
    t.store.apply(&t.beat());
    assert!(t.only().insight(t.now()).is_some_and(|i| i.head == "One step takes very long") && first(&t).is_empty());
}

#[test]
fn whoever_has_finished_gets_no_boost_but_says_why_it_is_done() {
    let t = start();
    step(&t, "edit a.rs", None);
    assert!(t.only().why_it_is_done(t.now()).is_none(), "it still works");
    finish(&t);
    let one = t.only();
    assert_eq!((classroom_core::Boosts::default(), "It ran no tests. Ask it to test its work.".to_owned()), (one.boosts(t.now()), one.advice(t.now())));
    assert_eq!(Some("It ran no tests after its last change."), one.why_it_is_done(t.now()).as_deref());
    let t = start();
    step(&t, "edit a.rs", None);
    step(&t, "npm test", None);
    finish(&t);
    assert_eq!(Some("It ran a test or a build after its last change."), t.only().why_it_is_done(t.now()).as_deref());
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { said: some("Done."), proof: some("All 3 tests pass."), ..t.report(Some(Finished), 0) });
    assert_eq!(Some("All 3 tests pass."), t.only().why_it_is_done(t.now()).as_deref(), "its own words count more");
    t.clock.add(HOUR);
    assert_eq!(Some("All 3 tests pass."), t.only().why_it_is_done(t.now()).as_deref(), "also later");
    t.store.apply(&SessionReport { task: some("Now the other one"), ..t.report(Some(Working), 0) });
    assert!(t.only().proof.is_empty() && t.only().why_it_is_done(t.now()).is_none());
}

#[test]
fn a_question_and_a_wish_come_before_all_boosts() {
    let t = start();
    for _ in 0..4 {
        step(&t, "npm test", Some("tests"));
    }
    t.store.apply(&SessionReport { tip: some("Give me the login"), ..t.report(Some(Working), 0) });
    assert_eq!("", first(&t));
    t.apply(Some(NeedsYou), 0);
    assert_eq!(classroom_core::Boosts::default(), t.only().boosts(t.now()));
}

#[test]
fn both_programs_explain_the_suggestions_alike() {
    let page = include_str!("../../../../plugin/page/index.html");
    for words in classroom_core::ABOUT_SUGGESTIONS {
        assert!(page.contains(&format!("<p>{words}</p>")), "{words}");
    }
    for b in classroom_core::SHOWN {
        assert!(page.contains(&format!("<div class=\"boost\"><b>{}</b><p>{}</p><small>{}</small></div>", b.name, b.why, b.from)), "{}", b.name);
    }
}

#[test]
fn a_boost_is_no_new_task() {
    let t = start();
    for _ in 0..4 {
        step(&t, "npm test", Some("tests"));
    }
    let boost = t.only().boosts(t.now()).first.unwrap();
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { task: some(boost.text), ..t.report(Some(Working), 0) });
    assert_eq!(("Fix it", ""), (&*t.only().task, first(&t)), "it starts anew with the same task");
    // Several at once, as much of them as the reporter tells.
    let several = classroom_core::Boosts::text(&t.only().boosts(t.now()).more);
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { task: some(classroom_core::text::head(&several, 300)), ..t.report(Some(Working), 0) });
    assert_eq!("Fix it", t.only().task);
}

#[test]
fn next_step_leads_to_one_who_would_work_better_only_once() {
    let t = start();
    t.store.apply(&SessionReport { context: Some(190_000), context_size: Some(200_000), ..t.report(Some(Working), 0) });
    step(&t, "edit a.rs", None);
    assert_eq!("notes", first(&t));
    let (all, mut mode) = (t.store.snapshot(), Productive::default());
    assert_eq!(NextStep::Go, mode.next_step(None, false, &all, t.now()));
    assert!(mode.nobody(&all, t.now()).starts_with("Somebody could work better."));
    assert!(mode.go(&all, t.now()).is_some());
    mode.left(&all[0], false);
    assert_ne!(NextStep::Go, mode.next_step(None, false, &all, t.now()));
    t.clock.add(10 * MINUTE);
    assert!(mode.next(&all, t.now()).is_none());
}

#[test]
fn agents_can_always_be_fanned_out() {
    let t = start();
    let fan_out = |t: &Test| {
        let boosts = t.only().boosts(t.now());
        let first = boosts.all().nth(boosts.fits).unwrap();
        assert_eq!(("fan-out", "Fan out agents"), (first.id, first.name), "the first of the others");
        assert_eq!(1, boosts.all().filter(|b| !b.color.is_empty()).count(), "only that one has a colour of its own");
    };
    fan_out(&t);
    for _ in 0..4 {
        step(&t, "npm test", Some("tests"));
    }
    fan_out(&t);
}

#[test]
fn several_go_out_as_one_message() {
    let t = start();
    t.store.apply(&SessionReport { context: Some(190_000), context_size: Some(200_000), ..t.report(Some(Working), 0) });
    step(&t, "edit a.rs", None);
    let boosts = t.only().boosts(t.now());
    let ids = |picked: Option<&[&str]>| boosts.chosen(picked).iter().map(|b| b.id).collect::<Vec<_>>();
    assert_eq!(vec!["notes"], ids(None), "the one that fits best, until the person chooses");
    assert_eq!(vec!["notes", "fan-out"], boosts.turned(None, "fan-out"), "it is picked too");
    assert_eq!(vec!["notes", "fan-out", "list"], ids(Some(&["list", "fan-out", "notes"])), "always in the order of the list");
    assert!(boosts.turned(None, "notes").is_empty() && ids(Some(&[])).is_empty(), "nothing is chosen, and that stays");
    assert_eq!(vec!["notes"], ids(Some(&["gone"])), "that one helps no more");
    let chosen = boosts.chosen(Some(&["fan-out", "notes"]));
    assert_eq!(format!("{}\n\n{}", chosen[0].text, chosen[1].text), classroom_core::Boosts::text(&chosen));
    assert!(classroom_core::Boosts::text(&boosts.all().collect::<Vec<_>>()).len() <= classroom_core::Prompt::MAX_TEXT);
}

/// A step that took so many seconds, with what a reporter says about it.
fn did(t: &Test, action: &str, seconds: i64, more: SessionReport) {
    t.clock.add(SECOND);
    let report = |more| SessionReport { action: some(action), call: some(action), ..more };
    t.store.apply(&report(t.report(Some(Working), 0)));
    t.clock.add(seconds * SECOND);
    let SessionReport { sent_at, machine, session_id, status, .. } = t.report(Some(Working), 0);
    t.store.apply(&report(SessionReport { sent_at, machine, session_id, status, action_done: true, ..more }));
}

fn looked(t: &Test, times: usize, seconds: i64) {
    (0..times).for_each(|i| did(t, &format!("read {i}.rs"), seconds, SessionReport { looks: true, ..Default::default() }));
}

fn edited(t: &Test) {
    did(t, "edit a.rs", 1, SessionReport::default());
}

/// `passed`: None if nobody can see it.
fn tested(t: &Test, action: &str, whole: bool, passed: Option<bool>, seconds: i64) {
    let trouble = (passed == Some(false)).then(|| Trouble { kind: "tests".into(), ..Default::default() });
    did(t, action, seconds, SessionReport { tests: Some(classroom_core::TestRun { whole, passed }), looks: true, trouble, ..Default::default() });
}

fn offers(t: &Test, id: &str) -> bool {
    t.only().boosts(t.now()).all().any(|b| b.id == id)
}

#[test]
fn whoever_only_looks_long_after_its_tests_passed_can_wrap_up() {
    let t = start();
    edited(&t);
    tested(&t, "npm test", true, Some(true), 20);
    looked(&t, 8, 40);
    assert_eq!("", first(&t), "a careful last look is fine");
    looked(&t, 1, 40);
    tested(&t, "npm test", true, Some(true), 20); // Once more, with nothing new in it
    assert_eq!("wrap-up", first(&t));
    assert_eq!("Its tests passed a while ago. Send it \"Wrap up\".", t.only().advice(t.now()));
    assert_eq!("10 steps since, all without a change.", t.only().insight(t.now()).unwrap().hint);
    // Also with a full memory, and after a restart of the app
    t.store.apply(&SessionReport { context: Some(190_000), context_size: Some(200_000), ..t.report(Some(Working), 0) });
    assert_eq!(("wrap-up", "Its tests passed a while ago. Send it \"Wrap up\"."), (first(&t), &*t.only().advice(t.now())));
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!(t.only().boosts(t.now()), other.snapshot()[0].boosts(t.now()));
    // It has the message, so it is not offered again for the same work.
    let text = t.only().boosts(t.now()).first.unwrap().text;
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { task: some(text), ..t.report(Some(Working), 0) });
    looked(&t, 12, 40);
    assert!(!offers(&t, "wrap-up") && t.only().task == "Fix it");
}

#[test]
fn nobody_is_told_to_wrap_up_in_the_middle_of_its_work() {
    let passed = || {
        let t = start();
        edited(&t);
        tested(&t, "npm test", true, Some(true), 20);
        t
    };
    let never = |t: &Test, why: &str| {
        looked(t, 14, 40);
        assert!(!offers(t, "wrap-up"), "{why}");
    };
    let t = start();
    never(&t, "it reads before its first change");
    tested(&t, "npm test", true, Some(true), 20);
    never(&t, "its first test run only shows how things are");
    let t = passed();
    looked(&t, 14, 1);
    assert!(!offers(&t, "wrap-up"), "all that took no minute");
    let t = passed();
    looked(&t, 3, 200);
    assert!(!offers(&t, "wrap-up"), "a few long steps");
    let t = passed();
    for _ in 0..4 {
        looked(&t, 6, 40);
        edited(&t);
        assert!(!offers(&t, "wrap-up"), "it still changes files");
    }
    never(&t, "the last change is not tested");
    let t = passed();
    did(&t, "python", 1, SessionReport::default());
    never(&t, "that could have changed a file");
    let t = passed();
    let trouble = Some(Trouble { kind: "build".into(), ..Default::default() });
    did(&t, "cargo build", 1, SessionReport { looks: true, trouble, ..Default::default() });
    never(&t, "something has to be repaired");
    let t = passed();
    t.store.apply(&SessionReport { agent: some("x"), action: some("edit b.rs"), action_done: true, ..t.report(Some(Working), 1) });
    never(&t, "an agent of it has changed something");
    // A part of the tests passes, but all of them have failed.
    let t = start();
    edited(&t);
    tested(&t, "cargo test", true, Some(false), 20);
    tested(&t, "cargo test parser", false, Some(true), 5);
    never(&t, "the others can still fail");
    let t = start();
    edited(&t);
    tested(&t, "npm test · grep", true, None, 20);
    never(&t, "nobody saw how it went");
    // Its own list says that more comes.
    let t = passed();
    let step = |words: &str, state| TodoStep { words: words.into(), state: Some(state), ..Default::default() };
    let steps = vec![step("Fix the parser", StepState::Done), step("Read the shop", StepState::Now), step("Fix the shop", StepState::Next)];
    t.store.apply(&SessionReport { todo: Some(Todo { all: true, steps, ..Default::default() }), ..t.report(Some(Working), 1) });
    never(&t, "it reads for the next part");
}

#[test]
fn slow_runs_of_all_tests_that_repeat() {
    let t = start();
    tested(&t, "cargo test", true, Some(true), 240);
    edited(&t);
    assert!(!offers(&t, "needed-tests"), "how things were before");
    tested(&t, "cargo test", true, Some(false), 240);
    edited(&t);
    assert!(!offers(&t, "needed-tests"), "once is right");
    tested(&t, "cargo test", true, Some(true), 240);
    looked(&t, 3, 1);
    assert!(!offers(&t, "needed-tests"), "it can be the last time");
    edited(&t);
    assert_eq!("needed-tests", first(&t));
    assert_eq!("It runs all tests each time. Send it \"Only needed tests\".", t.only().advice(t.now()));
    assert_eq!("4 min each time.", t.only().insight(t.now()).unwrap().hint);
    // It does so by itself now.
    tested(&t, "cargo test parser", false, Some(true), 70);
    edited(&t);
    assert!(!offers(&t, "needed-tests"));
    tested(&t, "cargo test", true, Some(true), 240);
    assert!(!offers(&t, "needed-tests"), "all of them once at the end");
}

#[test]
fn tests_that_are_quick_or_few_need_no_words() {
    for (whole, seconds, why) in [(true, 40, "quick"), (false, 200, "only some"), (true, 5 * 3600, "the computer slept")] {
        let t = start();
        for _ in 0..5 {
            edited(&t);
            tested(&t, "cargo test", whole, Some(true), seconds);
        }
        edited(&t);
        assert!(!offers(&t, "needed-tests"), "{why}");
    }
    // The tests are quick, but the person was not.
    let t = start();
    for _ in 0..3 {
        edited(&t);
        t.clock.add(SECOND);
        let test = || SessionReport { action: some("cargo test"), call: some("c"), ..t.report(Some(Working), 0) };
        t.store.apply(&test());
        t.store.apply(&SessionReport { status: Some(NeedsYou), rank: 1, ..test() });
        t.clock.add(5 * MINUTE);
        t.store.apply(&SessionReport { action_done: true, tests: Some(classroom_core::TestRun { whole: true, passed: Some(true) }), ..test() });
    }
    edited(&t);
    assert!(!offers(&t, "needed-tests"));
}

#[test]
fn both_have_a_colour_of_their_own_only_while_they_fit() {
    let t = start();
    edited(&t);
    tested(&t, "npm test", true, Some(true), 20);
    looked(&t, 12, 40);
    let boosts = t.only().boosts(t.now());
    let colors: Vec<_> = boosts.all().map(|b| b.color).filter(|c| !c.is_empty()).collect();
    assert!(colors.len() == 2 && colors[0] != colors[1], "{colors:?}");
    assert!(boosts.all().filter(|b| b.id == "wrap-up").count() == 1 && !offers(&t, "needed-tests"));
    assert_eq!(classroom_core::Boosts::default(), { finish(&t); t.only().boosts(t.now()) });
}
