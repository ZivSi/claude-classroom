//! Says in a few words how it goes for a session: "Can't find the git project. Tell it which folder to use." It is worked out from the
//! steps that the hooks report. No model is asked, so it costs no tokens and nothing leaves the computer.

use crate::boost::{boosts_in, is_boost};
use crate::checks::Checks;
use crate::doubt::{Doubt, GUESS, LOST, MAYBE, SURE, UNCLEAR};
use crate::read_doc::{without_own, SLASHES};
use crate::text::{self, clean};
use crate::trouble::{few_words, parts, program, step_in_short, LOOKS, MINOR};
use crate::{json, time, Session, SessionReport, SessionStatus, Time, Trouble, DAY, HOUR, MINUTE};
use serde::{Deserialize, Serialize};

/// What is remembered of the steps since the latest prompt. Never grows beyond a few thousand bytes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Trail {
    steps: u32,
    /// Steps that only read or searched, and those that changed a file.
    looks: u32,
    changes: u32,
    /// It has made something that can be tried: a changed file, but no text for people, or a build.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    made: bool,
    /// The last 16 steps, the latest in the lowest bit. 1 is one that failed.
    recent: u16,
    /// What is not solved yet, the latest last.
    #[serde(deserialize_with = "json::list")]
    open: Vec<Open>,
    /// The step at which something went well at last, and how often it had gone wrong.
    solved_at: u32,
    solved_after: u32,
    /// Files that were changed, with how often, the latest last. Within the folder of the session, without that folder.
    #[serde(deserialize_with = "json::list")]
    files: Vec<(String, u32)>,
    /// What went wrong in the latest steps that failed, the newest last.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    kinds: Vec<String>,
    /// What each of those steps was, in a few words or empty. An older helper has not saved them.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    did: Vec<String>,
    /// The latest calls that have begun, each with a second line that says what Claude does it for: their end does not tell it.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    begun: Vec<String>,
    /// The latest call, and how often it came in a row.
    pub(crate) call: String,
    in_a_row: u32,
    #[serde(skip_serializing_if = "Checks::is_empty")]
    checks: Checks,
    #[serde(skip_serializing_if = "Tries::is_empty")]
    tries: Tries,
    /// What its latest messages showed, the newest last. An empty kind is one without a doubt.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    doubts: Vec<Doubt>,
    /// The start of its latest message. The same one can be told many times.
    #[serde(skip_serializing_if = "String::is_empty")]
    heard: String,
    /// Steps since the latest doubt.
    since_doubt: u32,
    /// Reporter clock: when something was last changed, passed or saved, and the steps since then.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    result_at: Option<Time>,
    since_result: u32,
    /// Reporter clock: the end of the turn. What happens later belongs to a new one.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    over_at: Option<Time>,
    /// The boosts that it got for this work, and the steps since the latest one.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    got: Vec<String>,
    #[serde(skip_serializing_if = "is_zero")]
    since_got: u32,
    /// The next prompt belongs to the same work.
    #[serde(skip)]
    pub(crate) goes_on: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Open {
    trouble: Trouble,
    action: String,
    times: u32,
    /// Steps that went well since then.
    since: u32,
    /// The fewest tests or errors that were left. With fewer each time, it gets on.
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<u32>,
}

/// How often it changed something and the tests or the build still failed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Tries {
    failed: u32,
    /// The latest of them in a row before which it read nothing.
    blind: u32,
    has_changed: bool,
    has_looked: bool,
}

impl Tries {
    fn is_empty(&self) -> bool {
        *self == Tries::default()
    }

