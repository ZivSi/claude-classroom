//! The way of a session, step by step: what it has done, what it does, and what it intends to do. The steps are the to-do list that Claude
//! keeps itself. Without one they are the kinds of work it did, and what usually comes next is marked as a guess. No model is asked.

use crate::text::{self, clean};
use crate::{json, mission, time, Session, SessionReport, SessionStatus, Time, MINUTE};
use serde::{Deserialize, Serialize};

const MOST: usize = 100;
const MAX_FOUND: usize = 200;
/// Of a step that Claude tells only when it begins.
const MAX_TOLD: usize = 80;

/// Shortens a list that is too long. What is done goes first, so the present step always stays.
pub fn shorten<T>(steps: &mut Vec<T>, state: impl Fn(&T) -> Option<State>) {
    let find = |is_it: &dyn Fn(Option<State>) -> bool| steps.iter().position(|s| is_it(state(s)));
    let open = find(&|s| s == Some(State::Now)).or_else(|| find(&|s| s != Some(State::Done))).unwrap_or(steps.len());
    steps.drain(..open.min(steps.len().saturating_sub(MOST)));
    steps.truncate(MOST);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Next,
    Now,
    Done,
    /// Claude has gone on, or waits, while a command of this step still runs.
    Background,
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
    /// Claude has told these steps in its own words, because some sessions cannot keep a list. They belong to this one task.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub told: bool,
    #[serde(deserialize_with = "json::list")]
    pub steps: Vec<TodoStep>,
    /// The words of the step that it begins now. Those before it are done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<String>,
    /// The most useful thing that came out of the step before this news.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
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
    /// What came out of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
}

impl Todo {
    /// The list with these news in it, for whoever keeps it. `is_late`: they are older than what is known, so they only fill gaps.
    pub fn add(&mut self, news: &Todo, is_late: bool) {
        if let Some(found) = news.found.as_ref().map(|found| clean(found, MAX_FOUND)).filter(|found| !is_late && !found.is_empty()) {
            let is_known = self.steps.iter().any(|s| s.found.as_ref() == Some(&found));
            let find = |state| self.steps.iter().rposition(|s| s.state == Some(state));
            if let Some(at) = find(State::Now).or_else(|| find(State::Done)).filter(|_| !is_known) {
                self.steps[at].found = Some(found);
            }
        }
        if news.all && (!is_late || self.steps.is_empty()) {
            let mut old = std::mem::replace(self, Todo { now: None, found: None, ..news.clone() });
            // Told again, they are where they were.
            for step in &mut self.steps {
                // Each only once, because two steps can have the same words.
                let known = place_before(old.steps.iter().map(|s| &*s.words).collect(), &news.steps, &step.words).map(|at| old.steps.remove(at));
                if let Some(known) = known {
                    (step.state, step.found) = (step.state.or(known.state), step.found.take().or(known.found));
                }
            }
        }
        let place = news.now.as_ref().filter(|_| !is_late).and_then(|now| match place_of(self.steps.iter().map(|s| (&*s.words, s.state == Some(State::Done))).collect(), now) {
            Fit::At(at) => Some(at),
            Fit::New if self.told && !self.steps.is_empty() => {
                // The first one begins by itself.
                let at = self.steps.iter().rposition(|s| s.state.is_some_and(|state| state != State::Next)).map_or(usize::from(!news.all), |at| at + 1);
                self.steps.insert(at, TodoStep { words: clean(now, MAX_TOLD), ..TodoStep::default() });
                Some(at)
            }
            _ => None,
        });
        if let Some(place) = place.filter(|at| self.steps.get(*at).is_some_and(|s| s.state != Some(State::Done))) {
            for (i, step) in self.steps.iter_mut().enumerate().take(place + 1) {
                step.state = Some(if i < place { State::Done } else { State::Now });
            }
        }
        if self.told && news.is_from_tool() {
            *self = Todo::default();
        }
        for step in news.steps.iter().filter(|_| !news.all) {
            match self.steps.iter_mut().find(|s| s.id == step.id) {
                Some(known) => {
                    for (old, new) in [(&mut known.words, &step.words), (&mut known.why, &step.why)] {
                        if !new.is_empty() && (!is_late || old.is_empty()) {
                            new.clone_into(old);
                        }
                    }
                    known.state = if is_late { known.state.or(step.state) } else { step.state.or(known.state) };
                    known.gone |= step.gone;
                    known.found = step.found.clone().filter(|_| !is_late).or(known.found.take());
                }
                None => self.steps.push(step.clone()),
            }
        }
        shorten(&mut self.steps, |s| s.state);
    }

    /// Claude begins a list with its tool. That takes the place of the one that it told.
    fn is_from_tool(&self) -> bool {
        !self.all && self.steps.iter().any(|s| !s.words.is_empty())
    }

