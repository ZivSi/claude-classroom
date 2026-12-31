//! How a Claude on another computer sees its own work: no hook of ours can go along with its prompts, so it is asked now and then, in a side chat that
//! is gone again afterwards (`Remote::ask_itself`). It answers in the same lines that a Claude of this computer writes (`hook_translator::sort_out`).
//! That costs tokens, so only while advanced monitoring is on, somebody looks at the room, and the Claude has done something new.

use super::room::lock;
use crate::hook_translator::Words;
use classroom_core::{Session, SessionReport, SessionStatus, Time, MINUTE, SECOND};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// A short answer is over before this, and needs no question.
const FIRST: (i64, u32) = (20 * SECOND, 2);
/// And then again after so long, with so many new steps.
const AGAIN: (i64, u32) = (5 * MINUTE, 5);

/// One question to one Claude.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub key: String,
    pub environment: String,
    pub thread: String,
    task_sent_at: Time,
}

#[derive(Default)]
pub struct Itself {
    /// One question at a time.
    is_busy: AtomicBool,
    /// For each: its task, its steps then, and when.
    asked: Mutex<HashMap<String, (Time, u32, Time)>>,
}

impl Itself {
    /// Whom to ask now, whoever has waited longest first. Call `is_over` after it.
    pub fn next(&self, sessions: &[Arc<Session>], now: Time) -> Option<Question> {
        if self.is_busy.load(Ordering::Acquire) {
            return None;
        }
        let mut asked = lock(&self.asked);
        asked.retain(|key, _| sessions.iter().any(|s| s.key() == key));
        let since = |s: &Session| match asked.get(s.key()) {
            Some((task, steps, at)) if *task == s.task_sent_at => (*at, *steps, AGAIN),
            _ => (s.task_sent_at, 0, FIRST),
        };
        let is_due = |s: &Session| {
            let (at, steps, (patience, news)) = since(s);
            now - at >= patience && s.trail.steps() >= steps + news
        };
        // An agent of another chat is asked by that one, and a side chat has no side chat.
        let can_tell = |s: &Session| s.t3_parent.is_none() && !s.is_aside() && !s.is_away() && s.status_at(now) == SessionStatus::Working && !s.is_waiting(now);
        let session = sessions.iter().filter(|s| can_tell(s) && is_due(s)).min_by_key(|s| since(s).0)?;
        let question = Question { key: session.key().into(), environment: session.t3_environment.clone()?, thread: session.t3_thread.clone()?, task_sent_at: session.task_sent_at };
        asked.insert(question.key.clone(), (session.task_sent_at, session.trail.steps(), now));
        self.is_busy.store(true, Ordering::Release);
        Some(question)
    }

    pub fn is_over(&self) {
        self.is_busy.store(false, Ordering::Release);
    }
}

