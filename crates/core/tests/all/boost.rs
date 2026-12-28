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
    for (kind, id) in [("tests", "cause"), ("build", "rethink"), ("login", ""), ("gitRepo", ""), ("network", "offline"), ("package", "offline"), ("file", ""), ("edit", "rethink")] {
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
        step(&t, "curl x", Some("network"));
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
fn a_finished_one_proves_its_work_or_gets_fresh_eyes() {
    let t = start();
    for file in ["a.rs", "b.rs", "c.rs", "d.rs"] {
        step(&t, &format!("edit {file}"), None);
    }
    finish(&t);
    assert_eq!("test", first(&t));
    assert_eq!("It ran no tests. Send it \"Prove it works\".", t.only().advice(t.now()));
    step(&t, "npm test", None);
    let t = start();
    for file in ["a.rs", "b.rs", "c.rs", "d.rs"] {
        step(&t, &format!("edit {file}"), None);
    }
    step(&t, "npm test", None);
    finish(&t);
    assert_eq!("review", first(&t));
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
fn an_untested_one_with_a_full_memory_is_told_the_right_reason() {
    let t = start();
    t.store.apply(&SessionReport { context: Some(190_000), context_size: Some(200_000), ..t.report(Some(Working), 0) });
    step(&t, "edit a.rs", None);
    finish(&t);
    assert_eq!("It ran no tests. Send it \"Prove it works\".", t.only().advice(t.now()));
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
        let first = boosts.more.first().unwrap();
        assert_eq!(("fan-out", "Fan out agents"), (first.id, first.name), "the first of the others");
        assert_eq!(1, boosts.all().filter(|b| !b.color.is_empty()).count(), "only that one has a colour of its own");
    };
    fan_out(&t);
    for _ in 0..4 {
        step(&t, "npm test", Some("tests"));
    }
    fan_out(&t);
    finish(&t);
    fan_out(&t);
}

#[test]
fn several_go_out_as_one_message() {
    let t = start();
    t.store.apply(&SessionReport { context: Some(190_000), context_size: Some(200_000), ..t.report(Some(Working), 0) });
    step(&t, "edit a.rs", None);
    finish(&t);
    let boosts = t.only().boosts(t.now());
    let ids = |picked: Option<&[&str]>| boosts.chosen(picked).iter().map(|b| b.id).collect::<Vec<_>>();
    assert_eq!(vec!["test"], ids(None), "the one that fits best, until the person chooses");
    assert_eq!(vec!["test", "fan-out"], boosts.turned(None, "fan-out"), "it is picked too");
    assert_eq!(vec!["test", "fan-out", "list"], ids(Some(&["list", "fan-out", "test"])), "always in the order of the list");
    assert!(boosts.turned(None, "test").is_empty() && ids(Some(&[])).is_empty(), "nothing is chosen, and that stays");
    assert_eq!(vec!["test"], ids(Some(&["steps"])), "that one helps no more");
    assert_eq!(vec!["compact"], boosts.turned(Some(&["test", "list"]), "compact"), "a command goes out alone");
    assert_eq!(vec!["list"], boosts.turned(Some(&["compact"]), "list"));
    let chosen = boosts.chosen(Some(&["fan-out", "test"]));
    assert_eq!(format!("{}\n\n{}", chosen[0].text, chosen[1].text), classroom_core::Boosts::text(&chosen));
    assert!(classroom_core::Boosts::text(&boosts.all().collect::<Vec<_>>()).len() <= classroom_core::Prompt::MAX_TEXT);
}
