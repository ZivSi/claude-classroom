//! Compares what the room says about the Claudes of this computer with what T3 Code says. Both hear it in different ways, and a hook can get lost:
//! Claude Code was killed, the computer slept, or the helper was away. Only a difference that stays counts, since each of the two can be a moment late.

use super::remote::{is_busy, string};
use super::room::lock;
use classroom_core::{Session, SessionStatus, Time, SECOND};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const EVERY: Time = 5 * SECOND;
/// So long both have to say the same two different things.
const STAYS: Time = 8 * SECOND;

/// What T3 Code says instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Really {
    Works,
    /// Its turn is over, however that ended.
    IsOver,
}

#[derive(Default)]
pub struct Sync {
    is_busy: AtomicBool,
    looked: Mutex<Time>,
    /// For each: what is different, its last report then, and since when.
    odd: Mutex<HashMap<String, (Really, Time, Time)>>,
}

impl Sync {
    /// Whether it is time. Call `is_over` after it.
    pub fn begins(&self, now: Time) -> bool {
        let mut looked = lock(&self.looked);
        if (0..EVERY).contains(&(now - *looked)) || self.is_busy.swap(true, Ordering::AcqRel) {
            return false;
        }
        *looked = now;
        true
    }

    pub fn is_over(&self) {
        self.is_busy.store(false, Ordering::Release);
    }

    /// Who has to be corrected, and the chat of each.
    pub fn compare<'a>(&self, sessions: &[Arc<Session>], threads: &'a [Value], now: Time) -> Vec<(Arc<Session>, &'a Value, Really)> {
        let mut odd = lock(&self.odd);
        let before = std::mem::take(&mut *odd);
        let mut wrong = Vec::new();
        for s in sessions {
            let Some(thread) = threads.iter().find(|t| s.t3_thread.as_deref() == Some(string(t, "id"))) else { continue };
            let Some(really) = difference(s, thread, now) else { continue };
            let since = before.get(s.key()).filter(|(was, last, _)| (*was, *last) == (really, s.last_sent_at)).map_or(now, |(_, _, since)| *since);
            if now - since >= STAYS {
                wrong.push((s.clone(), thread, really));
            } else {
                odd.insert(s.key().to_owned(), (really, s.last_sent_at, since));
            }
        }
        wrong
    }
}

fn difference(s: &Session, thread: &Value, now: Time) -> Option<Really> {
    let status = string(thread, "status");
    let waits = !thread["pendingRuntimeRequest"].is_null();
    match s.status_at(now) {
        // Whoever waits for something in the background has ended its turn, and still works.
        SessionStatus::Quiet if status == "running" && !waits => Some(Really::Works),
        SessionStatus::Working | SessionStatus::Quiet if !s.waits && s.jobs.is_empty() && s.crew_at(now).is_empty() => (!status.is_empty() && !is_busy(status) && !waits).then_some(Really::IsOver),
        SessionStatus::Finished | SessionStatus::Idle => (status == "running" && !waits).then_some(Really::Works),
        // An error or a question at the end of a turn. What waits in T3 Code itself is looked after in `answers.rs`.
        SessionStatus::NeedsYou | SessionStatus::Failed if s.questions.iter().all(|q| q.reply || q.error.is_some()) => (status == "running" && !waits).then_some(Really::Works),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::{FakeClock, SessionReport, SessionStore};
    use serde_json::json;

    #[test]
    fn only_a_difference_that_stays_is_corrected() {
        let start = 1_790_000_000_000;
        let clock = Arc::new(FakeClock::new(start));
        let store = SessionStore::new(clock);
        let sync = Sync::default();
        let tell = |at: Time, status, more: SessionReport| assert!(store.apply(&SessionReport { sent_at: start + at, machine: "pc".into(), session_id: "a".into(), status: Some(status), t3_environment: Some("e".into()), t3_thread: Some("t".into()), ..more }));
        let look = |at: Time, status: &str, asks: bool| {
            let threads = [json!({ "id": "t", "status": status, "pendingRuntimeRequest": if asks { json!({}) } else { Value::Null } })];
            sync.compare(&store.snapshot(), &threads, start + at).into_iter().map(|w| w.2).next()
        };
        tell(0, SessionStatus::Working, SessionReport { task: Some("Fix it".into()), ..Default::default() });
        assert_eq!([None, None, None], [look(0, "running", false), look(5000, "completed", false), look(10_000, "completed", false)]);
        assert_eq!(Some(Really::IsOver), look(13_000, "interrupted", false));
        // Something has happened meanwhile, so it begins anew.
        assert_eq!(None, look(20_000, "completed", false));
        tell(21_000, SessionStatus::Working, SessionReport::default());
        assert_eq!([None, None], [look(29_000, "completed", false), look(33_000, "running", false)]);
        // It waits for a command in the background.
        tell(34_000, SessionStatus::Working, SessionReport { waits: true, ..Default::default() });
        assert_eq!([None, None], [look(35_000, "completed", false), look(50_000, "completed", false)]);
        tell(51_000, SessionStatus::Finished, SessionReport::default());
        assert_eq!([None, Some(Really::Works)], [look(52_000, "running", false), look(61_000, "running", false)]);
        // Whoever waits for a yes is never taken for somebody who works.
        tell(62_000, SessionStatus::NeedsYou, SessionReport { call: Some("c".into()), activity: Some("Allow x?".into()), ..Default::default() });
        assert_eq!([None, None], [look(63_000, "running", false), look(80_000, "running", false)]);
        // A question at the end of a turn, and it was answered.
        tell(81_000, SessionStatus::Working, SessionReport { task: Some("Go".into()), ..Default::default() });
        tell(82_000, SessionStatus::NeedsYou, SessionReport { reply: true, activity: Some("Which one?".into()), ..Default::default() });
        assert_eq!([None, Some(Really::Works)], [look(83_000, "running", false), look(92_000, "running", false)]);
    }

    #[test]
    fn looks_every_few_seconds_and_one_at_a_time() {
        let sync = Sync::default();
        let at = 1_790_000_000_000;
        assert!(sync.begins(at) && !sync.begins(at + EVERY));
        sync.is_over();
        assert!(!sync.begins(at + SECOND) && sync.begins(at + 2 * EVERY));
    }
}
