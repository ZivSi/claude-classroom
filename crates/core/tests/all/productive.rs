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
    mode.left(t.store.snapshot().iter().find(|s| s.session_id == id).unwrap());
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
    assert!(mode.nobody(&t.store.snapshot(), t.now()).starts_with("You have seen everyone"));
    // It goes on only when asked to, and starts again when all were seen.
    let all = t.store.snapshot();
    assert_eq!((None, None), (mode.go(&all, t.now()), mode.go(&all, t.now())));
    mode.step(false, &all, t.now());
    assert_eq!(None, mode.go(&all, t.now()), "first it says that all were seen");
    let ask = all.iter().find(|s| s.session_id == "ask").unwrap().key().to_owned();
    let mut again = Productive::default();
    all.iter().for_each(|s| again.left(s));
    again.step(true, &all, t.now());
    assert_eq!((Some(ask), None), (again.go(&all, t.now()), again.go(&all, t.now())));
    // Who still waits comes back after a while, a finished one does not.
    t.clock.add(2 * MINUTE + SECOND);
    assert_eq!("ask", next(&t, &mut mode));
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
    assert_eq!("Give it what it asks for: Give me the login.", of("a"));
    session(&t, "a", Working, Some("Nothing, I'm good"));
    assert_eq!("It says that it needs nothing. Let it work.", of("a"));
    session(&t, "a", Working, None);
    let fine = of("a");
    t.clock.add(SECOND);
    assert_eq!(fine, of("a"), "it does not change its mind");
    session(&t, "a", NeedsYou, None);
    assert!(of("a").starts_with("It wants to use \"read a.rs\"."), "{}", of("a"));
    let ask = |action: &str| {
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { session_id: "a".into(), action: some(action), call: some(action), ..t.report(Some(NeedsYou), 0) });
        of("a")
    };
    assert!(ask("rm").starts_with("It wants to use \"rm\"."), "{}", of("a"));
    assert!(ask("plan").starts_with("Read its plan."));
    session(&t, "a", Finished, None);
    assert!(of("a").starts_with("It is done."));
    // Changes without a test, and with one
    let work = |action: &str| t.store.apply(&SessionReport { session_id: "a".into(), action: some(action), action_done: true, ..t.report(Some(Working), 0) });
    session(&t, "a", Working, None);
    work("edit a.rs");
    t.store.apply(&SessionReport { session_id: "a".into(), ..t.report(Some(Finished), 1) });
    assert!(of("a").contains("ran no tests"), "{}", of("a"));
    session(&t, "a", Working, None);
    work("edit a.rs");
    work("cargo test");
    t.store.apply(&SessionReport { session_id: "a".into(), ..t.report(Some(Finished), 1) });
    assert!(of("a").contains("save them in git"), "{}", of("a"));
}
