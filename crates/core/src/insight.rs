//! Says in a few words how it goes for a session: "Can't find the git project. Tell it which folder to use." It is worked out from the
//! steps that the hooks report. No model is asked, so it costs no tokens and nothing leaves the computer.

use crate::checks::Checks;
use crate::text::clean;
use crate::trouble::{parts, LOOKS, MINOR};
use crate::{json, time, Session, SessionReport, SessionStatus, Time, Trouble, DAY, HOUR, MINUTE};
use serde::{Deserialize, Serialize};

/// What is remembered of the steps since the latest prompt. Never grows beyond a few hundred bytes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Trail {
    steps: u32,
    /// Steps that only read or searched, and those that changed a file.
    looks: u32,
    changes: u32,
    /// The last 16 steps, the latest in the lowest bit. 1 is one that failed.
    recent: u16,
    /// What is not solved yet, the latest last.
    #[serde(deserialize_with = "json::list")]
    open: Vec<Open>,
    /// The step at which something went well at last, and how often it had gone wrong.
    solved_at: u32,
    solved_after: u32,
    /// Files that were changed, with how often.
    #[serde(deserialize_with = "json::list")]
    files: Vec<(String, u32)>,
    /// The latest call, and how often it came in a row.
    pub(crate) call: String,
    in_a_row: u32,
    #[serde(skip_serializing_if = "Checks::is_empty")]
    checks: Checks,
    /// Reporter clock: the end of the turn. What happens later belongs to a new one.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    over_at: Option<Time>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Open {
    trouble: Trouble,
    action: String,
    times: u32,
    /// Steps that went well since then.
    since: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Good,
    Calm,
    Stuck,
}

/// What the card says about how it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insight {
    pub mood: Mood,
    /// A few words: what is the matter.
    pub head: String,
    /// One short line: what the person can do, or how much is done.
    pub hint: String,
    /// The latest steps, up to 8, the newest last: whether each went well.
    pub steps: Vec<bool>,
}

impl Open {
    /// Only the same step proves that it works now: "git status · sleep" is as good as "cd · git status".
    fn is_solved_by(&self, action: &str) -> bool {
        let is_repo = self.trouble.kind == "gitRepo";
        // In "cargo test · head", only the exit code of the last one counts. The end of the output, "tail", shows how it went,
        // and the reporter has looked for errors there.
        if self.action == action {
            return true;
        }
        if !is_repo && parts(action).any(|part| matches!(part, "head" | "grep" | "sed" | "tee")) {
            return false;
        }
        let tells = |part: &&str| !MINOR.contains(part) && !LOOKS.contains(part);
        parts(action).filter(tells).any(|part| {
            let has = |words: &[&str]| words.iter().any(|word| part.contains(word));
            parts(&self.action).any(|before| before == part)
                || match &*self.trouble.kind {
                    "gitRepo" => part.starts_with("git "), // With a repository, git itself works.
                    "tests" => has(&["test"]),
                    "build" => has(&["test", "build", "check", "tsc", "make"]),
                    "push" => has(&["push"]),
                    _ => false,
                }
        })
    }

    fn is_forgotten(&self) -> bool {
        self.since >= if self.trouble.is_lasting() { 5 * FORGOTTEN_AFTER } else { FORGOTTEN_AFTER }
    }

    /// What the person can do, or else how often it went wrong.
    fn hint(&self) -> String {
        match self.trouble.help() {
            "" => format!("It failed {}.", count(self.times, "time")),
            help => help.to_owned(),
        }
    }
}

/// After so many steps that went well, an old problem does not matter any more.
const FORGOTTEN_AFTER: u32 = 6;
const LONG: i64 = 3 * MINUTE;
/// These two have a boost of their own.
pub(crate) const TESTS_PASSED: &str = "Tests passed a while ago";
pub(crate) const ALL_TESTS: &str = "Runs all tests after each change";

fn is_change(word: &str) -> bool {
    matches!(word, "edit" | "write" | "multiedit" | "notebookedit")
}

