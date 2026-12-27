//! What the card says about how it goes.

use crate::*;
use SessionStatus::*;

/// One step that has just ended.
fn step(t: &Test, action: &str, said: Option<&str>) {
    t.clock.add(SECOND);
    let trouble = said.and_then(Trouble::of_failure);
    t.store.apply(&SessionReport { action: some(action), action_done: true, call: some(&format!("{action}{}", t.now())), trouble, ..t.report(Some(Working), 0) });
}

fn prompt(t: &Test) {
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { task: some("Fix it"), ..t.report(Some(Working), 0) });
}

fn words(t: &Test) -> String {
    t.only().insight(t.now()).map_or(String::new(), |i| i.words)
}

fn mood(t: &Test) -> Mood {
    t.only().insight(t.now()).unwrap().mood
}

const NO_REPO: &str = "Exit code 128\nfatal: not a git repository (or any of the parent directories): .git";

#[test]
fn a_session_that_does_not_find_the_repository() {
    let t = test();
    prompt(&t);
    assert_eq!("Just getting started.", words(&t));
    step(&t, "git status", Some(NO_REPO));
    assert_eq!((Mood::Calm, "Struggled a little to find the git repository, and goes on."), (mood(&t), &*words(&t)));
    step(&t, "git log", Some(NO_REPO));
    step(&t, "ls", None);
    step(&t, "git log", Some(NO_REPO));
    assert_eq!("Seems to struggle to find the git repository. It went wrong 3 times. Tell it which folder the project is in.", words(&t));
    // The same after a restart of the app
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!(t.only().insight(t.now()), other.snapshot()[0].insight(t.now()));
    step(&t, "cd · ls", None);
    assert_eq!(Mood::Stuck, mood(&t), "looking around proves nothing");
    // It found it.
    step(&t, "git status · sleep", None);
    assert_eq!((Mood::Good, "Struggled to find the git repository, but found a way."), (mood(&t), &*words(&t)));
    for _ in 0..6 {
        step(&t, "edit main.rs", None);
    }
    prompt(&t);
    assert_eq!("Just getting started.", words(&t), "a new task starts afresh");
}

#[test]
fn it_ends_well_or_not() {
    let t = test();
    prompt(&t);
    step(&t, "read a.rs", None);
    step(&t, "edit a.rs", None);
    step(&t, "write b.rs", None);
    assert_eq!("Going well: 3 steps, 2 files changed, no problems.", words(&t));
    t.apply(Some(Finished), 10);
    assert_eq!("Done after 3 steps, 2 files changed, no problems.", words(&t));
    // Late news of the same turn does not start a new one.
    t.store.apply(&SessionReport { action: some("ls"), action_done: true, ..t.report(Some(Working), 5) });
    assert_eq!("Done after 4 steps, 2 files changed, no problems.", words(&t));
    prompt(&t);
    for _ in 0..3 {
        step(&t, "npm test", Some("Exit code 1\n Tests failed: 2"));
    }
    t.apply(Some(Finished), 10);
    assert_eq!(Mood::Stuck, mood(&t));
    assert!(words(&t).contains("still struggled to get the tests to pass"));
}

#[test]
fn circles_long_steps_and_waiting() {
    let t = test();
    prompt(&t);
    for _ in 0..6 {
        step(&t, "edit Board.cs", None);
    }
    assert!(words(&t).starts_with("Keeps changing Board.cs: 6 times"));
    prompt(&t);
    for _ in 0..4 {
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { action: some("npm run"), action_done: true, call: some("same"), ..t.report(Some(Working), 0) });
    }
    assert!(words(&t).starts_with("Seems to go in circles: the same step 4 times"));
    prompt(&t);
    t.store.apply(&SessionReport { action: some("cargo build"), ..t.report(Some(Working), 1) });
    t.clock.add(4 * MINUTE);
    assert_eq!((Mood::Calm, "“cargo build” has been running for 4 min."), (mood(&t), &*words(&t)));
    t.apply(Some(NeedsYou), 0);
    t.clock.add(5 * MINUTE);
    assert_eq!("It cannot go on without you. It has been waiting for 5 min.", words(&t));
}

#[test]
fn agents_and_repeats_do_not_count() {
    let t = test();
    prompt(&t);
    let bad = || SessionReport { action: some("git status"), action_done: true, trouble: Trouble::of_failure(NO_REPO), ..t.report(Some(Working), 1) };
    t.store.apply(&SessionReport { agent: some("x"), ..bad() });
    t.store.apply(&SessionReport { beat: true, happened_at: Some(t.now() - SECOND), ..bad() });
    assert_eq!("Just getting started.", words(&t));
}

#[test]
fn what_went_wrong() {
    for (said, kind, about) in [
        (NO_REPO, "gitRepo", ""),
        ("Exit code 127\nbash: line 1: jq: command not found", "program", "jq"),
        ("Exit code 127\nzsh: command not found: jq", "program", "jq"),
        ("'jq' is not recognized as an internal or external command", "program", "jq"),
        ("Exit code 1\nModuleNotFoundError: No module named 'yaml'", "package", "yaml"),
        ("Exit code 101\nerror[E0308]: mismatched types", "build", ""),
        ("Exit code 101\ntest result: FAILED. 3 passed; 1 failed", "tests", ""),
        ("CONFLICT (content): Merge conflict in a.rs", "conflict", ""),
        ("File does not exist.", "file", ""),
        ("Exit code 1\nfatal: Authentication failed for 'https://x'", "login", ""),
        ("Exit code 3\nI am İ odd ß \u{1F600}", "", ""),
    ] {
        assert_eq!(Some(Trouble { kind: kind.into(), about: about.into() }), Trouble::of_failure(said), "{said}");
    }
    // Only that nothing was found
    for nothing in ["", "Exit code 1", "Exit code 1\n"] {
        assert_eq!(None, Trouble::of_failure(nothing));
    }
    assert_eq!(None, Trouble::of_success("12 tests failed in the past"));
    assert_eq!("gitRepo", Trouble::of_success(NO_REPO).unwrap().kind);
    // Long and odd output, cut in the middle of characters
    for text in ["ß", "İ", "\u{1F600}", "command not found", "command not foundß"] {
        for n in [1, 3999, 4001, 9001] {
            let _ = Trouble::of_failure(&text.repeat(n));
        }
    }
}

#[test]
fn only_looking_around() {
    let t = test();
    prompt(&t);
    for _ in 0..9 {
        step(&t, "grep", None);
    }
    assert!(words(&t).starts_with("Still finding its way around: 9 looks"));
    for _ in 0..9 {
        step(&t, "npm test", None);
    }
    assert!(words(&t).starts_with("Going well: 18 steps"));
}
