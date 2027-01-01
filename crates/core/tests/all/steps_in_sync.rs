//! Whole random tasks whose true steps are known. After every event, the card is compared with them.

use crate::random_life::Random;
use crate::*;
use SessionStatus::*;
use StepState::*;

type Shown = Vec<(String, StepState)>;

fn shown(t: &Test) -> Shown {
    let all = t.only().steps(t.now());
    let view = in_view(&all);
    assert!(all.iter().position(|s| s.state == Now).is_none_or(|now| view.contains(&now)), "the present step is folded: {view:?} {all:?}");
    all.into_iter().map(|s| (s.words, s.state)).collect()
}

fn begin(t: &Test) {
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { task: some("Fix it"), ..t.report(Some(Working), 0) });
}

/// The tools for lists: steps are added, renamed, begun, done out of order, opened again and deleted. Hooks overtake each other, words of the person come in between,
/// and the helper is closed for a while.
#[test]
fn the_card_is_the_list_of_the_tool() {
    let mut events = 0;
    for seed in 0..300 {
        let (t, mut dice) = (test(), Random(seed));
        begin(&t);
        let mut truth: Vec<(String, String, StepState)> = Vec::new();
        let (mut kept, mut late, mut made, mut is_closed, mut has_missed) = (Todo::default(), Vec::new(), 0, false, false);
        let is_whole = seed % 2 == 0;
        for _ in 0..40 {
            t.clock.add(200);
            let at = dice.next(truth.len().max(1) as i64) as usize;
            let mut step = TodoStep::default();
            match dice.next(8) {
                0..=2 => {
                    made += 1;
                    // Some have the same words.
                    step = TodoStep { id: made.to_string(), words: format!("Step {}", made % 7), state: Some(Next), ..step };
                    truth.push((step.id.clone(), step.words.clone(), Next));
                }
                _ if truth.is_empty() => continue,
                3 => step.words = format!("Other {}", dice.next(99)),
                4 => step.gone = true,
                5 => step.state = Some(Next),
                6 => step.state = Some(Now),
                _ => step.state = Some(Done),
            }
            if step.id.is_empty() {
                step.id.clone_from(&truth[at].0);
                if !step.words.is_empty() {
                    truth[at].1.clone_from(&step.words);
                }
                truth[at].2 = step.state.unwrap_or(truth[at].2);
                if step.gone {
                    truth.remove(at);
                }
            }
            if is_whole && truth.len() > 1 && dice.next(4) == 0 {
                let to = dice.next(truth.len().max(1) as i64) as usize;
                truth.swap(0, to);
            }
            // Two calls about the same step never run side by side.
            if late.iter().any(|(id, _): &(String, SessionReport)| *id == step.id) {
                late.drain(..).for_each(|(_, report)| _ = t.store.apply(&report));
            }
            let id = step.id.clone();
            let todo = if is_whole {
                Todo { all: true, steps: truth.iter().map(|s| TodoStep { words: s.1.clone(), state: Some(s.2), ..TodoStep::default() }).collect(), ..Todo::default() }
            } else {
                Todo { steps: vec![step], ..Todo::default() }
            };
            kept.add(&todo, false);
            let last = t.now();
            late.push((id, SessionReport { action: some("todowrite"), action_done: true, todo: Some(todo), ..t.report(Some(Working), 0) }));
            is_closed = if is_closed { dice.next(4) != 0 } else { dice.next(25) == 0 };
            if is_closed {
                has_missed = true;
                late.clear();
                continue;
            }
            // The newest can arrive first.
            if dice.next(3) == 0 && late.len() < 4 {
                continue;
            }
            while !late.is_empty() {
                let (_, next) = late.remove(dice.next(late.len() as i64) as usize);
                t.store.apply(&next);
                events += 1;
                shown(&t);
            }
            if std::mem::take(&mut has_missed) || dice.next(20) == 0 {
                t.clock.add(SECOND);
                t.store.apply(&SessionReport { todo: Some(kept.clone()), status: Some(Working), happened_at: Some(last + 1), task: some("Fix it"), ..t.beat() });
            } else if dice.next(20) == 0 {
                t.store.apply(&SessionReport { task: some("Use blue"), steers: true, ..t.report(Some(Working), 1) });
            }
            let words: Shown = truth.iter().map(|s| (s.1.clone(), s.2)).collect();
            assert_eq!(words, shown(&t), "seed {seed}, whole {is_whole}");
        }
    }
    println!("{events} events");
    assert!(events > 4000, "{events}");
}

