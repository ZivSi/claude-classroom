//! With advanced monitoring: which session needs the person most, and what they can do to get it on. Rules only, no model is asked.

use crate::insight::{Mood, ALL_TESTS, FAILS_OFTEN, FIXES_BLINDLY, FIXES_FAIL, GUESSES, HANGS, HAS_NO_IDEA, LONG_PART, LONG_STEP, NOT_CLEAR, NO_RESULT, ONE_FILE,
    REPEATS, TESTS_PASSED};
use crate::{Session, SessionStatus, Time, MINUTE};
use serde::Serialize;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

/// The teacher says this when somebody goes to the sofa for the first time.
pub const SOFA_LESSON: &str = "Sending a Claude to the sofa means the thread is settled. You can revert it later.";
/// The same without a sofa.
pub const SERIOUS_LESSON: &str = "Removing a Claude settles its thread. You can bring it back in T3 Code.";

/// After so long, a session that still waits may be shown again.
const AGAIN_AFTER: i64 = 2 * MINUTE;

/// How much one needs the person that waits for an answer, and one that works and would like something.
const ASKS: u8 = 0;
const WISHES: u8 = 2;

/// How much one needs the person that is just finished: once seen, it needs nothing.
const DONE: u8 = 6;

/// It has finished, and there is more to do than to read its answer.
const REVIEW: u8 = DONE - 1;

/// It needs nothing, but would work better with a boost. It comes last, and once is enough.
const BOOST: u8 = 7;

/// How the button "Next step" is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NextStep {
    /// Nobody else needs the person: gray and off.
    #[default]
    Nobody,
    /// Somebody does, but the one in view still needs something, or the others are only finished, and the person has seen them: gray and off as well.
    Later,
    /// Nobody is in view, or the person is done with that one, and somebody else waits: green.
    Go,
}

/// Remembers which sessions the person has just looked at.
#[derive(Debug, Default)]
pub struct Productive {
    left: HashMap<String, Left>,
    /// It has gone to somebody. It only goes on when the person asks for the next step.
    rests: bool,
    /// Who was in view when the person asked for the next step, or empty.
    from: String,
    /// The person wants no suggestions, so nobody is worth a visit for a boost alone.
    pub no_boosts: bool,
    /// Whose pull request the person has looked at.
    pub reviewed: Vec<String>,
    /// Who has just got the answer that it waits for, and has not read it yet.
    pub answered: Vec<String>,
}

/// A session that the person has looked at.
#[derive(Debug)]
struct Left {
    /// How it was then. If that has changed, it is new to the person.
    how: String,
    /// None until somebody asks who is next.
    at: Cell<Option<Time>>,
    /// The person has just given it something, and it has not read that yet.
    is_answered: bool,
}

impl Productive {
    pub fn new(no_boosts: bool) -> Self {
        Productive { no_boosts, ..Default::default() }
    }

    /// Where to go now: only once after the start, and once after each `step`.
    pub fn go(&mut self, tables: &[Arc<Session>], now: Time) -> Option<String> {
        if self.rests {
            return None;
        }
        self.rests = !tables.is_empty();
        self.clean(tables, now);
        let from = std::mem::take(&mut self.from);
        self.follower(tables, now, &from)
    }

    /// The person asks for the next one. `from`: the key of the one in view, or empty.
    pub fn step(&mut self, from: &str) {
        self.from = from.to_owned();
        self.rests = false;
    }

    /// Whether it is time for the next step.
    /// `is_answered`: the person has just given it something, and it has not read that yet.
    pub fn next_step(&self, shown: Option<&Session>, is_answered: bool, tables: &[Arc<Session>], now: Time) -> NextStep {
        self.date(now);
        // Its result has to be looked at first. Whoever closes the card or sends it to the sofa is done with it as well.
        let is_done = is_answered || shown.is_none_or(|s| self.is_reviewed(s) || self.need(s, now).is_none_or(|need| need == BOOST));
        let key = shown.map_or("", |s| s.key());
        if is_done && self.follower(tables, now, key).is_some() {
            NextStep::Go
        } else if tables.iter().any(|s| !s.is_all_about(key) && self.need(s, now).is_some()) {
            NextStep::Later
        } else {
            NextStep::Nobody
        }
    }