    /// `is_test`: a compiler names the line itself, so nothing has to be read after it.
    fn fail(&mut self, is_test: bool) {
        if self.has_changed {
            self.failed = self.failed.saturating_add(1);
            self.blind = if self.has_looked || !is_test { 0 } else { self.blind.saturating_add(1) };
        }
        (self.has_changed, self.has_looked) = (false, false);
    }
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
    /// The latest steps, up to 8, the newest last: what went wrong in each, in three words. None: it went well.
    pub steps: Vec<Option<&'static str>>,
    /// What each of them was, in a few words. Empty: it went well, or nobody knows.
    pub did: Vec<String>,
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
                    "folder" => parts(&self.action).any(|before| program(before) == program(part)),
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
/// So many of the latest steps are on the card, and of the files that it changed.
const SHOWN: u32 = 8;
/// So many of those files are remembered, and so long is a path at most.
const FILES: usize = 30;
const PATH: usize = 300;
const LONG: i64 = 3 * MINUTE;
/// Claude Code itself stops a command after ten minutes, so one that takes longer may hang.
const VERY_LONG: i64 = 10 * MINUTE;
/// So often a fix can fail before somebody should think again.
const TRIES: u32 = 3;
/// So many of its latest messages count, and a doubt only for so many steps.
const HEARD: usize = 4;
const DOUBTS_FOR: u32 = 12;
/// So many steps in so long without a result are worth a word.
const NO_RESULT_STEPS: u32 = 15;
const NO_RESULT_FOR: i64 = 20 * MINUTE;
/// Steps after a boost in which no other one lights up, and in which the same one is not offered.
const FOLLOWS: u32 = 6;
const SAME_AGAIN: u32 = 20;
/// On the card of whoever is silent, with for how long.
pub const NO_NEWS: &str = "No news from it";
/// Those with boosts of their own, by what the card says.
pub(crate) const FIXES_FAIL: &str = "Its fixes don't work";
pub(crate) const FIXES_BLINDLY: &str = "Fixes without looking";
pub(crate) const NOT_CLEAR: &str = "Not sure what you want";
pub(crate) const HAS_NO_IDEA: &str = "Its tries don't help";
pub(crate) const GUESSES: &str = "It guesses";
pub(crate) const LONG_PART: &str = "This part takes long";
pub(crate) const NO_RESULT: &str = "No result for a while";
pub(crate) const LONG_STEP: &str = "One step takes long";
pub(crate) const HANGS: &str = "One step takes very long";
pub(crate) const FAILS_OFTEN: &str = "Several steps went wrong";
pub(crate) const ONE_FILE: &str = "Keeps changing one file";
pub(crate) const REPEATS: &str = "Repeats the same step";
/// These two have a boost of their own.
pub(crate) const TESTS_PASSED: &str = "Tests passed a while ago";
pub(crate) const ALL_TESTS: &str = "Runs all tests after each change";

/// What Claude itself says that a command is for. Never the command, which can hold a secret: without the whole one, nobody knows which it is.
fn purpose(report: &SessionReport) -> Option<String> {
    let (tool, words) = report.activity.as_deref()?.split_once(": ")?;
    let is_told = matches!(tool, "Bash" | "PowerShell") && !report.detail.as_deref()?.contains(words);
    Some(few_words(words)).filter(|words| is_told && !words.is_empty())
}

fn is_change(word: &str) -> bool {
    matches!(word, "edit" | "write" | "multiedit" | "notebookedit")
}

/// The file that a step has changed: its place in the folder of the session, or else its whole path. Only its name if nobody tells more.
fn changed_file(report: &SessionReport, tool: &str, name: &str, folder: &str) -> String {
    let told = report.detail.as_deref().and_then(|d| d.split_once(": ")).filter(|(by, _)| by.eq_ignore_ascii_case(tool)).map_or("", |(_, path)| path);
    // The answer to "May I change this?" has no file, and its words can be anything.
    let is_path = if name.is_empty() { !matches!(tool, "edit" | "write") } else { told.rsplit(SLASHES).next().is_some_and(|last| last.starts_with(name.trim_end_matches('…'))) };
    // The reporter leaves out where Claude is now. After a "cd", that is not the folder of the session.
    let cwd = report.cwd.as_deref().unwrap_or_default().trim_end_matches(SLASHES);
    let below = without_own(cwd, folder);
    let path = if below.is_empty() || told.starts_with(SLASHES) || told.get(1..2) == Some(":") {
        without_own(told, folder).to_owned()
    } else {
        [below, if cwd.contains('\\') { "\\" } else { "/" }, told].concat()
    };
    match is_path && !told.is_empty() {
        true if text::len(&path) <= PATH => clean(&path, PATH),
        // Its name alone could be that of another file.
        true => format!("…/{name}"),
        false => name.to_owned(),
    }
}

impl Trail {
    /// So many steps since the task began.
    pub fn steps(&self) -> u32 {
        self.steps
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == Trail::default()
    }

