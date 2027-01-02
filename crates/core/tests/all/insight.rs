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
    assert_eq!(vec![Some("Git project missing"), Some("Git project missing"), None, None], t.only().insight(t.now()).unwrap().steps);
    prompt(&t);
    assert_eq!("", words(&t), "a new task starts afresh");
}

#[test]
fn the_files_that_it_changed() {
    let t = test();
    t.store.apply(&SessionReport { task: some("Fix it"), folder: some("/code/shop/"), ..t.report(Some(Working), 0) });
    let act = |action: &str, detail: Option<&str>, cwd: &str, trouble: Option<Trouble>| {
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { action: some(action), action_done: true, detail: detail.map(Into::into), cwd: some(cwd), trouble, ..t.report(Some(Working), 0) });
    };
    let found = || t.only().trail.changed();
    let changed = || found().map_or(String::new(), |(_, files, more)| files.iter().map(|f| &*f.0).chain([&*more].into_iter().filter(|m| !m.is_empty())).collect::<Vec<_>>().join("\n"));
    act("read a.rs", Some("Read: a.rs"), "/code/shop", None);
    act("edit a.rs", Some("Edit: a.rs"), "/code/shop", Trouble::of_failed_step("edit a.rs", ""));
    act("edit", Some("Edit: May I change a.rs?"), "/code/shop", None);
    assert_eq!(None, found(), "it only read, failed or asked");
    act("edit a.rs", Some("Edit: src/a.rs"), "/code/shop", None);
    act("write b.rs", Some("Write: b.rs"), "/code/shop/src/new", None);
    act("edit c.rs", Some("Edit: /code/shop/c.rs"), "/code/shop/src", None);
    act("edit d.rs", Some("Edit: /code/shopping/d.rs"), "/code/shop", None);
    act("notebookedit", Some("NotebookEdit: e.ipynb"), "/code/shop", None);
    act("edit f.rs", None, "/code/shop", None);
    act("edit g.rs", Some(&format!("Edit: {}/g.rs", "long".repeat(80))), "/code/shop", None);
    act("edit h.rs", Some("Edit: \u{202E}x/h.rs"), "/code/shop", None);
    assert_eq!("x/h.rs\n…/g.rs\nf.rs\ne.ipynb\n/code/shopping/d.rs\nc.rs\nsrc/new/b.rs\nsrc/a.rs", changed());
    act("edit a.rs", Some("Edit: a.rs"), "/code/shop/src", None);
    assert!(changed().starts_with("src/a.rs\nx/h.rs\n"), "the latest first, and each only once");
    assert_eq!([2, 1], [found().unwrap().1[0].1, found().unwrap().1[1].1], "how often");
    // The same after a restart of the app
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!(found(), other.snapshot()[0].trail.changed());
    act("edit i.rs", None, "/code/shop", None);
    assert!(changed().ends_with("\nc.rs\nand 1 more"));
    assert_eq!("9", found().unwrap().0);
    (0..50).for_each(|i| act(&format!("edit {i}.rs"), None, "/code/shop", None));
    assert!(changed().ends_with("\n42.rs\nand more"), "nobody knows how many");
    assert_eq!("30+", found().unwrap().0);
    prompt(&t);
    assert_eq!(None, found());
}