    /// What the teacher says while the next step invites.
    pub const GO_ON: &str = "All good here. Click me.";

    /// What the teacher says about somebody who has just got a message, when nobody else needs the person.
    pub const SENT: &str = "Sent. Now let it work.";

    /// What the teacher says while it offers that.
    pub const OFFER: &str = "Click here for a motivation boost.";

    /// Whether it offers now to say how much got done: only while nobody needs the person, and there is no other advice.
    pub fn offers(&self, shown: Option<&Session>, tables: &[Arc<Session>], now: Time) -> bool {
        let key = shown.map_or("", |s| s.key());
        shown.is_none_or(|s| self.need(s, now).is_none())
            && !tables.iter().any(|s| self.need(s, now).is_some_and(|need| need < DONE))
            && self.follower(tables, now, key).is_none()
    }

    /// The person has chosen for themselves.
    pub fn stay(&mut self) {
        self.rests = true;
    }

    /// The key of the session that needs the person most, or None if nobody does. Not one that they have just left, unless it has news.
    pub fn next(&mut self, tables: &[Arc<Session>], now: Time) -> Option<String> {
        self.clean(tables, now);
        self.first(tables, now, "")
    }

    fn clean(&mut self, tables: &[Arc<Session>], now: Time) {
        self.left.retain(|key, _| tables.iter().any(|s| s.key() == key));
        self.date(now);
    }

    fn date(&self, now: Time) {
        for left in self.left.values() {
            left.at.set(left.at.get().or(Some(now)));
        }
    }

    /// Whom the next step leads to: first those whom the person has not just seen. Whoever still needs them then comes again, the one they left first
    /// before the others.
    fn follower(&self, tables: &[Arc<Session>], now: Time, except: &str) -> Option<String> {
        self.first(tables, now, except).or_else(|| {
            let still = tables.iter().filter(|s| !s.is_all_about(except)).filter_map(|s| {
                let left = self.left.get(s.key()).filter(|left| !left.is_answered)?;
                Some((left.at.get(), self.need(s, now).filter(|need| *need < DONE)?, s.key()))
            });
            still.min().map(|(.., key)| key.to_owned())
        })
    }

    fn first(&self, tables: &[Arc<Session>], now: Time, except: &str) -> Option<String> {
        let wanting = tables.iter().filter(|s| !s.is_all_about(except)).filter_map(|s| {
            let need = self.need(s, now)?;
            let turn = match self.left.get(s.key()).filter(|left| left.how == s.how_it_is()) {
                // News: whoever needs the person most, and then whoever waits longest.
                None if need < DONE => (0, need, s.waits_since()),
                // Those without help come again, but not always before everybody else, or somebody would never have their turn.
                None if need == DONE => (1, 0, s.waits_since()),
                None => (2, 0, s.waits_since()),
                Some(_) if need >= DONE => return None,
                Some(left) => (1, 0, left.at.get().filter(|at| !(0..AGAIN_AFTER).contains(&(now - at)))?),
            };
            Some((turn, s.key()))
        });
        wanting.min().map(|(_, key)| key.to_owned())
    }

    #[inline(never)]
    fn need(&self, session: &Session, now: Time) -> Option<u8> {
        let need = session.need(now).filter(|need| *need != BOOST || !self.no_boosts);
        // An answer does not help against an error, or whoever is stuck: those are seen again.
        if matches!(need, Some(ASKS | WISHES | REVIEW | DONE)) && self.answered.iter().any(|key| key == session.key()) {
            return None;
        }
        if need == Some(REVIEW) && self.is_reviewed(session) { Some(DONE) } else { need }
    }

    /// Its pull request was all that the person had to look at, and they did.
    fn is_reviewed(&self, session: &Session) -> bool {
        self.reviewed.iter().any(|key| key == session.key()) && session.wish().is_none()
    }

