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

impl Worry {
    /// A command of it will not end by itself. In older versions of T3 Code, a message is read only after the command, so that
    /// one is stopped first.
    pub const HANGS: &str = "Its command hangs";
}

impl Session {
    /// The message of the teacher helps with the task that it has, and is no new one.
    pub(crate) fn is_hint(&self, prompt: &str) -> bool {
        let said = [self.worry.as_ref().map(|w| &w.say), self.verdict.as_ref().map(|v| &v.say), self.idea.as_ref().map(|i| &i.say), self.nudge.as_ref().map(|n| &n.say)];
        let prompt = crate::text::clean(prompt, 300);
        prompt == crate::resume::PICK_UP || !prompt.is_empty() && said.into_iter().flatten().any(|say| *say == prompt)
    }

    /// Whether the classroom has worded this prompt: a hint or a boost. So it says nothing about what the person likes.
    pub fn is_from_here(&self, prompt: &str) -> bool {
        self.is_hint(prompt) || crate::boost::is_boost(prompt)
    }

    /// Whether the message of the teacher helps only once the command is stopped.
    pub fn has_to_stop(&self, now: Time) -> bool {
        self.worry(now).is_some_and(|w| w.head == Worry::HANGS)
    }

    /// Only while it works, and only about the task that it has now. Whoever was cut off gets nothing but the message to go on.
    pub fn worry(&self, now: Time) -> Option<&Worry> {
        let fits = |w: &Worry| match self.status_at(now) {
            SessionStatus::Working | SessionStatus::Quiet => true,
            SessionStatus::Failed => w.say == crate::resume::PICK_UP,
            _ => false,
        };
        self.worry.as_ref().filter(|w| !w.is_over && w.task_sent_at == self.task_sent_at && fits(w))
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
        // A command that hangs has to be stopped first, and is silent for long.
        assert!(store.set_worry("a", Some(Worry { head: Worry::HANGS.into(), ..session.worry(now).unwrap().clone() })));
        let (hangs, late) = (store.snapshot().remove(0), now + 16 * crate::MINUTE);
        assert_eq!(hangs.status_at(late), SessionStatus::Quiet);
        assert!(hangs.has_to_stop(late) && !session.has_to_stop(now));
        assert_eq!((next(late), &*hangs.advice(late)), (NextStep::Go, "Its command hangs. Copy my message."));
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