    /// Follows a report of the session itself. `folder`: that of the session. Returns whether that was news.
    pub(crate) fn follow(&mut self, report: &SessionReport, folder: &str) -> bool {
        let is_own = report.agent.as_ref().is_none_or(String::is_empty);
        if report.beat || report.happened_at.is_some() {
            return false;
        }
        if !is_own {
            self.checks.has_company();
            return false;
        }
        if let Some(task) = &report.task {
            let got = std::mem::take(&mut self.got);
            let since_got = self.since_got;
            let goes_on = std::mem::take(&mut self.goes_on);
            if !goes_on {
                *self = Trail::default();
            }
            // Only the detail has all of a long message.
            let new = boosts_in(report.detail.as_deref().unwrap_or(task)).0;
            if goes_on || is_boost(task) {
                (self.got, self.since_got) = (got, if new.is_empty() { since_got } else { 0 });
                let is_known = |id: &&str| self.got.iter().any(|known| known == id);
                let new: Vec<String> = new.into_iter().filter(|id| !is_known(id)).map(str::to_owned).collect();
                self.got.extend(new);
            }
            return true;
        }
        if matches!(report.status, Some(SessionStatus::Finished | SessionStatus::Idle)) && !report.if_working {
            self.over_at = Some(report.sent_at);
            return true;
        }
        let has_heard = self.over_at.is_none() && self.hear(report);
        if report.status.is_none() {
            return has_heard;
        }
        if report.status != Some(SessionStatus::Working) {
            self.checks.waits();
            // It starts to count again when it goes on.
            self.result_at = None;
            return has_heard;
        }
        if report.goes_on {
            self.over_at = None;
        }
        let is_new = self.over_at.is_some_and(|over| report.is_after(over));
        if is_new {
            *self = Trail::default();
            self.hear(report);
        }
        if report.action_done {
            self.add(report, folder);
        } else {
            self.checks.begins(report);
            self.begins(report);
        }
        is_new || has_heard || report.action_done
    }

    fn begins(&mut self, report: &SessionReport) {
        let call = clean(report.call.as_deref().unwrap_or_default(), 40);
        let Some(words) = purpose(report).filter(|_| !call.is_empty()) else { return };
        self.take_purpose(&call);
        self.begun.push(format!("{call}\n{words}"));
        let too_many = self.begun.len().saturating_sub(SHOWN as usize);
        self.begun.drain(..too_many);
    }

    fn take_purpose(&mut self, call: &str) -> Option<String> {
        let at = self.begun.iter().position(|b| b.split('\n').next() == Some(call))?;
        self.begun.remove(at).split_once('\n').map(|(_, words)| words.to_owned())
    }

    /// What it has just written. Returns whether that was new.
    fn hear(&mut self, report: &SessionReport) -> bool {
        let Some(said) = report.said.as_deref().map(|said| clean(said, 60)).filter(|said| !said.is_empty() && *said != self.heard) else { return false };
        self.heard = said;
        let doubt = report.doubt.clone().unwrap_or_default();
        if doubt.kind == SURE {
            self.doubts.clear();
            return true;
        }
        if !doubt.kind.is_empty() {
            if self.since_doubt >= DOUBTS_FOR {
                self.doubts.clear(); // Those are over, and a new one does not bring them back.
            }
            self.since_doubt = 0;
        }
        self.doubts.push(Doubt { kind: clean(&doubt.kind, 20), words: clean(&doubt.words, 40) });
        if self.doubts.len() > HEARD {
            self.doubts.remove(0);
        }
        true
    }

    /// How often its latest messages showed this, and the latest words for it.
    fn doubts(&self, kind: &str) -> (usize, &str) {
        let mut all = self.doubts.iter().filter(|d| d.kind == kind && self.since_doubt < DOUBTS_FOR);
        let last = all.next_back();
        (all.count() + usize::from(last.is_some()), last.map_or("", |d| &d.words))
    }

    /// What it does not know, from its own words.
    fn in_doubt(&self) -> Option<(Mood, &'static str, String)> {
        let wrote = |words: &str| format!("It wrote \"{words}\".");
        let (unclear, lost, guess, maybe) = (self.doubts(UNCLEAR), self.doubts(LOST), self.doubts(GUESS), self.doubts(MAYBE));
        if unclear.0 > 0 {
            Some((Mood::Stuck, NOT_CLEAR, wrote(unclear.1)))
        } else if lost.0 > 1 {
            Some((Mood::Stuck, HAS_NO_IDEA, wrote(lost.1)))
        } else if guess.0 > 0 {
            Some((if guess.0 + maybe.0 > 1 { Mood::Stuck } else { Mood::Calm }, GUESSES, wrote(guess.1)))
        } else {
            (maybe.0 > 2).then(|| (Mood::Calm, GUESSES, format!("It often writes \"{}\".", maybe.1)))
        }
    }

