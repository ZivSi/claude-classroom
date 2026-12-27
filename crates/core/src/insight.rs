//! Says in one or two sentences how it goes for a session: "Seems to struggle to find the git repository". It is worked out from the
//! steps that the hooks report. No model is asked, so it costs no tokens and nothing leaves the computer.

use crate::text::clean;
use crate::{json, time, Session, SessionReport, SessionStatus, Time, Trouble, MINUTE};
use serde::{Deserialize, Serialize};

/// What is remembered of the steps since the latest prompt. Never grows beyond a few hundred bytes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Trail {
    steps: u32,
    failed: u32,
    /// Steps that only read or searched, and those that changed a file.
    looks: u32,
    changes: u32,
    /// The last 16 steps, the latest in the lowest bit. 1 is one that failed.
    recent: u16,
    /// What is not solved yet, the latest last.
    #[serde(deserialize_with = "json::list")]
    open: Vec<Open>,
    /// What went wrong several times and then well, and at which step.
    solved: String,
    solved_at: u32,
    /// Files that were changed, with how often.
    #[serde(deserialize_with = "json::list")]
    files: Vec<(String, u32)>,
    /// The latest call, and how often it came in a row.
    call: String,
    in_a_row: u32,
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
    pub words: String,
}

impl Open {
    /// Only the same step proves that it works now: "git status · sleep" is as good as "cd · git status". With a repository, git itself works.
    fn is_solved_by(&self, action: &str) -> bool {
        let tells = |part: &&str| !part.is_empty() && !MINOR.contains(part) && !LOOKS.contains(part);
        self.action == action
            || action.split(" · ").filter(tells).any(|part| {
                self.action.split(" · ").any(|before| before == part) || (self.trouble.kind == "gitRepo" && part.split(' ').next() == Some("git"))
            })
    }
}

/// After so many steps that went well, an old problem does not matter any more.
const FORGOTTEN_AFTER: u32 = 6;
const LONG: i64 = 3 * MINUTE;
/// Programs that say nothing about what a command was for.
const MINOR: [&str; 5] = ["cd", "sleep", "echo", "pwd", "mkdir"];
const LOOKS: [&str; 12] = ["read", "grep", "glob", "find", "ls", "cat", "rg", "search", "head", "tail", "tree", "sed"];

impl Trail {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Trail::default()
    }

    /// Follows a report of the session itself. Returns whether that was news.
    pub(crate) fn follow(&mut self, report: &SessionReport) -> bool {
        let is_own = report.agent.as_ref().is_none_or(String::is_empty);
        if !is_own || report.beat || report.happened_at.is_some() {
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
        if !report.action_done || report.status != Some(SessionStatus::Working) {
            return false;
        }
        if self.over_at.is_some_and(|over| report.sent_at > over) {
            *self = Trail::default();
        }
        self.add(report);
        true
    }

    fn add(&mut self, report: &SessionReport) {
        let action = clean(report.action.as_deref().unwrap_or_default(), 60);
        self.steps = self.steps.saturating_add(1);
        self.recent = self.recent << 1 | u16::from(report.trouble.is_some());
        let call = clean(report.call.as_deref().unwrap_or_default(), 40);
        self.in_a_row = if !call.is_empty() && call == self.call { self.in_a_row.saturating_add(1) } else { 1 };
        self.call = call;

        let Some(trouble) = &report.trouble else {
            self.went_well(&action);
            return;
        };
        self.failed = self.failed.saturating_add(1);
        let trouble = Trouble { kind: clean(&trouble.kind, 20), about: clean(&trouble.about, 40) };
        let is_same = |o: &Open| o.trouble.kind == trouble.kind && (!trouble.kind.is_empty() || o.action == action);
        let times = self.open.iter().position(is_same).map_or(0, |at| self.open.remove(at).times);
        self.open.push(Open { trouble, action, times: times.saturating_add(1), since: 0 });
        if self.open.len() > 4 {
            self.open.remove(0);
        }
    }

    fn went_well(&mut self, action: &str) {
        let (word, rest) = action.split_once(' ').unwrap_or((action, ""));
        if matches!(word, "edit" | "write" | "multiedit" | "notebookedit") {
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
                (self.solved, self.solved_at) = (open.trouble.words(&open.action), self.steps);
                self.recent = 0; // What went wrong on the way there is over.
            }
        }
        self.open.retain(|o| o.since < FORGOTTEN_AFTER);
    }

    /// What matters most: whatever needs the person, then what failed most often.
    fn worst(&self) -> Option<&Open> {
        self.open.iter().max_by_key(|o| (o.trouble.needs_person(), o.times))
    }
}

fn minutes(ms: i64) -> String {
    format!("{} min", ms / MINUTE)
}

