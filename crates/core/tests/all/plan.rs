//! The steps of a session.

use crate::*;
use SessionStatus::*;
use StepState::*;

fn news(t: &Test, all: bool, steps: &[(&str, &str, &str, Option<StepState>)]) {
    t.clock.add(SECOND);
    let steps = steps.iter().map(|(id, words, why, state)| TodoStep { id: (*id).into(), words: (*words).into(), why: (*why).into(), state: *state, gone: false, found: None }).collect();
    t.store.apply(&SessionReport { action: some("todo"), action_done: true, todo: Some(Todo { all, steps, ..Todo::default() }), ..t.report(Some(Working), 0) });
}

fn work(t: &Test, action: &str, done: bool) {
    t.store.apply(&SessionReport { action: some(action), action_done: done, ..t.report(Some(Working), 0) });
}

fn prompt(t: &Test) {
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { task: some("Fix it"), ..t.report(Some(Working), 0) });
}

fn steps(t: &Test) -> Vec<(String, StepState, Option<i64>)> {
    t.only().steps(t.now()).into_iter().map(|s| (s.words, s.state, s.took)).collect()
}

#[test]
fn the_list_of_claude_one_step_at_a_time() {
    let t = test();
    prompt(&t);
    news(&t, false, &[("1", "Find the login code in auth.ts", "We must know where it is. Then more.", Some(Next))]);
    news(&t, false, &[("2", "Run the tests", "", Some(Next))]);
    news(&t, false, &[("1", "", "", Some(Now))]);
    t.clock.add(9 * SECOND);
    assert_eq!(vec![("Find login code".into(), Now, Some(9 * SECOND)), ("Run tests".into(), Next, None)], steps(&t));
    let all = t.only().steps(t.now());
    assert_eq!(["We must know where it is.", "To see whether everything works."], [&*all[0].why, &*all[1].why]);
    news(&t, false, &[("1", "", "", Some(Done))]);
    news(&t, false, &[("7", "", "", Some(Done))]);
    t.clock.add(MINUTE);
    assert_eq!(vec![("Find login code".into(), Done, Some(10 * SECOND)), ("Run tests".into(), Next, None)], steps(&t));
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!(t.only().steps(t.now()), other.snapshot()[0].steps(t.now()));
    prompt(&t);
    assert_eq!(1, steps(&t).len(), "what is not done stays on the list");
}

#[test]
fn a_step_without_a_reason_says_what_it_is_for() {
    let why = |words: &str| {
        let t = test();
        prompt(&t);
        news(&t, true, &[("", words, "", Some(Next))]);
        t.only().steps(t.now())[0].why.clone()
    };
    assert_eq!("To get rid of the problem.", why("Fix the parser"));
    assert_eq!("Add a dark mode switch to the settings page. To make what you asked for.", why("Add a dark mode switch to the settings page"));
    assert_eq!("Write tests for the new parser. To see whether everything works.", why("Write tests for the new parser"));
    assert_eq!("Hebrew words go from right to left.", why("Hebrew words go from right to left"));
    assert_eq!("Claude gave no reason for this step.", why("Dark mode"));
}

#[test]
fn the_whole_list_at_once() {
    let t = test();
    prompt(&t);
    news(&t, true, &[("", "Do a", "", Some(Now)), ("", "Do b", "", Some(Next))]);
    t.clock.add(5 * SECOND);
    news(&t, true, &[("", "Do a", "", Some(Done)), ("", "Do b", "", Some(Now)), ("", "Do c", "", Some(Next))]);
    assert_eq!([Some(6 * SECOND), Some(0), None], [0, 1, 2].map(|i| steps(&t)[i].2));
    news(&t, true, &[]);
    assert!(!t.only().has_plan());
}

#[test]
fn without_a_list_it_is_what_it_did() {
    let t = test();
    prompt(&t);
    work(&t, "read a.rs", true);
    t.clock.add(4 * SECOND);
    work(&t, "grep", true);
    work(&t, "edit a.rs", true);
    let words: Vec<_> = steps(&t).into_iter().map(|s| (s.0, s.1)).collect();
    assert_eq!(vec![("Read the project".into(), Done), ("Change files".into(), Now), ("Test it".into(), Guess), ("Tell you".into(), Guess)], words);
    work(&t, "cd · cargo test · tail", true);
    assert_eq!(["Run the tests", "Tell you"], [&*steps(&t)[2].0, &*steps(&t)[3].0]);
    t.apply(Some(Finished), 0);
    assert!(steps(&t).iter().all(|s| s.1 == Done), "nothing is guessed after the end");
}

#[test]
fn reports_that_overtake_each_other() {
    let t = test();
    prompt(&t);
    let tell = |ms: i64, all: bool, id: &str, words: &str, state: StepState| {
        let step = TodoStep { id: id.into(), words: words.into(), state: Some(state), ..TodoStep::default() };
        t.store.apply(&SessionReport { action: some("todo"), action_done: true, todo: Some(Todo { all, steps: vec![step], ..Todo::default() }), ..t.report(Some(Working), ms) });
    };
    tell(30, false, "2", "Second", Next);
    tell(40, false, "1", "", Now);
    assert_eq!(1, steps(&t).len(), "nothing to show of the first yet");
    tell(20, false, "1", "First", Next);
    let all: Vec<_> = steps(&t).into_iter().map(|s| (s.0, s.1)).collect();
    assert_eq!(vec![("First".into(), Now), ("Second".into(), Next)], all);
    tell(60, true, "", "Fresh list", Now);
    tell(50, true, "", "Stale list", Now);
    assert_eq!("Fresh list", steps(&t)[0].0);
    // The clock of a step stands still while nothing is done.
    t.apply(Some(Finished), 70);
    t.clock.add(HOUR);
    assert!(steps(&t)[0].2.unwrap() < MINUTE);
}