    /// A new prompt: what is done goes, the rest stays on the list of Claude. What it told stays only while that work `goes_on`.
    pub fn next_task(&mut self, goes_on: bool) {
        let (told, stays) = (self.told, self.told && goes_on);
        self.steps.retain(|s| stays || !told && s.state != Some(State::Done) && !s.gone);
    }
}

/// Which step Claude means.
enum Fit {
    At(usize),
    /// Its words are only like those of a step, and that is no proof.
    Unclear,
    /// It is none of the list.
    New,
}

/// Claude does not always repeat its words exactly: "2. Fix the bug" is "Fix bug". `steps`: the words of each, and whether it is done.
fn place_of(steps: Vec<(&str, bool)>, words: &str) -> Fit {
    // How well a step fits: the same words, or only without the small ones, or so many words at its beginning. Of two that fit as well, the open one counts.
    const EXACT: usize = usize::MAX - 3;
    const SAME: usize = EXACT - 2;
    let (told, all) = (beginnings(words, 4), small_words(words));
    // A plan has no numbers in front either.
    let matter = beginnings(words.trim_start_matches(|c: char| !c.is_alphabetic()), usize::MAX);
    let whole = all.concat();
    let (mut best, mut place, mut is_like, mut same, mut is_mixed) = (0, None, false, None, false);
    for (at, (step, is_done)) in steps.into_iter().enumerate() {
        is_like |= shared(&beginnings(step, 4), &told) > 0;
        let parts = small_words(step);
        let (mine, count) = (parts.concat(), parts.len().min(all.len()));
        // With the same words twice, the one that is still to do is meant.
        let fit = if mine == whole {
            // "C++" and "C#" have the same letters.
            EXACT + 2 * usize::from(step == words) + usize::from(!is_done)
        } else if !matter.is_empty() && beginnings(step, usize::MAX) == matter {
            is_mixed |= same.as_ref().is_some_and(|other| *other != mine);
            same = Some(mine);
            SAME + usize::from(!is_done)
        } else if count > 0 && parts[..count] == all[..count] {
            count * 2 + usize::from(!is_done)
        } else {
            0
        };
        if fit > best {
            (best, place) = (fit, Some(at));
        }
    }
    match place {
        // Only small words tell them apart, and none has those of Claude.
        Some(_) if is_mixed && best < EXACT => Fit::Unclear,
        Some(at) => Fit::At(at),
        None if is_like || whole.is_empty() => Fit::Unclear,
        None => Fit::New,
    }
}

/// Which step of the list before is told again with these words. One that has its exact words in the `news` belongs to those.
fn place_before(old: Vec<&str>, news: &[TodoStep], words: &str) -> Option<usize> {
    let matter = beginnings(words, usize::MAX);
    let is_same = |s: &&str| !matter.is_empty() && beginnings(s, usize::MAX) == matter && news.iter().all(|n| n.words != *s);
    old.iter().position(|s| *s == words).or_else(|| old.iter().position(is_same))
}

/// The first letters of each word that matters, at most so many: with four, "Writing the docs" is "Write docs". One or many is the same.
fn beginnings(words: &str, most: usize) -> Vec<String> {
    small_words(words).into_iter().filter(|w| !matches!(&**w, "the" | "a" | "an" | "and" | "this" | "these")).map(|w| w.trim_end_matches('s').chars().take(most).collect()).collect()
}

/// How many words two steps share, or 0 if that is less than half of them, or only one such as "Run".
fn shared(one: &[String], other: &[String]) -> usize {
    let is_same = |a: &str, b: &str| a == b || a.len().min(b.len()) > 2 && (a.starts_with(b) || b.starts_with(a));
    let (count, all) = (one.iter().filter(|a| other.iter().any(|b| is_same(a, b))).count(), one.len().max(other.len()));
    if count * 2 >= all && (count > 1 || all == 1) { count } else { 0 }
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
    /// Reporter clock: when its state was told. Reports can overtake each other.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    told_at: Option<Time>,
    /// The ids of its commands that went on in the background.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    jobs: Vec<String>,
    /// Something of its kind went well, so Claude can be past it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    went_well: bool,
    /// Claude did not say that this is done. It does something that belongs to a later step.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    guessed: bool,
    /// What came out of it, in the words of Claude.
    #[serde(skip_serializing_if = "Option::is_none")]
    found: Option<String>,
}

/// The steps since the latest prompt.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Plan {
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    todo: Vec<Step>,
    /// The list is from what Claude said, not from its tool.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    told: bool,
    /// Kinds of work, for a session without a list. `id`: the name of the kind.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    work: Vec<Step>,
    /// Reporter clock: of the latest list that was told as a whole.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    listed_at: Option<Time>,
    /// Reporter clock: of the latest prompt.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    prompt_at: Option<Time>,
    /// Reporter clock: the end of the turn. What happens later belongs to a new one.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    over_at: Option<Time>,
    /// Since when it waits for the person in the middle of a step.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    asked_at: Option<Time>,
}