    /// What the teacher says about the one in view.
    pub fn advice(&self, session: &Session, now: Time) -> String {
        if self.no_boosts { session.plain_advice(now) } else { session.advice(now) }
    }

    /// What to say while nobody is looked at.
    pub fn nobody(&self, tables: &[Arc<Session>], now: Time) -> &'static str {
        if self.next_step(None, false, tables, now) == NextStep::Go {
            if tables.iter().any(|s| self.need(s, now).is_some_and(|need| need < BOOST)) {
                "Somebody needs you. Click me."
            } else {
                "Somebody could work better. Click me."
            }
        } else {
            "Nobody needs you."
        }
    }

    /// An answer can arrive or fail after the person has gone on. `is_answered`: whether this session has one, and whether it had one until now.
    pub fn answers(&mut self, is_answered: impl Fn(&str, bool) -> bool) {
        for (key, left) in &mut self.left {
            left.is_answered = is_answered(key, left.is_answered);
        }
    }

    /// The person has looked at this one, and has gone on.
    pub fn left(&mut self, session: &Session, is_answered: bool) {
        self.left.insert(session.key().to_owned(), Left { how: session.how_it_is(), at: Cell::new(None), is_answered });
    }
}

impl Session {
    /// What to write in its terminal after an error. "continue" does not help a chat without room.
    pub fn word_to_go_on(&self) -> &'static str {
        if self.failure().is_some_and(is_full) { "/compact" } else { "continue" }
    }

    /// What Claude asked for in its own words. None: it needs nothing, or has not said.
    #[inline(never)]
    pub fn wish(&self) -> Option<&str> {
        Some(self.tip.as_str()).filter(|tip| !tip.is_empty() && !self.tip_answered && !self.is_fine())
    }

    /// Its tip for the card, or empty. "Nothing, I'm good" is only true while it works and nothing is wrong: not while it asks something.
    #[inline(never)]
    pub fn tip_now(&self, mood: Mood, now: Time) -> &str {
        let is_at_work = self.status_at(now) == SessionStatus::Working;
        let is_over = self.tip_answered && !is_at_work || self.is_fine() && !(is_at_work && self.blocker.is_empty() && mood != Mood::Stuck);
        if is_over { "" } else { &self.tip }
    }

    /// Whether an answer to its tip can go into its chat in T3 Code. A question has its own place there.
    pub fn takes_answer(&self, now: Time) -> bool {
        self.wish().is_some() && self.t3_link().is_some() && matches!(self.status_at(now), SessionStatus::Working | SessionStatus::Quiet | SessionStatus::Finished)
    }

    /// Claude itself said that it needs nothing.
    #[inline(never)]
    fn is_fine(&self) -> bool {
        const AFTER_NO: &str = " thanks thank need needs help input tip tips further more problem problems questions issues ";
        const AFTER_NOTHING: &str = " thanks thank needed need to right for at else more now from i all required so yet blocking specific further really ";
        /// After these, it needs something after all.
        const BUT: &str = " but however unless except though although please would could if until ";
        // "I'm" is one word, and marks end one.
        let is_in = |all: &str, word: &str| !word.is_empty() && all.split(' ').any(|one| one == word);
        let tip = self.tip.to_ascii_lowercase().replace(['\'', '\u{2019}'], "");
        let tip = tip.trim_start_matches(|c: char| !c.is_alphanumeric());
        let mut words = tip.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
        let (first, next) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
        // "Nothing, I'm good": with a mark behind it, the word stands for itself. "No access to the server" is a wish.
        let stands_alone = || next.is_empty() || !tip[first.len()..].trim_start_matches([' ', '*']).starts_with(char::is_alphanumeric);
        let is_none = match first {
            "no" => stands_alone() || is_in(AFTER_NO, next),
            "nothing" | "none" => stands_alone() || is_in(AFTER_NOTHING, next),
            "nope" => true,
            "all" | "im" => is_in(" good fine set clear all ", next),
            "n" => next == "a",
            _ => false,
        };
        is_none && crate::text::len(&self.tip) < 100 && !is_in(BUT, next) && !words.any(|word| is_in(BUT, word))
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
        let worry = self.worry.as_ref().filter(|w| !w.is_over).map_or("", |w| &w.head);
        let missing = self.verdict().is_some_and(crate::Verdict::is_missing);
        let idea = self.idea.as_ref().filter(|i| !i.is_over).map_or("", |i| &i.head);
        format!("{:?} {question} {:?} {} {} {} {:?} {worry} {missing} {idea}", self.status, self.completed_at, self.goal, self.tip, self.failure().unwrap_or_default(), self.pull)
    }

    /// How much it needs the person: 0 is the most. None: it does not.
    #[inline(never)]
    fn need(&self, now: Time) -> Option<u8> {
        let is_stuck = || self.insight(now).is_some_and(|i| i.mood == Mood::Stuck);
        match self.status_at(now) {
            SessionStatus::NeedsYou => Some(ASKS),
            // Not a ghost: nobody can resume it while its computer is off.
            SessionStatus::Failed => Some(1),
            SessionStatus::Working if self.wish().is_some() => Some(WISHES),
            SessionStatus::Working if self.waits => None,
            SessionStatus::Working if is_stuck() => Some(3),
            // Nobody can do anything about it from here.
            SessionStatus::Quiet if self.is_offline(now) => None,
            SessionStatus::Quiet => Some(if self.worry(now).is_some() { 3 } else { 4 }),
            SessionStatus::Finished if self.waits_to_be_seen() => Some(if self.wish().is_some() || self.pull_for_you(now).is_some() || is_stuck() { REVIEW } else { DONE }),
            SessionStatus::Working if self.idea(now).is_some() || self.best_boost(now).is_some() => Some(BOOST),
            _ => None,
        }
    }

    /// What is going on in a few words, and what the person can do. Without the first part they ask themselves why. Only what is clear by itself
    /// has none: "Allow or deny it."
    pub fn advice(&self, now: Time) -> String {
        // Made for this work, so it helps more than a boost that fits many. But what goes wrong comes first.
        let is_stuck = || self.insight(now).is_some_and(|i| i.mood == Mood::Stuck);
        if let Some(idea) = self.idea(now).filter(|_| !is_stuck()) {
            return format!("{}. {} my message.", idea.head, if self.t3_link().is_some() { "Send it" } else { "Copy" });
        }
        self.best_boost(now).map_or_else(|| self.plain_advice(now), |boost| format!("{} Send it \"{}\".", self.why(now), boost.name))
    }

    /// What is going on at work or at the end, for the advice.
    #[inline(never)]
    fn why(&self, now: Time) -> String {
        let insight = self.insight(now);
        let stuck = insight.as_ref().filter(|i| i.mood == Mood::Stuck);
        let (done, all) = self.plan.progress(&self.jobs);
        match (stuck, self.status_at(now) == SessionStatus::Finished) {
            // "Stopped with a problem", and then the problem
            (Some(i), true) => return i.hint.clone(),
            (None, true) if self.verdict().is_some() => return insight.map_or(String::new(), |i| i.hint),
            (Some(i), false) => return format!("{}.", i.head),
            (None, true) if self.unchecked().is_some() => {
                return self.unchecked().map_or(String::new(), |(how, does)| format!("It says itself that it {how} not {does} this."));
            }
            (None, true) if all > done => "Its plan is not finished.",
            (None, true) if self.plan.is_tested() == Some(false) => "It ran no tests.",
            (None, true) if self.has_little_room() => "Its memory is almost full.",
            (None, true) if self.trail.changed_files() >= 4 => "It changed many files.",
            (None, true) => "It is done.",
            (None, false) if insight.as_ref().is_some_and(|i| i.head == TESTS_PASSED) => "Its tests passed a while ago.",
            (None, false) if self.has_little_room() => "Its memory is almost full.",
            (None, false) => match insight.as_ref().map_or("", |i| &i.head) {
                head @ (LONG_STEP | LONG_PART | NO_RESULT | GUESSES) => return format!("{head}."),
                REPEATS => "It repeats one step.",
                "Reading up first" => "It reads first.",
                ALL_TESTS => "It runs all tests each time.",
                _ => "All good.",
            },
        }
        .into()
    }

    /// Without a boost.
    #[inline(never)]
    fn plain_advice(&self, now: Time) -> String {
        match self.status_at(now) {
            SessionStatus::NeedsYou => match self.questions.last().and_then(|q| q.action.as_deref()).unwrap_or_default().trim_end_matches('?') {
                "plan" => "Read its plan. Say yes or no.",
                "question" => "Answer its question.",
                _ if self.waits_for_reply() => "Answer its question.",
                _ => "Allow or deny it.",
            },
            SessionStatus::Failed => match advice_for_error(self.failure().unwrap_or_default()) {
                USED_UP if self.worry(now).is_some() => "Its limit has reset. Resume it.",
                advice => advice,
            },
            SessionStatus::Quiet if self.is_offline(now) => "No connection to it. Is its computer on?",
            SessionStatus::Quiet if self.worry(now).is_none() => "No news for long. See if it hangs.",
            SessionStatus::Working | SessionStatus::Finished if self.wish().is_some() => "Give it what it asks for.",
            SessionStatus::Finished if self.pull_for_you(now).is_some() => "It opened a pull request. Review it.",
            SessionStatus::Finished => return format!("{} {}", self.why(now), self.advice_at_end(now)),
            SessionStatus::Working | SessionStatus::Quiet if self.worry(now).is_some() => {
                let what = match self.t3_link().is_some() { true if self.has_to_stop(now) => "Stop it with", true => "Send it", false => "Copy" };
                return format!("{} {what} my message.", self.why(now));
            }
            SessionStatus::Working if self.waits => "Its command still runs. Let it work.",
            SessionStatus::Working => return format!("{} {}", self.why(now), self.advice_at_work(now)),
            SessionStatus::Gone if self.completed_at.is_none() => "It is not connected. Go on in its chat, or press ×.",
            _ => "It rests. Give it a new task.",
        }
        .into()
    }

    fn advice_at_work(&self, now: Time) -> String {
        let insight = self.insight(now);
        match insight.as_ref().map_or("", |i| &i.head) {
            _ if self.has_little_room() && insight.as_ref().is_none_or(|i| i.mood != Mood::Stuck) => "Repeat what matters most.",
            HANGS | LONG_STEP => "See if it hangs.",
            FAILS_OFTEN => "Ask it what goes wrong.",
            ONE_FILE | FIXES_FAIL | HAS_NO_IDEA => "Tell it to stop and rethink.",
            REPEATS => "Ask it what it waits for.",
            FIXES_BLINDLY => "Tell it to read the code first.",
            NOT_CLEAR => "Tell it what you mean.",
            GUESSES => "Ask it how it knows that.",
            LONG_PART | NO_RESULT => "Ask it what takes so long.",
            TESTS_PASSED => "Ask it what is missing.",
            ALL_TESTS => "Tell it which tests matter.",
            _ if insight.as_ref().is_some_and(|i| i.mood == Mood::Stuck) => match self.trail.worst_kind() {
                "tests" => "Tell it what the right result is.",
                "build" => "Tell it what worked last time.",
                // Nothing is known that helps.
                _ => insight.as_ref().map(|i| &*i.hint).filter(|hint| !hint.starts_with("It failed")).unwrap_or("Give it a hint."),
            },
            _ => "Let it work.",
        }
        .into()
    }

    fn advice_at_end(&self, now: Time) -> String {
        let (done, all) = self.plan.progress(&self.jobs);
        if self.verdict().is_some_and(|v| !v.say.is_empty()) {
            if self.t3_link().is_some() { "Send it my message." } else { "Copy my message." }
        } else if self.verdict().is_some() {
            if self.trail.changed_files() > 0 { "Look at its changes." } else { "Read its answer." }
        } else if self.insight(now).is_some_and(|i| i.mood == Mood::Stuck) {
            "Tell it how to go on."
        } else if let Some((how, does)) = self.unchecked() {
            return if how == "could" { "Ask it what it needs for that.".into() } else { format!("Ask it to {does} it now.") };
        } else if all > done {
            "Tell it to go on."
        } else if self.plan.is_tested() == Some(false) {
            "Ask it to test its work."
        } else if self.has_little_room() {
            "Start a new chat."
        } else if self.plan.is_tested().is_some() {
            "Look at its changes."
        } else {
            "Read its answer."
        }
        .into()
    }

    fn has_little_room(&self) -> bool {
        self.fullness().is_some_and(|full| full >= 0.85)
    }
}