#[test]
fn a_beat_brings_a_list_that_was_missed() {
    let t = test();
    prompt(&t);
    let step = |words: &str| TodoStep { id: "1".into(), words: words.into(), state: Some(Next), ..TodoStep::default() };
    let beat = |words: &str| SessionReport { todo: Some(Todo { steps: vec![step(words)], ..Todo::default() }), status: Some(Working), ..t.beat() };
    t.store.apply(&beat("Missed step"));
    t.store.apply(&beat("Other words"));
    assert_eq!("Missed step", steps(&t)[0].0, "it only fills the gap");
    let mut kept = Todo::default();
    kept.add(&Todo { steps: vec![step("A")], ..Todo::default() }, false);
    kept.add(&Todo { steps: vec![TodoStep { state: Some(Done), ..step("") }], ..Todo::default() }, false);
    kept.add(&Todo { steps: vec![step("Late")], ..Todo::default() }, true);
    assert_eq!(("A", Some(Done)), (&*kept.steps[0].words, kept.steps[0].state));
    kept.next_task(true);
    assert!(kept.steps.is_empty());
}

#[test]
fn the_steps_that_claude_told() {
    let t = test();
    prompt(&t);
    let step = |words: &str| TodoStep { words: words.into(), ..TodoStep::default() };
    let tell = |all: bool, now: Option<&str>, action: &str| {
        t.clock.add(SECOND);
        let steps = if all { ["Read code", "Fix bug", "Run tests"].map(step).to_vec() } else { Vec::new() };
        let todo = Some(Todo { all, told: all, steps, now: now.map(str::to_owned), found: None });
        t.store.apply(&SessionReport { action: some(action), todo, ..t.report(Some(Working), 0) });
    };
    let states = || steps(&t).into_iter().map(|s| s.1).collect::<Vec<_>>();
    tell(true, None, "read a.rs");
    assert_eq!(vec![Now, Next, Next], states(), "the first one begins by itself");
    tell(false, Some("bug to fix"), "edit a.rs");
    assert_eq!(vec![Now, Next, Next], states(), "unknown words change nothing");
    tell(false, Some("Fix bug."), "edit a.rs");
    assert_eq!(vec![Done, Now, Next], states());
    tell(false, Some("Read code"), "read a.rs");
    assert_eq!(vec![Done, Now, Next], states(), "never backwards");
    prompt(&t);
    assert_eq!(vec![Done, Now, Next], states(), "an answer while it works changes nothing");
    t.clock.add(SECOND);
    t.store.apply(&t.report(Some(Finished), 0));
    assert_eq!(vec![Done, Done, Next], states(), "what it never began is not done");
    prompt(&t);
    assert!(!t.only().has_plan(), "told for one task only");
}

#[test]
fn at_most_eight_steps_are_in_view() {
    let view = |done: usize, all: usize| {
        let step = |i: usize| PlanStep { words: i.to_string(), why: String::new(), state: if i < done { Done } else { Next }, took: None, found: None };
        in_view(&(0..all).map(step).collect::<Vec<_>>())
    };
    assert_eq!([0..0, 0..3, 0..8, 0..8], [view(0, 0), view(1, 3), view(8, 8), view(0, 20)]);
    assert_eq!([9..17, 32..40, 3..11], [view(11, 17), view(40, 40), view(4, 20)], "the present step is always there");
    assert_eq!([0..9, 0..9], [view(9, 9), view(0, 9)], "one step alone does not fold");
}

#[test]
fn the_present_step_is_in_view_also_when_one_was_left_out() {
    let step = |state| PlanStep { words: "A".into(), why: String::new(), state, took: None, found: None };
    let mut all = vec![step(Next)];
    all.extend((0..11).map(|_| step(Done)));
    all.push(step(Now));
    all.extend((0..8).map(|_| step(Next)));
    assert_eq!(11..19, in_view(&all));
    for len in 0..=30 {
        for now in 0..len {
            let all: Vec<_> = (0..len).map(|i| step(if i < now { Done } else if i == now { Now } else { Next })).collect();
            let view = in_view(&all);
            assert!(view.contains(&now) && view.end <= len, "{len} {now} {view:?}");
            assert!(view.len() <= 9 && view.start != 1 && view.end + 1 != len, "{len} {now} {view:?}");
        }
    }
    assert_eq!([0..8, 0..8], [2, 1].map(|now| in_view(&(0..10).map(|i| step(if i < now { Done } else { Next })).collect::<Vec<_>>())));
}

#[test]
fn steps_with_the_same_words() {
    let t = test();
    prompt(&t);
    let list = [("", "Run tests", "", Some(Done)), ("", "Fix it", "", Some(Done)), ("", "Run tests", "", Some(Now))];
    news(&t, true, &list);
    t.clock.add(MINUTE);
    news(&t, true, &list);
    assert_eq!(Some(MINUTE + SECOND), steps(&t)[2].2, "its time does not begin anew");
    // The same in Claude's own words
    prompt(&t);
    let step = |words: &str| TodoStep { words: words.into(), ..TodoStep::default() };
    let mut kept = Todo::default();
    let mut tell = |all: bool, now: Option<&str>| {
        t.clock.add(SECOND);
        let steps = if all { ["Run tests", "Fix it", "Run tests"].map(step).to_vec() } else { Vec::new() };
        let todo = Todo { all, told: all, steps, now: now.map(str::to_owned), found: None };
        kept.add(&todo, false);
        t.store.apply(&SessionReport { action: some("cargo test"), todo: Some(todo), ..t.report(Some(Working), 0) });
        (steps_of(&t), kept.steps.iter().map(|s| s.state).collect::<Vec<_>>())
    };
    tell(true, None);
    tell(false, Some("Fix it"));
    assert_eq!(vec![Done, Now, Next], tell(true, None).0, "told once more");
    assert_eq!((vec![Done, Done, Now], vec![Some(Done), Some(Done), Some(Now)]), tell(false, Some("Run tests")));
}