/// A part of its list that takes so long is worth a word. If others are done, it also has to take so many times as long as they did.
const LONG_PART: i64 = 10 * MINUTE;
const TIMES_LONGER: i64 = 3;
/// With nothing to compare it with.
const LONG_ALONE: i64 = 20 * MINUTE;

/// The present part of its list, if it takes far too long.
pub(crate) struct SlowPart<'a> {
    pub words: &'a str,
    pub took: i64,
    /// How long the others usually took.
    pub usual: Option<i64>,
}

/// So many steps are shown at once.
const IN_VIEW: usize = 8;

/// The steps to show: the last one that is done, the present one, and those around them. The others fold into one line above and one below.
pub fn in_view(steps: &[PlanStep]) -> std::ops::Range<usize> {
    // Claude can leave a step out, so the present one is not always the first that is open.
    let find = |is_it: fn(&PlanStep) -> bool| steps.iter().position(is_it);
    let open = find(|s| s.state == State::Now).or_else(|| find(|s| s.state != State::Done)).unwrap_or(steps.len());
    let from = open.saturating_sub(1).min(steps.len().saturating_sub(IN_VIEW));
    // A line for one step would save nothing.
    let from = if from == 1 { 0 } else { from };
    let until = (from + IN_VIEW).min(steps.len());
    from..(if until + 1 == steps.len() { steps.len() } else { until })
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
    /// What came out of it, if Claude said so.
    pub found: Option<String>,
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
    Kind { name: "web", signs: &["read web page", "search web", "curl"], words: "Look online", why: "To look something up." },
    Kind { name: "look", signs: &["read", "grep", "glob", "find", "ls", "cat", "rg", "search", "head", "tail", "tree", "sed"], words: "Read the project",
        why: "To understand the project before it goes on." },
    Kind { name: "run", signs: &[], words: "Run commands", why: "To do a part of the task with a program." },
];

fn kind_of(action: &str) -> Option<&'static Kind> {
    let is_sign = |part: &str, sign: &str| part == sign || part.strip_prefix(sign).is_some_and(|rest| rest.starts_with(' ')) || sign.len() > 3 && part.split([' ', ':']).any(|word| word == sign);
    let parts = || crate::trouble::parts(action).filter(|part| *part != "test" && !crate::trouble::MINOR.contains(part));
    // Keeping the list or asking the person is no work, and "test" alone only looks whether a file is there.
    if matches!(parts().next()?, "todowrite" | "question" | "plan" | "enterplanmode" | "toolsearch") || action.starts_with("task") {
        return None;
    }
    KINDS.iter().find(|kind| parts().any(|part| kind.signs.iter().any(|sign| is_sign(part, sign)))).or(KINDS.last())
}

