//! How a Claude itself says that its work stands right now. It is asked now and then (`plugin/itself.rs` of the reporter), so this gets old quickly.

use crate::{json, Session, SessionStatus, Time, MINUTE};
use serde::{Deserialize, Serialize};

/// What it does then is something else already.
const OLD: (i64, u32) = (2 * MINUTE, 4);
/// "Working" says nothing special. Whoever guesses builds on something that it does not know for sure.
const STATES: [&str; 5] = ["Working", "Testing", "Waiting", "Guessing", "Stuck"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Standing {
    /// One of the above, or empty.
    #[serde(default, deserialize_with = "json::or_default")]
    pub state: String,
    /// What it does right now, and what for. Can be empty.
    #[serde(default, deserialize_with = "json::or_default")]
    pub words: String,
    /// Hub clock: when it was asked, and how many steps it had done then.
    #[serde(default, with = "crate::time::iso")]
    pub at: Time,
    #[serde(default)]
    pub steps: u32,
}

impl Standing {
    /// The word that Claude picked. None: that is no answer.
    pub fn state_of(word: &str) -> Option<String> {
        let first = word.split(|c: char| !c.is_alphabetic()).find(|part| !part.is_empty())?;
        STATES.iter().find(|state| state.eq_ignore_ascii_case(first)).map(|state| (*state).to_owned())
    }
}

impl Session {
    /// None: it was not asked, or it has done a lot since then.
    pub fn standing(&self, now: Time) -> Option<&Standing> {
        let is_new = |s: &&Standing| now - s.at < OLD.0 && self.trail.steps() <= s.steps.saturating_add(OLD.1);
        self.standing.as_ref().filter(|_| self.status_at(now) == SessionStatus::Working && !self.is_waiting(now)).filter(is_new)
    }

    /// That one in a word for the card, or empty.
    pub fn state_word(&self, now: Time) -> &str {
        self.standing(now).map_or("", |s| match &*s.state {
            "Working" => "",
            // A test or a command is over with its step.
            "Testing" | "Waiting" if self.trail.steps() > s.steps => "",
            state => state,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mood;

    #[test]
    fn only_a_known_word_is_a_state() {
        let of = |word| Standing::state_of(word);
        assert_eq!(["Stuck", "Guessing", "Waiting"].map(|s| Some(s.to_owned())), [of("stuck"), of(" **Guessing**."), of("waiting for the build")]);
        assert_eq!([None, None, None], [of("fine"), of(""), of("not stuck")]);
    }

    #[test]
    fn what_it_said_gets_old() {
        let at = 1_790_000_000_000;
        let standing = Some(Standing { state: "Testing".into(), words: "Runs the tests".into(), at, steps: 0 });
        let s = Session { status: SessionStatus::Working, last_seen: at, standing, ..Default::default() };
        assert!(s.state_word(at + MINUTE) == "Testing" && s.standing(at + 4 * MINUTE).is_none());
        let stuck = Session { standing: s.standing.clone().map(|now| Standing { state: "Stuck".into(), ..now }), ..s.clone() };
        assert_eq!((Mood::Stuck, "It says so itself."), stuck.insight(at + MINUTE).map(|i| (i.mood, i.hint)).as_ref().map(|(mood, hint)| (*mood, &**hint)).unwrap());
        assert!(stuck.boosts(at + MINUTE).fits > 0 && s.boosts(at + MINUTE).fits == 0);
        assert!(Session { status: SessionStatus::Finished, ..s }.standing(at + MINUTE).is_none());
    }
}