fn steps_of(t: &Test) -> Vec<StepState> {
    steps(t).into_iter().map(|s| s.1).collect()
}

#[test]
fn the_time_of_a_step_does_not_run_while_nobody_works() {
    let t = test();
    prompt(&t);
    news(&t, false, &[("1", "Fix it", "", Some(Now))]);
    t.clock.add(MINUTE);
    t.store.apply(&SessionReport { reply: true, activity: some("Which one?"), ..t.report(Some(NeedsYou), 0) });
    t.clock.add(MINUTE);
    t.store.apply(&SessionReport { ended: true, ..t.report(None, 0) });
    t.clock.add(10 * HOUR);
    prompt(&t);
    t.clock.add(MINUTE);
    let took = steps(&t)[0].2.unwrap();
    assert!((2 * MINUTE..3 * MINUTE).contains(&took), "{took}");
}

#[test]
fn steps_and_trouble_go_on_after_the_clock_was_set_back() {
    let t = test();
    prompt(&t);
    news(&t, true, &[("", "Do a", "", Some(Now)), ("", "Do b", "", Some(Next))]);
    t.clock.add(-HOUR);
    news(&t, true, &[("", "Do a", "", Some(Done)), ("", "Do b", "", Some(Now))]);
    assert_eq!(vec![Done, Now], steps_of(&t));
    let before = t.only().insight(t.now());
    work(&t, "edit a.rs", true);
    assert_ne!(before, t.only().insight(t.now()));
    // The end of the turn was before that, too.
    t.apply(Some(Finished), 0);
    t.clock.add(-HOUR);
    work(&t, "read a.rs", true);
    assert_eq!("1 step so far", t.only().insight(t.now()).unwrap().hint);
}

#[test]
fn an_end_that_the_app_missed_also_ends_the_steps() {
    let t = test();
    prompt(&t);
    t.clock.add(SECOND);
    let told = ["Read it", "Fix it", "Test it"].map(|words| TodoStep { words: words.into(), ..TodoStep::default() }).to_vec();
    t.store.apply(&SessionReport { todo: Some(Todo { all: true, told: true, steps: told, now: None, found: None }), action: some("read a.rs"), ..t.report(Some(Working), 0) });
    t.clock.add(MINUTE);
    let happened = t.now();
    t.clock.add(20 * SECOND);
    t.store.apply(&SessionReport { status: Some(Finished), happened_at: Some(happened), ..t.beat() });
    assert_eq!((Finished, vec![Done, Next, Next]), (t.status(), steps_of(&t)));
    prompt(&t);
    assert!(!t.only().has_plan());
}

fn tell_steps(t: &Test, words: &[&str], now: Option<&str>) {
    t.clock.add(SECOND);
    let steps = words.iter().map(|words| TodoStep { words: (*words).into(), ..TodoStep::default() }).collect();
    let todo = Some(Todo { all: !words.is_empty(), told: !words.is_empty(), steps, now: now.map(str::to_owned), found: None });
    t.store.apply(&SessionReport { action: some("read a.rs"), todo, ..t.report(Some(Working), 0) });
}

#[test]
fn the_present_step_of_a_long_list_stays() {
    // All at once, and also what the watcher keeps
    for (len, now) in [(40, 0), (40, 35), (150, 0), (150, 60), (150, 149)] {
        let t = test();
        prompt(&t);
        let words: Vec<String> = (0..len).map(|i| format!("Step {i}")).collect();
        let list: Vec<_> = words.iter().enumerate().map(|(i, w)| ("", &**w, "", Some(if i < now { Done } else if i == now { Now } else { Next }))).collect();
        news(&t, true, &list);
        let all = steps(&t);
        assert_eq!(Some(&words[now]), all.iter().find(|s| s.1 == Now).map(|s| &s.0), "{len} {now}");
        assert_eq!(len.min(100), all.len());
        let mut kept = Todo::default();
        let step = |s: &(&str, &str, &str, Option<StepState>)| TodoStep { words: s.1.into(), state: s.3, ..TodoStep::default() };
        kept.add(&Todo { all: true, steps: list.iter().map(step).collect(), ..Todo::default() }, false);
        assert!(kept.steps.len() <= 100 && kept.steps.iter().any(|s| s.state == Some(Now)));
    }
    // One after the other
    let t = test();
    prompt(&t);
    for i in 1..=40 {
        news(&t, false, &[(&i.to_string(), &format!("Step {i}"), "", Some(Next))]);
    }
    news(&t, false, &[("1", "", "", Some(Now))]);
    assert_eq!(("Step 1".to_owned(), Now, 40), (steps(&t)[0].0.clone(), steps(&t)[0].1, steps(&t).len()));
}

