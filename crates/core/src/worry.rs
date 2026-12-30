//! What the teacher has seen when it looked at the work of a Claude: something that the person should know. See `plugin/watch.rs`.

use crate::{time, Session, SessionStatus, Time};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Worry {
    /// A few words: what is the matter.
    pub head: String,
    /// What it did, in one sentence.
    pub seen: String,
    /// A message to it that could help. Only the person sends it.
    pub say: String,
    /// It is about this prompt, and no later one.
    #[serde(with = "time::iso")]
    pub task_sent_at: Time,
    /// The person has sent the message, or said that nothing is wrong.
    pub is_over: bool,
}

impl Session {
    /// The message of the teacher helps with the task that it has, and is no new one.
    pub(crate) fn is_hint(&self, prompt: &str) -> bool {
        self.worry.as_ref().is_some_and(|w| w.say == crate::text::clean(prompt, 300))
    }

    /// Only while it works, and only about the task that it has now.
    pub fn worry(&self, now: Time) -> Option<&Worry> {
        self.worry.as_ref().filter(|w| !w.is_over && w.task_sent_at == self.task_sent_at && self.status_at(now) == SessionStatus::Working)
    }
}

#[cfg(test)]
mod tests {
    use crate::{FakeClock, Mood, NextStep, Productive, SessionReport, SessionStatus, SessionStore, Worry, SECOND};
    use std::sync::Arc;

    #[test]
    fn a_worry_calls_the_person_until_there_is_a_new_message() {
        let clock = Arc::new(FakeClock::new(1_790_000_000_000));
        let store = SessionStore::new(clock.clone());
        let tell = |task: &str, at| store.apply(&SessionReport { sent_at: at, machine: "pc".into(), session_id: "a".into(), status: Some(SessionStatus::Working), task: Some(task.into()), ..Default::default() });
        let now = 1_790_000_000_000;
        tell("Fix it", now);
        let next = |now| Productive::new(false).next_step(None, false, &store.snapshot(), now);
        assert_eq!(next(now), NextStep::Nobody);
        let worry = Worry { head: "It is off track".into(), seen: "It writes a game.".into(), say: "Stop.".into(), task_sent_at: store.snapshot()[0].task_sent_at, is_over: false };
        assert!(store.set_worry("a", Some(worry.clone())) && !store.set_worry("a", Some(worry)) && !store.set_worry("b", None));
        let session = store.snapshot().remove(0);
        let insight = session.insight(now).unwrap();
        assert_eq!((insight.mood, &*insight.head, &*insight.hint), (Mood::Stuck, "It is off track", "It writes a game."));
        assert_eq!((next(now), &*session.advice(now)), (NextStep::Go, "It is off track. Copy my message."));
        // It is still known after a restart.
        let again = SessionStore::new(clock.clone());
        again.load(&store.save());
        assert!(again.snapshot()[0].worry(now).is_some());
        clock.add(SECOND);
        // What the teacher wrote is no new task.
        store.end_worry("a");
        assert!(store.snapshot()[0].worry(now).is_none());
        tell("Stop.", now + SECOND);
        assert_eq!(store.snapshot()[0].task, "Fix it");
        clock.add(SECOND);
        tell("Do this instead", now + 2 * SECOND);
        assert_eq!(store.snapshot()[0].task, "Do this instead");
        assert!(store.snapshot()[0].worry(now + 2 * SECOND).is_none() && next(now + 2 * SECOND) == NextStep::Nobody);
    }
}