    /// It changed something, and the tests or the build fail as before.
    fn fails_to_fix(&self) -> Option<(Mood, &'static str, String)> {
        let failed = || format!("Still wrong after {} changes.", self.tries.failed);
        if self.tries.blind >= 2 {
            Some((Mood::Stuck, FIXES_BLINDLY, "It read nothing before the last tries.".into()))
        } else {
            (self.tries.failed >= TRIES).then(|| (Mood::Stuck, FIXES_FAIL, failed()))
        }
    }

    /// `now`: by the clock of the reporter.
    fn without_result(&self, now: Time) -> Option<i64> {
        let since = now - self.result_at?;
        (since >= NO_RESULT_FOR && self.since_result >= NO_RESULT_STEPS).then_some(since)
    }

    fn has_result(&mut self, at: Time) {
        (self.result_at, self.since_result) = (Some(at), 0);
    }

    fn add(&mut self, report: &SessionReport, folder: &str) {
        let action = clean(report.action.as_deref().unwrap_or_default(), 60);
        self.steps = self.steps.saturating_add(1);
        self.recent = self.recent << 1 | u16::from(report.trouble.is_some());
        let call = clean(report.call.as_deref().unwrap_or_default(), 40);
        let purpose = self.take_purpose(&call);
        if let Some(trouble) = &report.trouble {
            self.kinds.push(clean(&trouble.kind, 20));
            self.did.push(purpose.unwrap_or_else(|| step_in_short(&action)));
            for list in [&mut self.kinds, &mut self.did] {
                let too_many = list.len().saturating_sub(SHOWN as usize);
                list.drain(..too_many);
            }
        }
        self.in_a_row = if !call.is_empty() && call == self.call { self.in_a_row.saturating_add(1) } else { 1 };
        self.call = call;
        self.since_doubt = self.since_doubt.saturating_add(1);
        self.since_result = self.since_result.saturating_add(1);
        self.since_got = self.since_got.saturating_add(u32::from(!self.got.is_empty()));
        self.result_at = self.result_at.or(Some(report.sent_at));
        let passed = report.tests.and_then(|run| run.passed);
        if passed == Some(true) {
            self.tries = Tries::default();
        }
        if passed == Some(true) || report.todo.is_some() || report.trouble.is_none() && parts(&action).any(|part| part.starts_with("git commit") || part.starts_with("git push")) {
            self.has_result(report.sent_at);
        }

        let is_change = report.trouble.is_none() && action.split(' ').next().is_some_and(is_change);
        self.checks.ends(report, is_change, self.changes > 0);
        // "cat" can write a file as well, and the reporter knows when it does not.
        let makes = |part: &str| matches!(part, "cat" | "tee" | "sed") && !report.looks || part.split(' ').any(|word| word == "build");
        self.made |= if is_change { ![".md", ".txt"].iter().any(|end| action.ends_with(end)) } else { report.trouble.is_none() && parts(&action).any(makes) };
        if is_change {
            self.tries.has_changed = true;
            self.has_result(report.sent_at);
        }
        let Some(trouble) = &report.trouble else {
            let (tool, name) = action.split_once(' ').unwrap_or((&action, ""));
            self.went_well(&action, if is_change { changed_file(report, tool, name, folder) } else { String::new() });
            return;
        };
        if matches!(&*trouble.kind, "tests" | "build") {
            self.tries.fail(trouble.kind == "tests");
        }
        let trouble = Trouble { kind: clean(&trouble.kind, 20), about: clean(&trouble.about, 40) };
        let is_same = |o: &Open| o.trouble.kind == trouble.kind && match &*trouble.kind {
            "" | "file" => o.action == action,
            // Whoever looks for another one, or has installed the last one, gets on.
            "program" | "package" => o.trouble.about == trouble.about,
            _ => true,
        };
        let old = self.open.iter().position(is_same).map(|at| self.open.remove(at));
        let (mut times, before) = old.map_or((0, None), |o| (o.times, o.left));
        if report.left.zip(before).is_some_and(|(left, before)| left < before) {
            (times, self.tries.failed, self.tries.blind) = (0, 0, 0);
            (self.solved_at, self.solved_after) = (self.steps, 0);
        }
        let left = report.left.into_iter().chain(before).min();
        self.open.push(Open { trouble, action, times: times.saturating_add(1), since: 0, left });
        if self.open.len() > 4 {
            self.open.remove(0);
        }
    }