impl Trail {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Trail::default()
    }

    /// Follows a report of the session itself. Returns whether that was news.
    pub(crate) fn follow(&mut self, report: &SessionReport) -> bool {
        let is_own = report.agent.as_ref().is_none_or(String::is_empty);
        if report.beat || report.happened_at.is_some() {
            return false;
        }
        if !is_own {
            self.checks.has_company();
            return false;
        }
        if report.task.is_some() {
            *self = Trail::default();
            return true;
        }
        if matches!(report.status, Some(SessionStatus::Finished | SessionStatus::Idle)) && !report.if_working {
            self.over_at = Some(report.sent_at);
            return true;
        }
        if report.status != Some(SessionStatus::Working) {
            self.checks.waits();
            return false;
        }
        if report.goes_on {
            self.over_at = None;
        }
        let is_new = self.over_at.is_some_and(|over| report.is_after(over));
        if is_new {
            *self = Trail::default();
        }
        if report.action_done {
            self.add(report);
        } else {
            self.checks.begins(report);
        }
        is_new || report.action_done
    }

    fn add(&mut self, report: &SessionReport) {
        let action = clean(report.action.as_deref().unwrap_or_default(), 60);
        self.steps = self.steps.saturating_add(1);
        self.recent = self.recent << 1 | u16::from(report.trouble.is_some());
        let call = clean(report.call.as_deref().unwrap_or_default(), 40);
        self.in_a_row = if !call.is_empty() && call == self.call { self.in_a_row.saturating_add(1) } else { 1 };
        self.call = call;

        let is_change = report.trouble.is_none() && action.split(' ').next().is_some_and(is_change);
        self.checks.ends(report, is_change, self.changes > 0);
        let Some(trouble) = &report.trouble else {
            self.went_well(&action);
            return;
        };
        let trouble = Trouble { kind: clean(&trouble.kind, 20), about: clean(&trouble.about, 40) };
        let is_same = |o: &Open| o.trouble.kind == trouble.kind && (!matches!(&*trouble.kind, "" | "file") || o.action == action);
        let times = self.open.iter().position(is_same).map_or(0, |at| self.open.remove(at).times);
        self.open.push(Open { trouble, action, times: times.saturating_add(1), since: 0 });
        if self.open.len() > 4 {
            self.open.remove(0);
        }
    }

    fn went_well(&mut self, action: &str) {
        let (word, rest) = action.split_once(' ').unwrap_or((action, ""));
        if is_change(word) {
            self.changes = self.changes.saturating_add(1);
            let times = self.files.iter().position(|f| f.0 == rest).map_or(0, |at| self.files.remove(at).1);
            if !rest.is_empty() {
                self.files.push((rest.into(), times.saturating_add(1)));
            }
            if self.files.len() > 12 {
                self.files.remove(0);
            }
        } else if LOOKS.contains(&word) {
            self.looks = self.looks.saturating_add(1);
        }
        for open in &mut self.open {
            open.since = open.since.saturating_add(1);
        }
        if let Some(at) = self.open.iter().position(|o| o.is_solved_by(action)) {
            let open = self.open.remove(at);
            if open.times > 1 {
                (self.solved_at, self.solved_after) = (self.steps, open.times);
            }
        }
        self.open.retain(|o| !o.is_forgotten());
    }

    /// What matters most: whatever needs the person, then what failed most often.
    fn worst(&self, counts: impl Fn(&&Open) -> bool) -> Option<&Open> {
        self.open.iter().filter(counts).max_by_key(|o| (o.trouble.needs_person(), o.times))
    }

    /// The kind of trouble it has now, or empty.
    pub(crate) fn worst_kind(&self) -> &str {
        self.worst(|o| o.times >= o.trouble.patience()).map_or("", |o| &o.trouble.kind)
    }

    /// Whether it can get further by itself, or else needs something that only the person has.
    pub(crate) fn can_think_about_it(&self) -> bool {
        // With a missing program or folder, a hint from the person helps more.
        !self.open.iter().any(|o| o.trouble.needs_person()) && self.worst(|o| o.times >= o.trouble.patience()).is_none_or(|o| o.trouble.help().is_empty())
    }

    pub(crate) fn changed_files(&self) -> usize {
        self.files.len()
    }

    /// Whether each of the latest steps went well, the newest last.
    fn latest(&self) -> Vec<bool> {
        (0..self.steps.min(8)).rev().map(|i| self.recent >> i & 1 == 0).collect()
    }

    /// How much is done.
    fn sum(&self) -> String {
        match self.files.len() as u32 {
            0 => format!("{} so far", count(self.steps, "step")),
            files => format!("{} changed", count(files, "file")),
        }
    }
}

/// "5 min", "3 h", "2 days".
fn about(ms: i64) -> String {
    match (ms / DAY, ms / HOUR) {
        (0, 0) => format!("{} min", ms / MINUTE),
        (0, hours) => format!("{hours} h"),
        (1, _) => "1 day".into(),
        (days, _) => format!("{days} days"),
    }
}

