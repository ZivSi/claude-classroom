//! With advanced monitoring: which session needs the person most, and what they can do to get it on. Rules only, no model is asked.

use crate::insight::Mood;
use crate::{Session, SessionStatus, Time, MINUTE};
use serde::Serialize;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

/// After so long, a session that still waits may be shown again.
const AGAIN_AFTER: i64 = 2 * MINUTE;

/// How the button "Next step" is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NextStep {
    /// Nobody else needs the person: gray, and it cannot be pressed.
    #[default]
    Nobody,
    /// Somebody does, but the one in view still needs something, or the person has just seen them all: gray.
    Later,
    /// Nobody is in view or that one has what it needs, and somebody else waits: green.
    Go,
}

/// Remembers which sessions the person has just looked at.
#[derive(Debug, Default)]
pub struct Productive {
    /// How it was when the person left it, and when that was. None until somebody asks who is next.
    left: HashMap<String, (String, Cell<Option<Time>>)>,
    /// It has gone to somebody. It only goes on when the person asks for the next step.
    rests: bool,
}

impl Productive {
    /// Where to go now: only once after the start, and once after each `step`.
    pub fn go(&mut self, tables: &[Arc<Session>], now: Time) -> Option<String> {
        if self.rests {
            return None;
        }
        self.rests = !tables.is_empty();
        self.next(tables, now)
    }

    /// The person asks for the next one. `is_free`: nobody is looked at. If all were seen by then, it starts again.
    pub fn step(&mut self, is_free: bool, tables: &[Arc<Session>], now: Time) {
        if is_free && self.next(tables, now).is_none() {
            self.left.clear();
        }
        self.rests = false;
    }

    /// Whether it is time for the next step.
    /// `is_answered`: the person has just given it something, and it has not read that yet.
    pub fn next_step(&self, shown: Option<&Session>, is_answered: bool, tables: &[Arc<Session>], now: Time) -> NextStep {
        self.date(now);
        let is_done = is_answered || shown.is_none_or(|s| s.need(now).is_none());
        let key = shown.map_or("", |s| s.key());
        if is_done && self.first(tables, now, key).is_some() {
            NextStep::Go
        } else if tables.iter().any(|s| !s.is_all_about(key) && s.need(now).is_some()) {
            NextStep::Later
        } else {
            NextStep::Nobody
        }
    }

    /// What the small Claude says while the next step invites.
    pub const GO_ON: &str = "All good here. Press \"Next step\".";

    /// The person has chosen for themselves.
    pub fn stay(&mut self) {
        self.rests = true;
    }

    /// The key of the session that needs the person most, or None if nobody does. Not one that they have just left, unless it has news.
    pub fn next(&mut self, tables: &[Arc<Session>], now: Time) -> Option<String> {
        self.left.retain(|key, _| tables.iter().any(|s| s.key() == key));
        self.date(now);
        self.first(tables, now, "")
    }

    fn date(&self, now: Time) {
        for (_, at) in self.left.values() {
            at.set(at.get().or(Some(now)));
        }
    }

    fn first(&self, tables: &[Arc<Session>], now: Time, except: &str) -> Option<String> {
        let is_seen = |s: &Session| {
            let Some((how, at)) = self.left.get(s.key()) else { return false };
            *how == s.how_it_is() && (s.status_at(now) == SessionStatus::Finished || at.get().is_some_and(|at| (0..AGAIN_AFTER).contains(&(now - at))))
        };
        let wanting = tables.iter().filter(|s| !s.is_all_about(except) && !is_seen(s)).filter_map(|s| Some((s.need(now)?, s.waits_since(), s)));
        // Whoever waits longest comes first.
        wanting.min_by(|a, b| (a.0, a.1, a.2.key()).cmp(&(b.0, b.1, b.2.key()))).map(|(_, _, s)| s.key().to_owned())
    }

    /// What to say while nobody is looked at.
    pub fn nobody(&mut self, tables: &[Arc<Session>], now: Time) -> &'static str {
        if self.next(tables, now).is_some() {
            "Somebody needs you. Press \"Next step\", and I take you there."
        } else if tables.iter().any(|s| s.need(now).is_some_and(|need| need < 6)) {
            "You have seen everyone who needs you. Press \"Next step\" to start again."
        } else {
            "Nobody needs you. Good time for a coffee."
        }
    }

    /// The person has looked at this one, and has gone on.
    pub fn left(&mut self, session: &Session) {
        self.left.insert(session.key().to_owned(), (session.how_it_is(), Cell::new(None)));
    }
}