#[test]
fn a_failed_step_says_what_it_was() {
    let t = test();
    prompt(&t);
    let run = |call: &str, activity: &str, detail: Option<&str>, action: &str| {
        t.clock.add(SECOND);
        let of = || SessionReport { action: some(action), call: some(call), detail: detail.map(String::from), ..t.report(Some(Working), 0) };
        t.store.apply(&SessionReport { activity: some(activity), ..of() });
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { activity: some("Thinking"), action_done: true, trouble: Trouble::of_failure(RED.unwrap()), ..of() });
    };
    let did = || t.only().insight(t.now()).unwrap().did;
    run("a", "Bash: Test the\u{200B} page", Some("Bash: cargo test -p web"), "cd · cargo test · tail");
    run("b", "Bash: TOKEN=hunter2 npm test", Some("Bash: TOKEN=hunter2 npm test"), "npm test");
    run("c", "Bash: TOKEN=hunter2 npm test", None, "npm test");
    run("d", "Bash", None, "bash");
    step(&t, "read a.rs", None);
    assert_eq!(vec!["Test the page", "npm test", "npm test", "", ""], did());
    // The same after a restart, and nothing that could be a secret is kept.
    let (saved, other) = (t.store.save(), t.another());
    other.load(&saved);
    assert_eq!(did(), other.snapshot()[0].insight(t.now()).unwrap().did);
    assert!(!serde_json::to_string(&t.only().trail).unwrap().contains("hunter2"));
    // Only the latest, each of them short
    (0..20).for_each(|i| run(&format!("{i}"), &format!("Bash: {i} {}", "é\u{1F600}".repeat(99)), Some("Bash: x"), "x"));
    let all = did();
    assert!(all.len() == 8 && all.iter().all(|words| text::len(words) <= 40 && words.ends_with('…')), "{all:?}");
    assert!(all[7].starts_with("19 "));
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
    assert_eq!("", words(&t), "its status already says that it needs the person");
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
        ("Exit code 101\nerror: could not find `Cargo.toml` in `/home/me` or any parent directory", "folder", ""),
        ("npm error enoent Could not read package.json: Error: ENOENT: no such file or directory", "folder", ""),
        ("Exit code 101\nerror[E0432]: unresolved import `crate::net`", "build", ""),
        ("npm error network request to https://x failed, reason: getaddrinfo ENOTFOUND x", "internet", ""),
        ("Exit code 1\n1 failed, 30 passed in 0.41s", "tests", ""),
        ("Failed to establish a new connection: [Errno -3] Temporary failure in name resolution", "internet", ""),
        ("Exit code 4\nTo get started with GitHub CLI, please run:  gh auth login", "login", ""),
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
    let kind = |action: &str| Trouble::of_failed_step(action, "Exit code 1").map(|t| t.kind);
    for (action, expected) in [("cargo test", "tests"), ("cd · npm run build", "build"), ("edit a.rs", "edit"), ("git push", "push"), ("node x.js", "")] {
        assert_eq!(Some(expected), kind(action).as_deref(), "{action}");
        assert_eq!(Some(expected), Trouble::of_marked_step(action).map(|t| t.kind).as_deref(), "{action}");
    }
    assert!(["cat", "cd · grep", "ls", "diff"].iter().all(|action| Trouble::of_marked_step(action).is_none()), "what it shows can be about anything");
}

#[test]
fn a_search_without_a_result_is_no_trouble() {
    for (action, said) in [
        ("grep", "Exit code 1\n"), ("cd · ls · grep", "Exit code 1\na.rs\nb.rs"), ("npm ci · findstr", "Exit code 1\nadded 12 packages"), ("git diff", "Exit code 1\n-old\n+new"),
        ("cat · rg", "Exit code 1\nnotes.txt:4: permission denied\n    a syntax error here"), ("cd · which", "Exit code 1\n/usr/bin/git\nwhich: no deno in (/usr/bin)"),
        ("cat · node · which", "Exit code 2\nok\nwhich: no deno in (/usr/bin)\nwhich: no bun in (/usr/bin)"), ("ls · test", "Exit code 1\na.rs"), ("ls · where", "Exit code 1\na.rs"),
        ("get_screen", "PAUSED: the user took control of the PC. End your turn."), ("node x.js · type", "PAUSED: the user took control"),
    ] {
        assert_eq!(None, Trouble::of_failed_step(action, said), "{action}: {said}");
    }
    let kind = |action: &str, said: &str| Trouble::of_failed_step(action, said).map(|t| t.kind);
    for (action, said, expected) in [
        ("cd · grep", "Exit code 2\ngrep: a.rs: No such file or directory", "file"), ("ls", "Exit code 1\nls: nowhere: No such file or directory", "file"),
        ("grep", "Exit code 2\ngrep: Unmatched [, [^, [:, [., or [=", ""), ("cat · sed", "Exit code 1\nsed: -e expression #1, char 3: unknown command", ""),
        ("cargo test · grep", "Exit code 1\ntest result: FAILED. 3 passed; 1 failed", "tests"), ("node · grep", "Exit code 1\nError: no answer", ""),
        ("cd · cat · head", "Exit code 1\nTraceback (most recent call last):\n  File \"a.py\"\nKeyError: 'x'", ""), ("cat · ls", "Exit code 1\n/usr/bin/bash: line 3: jq: command not found", "program"),
        ("grep · node", "Exit code 1\nno answer", ""), ("which", "Exit code 127\nbash: which: command not found", "program"), ("click", "The window is gone. PAUSED: the user took control", ""),
    ] {
        assert_eq!(Some(expected), kind(action, said).as_deref(), "{action}: {said}");
    }
    let t = test();
    prompt(&t);
    for _ in 0..6 {
        t.clock.add(SECOND);
        let trouble = Trouble::of_failed_step("cd · grep", "Exit code 1\na.rs");
        t.store.apply(&SessionReport { action: some("cd · grep"), action_done: true, call: some(&t.now().to_string()), trouble, ..t.report(Some(Working), 0) });
    }
    assert_eq!("Going well / 6 steps so far", words(&t));
    // Long and odd output
    let start = std::time::Instant::now();
    for text in ["ß", "a:", "which: no x\n", "\n", "grep: \u{1F600}\n", "error", "\u{0}:\u{200B}"] {
        for action in ["grep", "cd · cat · ls", "node · grep", "", " · "] {
            let _ = Trouble::of_failed_step(action, &format!("Exit code 1\n{}", text.repeat(100_000)));
        }
    }
    assert!(start.elapsed().as_secs() < 20);
}