    /// `file`: the one that it changed.
    fn went_well(&mut self, action: &str, file: String) {
        let word = action.split(' ').next().unwrap_or_default();
        if is_change(word) {
            self.changes = self.changes.saturating_add(1);
            let times = self.files.iter().position(|f| f.0 == file).map_or(0, |at| self.files.remove(at).1);
            if !file.is_empty() {
                self.files.push((file, times.saturating_add(1)));
            }
            if self.files.len() > FILES {
                self.files.remove(0);
            }
        } else if LOOKS.contains(&word) {
            self.looks = self.looks.saturating_add(1);
            self.tries.has_looked = true;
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
        if !self.open.iter().any(|o| matches!(&*o.trouble.kind, "tests" | "build")) {
            self.tries.failed = 0;
            self.tries.blind = 0;
        }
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

    /// Whether one of its latest failures was of these kinds, or of any without a kind.
    pub(crate) fn has_failed(&self, kinds: &[&str]) -> bool {
        self.kinds.iter().any(|kind| kinds.is_empty() || kinds.contains(&&**kind))
    }

    /// The tests passed, and no file has changed since.
    pub(crate) fn has_passed(&self) -> bool {
        self.checks.has_passed()
    }

    /// It has got a boost, and had no time to follow it.
    pub(crate) fn is_boosted(&self) -> bool {
        !self.got.is_empty() && self.since_got < FOLLOWS
    }

    /// It has got this one for the same work not long ago.
    pub(crate) fn has_got(&self, id: &str) -> bool {
        self.since_got < SAME_AGAIN && self.got.iter().any(|got| got == id)
    }

    pub(crate) fn has_made(&self) -> bool {
        self.made
    }

    pub(crate) fn changed_files(&self) -> usize {
        self.files.len()
    }

    /// How many files it changed since the latest prompt, the latest ones with how often, and how many more. Never one where that failed. None: it changed none.
    pub fn changed(&self) -> Option<(String, Vec<(String, u32)>, String)> {
        let all = self.files.len();
        let files: Vec<(String, u32)> = self.files.iter().rev().take(SHOWN as usize).cloned().collect();
        let more = all - files.len();
        // Earlier ones are forgotten, so nobody knows how many there were.
        let is_full = all >= FILES;
        let more = if more == 0 { String::new() } else if is_full { "and more".to_owned() } else { format!("and {more} more") };
        (all > 0).then(|| (format!("{all}{}", if is_full { "+" } else { "" }), files, more))
    }

    /// How often it changed this file. None: it did not.
    pub fn edits_of(&self, file: &str) -> Option<u32> {
        self.files.iter().find(|f| f.0 == file).map(|f| f.1)
    }

    /// What went wrong in each of the latest steps, the newest last, and what the step was. None: it went well.
    fn latest(&self) -> (Vec<Option<&'static str>>, Vec<String>) {
        let (mut kinds, mut did) = (self.kinds.iter().rev(), self.did.iter().rev());
        // Both are only those of the steps that failed. An older helper has not saved them.
        let mut all: Vec<(Option<&'static str>, String)> = (0..self.steps.min(SHOWN)).map(|i| match self.recent >> i & 1 {
            0 => (None, String::new()),
            _ => (Some(Trouble::in_short(kinds.next().map_or("", |k| k))), did.next().map_or_else(String::new, |words| few_words(words))),
        }).collect();
        all.reverse();
        all.into_iter().unzip()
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
            // Whoever has read its steps knows more than the rules.
            _ if self.worry(now).is_some() => self.worry(now).map(|w| (Mood::Stuck, w.head.clone(), w.seen.clone()))?,
            SessionStatus::Finished if self.verdict().is_some() => self.verdict().map(|v| v.words()).map(|(mood, head, hint)| (mood, head.to_owned(), hint))?,
            SessionStatus::Working => self.insight_at_work(now)?,
            SessionStatus::Quiet if self.is_offline(now) => (Mood::Stuck, NO_NEWS.into(), format!("For {}. No connection to it.", about(now.saturating_sub(self.cut_off?)))),
            SessionStatus::Quiet => (Mood::Stuck, NO_NEWS.into(), format!("For {}. It may hang.", about(now - self.last_heard()))),
            SessionStatus::Finished if trail.steps > 0 => match trail.worst(|o| o.trouble.is_lasting() || o.times > 1 && o.since < 3) {
                Some(o) => (Mood::Stuck, "Stopped with a problem".into(), format!("{}.", o.trouble.head())),
                None => (Mood::Good, "Done".into(), trail.sum().replace(" so far", "")),
            },
            _ => return None,
        };
        let (steps, did) = trail.latest();
        Some(Insight { mood, head, hint, steps, did })
    }