impl Plan {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Plan::default()
    }

    /// How many steps of the list of Claude are done, and how many there are.
    pub(crate) fn progress(&self, jobs: &[crate::Job]) -> (usize, usize) {
        let listed = || self.todo.iter().filter(|s| !s.words.is_empty());
        // Whose command still runs is not done.
        let is_done = |s: &&Step| s.state == State::Done && !jobs.iter().any(|job| s.jobs.contains(&job.id));
        (listed().filter(is_done).count(), listed().count())
    }

    /// The words of the step that Claude itself says it is at.
    pub(crate) fn present(&self) -> Option<&str> {
        self.todo.iter().find(|s| s.state == State::Now).map(|s| &*s.words)
    }

    pub(crate) fn slow_part(&self, now: Time) -> Option<SlowPart<'_>> {
        let present = self.todo.iter().find(|s| s.state == State::Now && !s.words.is_empty())?;
        let took = now - present.from?;
        let mut others: Vec<i64> = self.todo.iter().filter(|s| s.state == State::Done).filter_map(|s| Some(s.until? - s.from?)).filter(|ms| *ms > 0).collect();
        others.sort_unstable();
        let usual = others.get(others.len() / 2).copied().filter(|_| others.len() >= 2);
        let limit = usual.map_or(LONG_ALONE, |usual| LONG_PART.max(usual.saturating_mul(TIMES_LONGER)));
        (took >= limit).then_some(SlowPart { words: &present.words, took, usual })
    }

    /// Whether it tested or built after its latest change. None: it changed nothing.
    pub(crate) fn is_tested(&self) -> Option<bool> {
        let changed = self.work.iter().rposition(|s| s.id == "change")?;
        Some(self.work.iter().skip(changed).any(|s| s.id == "test" || s.id == "build"))
    }

    /// A heartbeat tells what this app has missed while it was closed: the whole list as it is now.
    pub(crate) fn catch_up(&mut self, report: &SessionReport, at: Time) -> bool {
        let Some(todo) = &report.todo else { return false };
        // What is done here was not missed: this app has guessed it, or only its side chat was told.
        let is_past = |now: &TodoStep| self.todo.iter().any(|s| s.state == State::Done && s.words == now.words);
        if self.told && todo.told && todo.steps.iter().any(|s| s.state == Some(State::Now) && is_past(s)) {
            return false;
        }
        if report.status == Some(SessionStatus::Working) {
            (self.over_at, self.asked_at) = (None, None);
        }
        // Not when it was sent: what was told meanwhile is newer.
        self.list(&Todo { all: true, ..todo.clone() }, report.happened_at.unwrap_or(report.sent_at), at)
    }

    /// `at`: when the report happened, by the clock of this app. `is_between`: what the person wrote only helps the work along. Returns whether that was news.
    pub(crate) fn follow(&mut self, report: &SessionReport, is_between: bool, at: Time) -> bool {
        if report.agent.as_ref().is_some_and(|agent| !agent.is_empty()) {
            return false;
        }
        let has_job = self.note_jobs(report);
        if report.beat || report.happened_at.is_some() {
            // It only repeats what this app may have missed.
            let missed = report.todo.as_ref().filter(|todo| self.todo.is_empty() && !todo.steps.is_empty());
            return missed.is_some_and(|todo| self.list(todo, report.sent_at, at)) || has_job;
        }
        if report.task.is_some() && !is_between {
            self.next_task(report.sent_at);
            self.prompt_at = Some(report.sent_at);
            return true;
        }
        // Before anything else, because it belongs to the step until now.
        let has_job = report.todo.as_ref().and_then(|todo| Some((todo.found.as_ref()?, &todo.now))).is_some_and(|(found, now)| self.find(found, now.as_deref(), report.sent_at)) || has_job;
        // The time in which it waits for an answer is not part of a step.
        match report.status {
            Some(SessionStatus::NeedsYou) => self.asked_at = self.asked_at.or(Some(at)),
            Some(_) => {
                let waited = self.asked_at.take().map_or(0, |asked| (at - asked).max(0));
                for step in self.todo.iter_mut().filter(|s| s.state == State::Now) {
                    step.from = step.from.map(|from| from + waited);
                }
            }
            None => {}
        }
        let is_over = matches!(report.status, Some(SessionStatus::Finished | SessionStatus::Idle)) && !report.if_working;
        if is_over || report.ended || report.reply || report.error.is_some() {
            // Its last words can begin the last step.
            if let Some(todo) = report.todo.as_ref().filter(|todo| todo.now.is_some()) {
                self.list(todo, report.sent_at, at);
            }
            self.over(report.sent_at, at);
            if is_over {
                self.end_told(report.status == Some(SessionStatus::Idle), at);
            }
            return true;
        }
        // With a list that Claude told comes what else happened. The tool for lists is no work by itself.
        let has_list = report.todo.as_ref().is_some_and(|todo| self.list(todo, report.sent_at, at));
        if has_list && !self.told {
            return true;
        }
        if report.status != Some(SessionStatus::Working) {
            return has_list || has_job;
        }
        if report.goes_on && self.over_at.is_some() {
            self.go_on(report.sent_at);
            return true;
        }
        if self.over_at.is_some_and(|over| report.is_after(over)) {
            self.next_task(report.sent_at);
        }
        let Some(kind) = report.action.as_deref().and_then(kind_of) else { return has_list || has_job };
        let went_well = report.action_done && report.trouble.is_none() && report.tests.is_none_or(|t| t.passed != Some(false));
        let has_list = self.told && self.move_on(kind.name, went_well, at) || has_list || has_job;
        // Several can run at once, so the end of one can be that of the kind before.
        let count = if report.action_done { 2 } else { 1 };
        if let Some((back, known)) = self.work.iter_mut().rev().take(count).enumerate().find(|(_, s)| s.id == kind.name) {
            let was = known.clone();
            if report.action_done {
                known.until = Some(at);
            }
            if back == 0 {
                known.state = State::Now;
            }
            return has_list || *known != was;
        }
        self.end(at);
        self.work.push(Step { id: kind.name.into(), state: State::Now, from: Some(at), ..Step::default() });
        if self.work.len() > MOST {
            self.work.remove(0);
        }
        true
    }

    /// What came out of the present step, or else of the one that ended last. Told again, it stays where it is. `now`: the step that Claude begins with it,
    /// which may seem to go on already (`move_on`).
    fn find(&mut self, found: &str, now: Option<&str>, told_at: Time) -> bool {
        let found = Some(clean(found, MAX_FOUND)).filter(|found| !found.is_empty());
        if found.is_none() || self.listed_at.is_some_and(|last| is_before(told_at, last)) || self.todo.iter().any(|s| s.found == found) {
            return false;
        }
        let present = self.todo.iter().rposition(|s| s.state == State::Now);
        let last = || self.todo.iter().enumerate().filter(|(_, s)| s.state == State::Done).max_by_key(|(_, s)| s.until).map(|(at, _)| at);
        let begins = now.and_then(|now| match place_of(self.todo.iter().map(|s| (&*s.words, s.state == State::Done)).collect(), now) {
            Fit::At(at) => self.todo.get(at).filter(|s| s.state != State::Done || s.guessed).and_then(|_| at.checked_sub(1)),
            _ => None,
        });
        let Some(at) = present.map(|at| at.min(begins.unwrap_or(at))).or_else(last) else { return false };
        self.todo[at].found = found;
        true
    }

    /// A command that goes on in the background belongs to the step in which it began.
    fn note_jobs(&mut self, report: &SessionReport) -> bool {
        let is_known = |id: &String| self.todo.iter().chain(&self.work).any(|s| s.jobs.contains(id));
        let told = report.jobs.iter().flatten().chain(&report.job).map(|job| &job.id);
        let new: Vec<String> = told.filter(|id| !id.is_empty() && !is_known(id)).cloned().collect();
        let present = self.todo.iter_mut().rev().find(|s| s.state == State::Now);
        for step in present.into_iter().chain(self.work.last_mut()) {
            step.jobs.extend_from_slice(&new);
        }
        !new.is_empty()
    }

    /// Claude often forgets to say that it begins the next step. What it does shows that too: it runs the tests after its changes. Only with
    /// proof that it has worked on the present step, and never over a step that is plainly something else.
    fn move_on(&mut self, does: &str, went_well: bool, at: Time) -> bool {
        let Some(present) = self.todo.iter().position(|s| s.state == State::Now) else { return false };
        let kind = |at: usize| self.todo.get(at).filter(|s| s.state == State::Next).and_then(|s| part_of(&s.words));
        let (own, next, after) = (part_of(&self.todo[present].words), kind(present + 1), kind(present + 2));
        // It is still at it. Whoever changes something also looks around.
        let stays = own.is_some_and(|own| is_part(own, does) || own == "change" && is_part("look", does));
        let had_success = self.todo[present].went_well;
        if stays || own.is_none() {
            self.todo[present].went_well |= went_well;
        }
        if stays || !had_success || present + 1 >= self.todo.len() {
            return false;
        }
        let goal = match (next, after) {
            (Some(next), _) if is_part(next, does) => present + 1,
            // Nobody knows what the words between them mean.
            (None, Some(after)) if is_part(after, does) && after != "look" => present + 2,
            _ => return false,
        };
        self.begin(Some(goal), at);
        for step in &mut self.todo[present..goal] {
            step.guessed = true;
        }
        true
    }

    /// Something in the background is done, and Claude goes on with the same task. What it told ended only because the turn did.
    fn go_on(&mut self, sent_at: Time) {
        let over_at = self.over_at;
        self.reopen_end();
        self.over_at = over_at;
        self.leave_out_pause(sent_at);
        self.over_at = None;
    }

    /// The turn is over, but its work is not: what only the end ticked is open again.
    pub(crate) fn reopen_end(&mut self) {
        let end = self.todo.iter().filter_map(|s| s.until).max();
        // After a question, the present step is still open.
        let is_ticked = self.told && self.over_at.take().is_some() && self.present().is_none();
        for step in self.todo.iter_mut().filter(|s| is_ticked && s.state == State::Done && s.until == end) {
            (step.state, step.until) = (if step.from.is_some() { State::Now } else { State::Next }, None);
        }
    }

    /// The time in which nobody worked is not part of a step.
    fn leave_out_pause(&mut self, sent_at: Time) {
        let pause = self.over_at.map_or(0, |over| (sent_at - over).max(0));
        for step in self.todo.iter_mut().filter(|s| s.state == State::Now) {
            step.from = step.from.map(|from| from + pause);
        }
    }

    /// What is not done yet stays on the list of Claude, also after a new prompt. What it told goes when all of it is over: a prompt
    /// in between only helps it along. `sent_at`: by the clock of the reporter.
    fn next_task(&mut self, sent_at: Time) {
        self.leave_out_pause(sent_at);
        let stays = self.told && self.present().is_some();
        let told = self.told;
        self.todo.retain(|s| stays || !told && s.state != State::Done);
        self.told = stays;
        self.work.clear();
        (self.over_at, self.asked_at) = (None, None);
    }

    /// The turn ended at `sent_at` by the clock of the reporter. More can follow, such as a goodbye, but the first counts.
    fn over(&mut self, sent_at: Time, at: Time) {
        self.over_at = Some(self.over_at.map_or(sent_at, |over| over.min(sent_at)));
        self.end(at);
    }

    /// Claude says at the beginning of a step that the one before is done, but nobody says it of the last one.
    /// `is_stopped`: by the person, so the rest will not be done.
    fn end_told(&mut self, is_stopped: bool, at: Time) {
        if self.told && is_stopped {
            self.todo.retain(|s| s.state == State::Done);
        }
        // What it never began is not done.
        let begun = self.todo.iter().rposition(|s| s.state == State::Now).map_or(0, |at| at + 1);
        for step in self.todo.iter_mut().take(begun).filter(|s| self.told && s.state != State::Done) {
            (step.state, step.until) = (State::Done, Some(at));
        }
    }

    /// The turn is over, and this app did not hear of it at that moment, or of the steps of a quick turn only now. Returns whether
    /// that was news.
    pub(crate) fn missed_end(&mut self, is_stopped: bool, sent_at: Time, at: Time) -> bool {
        let is_open = self.told && self.present().is_some();
        if self.is_empty() || self.over_at.is_some() && !is_open {
            return false;
        }
        self.over(sent_at, at);
        self.end_told(is_stopped, at);
        true
    }

    /// Nothing of the guessed kind goes on any more. The list of Claude only changes when Claude says so.
    fn end(&mut self, at: Time) {
        for step in self.work.iter_mut().filter(|s| s.state == State::Now) {
            (step.state, step.until) = (State::Done, step.until.or(Some(at)));
        }
    }

    /// `told_at`: by the clock of the reporter.
    fn list(&mut self, news: &Todo, told_at: Time, at: Time) -> bool {
        let before = self.todo.clone();
        if (news.all || news.now.is_some()) && self.listed_at.is_some_and(|last| is_before(told_at, last)) {
            return false;
        }
        // Its tool knows better, unless that list is from an earlier task.
        if news.told && !self.told && self.todo.iter().any(|s| s.state != State::Done && !s.words.is_empty() && s.told_at >= self.prompt_at) {
            return false;
        }
        if self.told && news.is_from_tool() {
            (self.told, self.todo) = (false, Vec::new());
        }
        let id_of = |step: &TodoStep| if step.id.is_empty() { format!("#{}", clean(&step.words, 80)) } else { clean(&step.id, 20) };
        let mut old = if news.all { std::mem::take(&mut self.todo) } else { Vec::new() };
        // "Run tests" of an earlier task says nothing about the one of today.
        if self.listed_at < self.prompt_at && !old.iter().map(|s| s.id.clone()).eq(news.steps.iter().map(id_of)) {
            old.clear();
        }
        if news.all || news.now.is_some() {
            self.listed_at = Some(told_at);
        }
        if news.all {
            self.told = news.told;
        }
        for step in &news.steps {
            let id = id_of(step);
            if step.gone {
                self.todo.retain(|s| s.id != id);
                continue;
            }
            let known = if news.all { None } else { self.todo.iter().position(|s| s.id == id) };
            let place = known.unwrap_or_else(|| {
                // The same step of the list before keeps its times. Each only once, because two steps can have the same words.
                let same = || place_before(old.iter().map(|s| &*s.words).collect(), &news.steps, &step.words).filter(|_| step.id.is_empty());
                let known = old.iter().position(|s| s.id == id).or_else(same).map(|at| old.remove(at));
                let step = Step { id: id.clone(), ..known.unwrap_or_default() };
                // By number, because the first can be told last.
                let number = |id: &str| id.parse::<u32>().ok();
                let is_later = |s: &Step| number(&s.id).zip(number(&id)).is_some_and(|(other, mine)| other > mine);
                let place = self.todo.iter().position(is_later).unwrap_or(self.todo.len());
                self.todo.insert(place, step);
                place
            });
            let Some(mine) = self.todo.get_mut(place) else { continue };
            for (known, new, most) in [(&mut mine.words, &step.words, 120), (&mut mine.why, &step.why, 200)] {
                if !new.is_empty() {
                    *known = clean(new, most);
                }
            }
            if step.found.is_some() {
                mine.found = step.found.as_ref().map(|found| clean(found, MAX_FOUND));
            }
            let is_late = mine.told_at.is_some_and(|last| is_before(told_at, last));
            let Some(state) = step.state.filter(|_| !is_late) else { continue };
            mine.told_at = Some(told_at);
            if state != mine.state {
                match state {
                    State::Now => (mine.from, mine.until) = (Some(at), None),
                    State::Done => mine.until = Some(at),
                    _ => (mine.from, mine.until) = (None, None),
                }
                mine.state = state;
            }
        }
        if self.told && !self.todo.is_empty() {
            let present = self.todo.iter().rposition(|s| s.state != State::Next);
            let fit = news.now.as_ref().map(|now| (now, place_of(self.todo.iter().map(|s| (&*s.words, s.state == State::Done)).collect(), now)));
            let place = match fit {
                Some((_, Fit::At(place))) => Some(place),
                // Claude does something that it had not planned.
                Some((now, Fit::New)) => {
                    let (words, place) = (clean(now, MAX_TOLD), present.map_or(0, |at| at + 1));
                    self.todo.insert(place, Step { id: format!("#{words}"), words, ..Step::default() });
                    Some(place)
                }
                _ => present.is_none().then_some(0),
            };
            self.reopen(place);
            self.begin(place, at);
        }
        shorten(&mut self.todo, |s| Some(s.state));
        self.todo != before
    }

    /// Claude says that it begins a step that only seemed to be done.
    fn reopen(&mut self, place: Option<usize>) {
        let Some(place) = place.filter(|at| self.todo.get(*at).is_some_and(|s| s.guessed && s.state == State::Done)) else { return };
        for step in self.todo[place..].iter_mut().filter(|s| s.guessed || s.state == State::Now) {
            (step.state, step.from, step.until, step.went_well, step.guessed, step.found) = (State::Next, None, None, false, false, None);
        }
    }

    /// Claude begins the step at this place, so those before it are done.
    fn begin(&mut self, place: Option<usize>, at: Time) {
        let Some(place) = place.filter(|place| self.todo.get(*place).is_some_and(|s| s.state == State::Next)) else { return };
        for step in self.todo.iter_mut().take(place).filter(|s| s.state != State::Done) {
            (step.state, step.until) = (State::Done, Some(at));
        }
        if let Some(step) = self.todo.get_mut(place) {
            (step.state, step.from, step.until) = (State::Now, Some(at), None);
        }
    }
}