fn says(t: &Test, said: &str) {
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { said: some(said), doubt: doubt(said), if_working: true, status: None, ..t.report(None, 0) });
}

#[test]
fn whoever_guesses_or_does_not_understand_says_so_itself() {
    let boosts = |t: &Test| { let b = t.only().boosts(t.now()); b.all().take(b.fits).map(|b| b.id).collect::<Vec<_>>() };
    let t = test();
    prompt(&t);
    step(&t, "read a.rs", None);
    says(&t, "This is probably the cache.");
    assert_eq!("Going well / 1 step so far", words(&t), "one small word is nothing");
    says(&t, "I'll assume that the port is 8080.");
    assert_eq!((Mood::Stuck, "It guesses / It wrote \"i'll assume\"."), (mood(&t), &*words(&t)));
    assert_eq!(vec!["look", "ask"], boosts(&t));
    assert_eq!("It guesses. Send it \"Look, don't guess\".", t.only().advice(t.now()));
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!(t.only().insight(t.now()), other.snapshot()[0].insight(t.now()));
    says(&t, "Found it: the port stands in config.toml.");
    assert_eq!("Going well / 1 step so far", words(&t), "now it knows");
    says(&t, "It is not clear which page you mean.");
    assert_eq!(((Mood::Stuck, "Not sure what you want / It wrote \"not clear which\"."), vec!["ask", "look"]), ((mood(&t), &*words(&t)), boosts(&t)));
    (0..12).for_each(|i| step(&t, &format!("edit {i}.rs"), None));
    assert_eq!("Going well / 12 files changed", words(&t), "it got on without an answer");
    says(&t, "The page is still broken.");
    says(&t, "The page is still broken.");
    assert_eq!(Mood::Good, mood(&t), "the same message can come twice");
    says(&t, "That didn't help either.");
    assert_eq!(("Its tries don't help / It wrote \"didn't help\".".to_owned(), vec!["rethink", "think"]), (words(&t), boosts(&t)));
    prompt(&t);
    assert_eq!("", words(&t), "a new task starts afresh");
}

#[test]
fn fixes_that_do_not_work() {
    let fix = |look: bool, result: Option<&str>| {
        let t = test();
        prompt(&t);
        for _ in 0..3 {
            if look {
                step(&t, "read a.rs", None);
            }
            step(&t, "edit a.rs", None);
            step(&t, "cargo test", result);
        }
        (words(&t), t.only().boosts(t.now()).first.map(|b| b.id))
    };
    assert_eq!(("Its fixes don't work / Still wrong after 3 changes.".to_owned(), Some("rethink")), fix(true, RED));
    assert_eq!(("Fixes without looking / It read nothing before the last tries.".to_owned(), Some("look")), fix(false, RED));
    assert_eq!(("Going well / 1 file changed".to_owned(), None), fix(true, None));
    // A test that is written first has to fail, and what passed is over.
    let t = test();
    prompt(&t);
    for _ in 0..5 {
        step(&t, "edit a.rs", None);
        step(&t, "cargo test", RED);
        step(&t, "edit a.rs", None);
        step(&t, "cargo test", None);
    }
    assert_eq!(Mood::Good, mood(&t));
}

#[test]
fn fewer_errors_each_time_is_progress() {
    let fix = |left: &[u32]| {
        let t = test();
        prompt(&t);
        for left in left {
            step(&t, "edit a.rs", None);
            t.clock.add(SECOND);
            t.store.apply(&SessionReport { action: some("cargo check"), action_done: true, left: Some(*left), trouble: Trouble::of_failure("error[E1]"), ..t.report(Some(Working), 0) });
        }
        words(&t)
    };
    assert_eq!("Going well / 1 file changed", fix(&[41, 23, 9, 2, 1]));
    assert_eq!("Its fixes don't work / Still wrong after 3 changes.", fix(&[2, 2, 2]));
    assert_eq!("Its fixes don't work / Still wrong after 4 changes.", fix(&[3, 2, 3, 2, 3, 2]), "there and back is none");
}