#[test]
fn a_list_that_comes_after_the_end_of_a_quick_turn_is_done() {
    let t = test();
    prompt(&t);
    t.clock.add(SECOND);
    t.apply(Some(Finished), 0);
    let end = t.now();
    let told = ["Read it", "Fix it"].map(|words| TodoStep { words: words.into(), ..TodoStep::default() }).to_vec();
    t.clock.add(10 * SECOND);
    t.store.apply(&SessionReport { status: Some(Finished), happened_at: Some(end), todo: Some(Todo { all: true, told: true, steps: told, now: None, found: None }), ..t.beat() });
    assert_eq!((Finished, vec![Done, Next]), (t.status(), steps_of(&t)));
}

/// The hook looks for them 0.6 seconds after the start of the step, which is over by then.
#[test]
fn words_in_front_of_a_quick_last_step_are_not_lost() {
    // Stopped by the person, only what it did is left, as if it had told no steps.
    for (end, states) in [(Working, vec![Now, Next]), (Finished, vec![Done, Next]), (Idle, vec![Done])] {
        let t = test();
        prompt(&t);
        t.clock.add(SECOND);
        let told = ["Read it", "Fix it"].map(|words| TodoStep { words: words.into(), ..TodoStep::default() }).to_vec();
        let todo = Some(Todo { all: true, told: true, steps: told, now: None, found: None });
        let late = SessionReport { todo, tip: some("Give me a key"), said: some("I look."), ..t.report(None, 1) };
        work(&t, "read a.rs", false);
        t.store.apply(&SessionReport { action: some("read a.rs"), action_done: true, ..t.report(Some(Working), 60) });
        t.apply(Some(end), 500);
        t.clock.add(600);
        assert!(t.store.apply(&late));
        assert_eq!((end, "Give me a key", states), (t.status(), &*t.only().tip, steps_of(&t)));
        // But not from before a new prompt.
        prompt(&t);
        t.store.apply(&late);
        assert_eq!("", t.only().tip);
    }
}

#[test]
fn a_command_in_the_background_that_is_done_is_no_new_task() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Build it", "Fix it", "Test it"], None);
    tell_steps(&t, &[], Some("Fix it"));
    work(&t, "edit a.rs", true);
    t.clock.add(SECOND);
    t.apply(Some(Finished), 0);
    t.clock.add(MINUTE);
    let how = t.only().insight(t.now());
    t.store.apply(&SessionReport { goes_on: true, ..t.report(Some(Working), 0) });
    assert_eq!(vec![Done, Now, Next], steps_of(&t), "it goes on where it was");
    assert_eq!(Some(1), t.only().insight(t.now()).map(|i| i.steps.len()));
    tell_steps(&t, &[], Some("Test it"));
    assert_eq!(vec![Done, Done, Now], steps_of(&t));
    assert!(steps(&t)[1].2.unwrap() < 10 * SECOND, "without the time in which it only waited");
    t.clock.add(SECOND);
    t.apply(Some(Finished), 0);
    assert_eq!((vec![Done, Done, Done], how), (steps_of(&t), t.only().insight(t.now())));
}

#[test]
fn a_question_is_no_work() {
    let t = test();
    prompt(&t);
    ["question", "plan", "toolsearch"].iter().for_each(|action| work(&t, action, true));
    assert!(steps(&t).is_empty());
}

fn job(id: &str) -> Job {
    Job { id: id.into(), words: "Download it".into(), at: 0 }
}

#[test]
fn a_step_whose_command_still_runs_is_not_done() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Download model", "Write docs", "Run tests"], None);
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { action: some("curl x"), action_done: true, job: Some(job("a")), ..t.report(Some(Working), 0) });
    assert_eq!(vec![Now, Next, Next], steps_of(&t));
    tell_steps(&t, &[], Some("Write docs"));
    assert_eq!(vec![Background, Now, Next], steps_of(&t));
    // The turn ends, and the command goes on. Nothing is green, and nobody has finished.
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { waits: true, jobs: Some(vec![job("a")]), ..t.report(Some(Working), 0) });
    assert_eq!(vec![Background, Now, Next], steps_of(&t));
    let idle = SessionReport { if_working: true, ..t.report(Some(Finished), 0) };
    t.store.apply(&idle);
    t.clock.add(3 * HOUR);
    assert!(t.only().is_waiting(t.now()) && t.status() == Working);
    assert!(t.only().insight(t.now()).is_none() && t.only().completed_at.is_none());
    // It is done, and Claude goes on.
    t.store.apply(&SessionReport { goes_on: true, job_done: some("a"), ..t.report(Some(Working), 0) });
    assert!(!t.only().is_waiting(t.now()));
    assert_eq!(vec![Done, Now, Next], steps_of(&t));
    t.clock.add(SECOND);
    t.apply(Some(Finished), 0);
    assert_eq!(vec![Done, Done, Next], steps_of(&t));
}

#[test]
fn the_step_in_which_claude_waits_is_not_green() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Read code", "Download model"], Some("Download model"));
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { waits: true, jobs: Some(vec![job("a")]), ..t.report(Some(Working), 0) });
    assert_eq!(vec![Done, Background], steps_of(&t));
}