/// Told before that, and not only after a clock was set back.
fn is_before(told_at: Time, last: Time) -> bool {
    told_at < last && !SessionReport::is_clock_change(told_at, last)
}

impl Session {
    /// Whether its list was told before the latest prompt.
    pub fn has_old_plan(&self) -> bool {
        self.has_plan() && self.plan.listed_at.is_some_and(|at| at < self.task_sent_at)
    }

    /// The words of its own steps as it wrote them, in the order of `steps`, which shortens them.
    pub fn told_words(&self) -> impl Iterator<Item = &str> {
        self.plan.todo.iter().map(|s| &*s.words).filter(|words| !words.is_empty())
    }

    /// The words of the step that Claude itself is at, or empty.
    pub fn present_step(&self) -> &str {
        self.plan.present().unwrap_or_default()
    }

    /// Whether the steps are those that Claude has written down itself.
    pub fn has_plan(&self) -> bool {
        self.plan.todo.iter().any(|s| !s.words.is_empty())
    }

    /// Its steps, from the first to the last.
    pub fn steps(&self, now: Time) -> Vec<PlanStep> {
        let is_at_work = self.status_at(now) == SessionStatus::Working;
        // Time stands still while the session does nothing.
        let until = if is_at_work { now } else { self.completed_at.unwrap_or(self.last_seen).min(now) };
        // Its command still runs, whatever Claude does meanwhile.
        let runs = |s: &Step| s.jobs.iter().any(|id| self.jobs.iter().any(|job| job.id == *id)) && (s.state == State::Done || s.state == State::Now && self.waits);
        let state = |s: &Step| if runs(s) { State::Background } else { s.state };
        let took = |s: &Step| match s.from {
            Some(from) if runs(s) => Some(now - from),
            Some(from) if s.state == State::Now => Some(until - from),
            Some(from) => Some(s.until.unwrap_or(until) - from),
            None => None,
        }.filter(|ms| *ms >= 0);
        if self.has_plan() {
            let why = |s: &Step| if s.why.is_empty() { purpose(&s.words) } else { first_sentence(&s.why) };
            return self.plan.todo.iter().filter(|s| !s.words.is_empty()).map(|s| PlanStep { words: mission::in_words(&s.words, 3), why: why(s), state: state(s), took: took(s), found: s.found.clone() }).collect();
        }
        let kind = |name: &str| KINDS.iter().find(|k| k.name == name);
        let step = |s: &Step| kind(&s.id).map(|k| PlanStep { words: k.words.into(), why: k.why.into(), state: state(s), took: took(s), found: None });
        let mut all: Vec<PlanStep> = self.plan.work.iter().filter_map(step).collect();
        let has = |name: &str| self.plan.work.iter().any(|s| s.id == name);
        if is_at_work && has("change") {
            let guess = |words: &str, why: &str| PlanStep { words: words.into(), why: format!("A guess, because Claude has not written a list. {why}"), state: State::Guess, took: None, found: None };
            if self.plan.is_tested() == Some(false) {
                all.push(guess("Test it", "After a change it usually tests."));
            }
            all.push(guess("Tell you", "At the end it says what it has done."));
        }
        all
    }
}

