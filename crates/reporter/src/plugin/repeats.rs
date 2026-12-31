//! The hook of each step brings along what Claude has written last, also if nothing came since the step before. Only the first of them is news: Claude may have gone on
//! to its next step meanwhile, or said in a side chat that nothing holds it up any more, and its old words must not undo that.

use super::room::lock;
use classroom_core::{SessionReport, SessionStatus, Todo};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Mutex;

/// More sessions than this never work at once.
const MOST: usize = 200;

#[derive(Clone, Default, PartialEq)]
struct Said {
    words: [Option<String>; 4],
    todo: Option<Todo>,
}

impl Said {
    fn of(report: &SessionReport) -> Said {
        // The tool for lists says neither what is done now nor what came out of it.
        let is_told = |todo: &Todo| todo.told || todo.now.is_some() || todo.found.is_some();
        let words = [&report.said, &report.tip, &report.blocker, &report.task_name].map(Clone::clone);
        Said { words, todo: report.todo.as_ref().filter(|todo| is_told(todo)).map(|todo| Todo { steps: if todo.told { todo.steps.clone() } else { Vec::new() }, all: false, ..todo.clone() }) }
    }

    fn is_empty(&self) -> bool {
        *self == Said::default()
    }
}

/// Its list without what Claude has written itself: that of its tools is always news.
fn news_of(report: &SessionReport) -> Option<Todo> {
    report.todo.clone().filter(|todo| !todo.told && (todo.all || !todo.steps.is_empty())).map(|todo| Todo { now: None, found: None, ..todo })
}

#[derive(Default)]
pub struct Repeats(Mutex<HashMap<String, Said>>);

/// Neither the beginning nor the end of a turn, nor one that repeats a whole state.
fn is_step(report: &SessionReport) -> bool {
    let is_end = report.reply || matches!(report.status, Some(SessionStatus::Finished | SessionStatus::Idle));
    report.rank < 2 && !is_end && !report.beat && !report.ended && report.task.is_none() && report.standing.is_none() && !report.if_working && report.is_own()
}

/// What an agent has said, with the key for it. Its hooks also bring along what it said last.
fn of_agent(report: &SessionReport) -> Option<(String, Said)> {
    let (agent, own) = (report.agent.as_ref().filter(|a| !a.is_empty())?, report.own.as_ref()?);
    Some((format!("{} {agent}", report.session_id), Said::of(own))).filter(|(_, said)| said.todo.is_some() && !report.agent_done)
}

