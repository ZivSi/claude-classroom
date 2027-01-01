use crate::{json, time, SessionReport, SessionStatus, Time, MINUTE};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// An agent that a session has started and that works for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubAgent {
    #[serde(default, deserialize_with = "json::or_default")]
    pub id: String,
    /// What it was started for, such as "Review the parser", or its type as long as nobody knows that.
    #[serde(default, deserialize_with = "json::or_default")]
    pub name: String,
    /// Reporter clock: its latest report.
    #[serde(default = "time::never", with = "time::iso")]
    pub at: Time,
    /// Has ended. Remembered for a while, so that a late report does not bring it back.
    #[serde(default)]
    pub done: bool,
}

const MAX: usize = 200;
/// Stands for all agents up to a moment: an interruption also ends those whose first report is still on its way.
const EVERYONE: &str = "*";

impl SubAgent {
    /// The agents after a report. When several start or work at once, their reports overtake each other, so each agent
    /// has its own order. Returns `Cow::Borrowed` if the report changes nothing. Used by the app and by the watcher.
    pub fn after<'a>(before: &'a [SubAgent], report: &SessionReport, at: Time) -> Cow<'a, [SubAgent]> {
        if let Some(known) = &report.agents {
            return Cow::Owned(known.clone());
        }
        if report.ended {
            return if before.is_empty() { Cow::Borrowed(before) } else { Cow::Owned(Vec::new()) };
        }
        // Its end can get lost, for example when Claude Code is stopped in the middle.
        let is_old = |a: &SubAgent| a.is_old_at(at);
        let ended = |a: &SubAgent| SubAgent { at, done: true, ..a.clone() };
        let Some(agent) = report.agent.as_deref().filter(|a| !a.is_empty()) else {
            // An interruption or a new start ends them all.
            if report.status == Some(SessionStatus::Idle) {
                let mut after: Vec<SubAgent> = before
                    .iter()
                    .filter(|a| a.id != EVERYONE && !is_old(a))
                    .map(|a| if a.done || a.at > at { a.clone() } else { ended(a) })
                    .collect();
                after.push(SubAgent { id: EVERYONE.into(), name: String::new(), at, done: true });
                return Cow::Owned(after);
            }
            // Someone who stops them, or a lost report, leaves no other trace.
            if let Some(running) = &report.running {
                let mut after: Vec<SubAgent> = before
                    .iter()
                    .filter(|a| !a.done || !is_old(a))
                    .map(|a| if a.done || running.iter().any(|r| r.id == a.id) { a.clone() } else { ended(a) })
                    .collect();
                let mut new: Vec<&SubAgent> = Vec::new();
                for r in running {
                    if new.len() < 100 && !before.iter().any(|a| a.id == r.id) && !new.iter().any(|a| a.id == r.id) {
                        new.push(r);
                    }
                }
                after.extend(new.into_iter().map(|r| SubAgent { at, done: false, ..r.clone() }));
                return Cow::Owned(after);
            }
            return if before.iter().any(is_old) { Cow::Owned(before.iter().filter(|a| !is_old(a)).cloned().collect()) } else { Cow::Borrowed(before) };
        };
        let old = before.iter().position(|a| a.id == agent);
        if before.iter().enumerate().any(|(i, a)| a.at >= at && (Some(i) == old || a.id == EVERYONE)) {
            return Cow::Borrowed(before);
        }
        // Not every report knows its real name. The others only tell its type.
        let known = old.and_then(|i| before.get(i)).map(|a| a.name.clone()).filter(|name| !name.is_empty());
        let name = report.own.as_ref().and_then(|own| own.t3_title.clone()).or(known).or_else(|| report.agent_name.clone()).unwrap_or_default();
        let now = SubAgent { id: agent.into(), name, at, done: report.agent_done };
        // They keep their order, because they keep their places.
        let mut after: Vec<SubAgent> = before
            .iter()
            .enumerate()
            .filter(|(i, a)| Some(*i) == old || !is_old(a))
            .map(|(i, a)| if Some(i) == old { now.clone() } else { a.clone() })
            .collect();
        if old.is_none() {
            after.push(now);
        }
        // Those who still work are kept first.
        while after.len() > MAX {
            after.remove(after.iter().position(|a| a.done).unwrap_or(0));
        }
        Cow::Owned(after)
    }

    pub(crate) fn is_old_at(&self, now: Time) -> bool {
        now - self.at > if self.done { 2 * MINUTE } else { 30 * MINUTE }
    }
}