fn count(n: u32, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl Session {
    /// How it goes right now, or None if there is nothing to tell.
    pub fn insight(&self, now: Time) -> Option<Insight> {
        let trail = &self.trail;
        let say = |mood, words: String| Some(Insight { mood, words });
        let worst = trail.worst();
        match self.status_at(now) {
            SessionStatus::Working => self.insight_at_work(now),
            SessionStatus::Quiet => say(Mood::Stuck, format!("Nothing was heard from it for {}. It may hang.", minutes(now - self.last_heard()))),
            SessionStatus::NeedsYou => {
                // The question has the clock of its computer.
                let asked = self.questions.last().map_or(self.last_seen, |q| q.at + (self.last_seen - self.last_sent_at));
                let waits = Some(now - asked).filter(|ms| *ms >= MINUTE).map_or(String::new(), |ms| format!(" It has been waiting for {}.", minutes(ms)));
                let before = worst.filter(|o| o.times > 1).map_or(String::new(), |o| format!(" Before that, it struggled {}.", o.trouble.words(&o.action)));
                say(Mood::Stuck, format!("It cannot go on without you.{waits}{before}"))
            }
            SessionStatus::Finished if trail.steps > 0 => match worst.filter(|o| o.times > 1 && o.since < 3) {
                Some(o) => say(Mood::Stuck, format!("It stopped, but it still struggled {} at the end. Better have a look.", o.trouble.words(&o.action))),
                None => say(Mood::Good, format!("Done after {}.", trail.summary())),
            },
            _ => None,
        }
    }

    fn insight_at_work(&self, now: Time) -> Option<Insight> {
        let trail = &self.trail;
        let say = |mood, words: String| Some(Insight { mood, words });
        if let Some(o) = trail.worst().filter(|o| o.times > 1 || o.trouble.needs_person()) {
            let tries = if o.times > 1 { format!(" It went wrong {} times.", o.times) } else { String::new() };
            return say(Mood::Stuck, format!("Seems to struggle {}.{tries} {}", o.trouble.words(&o.action), o.trouble.help()).trim_end().to_owned());
        }
        let failed = (trail.recent & 0b11_1111).count_ones();
        if failed >= 3 {
            return say(Mood::Stuck, format!("Seems to be looking for a way: {failed} of its last 6 steps went wrong."));
        }
        if trail.in_a_row >= 4 {
            return say(Mood::Stuck, format!("Seems to go in circles: the same step {} times in a row.", trail.in_a_row));
        }
        let has_agents = self.crew(now).next().is_some();
        let running = now - self.action_since;
        if !self.action_done && !self.action.is_empty() && running >= LONG && !has_agents {
            let hint = if running >= 5 * LONG { " It may hang." } else { "" };
            return say(if hint.is_empty() { Mood::Calm } else { Mood::Stuck }, format!("“{}” has been running for {}.{hint}", self.action, minutes(running)));
        }
        if let Some((file, times)) = trail.files.iter().max_by_key(|f| f.1).filter(|f| f.1 >= 6) {
            return say(Mood::Stuck, format!("Keeps changing {file}: {times} times so far. It may not be sure how to do it."));
        }
        if let Some(full) = self.fullness().filter(|full| *full >= 0.85) {
            return say(Mood::Stuck, format!("Its conversation is {}% full. It may soon forget details.", (full * 100.0).round()));
        }
        if let Some(o) = trail.open.last() {
            return say(Mood::Calm, format!("Struggled a little {}, and goes on.", o.trouble.words(&o.action)));
        }
        if !trail.solved.is_empty() && trail.steps - trail.solved_at.min(trail.steps) < FORGOTTEN_AFTER {
            return say(Mood::Good, format!("Struggled {}, but found a way.", trail.solved));
        }
        if (self.action_done || self.action.is_empty()) && now - self.last_seen >= LONG && !has_agents {
            return say(Mood::Calm, format!("Has been thinking for {}.", minutes(now - self.last_seen)));
        }
        if trail.looks >= 8 && trail.changes == 0 && trail.looks >= trail.steps / 4 * 3 {
            return say(Mood::Calm, format!("Still finding its way around: {} so far, nothing changed yet.", count(trail.looks, "look")));
        }
        match trail.steps {
            0 => say(Mood::Calm, "Just getting started.".into()),
            _ => say(Mood::Good, format!("Going well: {}.", trail.summary())),
        }
    }
}

impl Trail {
    fn summary(&self) -> String {
        let files = if self.files.is_empty() { String::new() } else { format!(", {} changed", count(self.files.len() as u32, "file")) };
        let failed = if self.failed == 0 { ", no problems".into() } else { format!(", {} on the way", count(self.failed, "problem")) };
        format!("{}{files}{failed}", count(self.steps, "step"))
    }
}