#[test]
fn steps_go_on_although_claude_does_not_say_so() {
    let t = test();
    let act = |action: &str| {
        t.clock.add(SECOND);
        work(&t, action, false);
        work(&t, action, true);
        steps_of(&t)
    };
    prompt(&t);
    tell_steps(&t, &["Read the code", "Fix the parser", "Run tests", "Commit it"], None);
    assert_eq!(vec![Now, Next, Next, Next], act("read a.rs"));
    assert_eq!(vec![Done, Now, Next, Next], act("edit a.rs"));
    assert_eq!(vec![Done, Now, Next, Next], act("read b.rs"), "whoever changes something also looks around");
    assert_eq!(vec![Done, Done, Now, Next], act("cargo test"));
    assert_eq!(vec![Done, Done, Now, Next], act("edit a.rs"), "never backwards by itself");
    // Claude says where it is, and that counts more.
    tell_steps(&t, &[], Some("Fix the parser"));
    assert_eq!(vec![Done, Now, Next, Next], steps_of(&t));
    // A list from its own tool is as it says.
    let t2 = test();
    prompt(&t2);
    news(&t2, true, &[("", "Read the code", "", Some(Now)), ("", "Fix the parser", "", Some(Next))]);
    work(&t2, "read a.rs", true);
    work(&t2, "edit a.rs", true);
    assert_eq!(vec![Now, Next], steps_of(&t2));
}

#[test]
fn a_step_begins_only_after_the_one_before_has_worked() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Fix the parser", "Run tests"], None);
    t.clock.add(SECOND);
    work(&t, "cargo test", true);
    assert_eq!(vec![Now, Next], steps_of(&t), "it only looks what is wrong");
}

fn tell(t: &Test, words: &[&str], now: Option<&str>, found: Option<&str>) {
    t.clock.add(SECOND);
    let steps = words.iter().map(|words| TodoStep { words: (*words).into(), ..TodoStep::default() }).collect();
    let todo = Some(Todo { all: !words.is_empty(), told: !words.is_empty(), steps, now: now.map(str::to_owned), found: found.map(str::to_owned) });
    t.store.apply(&SessionReport { action: some("read a.rs"), todo, ..t.report(Some(Working), 0) });
}

fn found(t: &Test) -> Vec<Option<String>> {
    t.only().steps(t.now()).into_iter().map(|s| s.found).collect()
}

#[test]
fn what_came_out_of_a_step_stays_with_it() {
    let t = test();
    prompt(&t);
    tell(&t, &[], None, Some("Nobody asked"));
    assert!(!t.only().has_plan(), "no list, no place for it");
    tell(&t, &["Read code", "Fix bug", "Run tests"], None, None);
    tell(&t, &[], Some("Fix bug"), Some(" The clock\nis wrong "));
    assert_eq!((vec![Done, Now, Next], vec![some("The clock is wrong"), None, None]), (steps_of(&t), found(&t)));
    tell(&t, &[], None, Some("The clock is wrong"));
    assert_eq!(vec![some("The clock is wrong"), None, None], found(&t), "told again, it does not move");
    tell(&t, &["Read code", "Fix bug", "Run tests"], None, Some("First"));
    tell(&t, &[], Some("Run tests"), Some("Two lines were enough"));
    assert_eq!(vec![some("The clock is wrong"), some("Two lines were enough"), None], found(&t), "the newest counts");
    // From before the latest step, so nobody knows which one it means.
    t.store.apply(&SessionReport { todo: Some(Todo { found: some("Late"), ..Todo::default() }), ..t.report(None, -500) });
    assert_eq!(None, found(&t)[2]);
    // It also comes with the last words, or right after them.
    t.clock.add(SECOND);
    let last = |words: &str| Some(Todo { found: Some(words.into()), ..Todo::default() });
    t.store.apply(&SessionReport { todo: last("All 9 pass"), ..t.report(Some(Finished), 0) });
    assert_eq!((vec![Done; 3], some("All 9 pass")), (steps_of(&t), found(&t)[2].clone()));
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { todo: last(&"x".repeat(900)), ..t.report(None, 0) });
    assert_eq!(200, found(&t)[2].as_ref().unwrap().chars().count());
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!(found(&t), other.snapshot()[0].steps(t.now()).into_iter().map(|s| s.found).collect::<Vec<_>>());
}

#[test]
fn a_report_without_a_finding_is_as_before() {
    assert_eq!("{\"steps\":[]}", serde_json::to_string(&Todo::default()).unwrap());
    assert_eq!(Todo { found: some("A"), ..Todo::default() }, serde_json::from_str("{\"found\":\"A\"}").unwrap());
    assert_eq!(Todo::default(), serde_json::from_str("{\"found\":null}").unwrap());
}

/// The kind of a step already showed that the next one began, before Claude said so with what it had found.
#[test]
fn what_was_found_stands_under_its_step_also_after_a_guess() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Read code", "Fix query", "Run tests", "Measure again"], None);
    work(&t, "read a.rs", true);
    work(&t, "edit a.rs", true);
    assert_eq!(vec![Done, Now, Next, Next], steps_of(&t));
    tell(&t, &[], Some("Fix query"), Some("212 queries"));
    work(&t, "edit a.rs", true);
    work(&t, "cargo test", true);
    assert_eq!(vec![Done, Done, Now, Next], steps_of(&t));
    tell(&t, &[], Some("Run tests"), Some("One query is enough"));
    assert_eq!((vec![Done, Done, Now, Next], vec![some("212 queries"), some("One query is enough"), None, None]), (steps_of(&t), found(&t)));
    // Without the name of a step, it is about the present one.
    tell(&t, &[], None, Some("All 42 pass"));
    assert_eq!(some("All 42 pass"), found(&t)[2]);
}