    fn insight_at_work(&self, now: Time) -> Option<(Mood, String, String)> {
        if self.waits {
            return None; // Its command runs, and nothing is wrong. Its status says so.
        }
        let trail = &self.trail;
        let say = |mood, head: &str, hint: String| Some((mood, head.to_owned(), hint));
        let has_agents = self.crew(now).next().is_some();
        let running = if self.action_done || self.action.is_empty() || has_agents { 0 } else { now - self.action_since };
        if running >= VERY_LONG {
            return say(Mood::Stuck, HANGS, format!("{} already. It may hang.", about(running)));
        }
        let worst = trail.worst(|o| o.times >= o.trouble.patience());
        if let Some((mood, head, hint)) = trail.fails_to_fix().filter(|_| worst.is_none_or(|o| !o.trouble.needs_person())) {
            return say(mood, head, hint);
        }
        if let Some(o) = worst {
            return say(Mood::Stuck, &o.trouble.head(), o.hint());
        }
        // Not what went wrong before the last problem was solved. Tests and builds fail all the time at work, and have more patience above. Nor one missing thing after the other.
        let failed = (trail.recent & 0b11_1111).count_ones();
        // But if nothing at all goes well, something is wrong.
        let is_all = failed == 6;
        let failed = trail.kinds.iter().rev().take(failed as usize).filter(|kind| !matches!(&***kind, "tests" | "build") && (is_all || !matches!(&***kind, "program" | "package"))).count();
        if failed >= 3 && trail.steps.saturating_sub(trail.solved_at) >= 6 {
            return say(Mood::Stuck, FAILS_OFTEN, format!("{failed} of the last 6."));
        }
        let is_lost = trail.open.iter().any(|o| matches!(&*o.trouble.kind, "tests" | "build"));
        if let Some((file, times)) = trail.files.iter().max_by_key(|f| f.1).filter(|f| f.1 >= 6 && is_lost) {
            let name = file.rsplit(SLASHES).next().unwrap_or_default();
            return say(Mood::Stuck, ONE_FILE, format!("{}, {times} times.", clean(name, 24)));
        }
        // Asked how it goes, it was honest.
        let says_so = || "It says so itself.".to_owned();
        match self.state_word(now) {
            "Stuck" => return say(Mood::Stuck, HAS_NO_IDEA, says_so()),
            "Guessing" => return say(Mood::Calm, GUESSES, says_so()),
            _ => {}
        }
        if let Some((mood, head, hint)) = trail.in_doubt() {
            return say(mood, head, hint);
        }
        // With more steps on its list, it reads for the next one.
        let (done, all) = self.plan.progress(&self.jobs);
        if let Some(looks) = trail.checks.looks_on().filter(|_| !has_agents && all <= done + 1) {
            return say(Mood::Calm, TESTS_PASSED, format!("{} since, all without a change.", count(looks, "step")));
        }
        if trail.in_a_row >= 4 {
            return say(Mood::Calm, REPEATS, format!("{} times in a row.", trail.in_a_row));
        }
        if running >= LONG {
            return say(Mood::Calm, LONG_STEP, format!("{}, {} already.", clean(&self.action, 20), about(running)));
        }
        if let Some(part) = self.plan.slow_part(now).filter(|_| !has_agents) {
            let usual = part.usual.map_or(String::new(), |ms| format!(" The others: {}.", about(ms.max(MINUTE))));
            return say(Mood::Calm, LONG_PART, format!("{}, {} already.{usual}", clean(part.words, 24), about(part.took)));
        }
        // The steps have the clock of its computer.
        let since = trail.without_result(now - (self.last_seen - self.last_sent_at)).filter(|_| !has_agents && !self.is_planning(now));
        if let Some(since) = since {
            return say(Mood::Calm, NO_RESULT, format!("{} in {}.", count(trail.since_result, "step"), about(since)));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_short() {
        for (ms, text) in [(59 * MINUTE, "59 min"), (HOUR, "1 h"), (24 * HOUR - 1, "23 h"), (24 * HOUR, "1 day"), (48 * HOUR, "2 days")] {
            assert_eq!(text, about(ms));
        }
    }
}
