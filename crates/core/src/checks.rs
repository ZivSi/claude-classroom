//! What the steps of a task say about its tests: whether they passed and it only looks around since then, and whether a long run of all tests
//! comes again and again. Nobody knows whether the work is right, so only what can be seen counts, and in doubt nothing is said.

use crate::testing::is_test;
use crate::text::clean;
use crate::{time, SessionReport, Time, MINUTE};
use serde::{Deserialize, Serialize};

/// A step that ran tests, on the wire.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TestRun {
    /// All tests, and not only some that were named.
    pub whole: bool,
    /// None: it cannot be seen, as in "npm test | grep x".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passed: Option<bool>,
}

/// So much looking around is no last look any more. That one is git status, git diff, a build, a lint and the changed files once more, so 5 to 8
/// quick steps. Both numbers have to be reached: many steps in one minute cost nothing, and one long build is not a lot of looking.
const LOOKS: u32 = 10;
const LOOKS_FOR: i64 = 5 * MINUTE;
/// From here on, a run of all tests is slow. Two of them and one more to come are over three minutes in which nobody works.
/// Below that, little can be won.
const SLOW: i64 = MINUTE;
/// One slow run after a change is right, and with the first fix it is two. Only when it changes files after that, more of them will come.
const SLOW_RUNS: u32 = 2;
/// Nobody tests for so long: the computer slept.
const TOO_LONG: i64 = 60 * MINUTE;

/// Since the latest prompt. A few numbers and two short ids, however long it works.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Checks {
    /// Reporter clock: when the tests passed with all changes in. None as soon as a file could have changed.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    passed_at: Option<Time>,
    /// Steps since then that only looked, and when the last one ended.
    looks: u32,
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    looked_at: Option<Time>,
    /// The call of the tests that failed last. Others that pass do not make up for it.
    failed: String,
    /// The tests that run now, and since when.
    call: String,
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    from: Option<Time>,
    /// Slow runs of all tests after a change, how long the latest one took, and whether files were changed after it.
    slow: u32,
    took: i64,
    goes_on: bool,
}

impl Checks {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Checks::default()
    }

    pub(crate) fn begins(&mut self, report: &SessionReport) {
        if is_test(report.action.as_deref().unwrap_or_default()) {
            self.call = call_of(report);
            self.from = Some(report.sent_at);
        }
    }

    /// The person is asked. How long that takes says nothing about the tests.
    pub(crate) fn waits(&mut self) {
        self.from = None;
    }

    /// An agent can change files that nobody here hears of.
    pub(crate) fn has_company(&mut self) {
        self.passed_at = None;
    }

    /// `has_changed`: whether it has changed a file for this task before.
    pub(crate) fn ends(&mut self, report: &SessionReport, is_change: bool, has_changed: bool) {
        let call = call_of(report);
        let took = self.from.filter(|_| self.call == call).map(|from| report.sent_at.saturating_sub(from));
        if took.is_some() {
            self.from = None;
        }
        if let Some(run) = report.tests {
            self.ran(run, report, call, has_changed);
            self.lasted(run, took.filter(|took| (0..TOO_LONG).contains(took)), has_changed);
        } else if is_change {
            self.passed_at = None;
            self.goes_on = self.slow > 0;
        } else if report.trouble.is_none() && report.looks {
            self.looked(report);
        } else if report.todo.is_none() {
            // It could have changed a file, or there is something to repair.
            self.passed_at = None;
        }
    }

    fn looked(&mut self, report: &SessionReport) {
        if self.passed_at.is_some() {
            self.looks = self.looks.saturating_add(1);
            self.looked_at = Some(report.sent_at);
        }
    }

    fn ran(&mut self, run: TestRun, report: &SessionReport, call: String, has_changed: bool) {
        match run.passed {
            Some(true) if has_changed && (run.whole || self.failed.is_empty() || self.failed == call) => {
                self.failed.clear();
                if self.passed_at.is_some() && report.looks {
                    self.looked(report); // Again, with nothing new in it
                } else {
                    (self.passed_at, self.looks, self.looked_at) = (Some(report.sent_at), 0, None);
                }
            }
            passed => {
                self.passed_at = None;
                if passed == Some(false) {
                    self.failed = call;
                }
            }
        }
    }

    fn lasted(&mut self, run: TestRun, took: Option<i64>, has_changed: bool) {
        match took {
            // It picks its tests by itself already.
            _ if !run.whole => self.slow = 0,
            Some(took) if took >= SLOW && has_changed => (self.slow, self.took) = (self.slow.saturating_add(1), took),
            // One that failed at once says nothing about the others.
            Some(took) if took < SLOW && run.passed == Some(true) => self.slow = 0,
            _ => {}
        }
        self.goes_on = false;
    }

    pub(crate) fn has_passed(&self) -> bool {
        self.passed_at.is_some()
    }

    /// The tests passed, and for a good while it only looks around: so many steps.
    pub(crate) fn looks_on(&self) -> Option<u32> {
        let (passed, looked) = (self.passed_at?, self.looked_at?);
        (self.looks >= LOOKS && looked.saturating_sub(passed) >= LOOKS_FOR).then_some(self.looks)
    }

    /// It runs all tests after each change, and they are slow: how long one run takes. More of them will come.
    pub(crate) fn repeats_all(&self) -> Option<i64> {
        (self.slow >= SLOW_RUNS && self.goes_on).then_some(self.took)
    }
}

fn call_of(report: &SessionReport) -> String {
    clean(report.call.as_deref().unwrap_or("?"), 40)
}