#[test]
fn the_list_of_the_watcher_keeps_what_was_found() {
    let step = |words: &str| TodoStep { words: words.into(), ..TodoStep::default() };
    let list = Todo { all: true, told: true, steps: vec![step("Read code"), step("Fix bug")], ..Todo::default() };
    let news = |now: Option<&str>, found: &str| Todo { now: now.map(str::to_owned), found: some(found), ..Todo::default() };
    let mut kept = Todo::default();
    kept.add(&list, false);
    kept.add(&news(Some("Read code"), "Too early"), false);
    kept.add(&news(Some("Fix bug"), "It is the clock"), false);
    kept.add(&news(None, "It is the clock"), false);
    kept.add(&news(None, "Late"), true);
    kept.add(&list, false);
    assert_eq!((None, vec![some("It is the clock"), None]), (kept.found.clone(), kept.steps.iter().map(|s| s.found.clone()).collect::<Vec<_>>()));
    // An app that starts later hears it from there.
    let t = test();
    prompt(&t);
    t.store.apply(&SessionReport { todo: Some(kept), status: Some(Working), ..t.beat() });
    assert_eq!((vec![Done, Now], vec![some("It is the clock"), None]), (steps_of(&t), found(&t)));
}

#[test]
fn a_step_that_was_not_planned_is_the_present_one() {
    let t = test();
    prompt(&t);
    let mut kept = Todo::default();
    let mut say = |words: &[&str], now: Option<&str>| {
        tell(&t, words, now, None);
        let steps = words.iter().map(|words| TodoStep { words: (*words).into(), ..TodoStep::default() }).collect();
        kept.add(&Todo { all: !words.is_empty(), told: !words.is_empty(), steps, now: now.map(str::to_owned), found: None }, false);
        let words = |s: &TodoStep| (s.words.clone(), s.state.unwrap_or_default());
        assert!(now.is_none() || kept.steps.iter().map(words).eq(steps_with(&t)), "the watcher knows the same");
        steps_with(&t)
    };
    let step = |words: &str, state| (words.to_owned(), state);
    say(&["Read code", "Fix bug", "Run tests"], None);
    let all = vec![step("Read code", Done), step("Ask database", Now), step("Fix bug", Next), step("Run tests", Next)];
    assert_eq!(all, say(&[], Some("Ask database")));
    assert_eq!(all, say(&[], Some("Read code")), "that is done already");
    assert_eq!(all, say(&[], Some("Tests to run")), "too much like another one");
    assert_eq!(all, say(&[], Some(" ")));
    assert_eq!(vec![Done, Done, Now, Next], say(&[], Some("Fix bug")).into_iter().map(|s| s.1).collect::<Vec<_>>());
    // Older than that one
    let late = Todo { now: some("Draw plan"), ..Todo::default() };
    t.store.apply(&SessionReport { todo: Some(late), ..t.report(None, -500) });
    assert_eq!(4, steps_of(&t).len());
    for i in 0..150 {
        say(&[], Some(&format!("{i}{i}{i}{i} zebra{i}")));
    }
    assert_eq!((100, 1), (steps_of(&t).len(), steps_of(&t).iter().filter(|s| **s == Now).count()));
    // The list from its own tool is as it says.
    let t = test();
    prompt(&t);
    news(&t, true, &[("", "Do a", "", Some(Now))]);
    tell(&t, &[], Some("Ask database"), None);
    assert_eq!(vec![Now], steps_of(&t));
}

fn steps_with(t: &Test) -> Vec<(String, StepState)> {
    steps(t).into_iter().map(|s| (s.0, s.1)).collect()
}

#[test]
fn a_new_list_owes_nothing_to_the_one_of_an_earlier_prompt() {
    let after = |list: &[&str], has_prompt: bool| {
        let t = test();
        prompt(&t);
        tell(&t, &["Run tests", "Fix bug", "Commit it"], None, None);
        tell(&t, &[], Some("Fix bug"), Some("Two fail"));
        assert!(!t.only().has_old_plan());
        if has_prompt {
            prompt(&t);
            assert!(t.only().has_old_plan());
        }
        tell(&t, list, None, None);
        assert!(!t.only().has_old_plan());
        (steps_of(&t), found(&t)[0].clone())
    };
    let other = ["Run tests", "Add page"];
    assert_eq!((vec![Now, Next], None), after(&other, true));
    assert_eq!((vec![Done, Next], some("Two fail")), after(&other, false));
    assert_eq!((vec![Done, Now, Next], some("Two fail")), after(&["Run tests", "Fix bug", "Commit it"], true), "the same list goes on");
}

/// The states of a told plan after Claude said "STEP: `now`".
fn after_step(list: &[&str], now: &str) -> Vec<StepState> {
    let t = test();
    prompt(&t);
    tell_steps(&t, list, None);
    tell_steps(&t, &[], Some(now));
    let steps = list.iter().map(|words| TodoStep { words: (*words).into(), ..TodoStep::default() }).collect();
    let mut kept = Todo { told: true, steps, ..Todo::default() };
    kept.steps[0].state = Some(Now);
    kept.add(&Todo { now: some(now), ..Todo::default() }, false);
    assert_eq!(steps_of(&t), kept.steps.iter().map(|s| s.state.unwrap_or_default()).collect::<Vec<_>>(), "the watcher knows the same: {now}");
    steps_of(&t)
}