impl Repeats {
    /// The report without the words that the room knows already.
    pub fn without<'a>(&self, report: &'a SessionReport) -> Cow<'a, SessionReport> {
        if let Some((key, said)) = of_agent(report) {
            // Only its steps go on without its words.
            let is_old = lock(&self.0).get(&key).is_some_and(|known| known.todo == said.todo);
            let own = report.own.as_ref().filter(|_| is_old).map(|own| SessionReport { todo: news_of(own), ..SessionReport::clone(own) });
            return own.map_or(Cow::Borrowed(report), |own| Cow::Owned(SessionReport { own: Some(Box::new(own)), ..report.clone() }));
        }
        let said = Said::of(report);
        if !is_step(report) || said.is_empty() || lock(&self.0).get(&report.session_id) != Some(&said) {
            return Cow::Borrowed(report);
        }
        Cow::Owned(SessionReport { said: None, doubt: None, tip: None, blocker: None, task_name: None, todo: news_of(report), ..report.clone() })
    }

    /// The room took it, and nothing newer was there. Returns whether Claude has written something new.
    pub fn note(&self, report: &SessionReport) -> bool {
        let mut all = lock(&self.0);
        if let Some((key, said)) = of_agent(report) {
            if all.len() >= MOST {
                all.clear();
            }
            all.insert(key, said);
            return false;
        }
        if !is_step(report) {
            if (report.rank >= 2 || report.task.is_some()) && report.is_own() || report.ended {
                all.remove(&report.session_id);
            }
            return false;
        }
        let said = Said::of(report);
        if said.is_empty() || all.get(&report.session_id) == Some(&said) {
            return false;
        }
        if all.len() >= MOST {
            all.clear();
        }
        all.insert(report.session_id.clone(), said);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::{SessionStore, StepState, SystemClock, TodoStep};
    use std::sync::Arc;

    #[test]
    fn old_words_do_not_undo_what_came_after_them() {
        let (store, repeats) = (SessionStore::new(Arc::new(SystemClock)), Repeats::default());
        let now = classroom_core::time::now() - classroom_core::MINUTE;
        let one = || store.at_work("a").unwrap();
        let of = |at: i64| SessionReport { session_id: "a".into(), machine: "m".into(), sent_at: now + at * 100, ..Default::default() };
        let tell = |report: SessionReport| {
            store.apply(&repeats.without(&report));
            one().last_sent_at == report.sent_at && repeats.note(&report)
        };
        // Its words come with each step.
        let step = |at: i64, action: &str, done: bool| {
            let steps = ["Fix login", "Run tests"].map(|words| TodoStep { words: words.into(), ..Default::default() }).into();
            SessionReport { status: Some(SessionStatus::Working), action: Some(action.into()), action_done: done, said: Some("I fix it.".into()), tip: Some("Give me a key".into()), blocker: Some("No key".into()),
                todo: Some(Todo { all: true, told: true, steps, now: Some("Fix login".into()), found: None }), ..of(at) }
        };
        let step_now = || one().steps(classroom_core::time::now()).iter().find(|s| s.state == StepState::Now).map(|s| s.words.clone());
        tell(SessionReport { status: Some(SessionStatus::Working), task: Some("Fix the login".into()), rank: 2, ..of(0) });
        assert_eq!((true, false), (tell(step(1, "edit", false)), tell(step(2, "edit", true))));
        assert_eq!((Some("Fix login".into()), "No key"), (step_now(), &*one().blocker));
        // The tests begin, so the next step has begun. A side chat says that it has its key.
        tell(step(3, "cargo test", false));
        assert_eq!(Some("Run tests".into()), step_now());
        tell(SessionReport { if_working: true, tip: Some("nothing, I'm good".into()), blocker: Some(String::new()), ..of(4) });
        tell(step(5, "cargo test", true));
        assert_eq!((Some("Run tests".into()), "", None), (step_now(), &*one().blocker, one().wish()));
        // New words count, and so do the same ones in the next turn.
        assert!(tell(SessionReport { blocker: Some("No disk".into()), ..step(6, "ls", false) }));
        assert_eq!("No disk", one().blocker);
        tell(SessionReport { status: Some(SessionStatus::Working), task: Some("Go on with the rest of it, please".into()), rank: 2, ..of(7) });
        assert!(tell(SessionReport { blocker: Some("No disk".into()), ..step(8, "ls", false) }));
        assert_eq!("No disk", one().blocker);
        // So with a line that only names the step.
        let next = |at: i64| SessionReport { todo: Some(Todo { now: Some("Fix login".into()), ..Default::default() }), said: None, tip: None, blocker: None, ..step(at, "ls", true) };
        assert!(tell(next(9)) && repeats.without(&next(10)).todo.is_none());
        // A list of its tools is no words.
        let list = SessionReport { todo: Some(Todo { all: true, ..Default::default() }), blocker: Some("No disk".into()), ..step(11, "ls", true) };
        assert!(tell(list.clone()) && repeats.without(&list).todo.is_some());
    }

    /// The same words at the end of the next turn. On another computer no report has a rank.
    #[test]
    fn each_end_of_a_turn_has_its_words() {
        let repeats = Repeats::default();
        let step = SessionReport { session_id: "a".into(), said: Some("Done.".into()), tip: Some("Give me a key".into()), ..Default::default() };
        let end = SessionReport { status: Some(SessionStatus::Finished), ..step.clone() };
        repeats.note(&step);
        assert_eq!(end, *repeats.without(&end));
        repeats.note(&end);
        repeats.note(&SessionReport { task: Some("Next".into()), said: None, tip: None, ..step.clone() });
        assert_eq!(step, *repeats.without(&step));
    }

    #[test]
    fn an_agent_tells_its_step_once() {
        let repeats = Repeats::default();
        let of = |now: &str| {
            let own = SessionReport { task: Some("Read it".into()), todo: Some(Todo { now: Some(now.into()), ..Default::default() }), ..Default::default() };
            SessionReport { session_id: "a".into(), agent: Some("x".into()), own: Some(Box::new(own)), ..Default::default() }
        };
        let step = |report: &SessionReport| repeats.without(report).own.as_ref().unwrap().todo.is_some();
        assert!(step(&of("Fix it")) && !repeats.note(&of("Fix it")));
        assert!(!step(&of("Fix it")) && step(&of("Test it")));
        assert!(step(&SessionReport { agent: Some("y".into()), ..of("Fix it") }));
        assert_eq!(Some("Read it"), repeats.without(&of("Fix it")).own.as_ref().unwrap().task.as_deref());
    }

    #[test]
    fn a_report_that_was_overtaken_does_not_count() {
        let repeats = Repeats::default();
        let report = SessionReport { session_id: "a".into(), said: Some("One".into()), ..Default::default() };
        assert!(repeats.without(&report).said.is_some() && repeats.without(&report).said.is_some(), "nobody has noted it");
        assert!(repeats.note(&report) && repeats.without(&report).said.is_none());
        for i in 0..1000 {
            repeats.note(&SessionReport { session_id: i.to_string(), ..report.clone() });
        }
        assert!(lock(&repeats.0).len() <= MOST);
    }
}