/// Its chat has no room left.
fn is_full(error: &str) -> bool {
    let why = error.to_lowercase();
    ["context limit", "context window", "context length", "prompt is too long", "conversation too long", "conversation is too long"].iter().any(|w| why.contains(w))
}

pub(crate) const BROKE: &str = "The connection broke. Resume it.";
pub(crate) const USED_UP: &str = "Its limit is used up. Resume it when it resets.";
/// Nobody knows why.
pub(crate) const STOPPED: &str = "It stopped with an error. Resume it.";

/// What helps after an error, from what Claude Code says about it. Its longer sentences come before single words: a "limit" can be the one of the
/// account, of the conversation or of one answer.
pub(crate) fn advice_for_error(error: &str) -> &'static str {
    let why = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| why.contains(word));
    // "API Error: 529 Overloaded", but not a line with 500 files in it.
    let has_code = |codes: &[&str]| codes.iter().any(|code| ["error: ", "error ", "status code ", "("].iter().any(|before| why.contains(&format!("{before}{code}"))));
    if has(&["not your usage limit"]) {
        BROKE
    } else if is_full(error) {
        "Its chat is full. Write \"/compact\" in it."
    } else if has(&["output token maximum", "max output tokens", "max_output_tokens"]) {
        "Its answer got too long. Ask for smaller steps."
    } else if has(&["too large", "exceeds the maximum", "exceeds maximum", "too many pages"]) {
        "A file in its chat is too large. Start a new chat."
    } else if has(&["credit balance", "billing"]) {
        "No credit left. Add some, then resume it."
    } else if has(&["usage limit", "rate limit", "rate_limit", "limit reached", "hit your", "session limit", "weekly limit", "spend limit", "extra usage"]) || has_code(&["429"]) {
        USED_UP
    } else if has(&["usage policy"]) {
        "Claude refused this. Say it in other words."
    } else if has(&["selected model", "model not found", "model_not_found", "claude pro plan"]) {
        "It can't use this model. Choose another one."
    } else if has(&["overloaded", "high load", "server error", "connection", "unable to connect", "timed out", "timeout", "stalled", "fetch failed", "unavailable", "bad gateway"])
        || has_code(&["500", "502", "503", "504", "529"])
    {
        BROKE
    } else if has(&["login", "logged in", "authenticat", "oauth", "api key"]) || has_code(&["401"]) {
        "It is signed out. Sign in, then resume it."
    } else if has(&["invalid request", "invalid_request"]) || has_code(&["400"]) {
        "It stopped with an error. Resume it, or start a new chat."
    } else {
        STOPPED
    }
}

