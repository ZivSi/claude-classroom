//! Whether a finished task is really done: what had to be true for that, and what the work shows. The teacher finds that out, see `plugin/watch.rs`.

use crate::{time, Mood, Session, Time};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Proof {
    /// Its steps show it.
    Met,
    /// Its steps show that it is not so, or nobody has done it.
    Missing,
    /// Only its own words say so, or they do not say it either.
    #[default]
    Open,
}

/// One thing that has to be true.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Point {
    pub words: String,
    pub proof: Proof,
    /// What shows it, in a few words.
    pub seen: String,
}

/// The definition of done, point by point.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Verdict {
    pub points: Vec<Point>,
    /// A message for what is missing or not proven. Only the person sends it.
    pub say: String,
    /// It is about this end, and no later one.
    #[serde(with = "time::iso")]
    pub completed_at: Time,
    /// The person has sent the message, or said that nothing is wrong.
    pub is_over: bool,
}

impl Verdict {
    fn count(&self, proof: Proof) -> usize {
        self.points.iter().filter(|p| p.proof == proof).count()
    }

    pub fn is_missing(&self) -> bool {
        self.count(Proof::Missing) > 0
    }

    /// How it is in a few words, and one short line.
    pub(crate) fn words(&self) -> (Mood, &'static str, String) {
        let (missing, open, all) = (self.count(Proof::Missing), self.count(Proof::Open), self.points.len());
        let are = |n: usize| if n == 1 { "is" } else { "are" };
        match (missing, open) {
            (0, 0) if all == 1 => (Mood::Good, "Done", "What you asked for is there.".into()),
            (0, 0) => (Mood::Good, "Done", format!("All {all} points are met.")),
            (0, open) => (Mood::Calm, "Says it is done", format!("{open} of {all} {} not proven.", are(open))),
            (missing, _) => (Mood::Stuck, "Not done", format!("{missing} of {all} {} missing.", are(missing))),
        }
    }
}

impl Session {
    /// Only about the end that the person sees now.
    pub fn verdict(&self) -> Option<&Verdict> {
        self.verdict.as_ref().filter(|v| !v.is_over && !v.points.is_empty() && self.is_done() && self.completed_at == Some(v.completed_at))
    }
}

#[cfg(test)]
mod tests {
    use crate::*;
    use std::sync::Arc;

    #[test]
    fn whoever_is_not_done_calls_the_person_until_it_goes_on() {
        let start = 1_790_000_000_000;
        let clock = Arc::new(FakeClock::new(start));
        let store = SessionStore::new(clock.clone());
        let tell = |status, task: Option<&str>| {
            clock.add(SECOND);
            store.apply(&SessionReport { sent_at: Clock::now(&*clock), machine: "pc".into(), session_id: "a".into(), status: Some(status), task: task.map(Into::into), ..Default::default() });
        };
        tell(SessionStatus::Working, Some("Fix it"));
        tell(SessionStatus::Finished, None);
        let session = || store.snapshot().remove(0);
        let point = |proof| DonePoint { words: "The tests pass".into(), proof, seen: "Step 4 failed".into() };
        let with = |proofs: &[Proof]| Verdict { points: proofs.iter().map(|p| point(*p)).collect(), say: "Run the tests.".into(), completed_at: session().completed_at.unwrap(), is_over: false };
        for (proofs, mood, head, hint) in [
            (&[Proof::Met, Proof::Met][..], Mood::Good, "Done", "All 2 points are met."), (&[Proof::Met], Mood::Good, "Done", "What you asked for is there."),
            (&[Proof::Met, Proof::Open], Mood::Calm, "Says it is done", "1 of 2 is not proven."), (&[Proof::Missing, Proof::Open, Proof::Missing], Mood::Stuck, "Not done", "2 of 3 are missing."),
        ] {
            assert!(store.set_verdict("a", Some(with(proofs))));
            let insight = session().insight(start).unwrap();
            assert_eq!((mood, head, hint), (insight.mood, &*insight.head, &*insight.hint));
        }
        assert_eq!("2 of 3 are missing. Copy my message.", session().advice(start));
        store.set_verdict("a", Some(Verdict { say: String::new(), ..with(&[Proof::Met, Proof::Met]) }));
        assert_eq!("All 2 points are met. Read its answer.", session().advice(start));
        store.set_verdict("a", Some(with(&[Proof::Missing])));
        // It is still known after a restart.
        let again = SessionStore::new(clock.clone());
        again.load(&store.save());
        assert!(again.snapshot()[0].verdict().is_some_and(Verdict::is_missing));
        assert!(store.end_verdict("a") && !store.end_verdict("a") && session().verdict().is_none());
        // The message of the teacher belongs to the same task, and the next end is judged anew.
        store.set_verdict("a", Some(with(&[Proof::Missing])));
        tell(SessionStatus::Working, Some("Run the tests."));
        assert!(session().verdict().is_none() && session().task == "Fix it");
        tell(SessionStatus::Finished, None);
        assert!(session().verdict().is_none());
    }
}
