//! With advanced monitoring: which session needs the person most, and what they can do to get it on. Rules only, no model is asked.

use crate::insight::Mood;
use crate::{Session, SessionStatus, Time, MINUTE};
use serde::Serialize;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

/// After so long, a session that still waits may be shown again.
const AGAIN_AFTER: i64 = 2 * MINUTE;

/// How much one needs the person that is just finished: once seen, it needs nothing.
const DONE: u8 = 6;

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
    /// Nobody is in view or that one has what it needs, and somebody else waits: green.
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
        let is_done = is_answered || shown.is_none_or(|s| self.need(s, now).is_none_or(|need| need >= DONE));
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
    pub const GO_ON: &str = "All good here. Click me or \"Next step\".";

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

    fn need(&self, session: &Session, now: Time) -> Option<u8> {
        session.need(now).filter(|need| *need != BOOST || !self.no_boosts)
    }

    /// What the teacher says about the one in view.
    pub fn advice(&self, session: &Session, now: Time) -> String {
        if self.no_boosts { session.plain_advice(now) } else { session.advice(now) }
    }

    /// What to say while nobody is looked at.
    pub fn nobody(&self, tables: &[Arc<Session>], now: Time) -> &'static str {
        if self.next_step(None, false, tables, now) == NextStep::Go {
            if tables.iter().any(|s| self.need(s, now).is_some_and(|need| need < BOOST)) {
                "Somebody needs you. Click me or \"Next step\"."
            } else {
                "Somebody could work better. Click me or \"Next step\"."
            }
        } else {
            "Nobody needs you. Good time for a coffee."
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

    /// It has finished and asked for nothing, so the person only had to see it.
    pub fn is_just_done(&self, now: Time) -> bool {
        self.need(now) == Some(DONE)
    }

    /// How much it needs the person: 0 is the most. None: it does not.
    #[inline(never)]
    fn need(&self, now: Time) -> Option<u8> {
        let is_stuck = || self.insight(now).is_some_and(|i| i.mood == Mood::Stuck);
        match self.status_at(now) {
            SessionStatus::NeedsYou => Some(0),
            // Not a ghost: nobody can resume it while its computer is off.
            SessionStatus::Failed => Some(1),
            SessionStatus::Working if self.wish().is_some() => Some(2),
            SessionStatus::Working if is_stuck() => Some(3),
            SessionStatus::Quiet => Some(4),
            SessionStatus::Finished if self.waits_to_be_seen() => Some(if self.wish().is_some() || is_stuck() { 5 } else { DONE }),
            SessionStatus::Working if self.best_boost(now).is_some() => Some(BOOST),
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
        if let Some(boost) = self.best_boost(now) {
            let why = if self.status_at(now) == SessionStatus::Finished { self.advice_at_end(now, is_full) } else { self.advice_at_work(now, is_full) };
            // What is wrong, and then the message that helps.
            let what = why.split(". ").next().unwrap_or_default().trim_end_matches('.');
            // Its card shows this hint too, so both are said.
            let help = self.insight(now).filter(|_| boost.id == "offline").map_or(String::new(), |i| format!(" {} Or", i.hint));
            return format!("{what}.{help} {} it \"{}\".", if help.is_empty() { "Send" } else { "send" }, boost.name);
        }
        self.plain_advice(now)
    }

    /// Without a boost.
    #[inline(never)]
    fn plain_advice(&self, now: Time) -> String {
        let is_full = self.fullness().is_some_and(|full| full >= 0.85);
        match self.status_at(now) {
            SessionStatus::NeedsYou => self.advice_for_question(),
            SessionStatus::Failed => advice_for_error(self.failure().unwrap_or_default()).into(),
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

    #[inline(never)] // Smaller, which counts on the page.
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

    #[inline(never)]
    fn advice_at_end(&self, now: Time, is_full: bool) -> String {
        if let Some(wish) = self.wish() {
            let is_stuck = self.insight(now).is_some_and(|i| i.mood == Mood::Stuck);
            return format!("{} asks for something: {wish}", if is_stuck { "It stopped with a problem, and" } else { "It is done, but it" });
        }
        if let Some(i) = self.insight(now).filter(|i| i.mood == Mood::Stuck) {
            return format!("It stopped with a problem. {} Tell it how to go on.", i.hint);
        }
        let (done, all) = self.plan.progress();
        if all > done {
            let rest = all - done;
            return format!("{rest} step{} of its list {} not done yet. Tell it to go on.", if rest == 1 { "" } else { "s" }, if rest == 1 { "is" } else { "are" });
        }
        if is_full && self.plan.is_tested() != Some(false) {
            return "Its memory is almost full. Start a new chat for the next task.".into();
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

/// Its chat has no room left.
fn is_full(error: &str) -> bool {
    let why = error.to_lowercase();
    ["context limit", "context window", "context length", "prompt is too long", "conversation too long", "conversation is too long"].iter().any(|w| why.contains(w))
}

/// What helps after an error, from what Claude Code says about it. Its longer sentences come before single words: a "limit" can be the one of the
/// account, of the conversation or of one answer.
fn advice_for_error(error: &str) -> &'static str {
    let why = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| why.contains(word));
    // "API Error: 529 Overloaded", but not a line with 500 files in it.
    let has_code = |codes: &[&str]| codes.iter().any(|code| ["error: ", "error ", "status code ", "("].iter().any(|before| why.contains(&format!("{before}{code}"))));
    const BROKE: &str = "The connection to Claude broke, not its work. Just resume it.";
    if has(&["not your usage limit"]) {
        BROKE
    } else if is_full(error) {
        "Its chat is full. Write \"/compact\" in it, or start a new one."
    } else if has(&["output token maximum", "max output tokens", "max_output_tokens"]) {
        "Its answer got too long. Resume it, and ask for smaller steps."
    } else if has(&["too large", "exceeds the maximum", "exceeds maximum", "too many pages"]) {
        "Something in its chat is too large, perhaps a picture or a file. Start a new chat without it."
    } else if has(&["credit balance", "billing"]) {
        "Its account has no credit left. Add some, then resume it."
    } else if has(&["usage limit", "rate limit", "rate_limit", "limit reached", "hit your", "session limit", "weekly limit", "spend limit", "extra usage"]) || has_code(&["429"]) {
        "Its limit is used up. Resume it when the limit starts anew, and take another one until then."
    } else if has(&["usage policy"]) {
        "Claude does not answer this. Say it in other words, or start a new chat."
    } else if has(&["selected model", "model not found", "model_not_found", "claude pro plan"]) {
        "It cannot use this model. Choose another one in its chat, then resume it."
    } else if has(&["overloaded", "high load", "server error", "connection", "unable to connect", "timed out", "timeout", "stalled", "fetch failed", "unavailable", "bad gateway"])
        || has_code(&["500", "502", "503", "504", "529"])
    {
        BROKE
    } else if has(&["login", "logged in", "authenticat", "oauth", "api key"]) || has_code(&["401"]) {
        "It is signed out. Sign in on its computer, then resume it."
    } else if has(&["invalid request", "invalid_request"]) || has_code(&["400"]) {
        "It stopped with an error. Resume it. If it stops again, start a new chat."
    } else {
        "It stopped with an error. Resume it, and it goes on where it was."
    }
}

#[cfg(test)]
mod tests {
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
            ("max output tokens", "answer got too long"),
            ("API Error: Claude's response exceeded the 32000 output token maximum.", "answer got too long"),
            ("Request too large (max 32MB).", "too large"),
            ("Credit balance is too low", "no credit"),
            ("billing error", "no credit"),
            ("rate limit", "limit is used up"),
            ("You've hit your session limit \u{b7} resets 3:45pm", "limit is used up"),
            ("Claude usage limit reached. Your limit will reset at 3pm.", "limit is used up"),
            ("This request would exceed your organization's rate limit of 8,000 output tokens per minute", "limit is used up"),
            ("API Error: Request rejected (429)", "limit is used up"),
            ("API Error: Server is temporarily limiting requests (not your usage limit)", "connection"),
            ("API Error: Claude Code is unable to respond to this request, which appears to violate our Usage Policy", "does not answer"),
            ("There's an issue with the selected model (x). It may not exist or you may not have access to it.", "this model"),
            ("model not found", "this model"),
            ("API Error: 529 Overloaded.", "connection"),
            ("API Error: 500 Internal server error", "connection"),
            ("server error", "connection"),
            ("Unable to connect to API (ECONNREFUSED)", "connection"),
            ("Request timed out", "connection"),
            ("Not logged in \u{b7} Please run /login", "signed out"),
            ("authentication failed", "signed out"),
            ("oauth org not allowed", "signed out"),
            ("API Error: 401 Unauthorized", "signed out"),
            ("invalid request", "stops again"),
            ("API Error: 400 tool use concurrency issues", "stops again"),
            ("API error", "where it was"),
            ("The author of 500 files hit a wall", "where it was"),
        ] {
            assert!(advice_for_error(said).contains(advice), "{said}: {}", advice_for_error(said));
        }
    }
}