#[test]
fn a_step_in_slightly_other_words_is_the_planned_one() {
    let plan = ["Read code", "Fix bug", "Update the docs and tests", "Run tests"];
    for now in ["Fix bug", "FIX BUG!", "**Fix bug**", "`Fix` bug…", "Fix-bug", "Fix bug (it crashes)"] {
        assert_eq!(vec![Done, Now, Next, Next], after_step(&plan, now), "as before: {now}");
    }
    for now in ["Fix the bug", "fix a bug.", "Fix this bug", "2. Fix bug", "2) Fix the bug", "2/4: Fix bug", "#2 Fix bug"] {
        assert_eq!(vec![Done, Now, Next, Next], after_step(&plan, now), "{now}");
    }
    assert_eq!(vec![Done, Done, Now, Next], after_step(&plan, "Update docs & tests"), "the plan can have the small words, too");
    assert_eq!(vec![Done, Done, Done, Now], after_step(&["Fix", "Read code", "Fix it", "Fix bug"], "Fix the bug"), "better than one that only begins like it");
    assert_eq!(vec![Now, Next, Next, Next], after_step(&plan, "Tests to run"), "the order of the words counts");
}

#[test]
fn steps_that_only_small_words_tell_apart_stay_unclear() {
    let plan = ["Read code", "Fix bug", "Fix the bug"];
    assert_eq!(vec![Now, Next, Next], after_step(&plan, "Fix a bug"));
    assert_eq!(vec![Done, Now, Next], after_step(&plan, "fix bug"));
    assert_eq!(vec![Done, Done, Now], after_step(&plan, "Fix the bug."));
    // The same words twice are not unclear: the one that is still to do is meant.
    assert_eq!(vec![Done, Now, Next], after_step(&["Read code", "Run tests", "Run tests"], "Run the tests"));
}

#[test]
fn signs_tell_steps_apart_that_have_the_same_letters() {
    for (one, other) in [("Fix C++ build", "Fix C# build"), ("Use v1.2", "Use v12"), ("🚀", "✅")] {
        assert_eq!(vec![Done, Now, Next], after_step(&["Read code", one, other], one));
        assert_eq!(vec![Done, Done, Now], after_step(&["Read code", one, other], other), "{other}");
    }
}

#[test]
fn a_list_told_again_in_slightly_other_words_goes_on() {
    let again = |first: &[&str], now: &str, second: &[&str]| {
        let t = test();
        prompt(&t);
        let mut kept = Todo::default();
        for (words, now) in [(first, None), (&[], Some(now)), (second, None)] {
            tell(&t, words, now, None);
            let steps = words.iter().map(|words| TodoStep { words: (*words).into(), ..TodoStep::default() }).collect();
            kept.add(&Todo { all: !words.is_empty(), told: !words.is_empty(), steps, now: now.map(str::to_owned), found: None }, false);
        }
        let states = steps_of(&t);
        assert!(kept.steps.iter().zip(&states).all(|(s, state)| s.state.is_none_or(|s| s == *state)), "the watcher knows the same");
        assert!(kept.steps.iter().any(|s| s.state == Some(Now)) == states.contains(&Now));
        (states, steps(&t).into_iter().map(|s| s.2).collect::<Vec<_>>())
    };
    let plan = ["Read code", "Fix bug", "Run tests"];
    let (states, took) = again(&plan, "Fix bug", &["Read the code", "Fix the bug", "Run tests", "Commit it"]);
    assert_eq!(vec![Done, Now, Next, Next], states);
    assert_eq!(vec![Some(SECOND), Some(SECOND), None, None], took, "its time goes on, too");
    // The one with exactly these words comes first, wherever it stands.
    assert_eq!(vec![Done, Next, Now], again(&plan, "Fix bug", &["Read code", "Fix a bug", "Fix bug"]).0);
    assert_eq!(vec![Done, Now, Next], again(&["Run tests", "Fix it", "Run tests"], "Fix it", &["Run the tests", "Fix it", "Run the tests"]).0);
    // Another step that only begins like it is not done.
    assert_eq!(vec![Next, Now], again(&["Read", "Fix bug"], "Fix bug", &["Read docs", "Fix bug"]).0);
}

#[test]
fn the_step_that_fits_best_is_meant() {
    let plan = ["Test", "Test page", "Commit"];
    assert_eq!(vec![Done, Now, Next], after_step(&plan, "Test page layout"));
    assert_eq!(vec![Done, Done, Now], after_step(&["Read code", "Fix", "Fix login page"], "Fix login page on phones"));
    assert_eq!(vec![Done, Now, Next], after_step(&["Read code", "Test page", "Test form"], "Test"), "the first of those that fit as well");
}

#[test]
fn a_step_ends_with_a_whole_word() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Read code", "Level 1", "Level 2"], None);
    tell_steps(&t, &[], Some("Level 12"));
    let step = |words: &str, state| (words.to_owned(), state);
    assert_eq!(vec![step("Read code", Done), step("Level 12", Now), step("Level 1", Next), step("Level 2", Next)], steps_with(&t));
    let plan = ["Read code", "Run tests", "Level 1"];
    assert_eq!(vec![Done, Done, Now], after_step(&plan, "Level 1 again"));
    assert_eq!(vec![Done, Now, Next], after_step(&plan, "Run test"), "one or many is the same");
}

fn create(id: &str, words: &str, state: Option<StepState>) -> TodoStep {
    TodoStep { id: id.into(), words: words.into(), state, ..TodoStep::default() }
}

