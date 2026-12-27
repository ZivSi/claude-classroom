//! The way of a session, step by step: what it has done, what it does, and what it intends to do. The steps are the to-do list that Claude
//! keeps itself. Without one they are the kinds of work it did, and what usually comes next is marked as a guess. No model is asked.

use crate::text::{self, clean};
use crate::{json, mission, time, Session, SessionReport, SessionStatus, Time};
use serde::{Deserialize, Serialize};

const MOST: usize = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Next,
    Now,
    Done,
    /// Claude has not said that it will do this. It is only what usually comes next.
    Guess,
}

/// News about the to-do list of Claude, on the wire. Empty texts are unknown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Todo {
    /// This is the whole list, not only what has changed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
    #[serde(deserialize_with = "json::list")]
    pub steps: Vec<TodoStep>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TodoStep {
    /// Its number in the list, or empty if the list has none.
    pub id: String,
    pub words: String,
    pub why: String,
    pub state: Option<State>,
    /// It was taken off the list.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

/// What is remembered of one step.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Step {
    id: String,
    words: String,
    why: String,
    state: State,
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    from: Option<Time>,
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    until: Option<Time>,
}

/// The steps since the latest prompt.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Plan {
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    todo: Vec<Step>,
    /// Kinds of work, for a session without a list. `id`: the name of the kind.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    work: Vec<Step>,
}

/// One step for the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanStep {
    /// At most three words.
    pub words: String,
    /// One sentence: why it is, was or will be done.
    pub why: String,
    pub state: State,
    /// How long it took, or takes so far. None: it has not begun, or nobody saw when.
    pub took: Option<i64>,
}

struct Kind {
    name: &'static str,
    signs: &'static [&'static str],
    words: &'static str,
    why: &'static str,
}

/// The first one that fits a part of an action counts. Anything else is `run`.
const KINDS: [Kind; 9] = [
    Kind { name: "test", signs: &["test", "jest", "pytest", "vitest"], words: "Run the tests", why: "To see whether everything still works." },
    Kind { name: "build", signs: &["build", "check", "tsc", "make", "clippy", "lint"], words: "Build it", why: "To see whether the code still fits together." },
    Kind { name: "change", signs: &["edit", "write", "multiedit", "notebookedit"], words: "Change files", why: "To make the change that you asked for." },
    Kind { name: "save", signs: &["git commit", "git push", "git add", "gh pr"], words: "Save the work", why: "To keep the changes in git." },
    Kind { name: "git", signs: &["git"], words: "Check git", why: "To see what has changed in the project." },
    Kind { name: "agents", signs: &["agent"], words: "Use helpers", why: "To share the work with other agents." },
    Kind { name: "web", signs: &["web", "fetch", "curl", "search web"], words: "Look online", why: "To look something up." },
    Kind { name: "look", signs: &["read", "grep", "glob", "find", "ls", "cat", "rg", "search", "head", "tail", "tree", "sed"], words: "Read the project",
        why: "To understand the project before it goes on." },
    Kind { name: "run", signs: &[], words: "Run commands", why: "To do a part of the task with a program." },
];

fn kind_of(action: &str) -> Option<&'static Kind> {
    let is_sign = |part: &str, sign: &str| part == sign || part.strip_prefix(sign).is_some_and(|rest| rest.starts_with(' ')) || sign.len() > 3 && part.split([' ', ':']).any(|word| word == sign);
    let parts = || crate::trouble::parts(action).filter(|part| !crate::trouble::MINOR.contains(part));
    parts().next()?;
    KINDS.iter().find(|kind| parts().any(|part| kind.signs.iter().any(|sign| is_sign(part, sign)))).or(KINDS.last())
}