fn count(n: u32, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// What keeps a working session from getting on, in a few words.
pub fn insight_words(s: &Session, now: Time) -> Option<String> {
    let insight = s.insight(now).filter(|i| i.mood == Mood::Stuck && s.status_at(now) == SessionStatus::Working)?;
    Some(insight.head)
}

impl Session {
    /// How it goes right now, or None if there is nothing to tell.
    pub fn insight(&self, now: Time) -> Option<Insight> {
        let trail = &self.trail;
        let (mood, head, hint) = match self.status_at(now) {
            SessionStatus::Working => self.insight_at_work(now)?,
            SessionStatus::Quiet => (Mood::Stuck, "No news from it".into(), format!("For {}. It may hang.", about(now - self.last_heard()))),
            SessionStatus::NeedsYou => {
                // The question has the clock of its computer.
                let asked = self.questions.last().map_or(self.last_seen, |q| q.at + (self.last_seen - self.last_sent_at));
                let what = if self.waits_for_reply() { "It has a question for you." } else { "It can't go on without you." };
                (Mood::Stuck, "Waiting for you".into(), if now - asked >= MINUTE { format!("For {}.", about(now - asked)) } else { what.into() })
            }
            SessionStatus::Finished if trail.steps > 0 => match trail.worst(|o| o.trouble.is_lasting() || o.times > 1 && o.since < 3) {
                Some(o) => (Mood::Stuck, "Stopped with a problem".into(), format!("{}.", o.trouble.head())),
                None => (Mood::Good, "Done".into(), trail.sum().replace(" so far", "")),
            },
            _ => return None,
        };
        Some(Insight { mood, head, hint, steps: trail.latest() })
    }

    fn insight_at_work(&self, now: Time) -> Option<(Mood, String, String)> {
        let trail = &self.trail;
        let say = |mood, head: &str, hint: String| Some((mood, head.to_owned(), hint));
        let has_agents = self.crew(now).next().is_some();
        let running = if self.action_done || self.action.is_empty() || has_agents { 0 } else { now - self.action_since };
        if running >= 5 * LONG {
            return say(Mood::Stuck, "One step takes very long", format!("{} already. It may hang.", about(running)));
        }
        if let Some(o) = trail.worst(|o| o.times >= o.trouble.patience()) {
            return say(Mood::Stuck, &o.trouble.head(), o.hint());
        }
        // Not what went wrong before the last problem was solved.
        let failed = (trail.recent & 0b11_1111).count_ones();
        if failed >= 3 && trail.steps.saturating_sub(trail.solved_at) >= 6 {
            return say(Mood::Stuck, "Several steps went wrong", format!("{failed} of the last 6."));
        }
        let is_lost = trail.open.iter().any(|o| matches!(&*o.trouble.kind, "tests" | "build"));
        if let Some((file, times)) = trail.files.iter().max_by_key(|f| f.1).filter(|f| f.1 >= 6 && is_lost) {
            return say(Mood::Stuck, "Keeps changing one file", format!("{}, {times} times.", clean(file, 24)));
        }
        // With more steps on its list, it reads for the next one.
        let (done, all) = self.plan.progress();
        if let Some(looks) = trail.checks.looks_on().filter(|_| !has_agents && all <= done + 1) {
            return say(Mood::Calm, TESTS_PASSED, format!("{} since, all without a change.", count(looks, "step")));
        }
        if trail.in_a_row >= 4 {
            return say(Mood::Calm, "Repeats the same step", format!("{} times in a row.", trail.in_a_row));
        }
        if running >= LONG {
            return say(Mood::Calm, "One step takes long", format!("{}, {} already.", clean(&self.action, 20), about(running)));
        }
        if trail.solved_after > 0 && trail.steps.saturating_sub(trail.solved_at) < FORGOTTEN_AFTER {
            return say(Mood::Good, "Problem solved", format!("After {}.", count(trail.solved_after, "failed try").replace("trys", "tries")));
        }
        // Its agents or a workflow go on, and its status says so.
        if self.activity.starts_with("Waiting for") {
            return None;
        }
        let quiet = now - self.last_seen.max(self.action_since);
        if running == 0 && quiet >= LONG && !has_agents {
            return say(Mood::Calm, "Thinking", format!("For {}.", about(quiet)));
        }
        if self.fullness().is_some_and(|full| full >= 0.85) {
            return say(Mood::Calm, "Its memory is almost full", "It may forget early details.".into());
        }
        if let Some(took) = trail.checks.repeats_all() {
            return say(Mood::Calm, ALL_TESTS, format!("{} each time.", about(took)));
        }
        if trail.looks >= 8 && trail.changes == 0 && trail.looks >= trail.steps / 4 * 3 {
            return say(Mood::Calm, "Reading up first", "Nothing changed yet.".into());
        }
        if trail.steps == 0 { None } else { say(Mood::Good, "Going well", trail.sum()) }
    }
}
