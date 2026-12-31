//! Whether the person has answered a Claude of this computer in T3 Code itself. A question is only over if it was seen there and is gone:
//! whoever still waits must never look as if they worked.

use super::room::lock;
use classroom_core::{Session, SessionStatus, Time, SECOND};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// A new question is looked at often, and an old one seldom.
const SOON: Time = SECOND;
const LATER: Time = 10 * SECOND;

#[derive(Default)]
struct Seen {
    /// The requests and their calls, and when they were seen last.
    all: Vec<(String, String)>,
    at: Time,
    looked: Time,
}

/// What was answered: these calls, and everything that came until then.
#[derive(Debug, PartialEq)]
pub struct Over {
    pub calls: Vec<String>,
    pub until: Time,
}

#[derive(Default)]
pub struct Answers {
    is_busy: AtomicBool,
    seen: Mutex<HashMap<String, Seen>>,
}

impl Answers {
    /// Whom to look at now, if somebody waits and it is time. Then `is_over` has to follow.
    pub fn next<'a>(&self, sessions: impl Iterator<Item = &'a Session>, now: Time) -> Option<String> {
        if self.is_busy.load(Ordering::Relaxed) {
            return None;
        }
        let since = |s: &Session| s.questions.iter().filter(|q| q.waits_in_t3()).map(|q| q.at).max();
        let waiting: Vec<(&str, Time)> = sessions.filter(|s| s.status_at(now) == SessionStatus::NeedsYou).filter_map(|s| Some((s.key(), since(s)?))).collect();
        let mut seen = lock(&self.seen);
        seen.retain(|key, _| waiting.iter().any(|(k, _)| k == key));
        let looked = |key: &str| seen.get(key).map_or(0, |s| s.looked);
        let is_due = |(key, since): &&(&str, Time)| !(0..((now - since) / 10).clamp(SOON, LATER)).contains(&(now - looked(key)));
        let key = waiting.iter().filter(is_due).min_by_key(|(key, _)| looked(key))?.0.to_owned();
        seen.entry(key.clone()).or_default().looked = now;
        self.is_busy.store(true, Ordering::Relaxed);
        Some(key)
    }

    pub fn is_over(&self) {
        self.is_busy.store(false, Ordering::Relaxed);
    }

    /// `all`: what waits in T3 Code at `now`. None: nothing was answered.
    pub fn learn(&self, key: &str, all: Vec<(String, String)>, now: Time) -> Option<Over> {
        let mut seen = lock(&self.seen);
        let seen = seen.get_mut(key)?;
        let gone: Vec<_> = seen.all.iter().filter(|old| !all.iter().any(|new| new.0 == old.0)).map(|old| old.1.clone()).collect();
        // What came after the last look can be too new for T3 Code.
        let until = if all.is_empty() { seen.at } else { 0 };
        (seen.all, seen.at) = (all, now);
        (!gone.is_empty()).then(|| Over { calls: gone.into_iter().filter(|call| !call.is_empty()).collect(), until })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::{FakeClock, SessionReport, SessionStore};
    use std::sync::Arc;

    #[test]
    fn a_question_is_over_once_it_is_gone_in_t3_code() {
        let start = 1_790_000_000_000;
        let clock = Arc::new(FakeClock::new(start));
        let store = SessionStore::new(clock);
        let ask = |call: &str, at| {
            let status = Some(SessionStatus::NeedsYou);
            store.apply(&SessionReport { sent_at: start + at, machine: "pc".into(), session_id: "a".into(), status, call: Some(call.into()), activity: Some(call.into()), ..Default::default() });
        };
        let answers = Answers::default();
        let waits = |call: &str| (format!("r {call}"), call.to_owned());
        let look = |at, all: &[&str]| {
            let one = store.at_work("a").unwrap();
            let key = answers.next([&*one].into_iter(), start + at)?;
            answers.is_over();
            let over = answers.learn(&key, all.iter().map(|call| waits(call)).collect(), start + at)?;
            store.answered_calls(&key, &over.calls, over.until);
            Some(store.at_work("a").unwrap().questions.len())
        };
        ask("one", 0);
        assert_eq!(None, look(500, &[]), "T3 Code does not know it yet");
        assert_eq!(None, look(1500, &["one"]));
        ask("two", 1600);
        assert_eq!(None, look(1700, &["one"]), "not so soon again");
        assert_eq!(Some(1), look(2600, &["two"]), "the first one was allowed");
        ask("three", 3000);
        assert_eq!(Some(1), look(3700, &[]), "the newest one is still on its way");
        assert_eq!(SessionStatus::NeedsYou, store.at_work("a").unwrap().status);
        assert_eq!((None, Some(0)), (look(4800, &["three"]), look(5900, &[])));
        assert_eq!(SessionStatus::Working, store.at_work("a").unwrap().status);
        assert_eq!(None, look(9000, &[]), "nobody waits any more");
    }
}