impl Plan {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Plan::default()
    }

    /// `at`: when the report happened, by the clock of this app. Returns whether that was news.
    pub(crate) fn follow(&mut self, report: &SessionReport, at: Time) -> bool {
        let is_own = report.agent.as_ref().is_none_or(String::is_empty);
        if !is_own || report.beat || report.happened_at.is_some() {
            return false;
        }
        if report.task.is_some() {
            // What is not done yet stays on the list of Claude, also after a new prompt.
            self.todo.retain(|s| s.state != State::Done);
            self.work.clear();
            return true;
        }
        if matches!(report.status, Some(SessionStatus::Finished | SessionStatus::Idle)) && !report.if_working {
            self.end(at);
            return true;
        }
        if let Some(todo) = &report.todo {
            self.list(todo, at);
            return true;
        }
        let Some(kind) = report.action.as_deref().filter(|_| report.status == Some(SessionStatus::Working)).and_then(kind_of) else { return false };
        match self.work.last_mut() {
            Some(last) if last.id == kind.name => {
                let is_news = last.state != State::Now || report.action_done;
                (last.state, last.until) = (State::Now, Some(at).filter(|_| report.action_done).or(last.until));
                is_news
            }
            _ => {
                self.end(at);
                self.work.push(Step { id: kind.name.into(), state: State::Now, from: Some(at), ..Step::default() });
                if self.work.len() > MOST {
                    self.work.remove(0);
                }
                true
            }
        }
    }

    /// Nothing of the guessed kind goes on any more. The list of Claude only changes when Claude says so.
    fn end(&mut self, at: Time) {
        for step in self.work.iter_mut().filter(|s| s.state == State::Now) {
            (step.state, step.until) = (State::Done, step.until.or(Some(at)));
        }
    }

    fn list(&mut self, news: &Todo, at: Time) {
        let old = if news.all { std::mem::take(&mut self.todo) } else { Vec::new() };
        for (i, step) in news.steps.iter().take(MOST).enumerate() {
            let id = if step.id.is_empty() { format!("#{}", clean(&step.words, 80)) } else { clean(&step.id, 20) };
            let known = if news.all { None } else { self.todo.iter().position(|s| s.id == id) };
            if step.gone {
                self.todo.retain(|s| s.id != id);
                continue;
            }
            if known.is_none() && step.words.is_empty() {
                continue; // Its beginning was missed, so there is nothing to show.
            }
            let at_place = match known {
                Some(place) => place,
                None => {
                    // The same step of the list before keeps its times.
                    let before = old.iter().find(|s| s.id == id).or(old.get(i).filter(|_| old.len() == news.steps.len())).cloned().unwrap_or_default();
                    self.todo.push(Step { id, ..before });
                    self.todo.len() - 1
                }
            };
            let Some(mine) = self.todo.get_mut(at_place) else { continue };
            for (known, new, most) in [(&mut mine.words, &step.words, 120), (&mut mine.why, &step.why, 200)] {
                if !new.is_empty() {
                    *known = clean(new, most);
                }
            }
            if let Some(state) = step.state.filter(|s| *s != mine.state) {
                match state {
                    State::Now => (mine.from, mine.until) = (Some(at), None),
                    State::Done => mine.until = Some(at),
                    _ => (mine.from, mine.until) = (None, None),
                }
                mine.state = state;
            }
        }
        while self.todo.len() > MOST {
            self.todo.remove(0);
        }
    }
}

impl Session {
    /// Whether the steps are those that Claude has written down itself.
    pub fn has_plan(&self) -> bool {
        !self.plan.todo.is_empty()
    }

    /// Its steps, from the first to the last.
    pub fn steps(&self, now: Time) -> Vec<PlanStep> {
        let is_at_work = self.status_at(now) == SessionStatus::Working;
        let took = |s: &Step| s.from.map(|from| if s.state == State::Now { now } else { s.until.unwrap_or(now) } - from).filter(|ms| *ms >= 0);
        if self.has_plan() {
            let why = |s: &Step| if s.why.is_empty() { format!("Claude has put this on its list: {}", ended(&s.words)) } else { first_sentence(&s.why) };
            return self.plan.todo.iter().map(|s| PlanStep { words: mission::in_words(&s.words, 3), why: why(s), state: s.state, took: took(s) }).collect();
        }
        let kind = |name: &str| KINDS.iter().find(|k| k.name == name);
        let step = |s: &Step| kind(&s.id).map(|k| PlanStep { words: k.words.into(), why: k.why.into(), state: s.state, took: took(s) });
        let mut all: Vec<PlanStep> = self.plan.work.iter().filter_map(step).collect();
        let has = |name: &str| self.plan.work.iter().any(|s| s.id == name);
        if is_at_work && has("change") {
            let is_tested = self.plan.work.iter().rev().take_while(|s| s.id != "change").any(|s| s.id == "test" || s.id == "build");
            let guess = |words: &str, why: &str| PlanStep { words: words.into(), why: format!("A guess, because Claude has not written a list. {why}"), state: State::Guess, took: None };
            if !is_tested {
                all.push(guess("Test it", "After a change it usually tests."));
            }
            all.push(guess("Tell you", "At the end it says what it has done."));
        }
        all
    }
}

fn ended(words: &str) -> String {
    let words = words.trim();
    if words.ends_with(['.', '!', '?']) { words.to_owned() } else { format!("{words}.") }
}

fn first_sentence(words: &str) -> String {
    let words = words.trim();
    let end = words.match_indices(['.', '!', '?']).map(|(at, sign)| at + sign.len()).find(|end| words.get(*end..).is_none_or(|rest| rest.is_empty() || rest.starts_with(' ')));
    ended(text::head(words, end.unwrap_or(words.len())))
}