#[test]
fn the_list_of_its_tool_takes_the_place_of_the_one_it_told() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Read code", "Fix bug"], None);
    news(&t, false, &[("1", "Read the code", "", Some(Next))]);
    news(&t, false, &[("2", "Fix the bug", "", Some(Next))]);
    news(&t, false, &[("1", "", "", Some(Now))]);
    assert_eq!(vec![("Read code".to_owned(), Now), ("Fix bug".to_owned(), Next)], steps_with(&t));
    // Told again, its tool still knows better. After the next prompt it can be about something else.
    tell_steps(&t, &["Other words", "For it"], None);
    assert_eq!("Read code", steps(&t)[0].0);
    prompt(&t);
    tell_steps(&t, &["Draw page", "Show it"], None);
    assert_eq!("Draw page", steps(&t)[0].0);
    let mut kept = Todo { all: true, told: true, steps: vec![create("", "Read code", Some(Now))], ..Todo::default() };
    kept.add(&Todo { steps: vec![create("1", "Read the code", Some(Next))], ..Todo::default() }, false);
    assert_eq!((false, 1), (kept.told, kept.steps.len()));
}

#[test]
fn a_step_that_begins_with_the_last_words_is_done_at_the_end() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Read code", "Compare both", "Tell result", "Ask team"], Some("Compare both"));
    t.clock.add(SECOND);
    let last = Todo { now: some("Tell the result"), found: some("Both are slow"), ..Todo::default() };
    t.store.apply(&SessionReport { todo: Some(last.clone()), ..t.report(Some(Finished), 0) });
    assert_eq!((vec![Done, Done, Done, Next], some("Both are slow")), (steps_of(&t), found(&t)[1].clone()));
    // A question at the end is a step that goes on.
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Read code", "Tell result"], None);
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { todo: Some(last), reply: true, ..t.report(Some(NeedsYou), 0) });
    assert_eq!(vec![Done, Now], steps_of(&t));
}

#[test]
fn what_it_did_while_the_helper_was_closed_is_on_its_list() {
    let missed = |t: &Test, kept: &Todo, status, task: &str| {
        t.clock.add(MINUTE);
        t.store.apply(&SessionReport { todo: Some(kept.clone()), status: Some(status), task: some(task), happened_at: Some(t.now() - 10 * SECOND), ..t.beat() });
        steps_with(t)
    };
    let of = |words: &str, state| (words.to_owned(), state);
    // With its tool
    let t = test();
    prompt(&t);
    news(&t, false, &[("1", "Read code", "", Some(Now))]);
    news(&t, false, &[("2", "Fix bug", "", Some(Next))]);
    let mut kept = Todo { steps: vec![create("1", "Read code", Some(Done)), create("2", "Fix bug", Some(Now)), create("3", "Run tests", Some(Next))], ..Todo::default() };
    assert_eq!(vec![of("Read code", Done), of("Fix bug", Now), of("Run tests", Next)], missed(&t, &kept, Working, "Fix it"));
    news(&t, false, &[("2", "", "", Some(Done))]);
    assert_eq!(vec![Done, Done, Next], steps_of(&t));
    // Another heartbeat is no news.
    kept.steps.remove(0);
    t.store.apply(&SessionReport { todo: Some(kept), status: Some(Working), happened_at: Some(t.now() - SECOND), ..t.beat() });
    assert_eq!(3, steps_of(&t).len());
    // In its own words
    let told = |states: [Option<StepState>; 3]| Todo { all: true, told: true, steps: ["Read code", "Fix bug", "Run tests"].iter().zip(states).map(|(words, state)| create("", words, state)).collect(), ..Todo::default() };
    for (status, last) in [(Working, Now), (Finished, Done)] {
        let t = test();
        prompt(&t);
        tell_steps(&t, &["Read code", "Fix bug", "Run tests"], None);
        assert_eq!(vec![Done, Done, last], missed(&t, &told([Some(Done), Some(Done), Some(Now)]), status, "Fix it").into_iter().map(|s| s.1).collect::<Vec<_>>());
    }
    // What the kind of its work has shown since then is not known there.
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Read code", "Fix bug", "Run tests"], None);
    work(&t, "read a.rs", true);
    work(&t, "edit a.rs", true);
    missed(&t, &told([Some(Now), None, None]), Working, "Fix it");
    assert_eq!(vec![Done, Now, Next], steps_of(&t));
    // The steps of a task that is over are gone.
    missed(&t, &Todo { all: true, told: true, ..Todo::default() }, Working, "Write a page");
    assert!(!t.only().has_plan());
}

#[test]
fn words_in_the_middle_of_the_work_take_nothing_from_the_list() {
    let t = test();
    prompt(&t);
    news(&t, true, &[("", "Read code", "", Some(Now)), ("", "Fix bug", "", Some(Next))]);
    t.clock.add(MINUTE);
    news(&t, true, &[("", "Read code", "", Some(Done)), ("", "Fix bug", "", Some(Now))]);
    let before = steps(&t)[0].clone();
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { task: some("Use the new one"), steers: true, ..t.report(Some(Working), 0) });
    assert_eq!((vec![Done, Now], before), (steps_of(&t), steps(&t)[0].clone()));
}

#[test]
fn of_two_steps_that_fit_as_well_the_open_one_is_meant() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Test page", "Fix page", "Test form"], Some("Fix page"));
    tell_steps(&t, &[], Some("Test"));
    assert_eq!(vec![Done, Done, Now], steps_of(&t));
}

#[test]
fn what_it_said_of_an_earlier_step_goes_with_that_step() {
    let t = test();
    prompt(&t);
    tell_steps(&t, &["Read code", "Run tests"], None);
    let standing = Standing { state: "Stuck".into(), words: "Reads the parser".into(), ..Standing::default() };
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { standing: Some(standing), if_working: true, ..t.report(None, 0) });
    work(&t, "read a.rs", true);
    assert!(t.only().standing(t.now()).is_some());
    tell_steps(&t, &[], Some("Run tests"));
    assert_eq!(None, t.only().standing(t.now()));
}