#[cfg(test)]
mod tests {
    use crate::{Mood, Session, SessionStatus};
    use super::{advice_for_error, is_full};

    #[test]
    fn only_a_full_chat_needs_another_word_than_continue() {
        assert!(is_full("Context limit reached \u{b7} /compact or /clear to continue") && is_full("Prompt is too long"));
        assert!(!is_full("5-hour limit reached") && !is_full("API Error: 529 Overloaded"));
    }

    #[test]
    fn every_error_of_claude_code_has_its_own_advice() {
        for (said, advice) in [
            ("Context limit reached \u{b7} /compact or /clear to continue", "chat is full"),
            ("API Error: 400 input length and `max_tokens` exceed context limit: 188240 + 21333 > 200000", "chat is full"),
            ("Prompt is too long", "chat is full"),
            ("max output tokens", "too long"),
            ("API Error: Claude's response exceeded the 32000 output token maximum.", "too long"),
            ("Request too large (max 32MB).", "too large"),
            ("Credit balance is too low", "No credit"),
            ("billing error", "No credit"),
            ("rate limit", "limit is used up"),
            ("You've hit your session limit \u{b7} resets 3:45pm", "limit is used up"),
            ("Claude usage limit reached. Your limit will reset at 3pm.", "limit is used up"),
            ("This request would exceed your organization's rate limit of 8,000 output tokens per minute", "limit is used up"),
            ("API Error: Request rejected (429)", "limit is used up"),
            ("API Error: Server is temporarily limiting requests (not your usage limit)", "connection broke"),
            ("API Error: Claude Code is unable to respond to this request, which appears to violate our Usage Policy", "refused"),
            ("There's an issue with the selected model (x). It may not exist or you may not have access to it.", "this model"),
            ("model not found", "this model"),
            ("API Error: 529 Overloaded.", "connection broke"),
            ("API Error: 500 Internal server error", "connection broke"),
            ("server error", "connection broke"),
            ("Unable to connect to API (ECONNREFUSED)", "connection broke"),
            ("Request timed out", "connection broke"),
            ("Not logged in \u{b7} Please run /login", "signed out"),
            ("authentication failed", "signed out"),
            ("oauth org not allowed", "signed out"),
            ("API Error: 401 Unauthorized", "signed out"),
            ("invalid request", "or start a new chat"),
            ("API Error: 400 tool use concurrency issues", "or start a new chat"),
            ("API error", "with an error. Resume it."),
            ("The author of 500 files hit a wall", "with an error. Resume it."),
        ] {
            assert!(advice_for_error(said).contains(advice) && advice_for_error(said).len() < 60, "{said}: {}", advice_for_error(said));
        }
    }

