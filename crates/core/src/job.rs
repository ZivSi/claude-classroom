//! Commands that go on in the background, such as a download. Claude can do something else meanwhile, or end its turn and wait for them.
//! Then it has not finished: Claude Code wakes it when they are done.

use crate::text::clean;
use crate::{json, time, Session, SessionReport, SessionStatus, Time};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    #[serde(default, deserialize_with = "json::or_default")]
    pub id: String,
    /// What it does, or empty.
    #[serde(default, deserialize_with = "json::or_default")]
    pub words: String,
    /// When it was first heard of.
    #[serde(default = "time::never", with = "time::iso")]
    pub at: Time,
}

const MOST: usize = 20;

impl Job {
    /// Those that run after a report, by the same rules in the app and in the watcher. `at`: when that was, by the clock of whoever asks.
    pub fn after(before: &[Job], report: &SessionReport, at: Time) -> Vec<Job> {
        if report.ended {
            return Vec::new(); // They end with Claude Code.
        }
        let known = |id: &str| before.iter().find(|j| j.id == id);
        let cleaned = |job: &Job| {
            let old = known(&job.id);
            let words = Some(clean(&job.words, 100)).filter(|words| !words.is_empty()).or_else(|| old.map(|j| j.words.clone())).unwrap_or_default();
            // After a restart, its own time is all that is known.
            Job { id: clean(&job.id, 80), words, at: old.map_or(if job.at > 0 && job.at < at { job.at } else { at }, |j| j.at) }
        };
        let mut after: Vec<Job> = match &report.jobs {
            Some(all) => all.iter().map(cleaned).collect(),
            None => before.to_vec(),
        };
        if let Some(job) = report.job.as_ref().filter(|job| known(&job.id).is_none()) {
            after.push(cleaned(job));
        }
        after.retain(|j| !j.id.is_empty() && report.job_done.as_ref() != Some(&j.id));
        after.drain(..after.len().saturating_sub(MOST));
        after
    }
}

impl Session {
    /// It has ended its turn, and goes on by itself when its commands are done.
    pub fn is_waiting(&self, now: Time) -> bool {
        self.waits && self.status_at(now) == SessionStatus::Working
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, words: &str, at: Time) -> Job {
        Job { id: id.into(), words: words.into(), at }
    }

    #[test]
    fn they_come_and_go() {
        let started = SessionReport { job: Some(job("a", "Download it", 0)), ..Default::default() };
        let one = Job::after(&[], &started, 5);
        assert_eq!(vec![job("a", "Download it", 5)], one);
        assert_eq!(one, Job::after(&one, &started, 9), "told twice");
        let all = SessionReport { jobs: Some(vec![job("a", "", 0), job("b", "Test it", 0), job("", "?", 0)]), ..Default::default() };
        let two = Job::after(&one, &all, 9);
        assert_eq!(vec![job("a", "Download it", 5), job("b", "Test it", 9)], two);
        assert_eq!(vec![job("b", "Test it", 9)], Job::after(&two, &SessionReport { job_done: Some("a".into()), ..Default::default() }, 10));
        assert_eq!(two, Job::after(&two, &SessionReport::default(), 10));
        assert!(Job::after(&two, &SessionReport { jobs: Some(Vec::new()), ..Default::default() }, 10).is_empty());
        assert!(Job::after(&two, &SessionReport { ended: true, ..Default::default() }, 10).is_empty());
    }
}