impl Session {
    /// What Claude asked for in its own words. None: it needs nothing, or has not said.
    pub fn wish(&self) -> Option<&str> {
        Some(self.tip.as_str()).filter(|tip| !tip.is_empty() && !self.is_fine())
    }

    /// Whether an answer to its tip can go into its chat in T3 Code. A question has its own place there.
    pub fn takes_answer(&self, now: Time) -> bool {
        self.wish().is_some() && self.t3_link().is_some() && matches!(self.status_at(now), SessionStatus::Working | SessionStatus::Quiet | SessionStatus::Finished)
    }

    /// Claude itself said that it needs nothing.
    fn is_fine(&self) -> bool {
        const AFTER_NO: [&str; 14] =
            ["thanks", "thank", "need", "needs", "help", "input", "tip", "tips", "further", "more", "problem", "problems", "questions", "issues"];
        let tip = self.tip.trim_start_matches(|c: char| !c.is_alphanumeric());
        let (first, rest) = tip.split_at(tip.find(|c: char| !c.is_alphanumeric()).unwrap_or(tip.len()));
        let is = |word: &str, one: &str| word.eq_ignore_ascii_case(one);
        // "No access to the server" is a wish, "No, all good" is none.
        let says_no = || {
            let next = rest.trim_start().split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
            is(first, "no") && (next.is_empty() || AFTER_NO.iter().any(|word| is(next, word)))
        };
        (is(first, "nothing") || is(first, "none") || says_no()) && crate::text::len(&self.tip) < 40
    }

    /// It is that session, or only leads it and waits for nothing but its answer.
    fn is_all_about(&self, key: &str) -> bool {
        self.key() == key || !key.is_empty() && !self.questions.is_empty() && self.questions.iter().all(|q| q.agent == key)
    }

    /// Hub clock. Its agents can go on while it waits, so the latest report says little.
    fn waits_since(&self) -> Time {
        // The question has the clock of its computer.
        self.questions.first().map_or(self.completed_at.unwrap_or(self.last_seen), |q| q.at + (self.last_seen - self.last_sent_at))
    }

    /// Changes when there is something new for the person to see.
    fn how_it_is(&self) -> String {
        let question = self.questions.last().map_or(0, |q| q.at);
        format!("{:?} {question} {:?} {} {} {}", self.status, self.completed_at, self.goal, self.tip, self.failure().unwrap_or_default())
    }

    /// How much it needs the person: 0 is the most. None: it does not.
    fn need(&self, now: Time) -> Option<u8> {
        let is_stuck = || self.insight(now).is_some_and(|i| i.mood == Mood::Stuck);
        match self.status_at(now) {
            SessionStatus::NeedsYou => Some(0),
            // Not a ghost: nobody can resume it while its computer is off.
            SessionStatus::Failed => Some(1),
            SessionStatus::Working if self.wish().is_some() => Some(2),
            SessionStatus::Working if is_stuck() => Some(3),
            SessionStatus::Quiet => Some(4),
            SessionStatus::Finished if self.waits_to_be_seen() => Some(if self.wish().is_some() || is_stuck() { 5 } else { 6 }),
            _ => None,
        }
    }

    /// One of these, always the same one for the same situation of this session.
    fn one_of(&self, all: &[&str]) -> String {
        let mark = self.how_it_is().bytes().chain(self.key().bytes()).fold(7u32, |sum, b| sum.wrapping_mul(31).wrapping_add(b.into()));
        all.get(mark as usize % all.len().max(1)).copied().unwrap_or_default().to_owned()
    }

    /// One or two short sentences: what the person can do now to get this session on. Only from what is known about it.
    pub fn advice(&self, now: Time) -> String {
        let is_full = self.fullness().is_some_and(|full| full >= 0.85);
        match self.status_at(now) {
            SessionStatus::NeedsYou => self.advice_for_question(),
            SessionStatus::Failed => {
                let why = self.failure().unwrap_or_default().to_lowercase();
                let has = |words: &[&str]| words.iter().any(|word| why.contains(word));
                if has(&["limit"]) {
                    "Its limit is used up. Resume it when the limit starts anew, and take another one until then.".into()
                } else if has(&["overloaded", "529", "500", "connection", "timed out", "timeout"]) {
                    "The connection to Claude broke, not its work. Just resume it.".into()
                } else if has(&["login", "auth", "api key", "401"]) {
                    "It is signed out. Sign in on its computer, then resume it.".into()
                } else {
                    "It stopped with an error. Resume it, and it goes on where it was.".into()
                }
            }
            SessionStatus::Quiet => "It has been silent for long. Open its chat and see whether a command hangs there.".into(),
            SessionStatus::Finished => self.advice_at_end(now, is_full),
            SessionStatus::Working => self.advice_at_work(now, is_full),
            SessionStatus::Gone if self.completed_at.is_none() => "It was closed, or its computer is off. Go on in its chat, or press × and it leaves.".into(),
            _ => "It rests. Give it a new task when you have one.".into(),
        }
    }