    #[test]
    fn whoever_is_fine_is_known_by_its_words() {
        let one = |tip: &str| Session { tip: tip.into(), ..Default::default() };
        for fine in ["Nothing, I'm good", "nothing", "Nothing needed right now, the tests are running and all of it goes as planned.", "None", "No, all good", "No thanks", "N/A",
            "All good, thanks", "I\u{2019}m good", "**Nothing** \u{2014} just wait", "Nope"] {
            assert_eq!(None, one(fine).wish(), "{fine}");
        }
        for wish in ["No access to the server", "Nothing works without the API key", "Nothing, but a test account would help", "Give me the port", "All tests need a database",
            "Good test data", "None of the logins work"] {
            assert_eq!(Some(wish), one(wish).wish());
        }
    }

    #[test]
    fn a_tip_says_that_all_is_good_only_while_it_is() {
        let now = 1_790_000_000_000;
        let one = |status, tip: &str, blocker: &str| Session { status, tip: tip.into(), blocker: blocker.into(), last_seen: now, ..Default::default() };
        let shown = |s: Session, mood| s.tip_now(mood, now).to_owned();
        let fine = "Nothing, I'm good";
        assert_eq!(fine, shown(one(SessionStatus::Working, fine, ""), Mood::Good));
        assert_eq!("", shown(one(SessionStatus::NeedsYou, fine, ""), Mood::Calm), "it asks something");
        assert_eq!("", shown(one(SessionStatus::Working, fine, "The server is down"), Mood::Good));
        assert_eq!("", shown(one(SessionStatus::Working, fine, ""), Mood::Stuck));
        assert_eq!("Give me the port", shown(one(SessionStatus::NeedsYou, "Give me the port", ""), Mood::Calm));
        let heard = |status| Session { tip_answered: true, ..one(status, "Give me the port", "") };
        assert_eq!(("Give me the port".into(), String::new()), (shown(heard(SessionStatus::Working), Mood::Good), shown(heard(SessionStatus::Finished), Mood::Good)));
        assert_eq!(None, heard(SessionStatus::Working).wish());
    }
}