#[test]
fn a_part_that_takes_far_longer_than_the_others() {
    let list = |t: &Test, now: usize| {
        let state = |i: usize| Some(if i < now { StepState::Done } else if i == now { StepState::Now } else { StepState::Next });
        let steps = ["Read it", "Plan it", "Fix login", "Test it"].iter().enumerate().map(|(i, w)| TodoStep { words: (*w).into(), state: state(i), ..Default::default() }).collect();
        t.store.apply(&SessionReport { todo: Some(Todo { all: true, steps, ..Default::default() }), action: some("todowrite"), action_done: true, ..t.report(Some(Working), 0) });
    };
    let t = test();
    prompt(&t);
    for now in 0..3 {
        list(&t, now);
        t.clock.add(2 * MINUTE);
    }
    let wait = |minutes: i64| (0..minutes).for_each(|i| { t.clock.add(MINUTE - SECOND); step(&t, &format!("edit {i}.rs"), None); });
    wait(7);
    assert_eq!(Mood::Good, mood(&t));
    // The person thinks about a question. That is not its time.
    t.apply(Some(NeedsYou), 0);
    t.clock.add(9 * MINUTE);
    step(&t, "edit x.rs", None);
    assert_eq!(Mood::Good, mood(&t));
    wait(2);
    assert_eq!((Mood::Calm, "This part takes long / Fix login, 11 min already. The others: 2 min."), (mood(&t), &*words(&t)));
    assert_eq!(Some("steps"), t.only().boosts(t.now()).first.map(|b| b.id));
    list(&t, 3);
    assert_eq!(Mood::Good, mood(&t));
}

#[test]
fn many_steps_without_a_result() {
    let t = test();
    prompt(&t);
    step(&t, "edit a.rs", None);
    let run = |times: i64| (0..times).for_each(|i| { t.clock.add(80 * SECOND); step(&t, &format!("node {i}"), None); });
    run(14);
    assert_eq!("Going well / 1 file changed", words(&t));
    run(3);
    assert_eq!("No result for a while / 17 steps in 22 min.", words(&t));
    step(&t, "git commit", None);
    assert_eq!("Going well / 1 file changed", words(&t));
}

#[test]
fn a_search_that_may_never_have_run_hides_nothing() {
    for (action, said) in [
        ("npm run lint · grep", "Exit code 1\na.js\n  3:1  no-undef\n3 problems"), ("deploy · grep", "Exit code 1\nDeploy rejected: quota exceeded"),
        ("npm ci · npm run lint · grep", "Exit code 1\nadded 12 packages\n3 problems"), ("npm ci · ls", "Exit code 1\nThe lock file is out of date"),
    ] {
        assert!(Trouble::of_failed_step(action, said).is_some(), "{action}: {said}");
    }
    assert_eq!(None, Trouble::of_failed_step("npm run lint · grep", "Exit code 1"), "nothing says that something went wrong");
}

#[test]
fn what_hides_a_real_problem_is_told() {
    // Nothing at all works: one missing program after the other is no progress then.
    let t = test();
    prompt(&t);
    for name in ["cargo", "gcc", "make", "cmake", "ninja", "clang", "zig"] {
        step(&t, name, Some(&format!("Exit code 127\nbash: {name}: command not found")));
    }
    assert_eq!((Mood::Stuck, "Several steps went wrong / 6 of the last 6."), (mood(&t), &*words(&t)));
    // The tests did not ask for a sign-in, the push did. But a test about it can say anything.
    let kind = |action: &str| Trouble::of_failed_step(action, "Exit code 128\nfatal: Authentication failed for 'https://github.com/a/b'").unwrap().kind;
    assert_eq!("login", kind("cargo test · git push"));
    assert_ne!("login", kind("cargo test"));
}

#[test]
fn the_question_of_an_agent_outlives_the_turn_while_a_workflow_runs() {
    let t = test();
    prompt(&t);
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { agent: some("a"), call: some("c"), activity: some("Allow Bash: rm?"), ..t.report(Some(NeedsYou), 0) });
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { activity: some("Waiting for a workflow"), ..t.report(Some(Working), 0) });
    assert_eq!((NeedsYou, "Allow Bash: rm?"), (t.only().status_at(t.now()), &*t.only().activity));
}