/// What steps are for, by the word that they begin with.
const PURPOSES: [(&[&str], &str); 11] = [
    (&["test", "tests", "verify", "check", "validate", "confirm", "ensure"], "To see whether everything works."),
    (&["fix", "repair", "solve", "resolve", "debug", "correct", "handle"], "To get rid of the problem."),
    (&["read", "find", "look", "explore", "search", "understand", "investigate", "analyze", "analyse", "inspect", "locate", "study", "examine", "identify"],
        "To understand it before anything is changed."),
    (&["plan", "design", "decide", "choose", "outline"], "To know the way before the work begins."),
    (&["review", "audit"], "To find mistakes before you do."),
    (&["remove", "delete", "clean", "drop"], "To get rid of what is not needed any more."),
    (&["commit", "push", "save", "merge"], "To keep the changes in git."),
    (&["document", "explain", "describe"], "So that others can understand it."),
    (&["install", "set", "setup", "configure", "prepare"], "To have everything ready for the work."),
    (&["tell", "report", "summarize", "summarise"], "So that you know what was done."),
    (&["add", "create", "write", "implement", "build", "make", "draw", "change", "update", "edit", "refactor", "rename", "move", "improve", "replace"],
        "To make what you asked for."),
];

/// Its words in small letters, without the marks.
#[inline(never)]
fn small_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// The kind of work that a step of Claude is, as in `KINDS`, if its words say so. "Write tests" is a change, and "Run tests" a test.
fn part_of(words: &str) -> Option<&'static str> {
    const CHANGES: [&str; 26] = ["add", "create", "write", "implement", "make", "draw", "change", "update", "edit", "refactor", "rename", "move", "improve", "replace", "fix",
        "repair", "solve", "resolve", "correct", "handle", "remove", "delete", "clean", "drop", "document", "adjust"];
    const LOOKS: [&str; 16] = ["read", "find", "look", "explore", "search", "understand", "investigate", "analyze", "analyse", "inspect", "locate", "study", "examine", "identify", "review",
        "scan"];
    let all = small_words(words);
    let first = &**all.first()?;
    let has = |words: &[&str]| all.iter().any(|w| words.contains(&&**w));
    match () {
        () if CHANGES.contains(&first) => Some("change"),
        () if LOOKS.contains(&first) => Some("look"),
        () if has(&["test", "tests", "testing", "verify"]) => Some("test"),
        () if has(&["commit", "push", "save", "pr"]) => Some("save"),
        () if has(&["build", "compile", "lint", "typecheck", "clippy"]) => Some("build"),
        () => None,
    }
}

