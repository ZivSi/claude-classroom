//! "Productive mode": which session needs the person most, and what they can do to get it on. Rules only, no model is asked.

use crate::insight::Mood;
use crate::{Session, SessionStatus, Time, MINUTE};
use std::collections::HashMap;
use std::sync::Arc;

/// After so long, a session that still waits may be shown again.
const AGAIN_AFTER: i64 = 2 * MINUTE;

/// Remembers which sessions the person has just looked at.
#[derive(Debug, Default)]
pub struct Productive {
    /// How it was when the person left it, and when that was.
    left: HashMap<String, (String, Option<Time>)>,
}

impl Productive {
    /// The key of the session that needs the person most, or None if nobody does. Not one that they have just left, unless it has news.
    pub fn next(&mut self, tables: &[Arc<Session>], now: Time) -> Option<String> {
        self.left.retain(|key, _| tables.iter().any(|s| s.key() == key));
        for (_, at) in self.left.values_mut() {
            at.get_or_insert(now);
        }
        let is_seen = |s: &Session| {
            let Some((how, at)) = self.left.get(s.key()) else { return false };
            *how == s.how_it_is() && (s.status_at(now) == SessionStatus::Finished || at.is_some_and(|at| now - at < AGAIN_AFTER))
        };
        let wanting = tables.iter().filter(|s| !is_seen(s)).filter_map(|s| Some((s.need(now)?, s.last_seen, s)));
        // Whoever waits longest comes first.
        wanting.min_by(|a, b| (a.0, a.1, a.2.key()).cmp(&(b.0, b.1, b.2.key()))).map(|(_, _, s)| s.key().to_owned())
    }

    /// What to say while `next` finds nobody.
    pub fn nobody(&self, tables: &[Arc<Session>], now: Time) -> &'static str {
        if tables.iter().any(|s| s.need(now).is_some_and(|need| need < 6)) {
            "You have seen everyone who needs you. In 2 minutes I show you those again who still wait."
        } else {
            "Nobody needs you. Good time for a coffee."
        }
    }

    /// The person has looked at this one, and has gone on.
    pub fn left(&mut self, session: &Session) {
        self.left.insert(session.key().to_owned(), (session.how_it_is(), None));
    }
}

impl Session {
    /// What Claude asked for in its own words. None: it needs nothing, or has not said.
    pub fn wish(&self) -> Option<&str> {
        Some(self.tip.as_str()).filter(|tip| !tip.is_empty() && !self.is_fine())
    }

    /// Claude itself said that it needs nothing.
    fn is_fine(&self) -> bool {
        let first = self.tip.split(|c: char| !c.is_alphanumeric()).find(|word| !word.is_empty()).unwrap_or_default();
        ["nothing", "none", "no"].iter().any(|no| first.eq_ignore_ascii_case(no)) && crate::text::len(&self.tip) < 40
    }

    /// Changes when there is something new for the person to see.
    fn how_it_is(&self) -> String {
        let question = self.questions.last().map_or(0, |q| q.at);
        format!("{:?} {question} {} {} {}", self.status, self.goal, self.tip, self.failure().unwrap_or_default())
    }

    /// How much it needs the person: 0 is the most. None: it does not.
    fn need(&self, now: Time) -> Option<u8> {
        let is_stuck = || self.insight(now).is_some_and(|i| i.mood == Mood::Stuck);
        match self.status_at(now) {
            SessionStatus::NeedsYou => Some(0),
            _ if self.failure().is_some() => Some(1),
            SessionStatus::Working if self.wish().is_some() => Some(2),
            SessionStatus::Working if is_stuck() => Some(3),
            SessionStatus::Quiet => Some(4),
            SessionStatus::Finished if self.waits_to_be_seen() => Some(if self.wish().is_some() || is_stuck() { 5 } else { 6 }),
            _ => None,
        }
    }

    fn asks_about(&self, what: &str) -> bool {
        self.questions.last().and_then(|q| q.action.as_deref()).is_some_and(|action| action.starts_with(what))
    }

    /// One or two short sentences: what the person can do now to get this session on.
    pub fn advice(&self, now: Time) -> String {
        let wish = |before: &str| self.wish().map(|wish| format!("{before} {wish}"));
        let is_full = self.fullness().is_some_and(|full| full >= 0.85);
        let insight = self.insight(now);
        let stuck = insight.as_ref().filter(|i| i.mood == Mood::Stuck);
        match self.status_at(now) {
            SessionStatus::NeedsYou if self.waits_for_reply() => "Answer its question. It waits for you.".into(),
            SessionStatus::NeedsYou if self.asks_about("plan") => "Read its plan and say yes, or what to change. It starts after that.".into(),
            SessionStatus::NeedsYou if self.asks_about("question") => "Answer its question. It waits for you.".into(),
            SessionStatus::NeedsYou => "Allow or deny what it asks for. It can't go on before that.".into(),
            _ if self.failure().is_some() => "It stopped with an error. Resume it, and it goes on where it was.".into(),
            SessionStatus::Quiet => "It has been silent for long. Open its chat and see whether it hangs.".into(),
            SessionStatus::Finished => match (wish("It is done, but it asks for something:"), stuck) {
                (Some(words), _) => words,
                (None, Some(i)) => format!("It stopped with a problem. {} Tell it how to go on.", i.hint),
                (None, None) if is_full => "It is done. Start a new chat for the next task, because its memory is almost full.".into(),
                (None, None) => "It is done. Check the result, then give it the next task or dismiss it.".into(),
            },
            SessionStatus::Working => match (wish("Give it what it asks for:"), stuck) {
                (Some(words), _) => words,
                (None, Some(i)) => format!("{}. {}", i.head, i.hint),
                (None, None) if is_full => "Its memory is almost full. Repeat what matters most in your next message.".into(),
                (None, None) if self.is_fine() => "It says that it needs nothing. Let it work.".into(),
                (None, None) => "It goes well. Let it work.".into(),
            },
            _ => "It rests. Give it a new task when you have one.".into(),
        }
    }
}
