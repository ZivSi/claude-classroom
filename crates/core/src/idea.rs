//! One tip of the teacher that is made for this work: something open that the rules cannot see. Nothing is wrong, so it calls nobody loudly. See `plugin/tips.rs`.

use crate::{Session, SessionStatus, Time, Worry};

impl Session {
    /// The tip, in the same form as a worry, as long as it fits. What Claude asks for and what goes wrong come first. The helper takes it away once it is old.
    pub fn idea(&self, now: Time) -> Option<&Worry> {
        let is_free = || self.status_at(now) == SessionStatus::Working && !self.waits && self.wish().is_none() && self.worry(now).is_none();
        self.idea.as_ref().filter(|i| !i.is_over && i.task_sent_at == self.task_sent_at && is_free())
    }
}

#[cfg(test)]
mod tests {
    use crate::{FakeClock, NextStep, Productive, SessionReport, SessionStatus, SessionStore, Worry, SECOND};
    use std::sync::Arc;

    #[test]
    fn a_tip_is_quiet_and_goes_once_it_does_not_fit() {
        let start = 1_790_000_000_000;
        let clock = Arc::new(FakeClock::new(start));
        let store = SessionStore::new(clock.clone());
        let tell = |at, change: SessionReport| store.apply(&SessionReport { sent_at: at, machine: "pc".into(), session_id: "a".into(), status: Some(SessionStatus::Working), ..change });
        let task = |words: &str| SessionReport { task: Some(words.into()), ..Default::default() };
        let next = |no_boosts, now| Productive::new(no_boosts).next_step(None, false, &store.snapshot(), now);
        let one = || store.snapshot().remove(0);
        tell(start, task("Add an export"));
        let idea = Worry { head: "The old export is unchecked".into(), seen: String::new(), say: "Run the test of the old export.".into(), task_sent_at: one().task_sent_at, is_over: false };
        assert!(store.set_idea("a", Some(idea.clone())) && !store.set_idea("a", Some(idea.clone())));
        assert_eq!((next(false, start), next(true, start)), (NextStep::Go, NextStep::Nobody), "only with suggestions");
        assert_eq!("The old export is unchecked. Copy my message.", one().advice(start));
        // It is still known after a restart.
        let again = SessionStore::new(clock.clone());
        again.load(&store.save());
        assert_eq!(Some(&idea), again.snapshot()[0].idea(start));
        // What goes wrong comes first.
        let worry = Worry { head: "It is off track".into(), seen: "It writes a game.".into(), say: "Stop.".into(), task_sent_at: idea.task_sent_at, is_over: false };
        store.set_worry("a", Some(worry));
        assert!(one().idea(start).is_none() && one().advice(start).starts_with("It is off track"));
        store.set_worry("a", None);
        // And what Claude asks for.
        clock.add(SECOND);
        tell(start + SECOND, SessionReport { tip: Some("Give me access".into()), ..Default::default() });
        assert!(one().idea(start + SECOND).is_none());
        clock.add(SECOND);
        // The person sent it: that is no new task.
        assert!(store.end_idea("a") && !store.end_idea("a"));
        tell(start + 2 * SECOND, task("Run the test of the old export."));
        assert_eq!(("Add an export", true), (&*one().task, one().idea(start + 2 * SECOND).is_none()));
    }
}