    fn advice_for_question(&self) -> String {
        let action = self.questions.last().and_then(|q| q.action.as_deref()).unwrap_or_default().trim_end_matches('?');
        match action {
            _ if self.waits_for_reply() => self.one_of(&[
                "It ended with a question. One short answer is enough to get it going.",
                "It wants to know something before it goes on. Write back what you prefer.",
                "Answer its question. If you don't mind either way, say \"you decide\".",
            ]),
            "question" => self.one_of(&[
                "It lets you choose. Pick one, and it goes on at once.",
                "Answer its question, so it can move on. You can also write an answer of your own.",
                "It needs a decision from you. If you are not sure, take its first choice.",
            ]),
            "plan" => "Read its plan. Say yes, or what to change, because changes are cheap before it starts.".into(),
            "" => "It waits for your yes or no. Open its chat and answer.".into(),
            tool => format!("It wants to use \"{tool}\". Allow it if that looks right. If not, deny it and say what to do instead."),
        }
    }

    fn advice_at_work(&self, now: Time, is_full: bool) -> String {
        if let Some(wish) = self.wish() {
            return format!("Give it what it asks for: {wish}");
        }
        let insight = self.insight(now);
        if let Some(i) = insight.as_ref().filter(|i| i.mood == Mood::Stuck) {
            let more = match self.trail.worst_kind() {
                "tests" => "Tell it which test matters, or what the right result is.",
                "build" => "Paste the error that you see yourself, or tell it what worked last time.",
                "" if i.head.starts_with("Keeps") => "Tell it to stop, and to explain the problem before the next change.",
                "" => "Ask it what it tries to do. A hint of yours may save it many steps.",
                _ => &i.hint,
            };
            return format!("{}. {more}", i.head);
        }
        if is_full {
            return "Its memory is almost full. Repeat what matters most in your next message.".into();
        }
        match insight.as_ref().map_or("", |i| &i.head) {
            "Repeats the same step" => return "It does the same step again and again. Ask it what it waits for.".into(),
            "One step takes long" => return "One step takes long. Look whether it really has to run now, or can run in the background.".into(),
            "Reading up first" => return "It still reads a lot. Tell it which files matter, and it gets there sooner.".into(),
            _ => {}
        }
        let (done, all) = self.plan.progress();
        if all > done && done > 0 {
            return format!("{done} of its {all} steps are done. Let it work, or write the next task meanwhile.");
        }
        if self.is_fine() {
            return "It says that it needs nothing. Let it work.".into();
        }
        self.one_of(&["It goes well. Let it work.", "All is well here. Write the next task meanwhile.", "Nothing to do for you here. It is on its way."])
    }

    fn advice_at_end(&self, now: Time, is_full: bool) -> String {
        if let Some(wish) = self.wish() {
            return format!("It is done, but it asks for something: {wish}");
        }
        if let Some(i) = self.insight(now).filter(|i| i.mood == Mood::Stuck) {
            return format!("It stopped with a problem. {} Tell it how to go on.", i.hint);
        }
        let (done, all) = self.plan.progress();
        if all > done {
            let rest = all - done;
            return format!("{rest} step{} of its list {} not done yet. Tell it to go on.", if rest == 1 { "" } else { "s" }, if rest == 1 { "is" } else { "are" });
        }
        if is_full {
            return "It is done. Start a new chat for the next task, because its memory is almost full.".into();
        }
        match self.plan.is_tested() {
            Some(false) => "It changed files, but ran no tests after that. Ask it to test its work.".into(),
            Some(true) => "It changed files and tested them. Look at the changes, then save them in git.".into(),
            None => self.one_of(&[
                "It is done. Read its answer, then give it the next task or dismiss it.",
                "It is done. If the answer helps, give it the next step. If not, say what is missing.",
            ]),
        }
    }
}
