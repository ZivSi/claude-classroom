mod aides;
mod boost;
mod core;
mod golden;
mod hostile;
mod insight;
mod markdown;
mod permission;
mod plan;
mod productive;
mod prompt;
mod random_life;
mod scenario;
mod steps_in_sync;

use classroom_core::*;
use std::sync::Arc;

pub const NOON: Time = 1_767_268_800_000; // 2026-01-01, 12:00

pub struct Test {
    pub clock: Arc<FakeClock>,
    pub store: Arc<SessionStore>,
}

pub fn test() -> Test {
    let clock = Arc::new(FakeClock::new(NOON));
    Test { store: Arc::new(SessionStore::new(clock.clone())), clock }
}

impl Test {
    pub fn now(&self) -> Time {
        self.clock.now()
    }

    pub fn another(&self) -> SessionStore {
        SessionStore::new(self.clock.clone())
    }

    pub fn only(&self) -> Arc<Session> {
        let mut all = self.store.snapshot();
        assert_eq!(1, all.len());
        all.remove(0)
    }

    pub fn status(&self) -> SessionStatus {
        self.only().status_at(self.now())
    }

    /// Of the session "s1", at some milliseconds from now.
    pub fn report(&self, status: Option<SessionStatus>, ms: i64) -> SessionReport {
        SessionReport { sent_at: self.now() + ms, machine: "PC".into(), session_id: "s1".into(), status, ..Default::default() }
    }

    pub fn apply(&self, status: Option<SessionStatus>, ms: i64) -> bool {
        self.store.apply(&self.report(status, ms))
    }

    pub fn beat(&self) -> SessionReport {
        SessionReport { beat: true, ..self.report(None, 0) }
    }

    /// The app looks every ten seconds.
    pub fn pass(&self, ms: i64) {
        for _ in 0..(ms + 9 * SECOND) / (10 * SECOND) {
            self.clock.add(10 * SECOND);
            self.store.snapshot();
        }
    }
}

pub fn some(text: &str) -> Option<String> {
    Some(text.into())
}