/// Whether what it does right now belongs to such a step.
fn is_part(step: &str, does: &str) -> bool {
    match step {
        "test" | "build" => matches!(does, "test" | "build"),
        "look" => matches!(does, "look" | "git" | "web" | "agents"),
        _ => step == does,
    }
}

/// Whether a prompt begins like a new task: "Now please add a contact page", but not "Yes, add it" or "The blue one".
pub(crate) fn is_order(prompt: &str) -> bool {
    const BEFORE: [&str; 15] = ["now", "next", "then", "also", "and", "please", "ok", "okay", "great", "thanks", "good", "can", "could", "you", "let"];
    small_words(prompt).iter().take(6).map(String::as_str).find(|w| !BEFORE.contains(w)).is_some_and(|word| PURPOSES.iter().any(|p| p.0.contains(&word)))
}

/// What a step is for if Claude has not said it: all of its words if the screen only shows some, and what such steps are for.
fn purpose(words: &str) -> String {
    let all = small_words(words);
    let of = |word: &str| PURPOSES.iter().find(|p| p.0.contains(&word)).map(|p| p.1);
    // "Run the tests" and "Write tests" are about tests.
    let is_test = all.iter().take(4).any(|w| w == "test" || w == "tests");
    let what = if is_test { of("test") } else { all.first().and_then(|w| of(w)) };
    match (all.len() > 4, what) {
        (true, Some(what)) => format!("{} {what}", ended(words)),
        (true, None) => ended(words),
        (false, Some(what)) => what.into(),
        (false, None) => "Claude gave no reason for this step.".into(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_that_goes_on_opens_the_plan_again() {
        let step = |words: &str| TodoStep { words: words.into(), ..TodoStep::default() };
        let mut plan = Plan::default();
        plan.list(&Todo { all: true, told: true, steps: ["Read", "Fix", "Test"].map(step).to_vec(), ..Todo::default() }, 1, 1);
        plan.list(&Todo { now: Some("Fix".into()), ..Todo::default() }, 2, 2);
        let before = plan.clone();
        plan.reopen_end();
        assert_eq!(before, plan, "nothing has ended");
        plan.over(3, 3);
        plan.end_told(false, 3);
        assert_ne!(before, plan);
        plan.reopen_end();
        assert_eq!(before, plan);
        // After a question, nothing was ticked.
        plan.over(3, 3);
        plan.reopen_end();
        assert_eq!(before, plan);
    }
}
