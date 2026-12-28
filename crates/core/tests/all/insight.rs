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
    t.only().insight(t.now()).map_or(String::new(), |i| format!("{} / {}", i.head, i.hint))
}

fn mood(t: &Test) -> Mood {
    t.only().insight(t.now()).unwrap().mood
}

const NO_REPO: &str = "Exit code 128\nfatal: not a git repository (or any of the parent directories): .git";
const RED: Option<&str> = Some("Exit code 1\n Tests failed: 2");

#[test]
fn a_session_that_does_not_find_the_repository() {
    let t = test();
    prompt(&t);
    assert_eq!("", words(&t), "nothing to tell yet");
    step(&t, "git status", Some(NO_REPO));
    assert_eq!("Going well / 1 step so far", words(&t), "once is nothing");
    step(&t, "cd · sleep · git status", Some(NO_REPO));
    assert_eq!((Mood::Stuck, "Can't find the git project / Tell it which folder to use."), (mood(&t), &*words(&t)));
    // The same after a restart of the app
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!(t.only().insight(t.now()), other.snapshot()[0].insight(t.now()));
    step(&t, "cd · ls", None);
    assert_eq!(Mood::Stuck, mood(&t), "looking around proves nothing");
    // It found it.
    step(&t, "git diff · sleep", None);
    assert_eq!((Mood::Good, "Problem solved / After 2 failed tries."), (mood(&t), &*words(&t)));
    assert_eq!(vec![false, false, true, true], t.only().insight(t.now()).unwrap().steps);
    prompt(&t);
    assert_eq!("", words(&t), "a new task starts afresh");
}

#[test]
fn it_ends_well_or_not() {
    let t = test();
    prompt(&t);
    step(&t, "read a.rs", None);
    step(&t, "edit a.rs", None);
    step(&t, "write b.rs", None);
    assert_eq!("Going well / 2 files changed", words(&t));
    t.apply(Some(Finished), 10);
    assert_eq!("Done / 2 files changed", words(&t));
    // Late news of the same turn does not start a new one.
    t.store.apply(&SessionReport { action: some("ls"), action_done: true, ..t.report(Some(Working), 5) });
    assert_eq!("Done / 2 files changed", words(&t));
    prompt(&t);
    step(&t, "npm test", RED);
    for _ in 0..8 {
        step(&t, "read a.rs", None);
    }
    t.apply(Some(Finished), 10);
    assert_eq!((Mood::Stuck, "Stopped with a problem / The tests fail."), (mood(&t), &*words(&t)));
}

#[test]
fn tests_that_fail_are_part_of_the_work() {
    let t = test();
    prompt(&t);
    for _ in 0..2 {
        step(&t, "cargo test", RED);
        step(&t, "edit a.rs", None);
    }
    assert_eq!(Mood::Good, mood(&t));
    // Only the exit code of "head" counts here.
    step(&t, "cargo test · head", None);
    t.apply(Some(Finished), 0);
    assert_eq!(Mood::Stuck, mood(&t));
    prompt(&t);
    step(&t, "cargo test", RED);
    step(&t, "cargo test · tail", None);
    t.apply(Some(Finished), 0);
    assert_eq!(Mood::Good, mood(&t));
    prompt(&t);
    step(&t, "cargo test", RED);
    step(&t, "npx jest test", None);
    t.apply(Some(Finished), 0);
    assert_eq!("Done / 2 steps", words(&t));
}

#[test]
fn circles_long_steps_and_waiting() {
    let t = test();
    prompt(&t);
    for _ in 0..6 {
        step(&t, "edit Board.cs", None);
    }
    assert_eq!(Mood::Good, mood(&t), "many small edits are fine");
    step(&t, "dotnet test", RED);
    assert_eq!("Keeps changing one file / Board.cs, 6 times.", words(&t));
    prompt(&t);
    for _ in 0..4 {
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { action: some("npm run"), action_done: true, call: some("same"), ..t.report(Some(Working), 0) });
    }
    assert_eq!((Mood::Calm, "Repeats the same step / 4 times in a row."), (mood(&t), &*words(&t)));
    prompt(&t);
    t.store.apply(&SessionReport { action: some("cargo build"), ..t.report(Some(Working), 1) });
    t.clock.add(4 * MINUTE);
    assert_eq!((Mood::Calm, "One step takes long / cargo build, 4 min already."), (mood(&t), &*words(&t)));
    t.apply(Some(NeedsYou), 0);
    t.clock.add(5 * MINUTE);
    assert_eq!("Waiting for you / For 5 min.", words(&t));
    for (waited, text) in [(59 * MINUTE, "59 min"), (HOUR, "1 h"), (24 * HOUR - 1, "23 h"), (24 * HOUR, "1 day"), (48 * HOUR, "2 days")] {
        let look = t.only().insight(t.now() - 5 * MINUTE + waited).unwrap();
        assert_eq!(format!("For {text}."), look.hint);
    }
}

#[test]
fn agents_and_repeats_do_not_count() {
    let t = test();
    prompt(&t);
    let bad = || SessionReport { action: some("git status"), action_done: true, trouble: Trouble::of_failure(NO_REPO), ..t.report(Some(Working), 1) };
    t.store.apply(&SessionReport { agent: some("x"), ..bad() });
    t.store.apply(&SessionReport { beat: true, happened_at: Some(t.now() - SECOND), ..bad() });
    assert_eq!("", words(&t));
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
    assert_eq!("Reading up first / Nothing changed yet.", words(&t));
    for _ in 0..9 {
        step(&t, "npm test", None);
    }
    assert_eq!("Going well / 18 steps so far", words(&t));
}

#[test]
fn what_a_step_shows_depends_on_the_step() {
    assert_eq!(None, Trouble::of_good_step("curl", "HTTP/1.1 401 Unauthorized"));
    assert_eq!(None, Trouble::of_good_step("cat", NO_REPO));
    assert!(Trouble::of_good_step("git log · head", NO_REPO).is_some());
    assert_eq!(None, Trouble::of_failed_step("cd · grep", "Exit code 1"));
    assert_eq!(Some(Trouble::default()), Trouble::of_failed_step("cargo test", "Exit code 101"));
}