/// What its answer changes. Nothing: the person has written something new meanwhile, or its turn is over, or it said nothing of use.
pub fn learn(question: &Question, session: &Session, words: Words, now: Time) -> Vec<SessionReport> {
    let is_same = session.task_sent_at == question.task_sent_at && session.status_at(now) == SessionStatus::Working;
    if !is_same || (&words.tip, &words.name, &words.todo, &words.blocker) == (&None, &None, &None, &None) {
        return Vec::new();
    }
    let mut todo = words.todo;
    if session.has_plan() {
        // Its own list is better than what it remembers of it, and each answer has other words for the same steps.
        todo.iter_mut().for_each(|t| (t.all, t.told, t.steps) = (false, false, Vec::new()));
    }
    let about = SessionReport {
        // Right after what is known, by the clock of those reports: it must not overtake what the chat itself does meanwhile.
        sent_at: session.last_sent_at + 1,
        machine: session.machine.clone(),
        session_id: session.key().into(),
        t3_environment: session.t3_environment.clone(),
        t3_thread: session.t3_thread.clone(),
        if_working: true,
        ..Default::default()
    };
    // A name comes in a report of its own.
    let name = words.name.map(|name| SessionReport { task_name: Some(name), ..about.clone() });
    let todo = todo.filter(|t| t.now.is_some() || !t.steps.is_empty());
    name.into_iter().chain([SessionReport { tip: words.tip, todo, blocker: words.blocker, ..about }]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook_translator::sort_out;
    use classroom_core::{SessionStore, SystemClock};

    fn report(key: &str, at: Time) -> SessionReport {
        SessionReport { session_id: key.into(), machine: "box".into(), sent_at: at, status: Some(SessionStatus::Working), t3_environment: Some("far".into()), t3_thread: Some(format!("t-{key}")), ..Default::default() }
    }

    /// Works since so long, with so many steps.
    fn work(store: &SessionStore, key: &str, since: Time, steps: i64) {
        store.apply(&SessionReport { task: Some("Fix the login".into()), ..report(key, since) });
        more(store, key, since, steps);
    }

    fn more(store: &SessionStore, key: &str, since: Time, steps: i64) {
        for step in 1..=steps {
            store.apply(&SessionReport { action: Some("cargo test".into()), action_done: true, call: Some(format!("{since}-{step}")), ..report(key, since + step) });
        }
    }

    #[test]
    fn asks_only_who_works_and_has_news() {
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        let next = |at: Time| {
            let found = itself.next(&store.snapshot(), at).map(|q| q.key);
            itself.is_over();
            found
        };
        work(&store, "a", now - 10 * SECOND, 9);
        work(&store, "b", now - 40 * SECOND, 1);
        assert_eq!(None, next(now), "too new, or hardly a step");
        work(&store, "c", now - 50 * SECOND, 3);
        assert_eq!((Some("c".into()), None), (next(now), next(now + SECOND)));
        assert_eq!((Some("a".into()), None), (next(now + 15 * SECOND), next(now + 6 * MINUTE)), "nothing new");
        more(&store, "c", now, 5);
        assert_eq!((None, Some("c".into())), (next(now + 4 * MINUTE), next(now + 5 * MINUTE + SECOND)));
        store.apply(&SessionReport { status: Some(SessionStatus::Finished), ..report("a", now + 9) });
        store.apply(&SessionReport { t3_parent: Some("t-c".into()), ..report("b", now + 9) });
        more(&store, "a", now - 5 * SECOND, 20);
        more(&store, "b", now + 10, 20);
        assert_eq!(None, next(now + 9 * MINUTE), "done, or an agent");
    }

    #[test]
    fn one_question_at_a_time() {
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        work(&store, "a", now - MINUTE, 3);
        work(&store, "b", now - MINUTE, 3);
        assert!(itself.next(&store.snapshot(), now).is_some() && itself.next(&store.snapshot(), now).is_none());
        itself.is_over();
        assert!(itself.next(&store.snapshot(), now).is_some());
    }

    #[test]
    fn its_answer_is_on_the_card_until_it_is_over() {
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        let one = || store.at_work("a").unwrap();
        work(&store, "a", now - MINUTE, 3);
        let question = itself.next(&store.snapshot(), now).unwrap();
        let said = "TASK: Login fix\nSTEPS: Read code (to see it) > Fix login (it fails) > Run tests (to be sure)\nSTEP: Fix login\nBLOCKED: The test server is down\nTIP: Start the test server";
        let tell = |reports: Vec<SessionReport>| assert!(!reports.is_empty() && reports.iter().all(|r| store.apply(r)));
        tell(learn(&question, &one(), sort_out(said), now));
        let s = one();
        assert_eq!(("Login fix", "The test server is down", Some("Start the test server"), 3), (&*s.task_name, &*s.blocker, s.wish(), s.steps(now).len()));
        assert_eq!((SessionStatus::Working, "cargo test"), (s.status, &*s.action), "what it does stays");
        // The next answer has other words for its steps, and it goes on with the last one.
        tell(learn(&question, &s, sort_out("STEPS: Look > Repair > Test\nSTEP: Run tests\nBLOCKED: nothing\nTIP: nothing, I'm good"), now));
        assert_eq!((3, "", None), (one().steps(now).len(), &*one().blocker, one().wish()));
        assert_eq!("Run tests", one().steps(now).iter().find(|s| s.state == classroom_core::StepState::Now).unwrap().words);

        store.apply(&SessionReport { blocker: Some("No key".into()), ..report("a", now) });
        assert_eq!("No key", one().blocker);
        store.apply(&SessionReport { said: Some("I found the key.".into()), ..report("a", now + 1) });
        assert_eq!("", one().blocker, "it goes on");
        // Too late: the person has written something else, or its turn is over.
        let none = || learn(&question, &one(), sort_out(said), now).is_empty();
        assert!(!none() && learn(&question, &one(), sort_out("I am working on it."), now).is_empty());
        store.apply(&SessionReport { status: Some(SessionStatus::Finished), ..report("a", now + 2) });
        assert!(none());
        store.apply(&SessionReport { task: Some("Now write the docs for all of it, please".into()), ..report("a", now + 3) });
        assert!(none());
    }
}