/// Claude tells its steps, and where it is. It says so in slightly other words, late, or not at all.
#[test]
fn the_card_goes_along_with_the_steps_it_told() {
    const STEPS: [(&str, &str); 9] = [("Read code", "read a.rs"), ("Fix the parser", "edit a.rs"), ("Run tests", "cargo test"), ("Clean up docs", "edit b.md"), ("Look for bugs", "grep"),
        ("Run tests", "cargo test"), ("תקן את הבאג", "edit c.rs"), ("修复登录页面", "edit d.rs"), ("Commit it", "git commit")];
    let (mut events, mut wrong, mut wrong_told, mut slowest, mut changes) = (0, 0, 0, 0, 0);
    for seed in 0..400 {
        let (t, mut dice) = (test(), Random(seed));
        begin(&t);
        let mut steps: Vec<_> = STEPS.into_iter().filter(|_| dice.next(4) != 0).collect();
        // Nobody can tell which of two that follow each other is meant.
        steps.dedup();
        let list = || Todo { all: true, told: true, steps: steps.iter().map(|s| TodoStep { words: s.0.into(), ..TodoStep::default() }).collect(), ..Todo::default() };
        let (mut todo, mut highest, mut kept) = (Some(list()), 0, Todo::default());
        for (now, (words, action)) in steps.iter().enumerate() {
            let forgets = now > 0 && dice.next(6) == 0;
            if now > 0 {
                let said = match dice.next(5) { 0 => format!("**{words}**"), 1 => format!("{}. {words}", now + 1), 2 => words.to_uppercase(), 3 => words.replace("the ", ""), _ => (*words).into() };
                todo = Some(Todo { now: Some(said).filter(|_| !forgets), found: Some(format!("Found {now}")), ..if dice.next(6) == 0 { list() } else { Todo::default() } });
            }
            let (mut waits, count) = (0, 1 + dice.next(4));
            changes += 1;
            for i in 0..count {
                t.clock.add(SECOND);
                let todo = todo.take();
                todo.iter().for_each(|todo| kept.add(todo, false));
                let begin = SessionReport { action: some(action), call: some(&format!("{now}-{i}")), todo, ..t.report(Some(Working), 0) };
                let end = SessionReport { action_done: true, todo: None, ..t.report(Some(Working), 100) };
                let both = [begin.clone(), SessionReport { action: some(action), call: begin.call.clone(), ..end }];
                for report in &both {
                    t.store.apply(report);
                    events += 1;
                    let all = shown(&t);
                    let present: Vec<usize> = all.iter().enumerate().filter(|s| s.1.1 == Now).map(|s| s.0).collect();
                    assert_eq!(1, present.len(), "seed {seed}: {all:?}");
                    assert!(all[..present[0]].iter().all(|s| s.1 == Done) && all[present[0] + 1..].iter().all(|s| s.1 == Next), "seed {seed}: {all:?}");
                    assert!(present[0] >= highest && present[0] <= now, "seed {seed}: it goes back, or runs ahead: {now} {all:?}");
                    highest = present[0];
                    let is_wrong = highest != now;
                    wrong += usize::from(is_wrong);
                    wrong_told += usize::from(is_wrong && !forgets);
                    waits += usize::from(is_wrong);
                                    }
            }
            slowest = slowest.max(if forgets { 0 } else { waits });
        }
        t.clock.add(SECOND);
        t.store.apply(&t.report(Some(Finished), 0));
        assert!(shown(&t).iter().take(highest + 1).all(|s| s.1 == Done));
    }
    println!("{events} events, {changes} changes, {wrong} wrong, {wrong_told} although it was told, slowest {slowest}");
    assert_eq!((0, 0), (wrong_told, slowest), "what it told stands there with the same event");
}
