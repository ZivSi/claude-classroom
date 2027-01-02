use crate::{json, time, SessionReport, SessionStatus, Time};
use serde::{Deserialize, Serialize};

/// Something that waits for the person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    /// The subagent that asks; empty for the main one.
    #[serde(default, deserialize_with = "json::or_default")]
    pub agent: String,
    /// The tool call that waits, or empty if it is not about a tool.
    #[serde(default, deserialize_with = "json::or_default")]
    pub call: String,
    /// Reporter clock.
    #[serde(default = "time::never", with = "time::iso")]
    pub at: Time,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// Not a question, but an error that stopped the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Claude ended its turn with it, so the answer is a new prompt.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reply: bool,
}

/// Tools that Claude starts together begin within this time. After a refusal, the next one takes longer.
const TOGETHER: i64 = 800;

impl Question {
    /// T3 Code keeps it until the person answers. Not an error, and not the end of a turn.
    pub fn waits_in_t3(&self) -> bool {
        self.error.is_none() && (!self.reply || self.call == "AskUserQuestion")
    }

    pub(crate) fn is_about(&self, agent: &str, call: &str) -> bool {
        self.agent == agent && self.call == call
    }

    /// Whether a report tells that a tool which waited has run, so that the person must have allowed it.
    pub fn is_answer(questions: &[Question], report: &SessionReport, at: Time) -> bool {
        let (agent, call) = (report.agent.as_deref().unwrap_or(""), report.call.as_deref().unwrap_or(""));
        report.action_done
            && report.status == Some(SessionStatus::Working)
            && !call.is_empty()
            && questions.iter().any(|q| q.is_about(agent, call) && q.at <= at)
    }

    /// What a report means for the status and the open questions. Several agents and tools work at the same time, and what
    /// one does must not hide that another waits. Used by the app and by the reporter's watcher, so that both agree.
    pub fn after(
        before: Option<SessionStatus>, questions: &[Question], report: &SessionReport, at: Time,
    ) -> (Option<SessionStatus>, Vec<Question>) {
        use SessionStatus::*;
        if let Some(known) = &report.questions {
            return (report.status, known.clone());
        }
        let mut open = questions.to_vec();
        let (agent, call) = (report.agent.as_deref().unwrap_or(""), report.call.as_deref().unwrap_or(""));
        match report.status {
            None if report.agent_done => open.retain(|q| q.agent != agent),
            Some(Finished) => open.retain(|q| q.agent != agent),
            // The others go on, and may still wait.
            Some(Working) if report.running.is_some() => open.retain(|q| q.agent != agent),
            None => {}
            // A notice without details is about a question that was already reported in full.
            Some(NeedsYou) if call.is_empty() && report.activity.is_none() && !open.is_empty() => {}
            Some(NeedsYou) => {
                open.retain(|q| !q.is_about(agent, call));
                // Only a notice has no words.
                let activity = report.activity.clone().or_else(|| Some("Needs your input".into()));
                open.push(Question { agent: agent.into(), call: call.into(), at, activity, action: report.action.clone(), error: report.error.clone(), reply: report.reply });
                if open.len() > 20 {
                    open.remove(0);
                }
            }
            // This call was answered. If its agent starts something else later on, it was refused.
            Some(Working) if !call.is_empty() => {
                open.retain(|q| q.agent != agent || !(q.call == call || q.call.is_empty() || (!report.action_done && at - q.at > TOGETHER)))
            }
            // The news of one agent answers nothing that another one asks.
            Some(Working) if report.goes_on => open.retain(|q| q.agent != agent),
            // Claude Code starts again. What its last turn ended with waits for the next prompt.
            Some(Idle) if report.activity.as_deref() == Some("") => open.retain(|q| q.reply || q.error.is_some()),
            // The end of a turn while a workflow goes on, whose agents may still wait for an answer.
            Some(Working) if report.activity.as_deref() == Some(crate::session::WORKFLOW) => open.retain(|q| q.agent != agent),
            // A prompt or an interruption.
            _ => open.clear(),
        }
        // Whoever does not run any more asks nothing.
        if let Some(running) = &report.running {
            open.retain(|q| q.agent.is_empty() || running.iter().any(|r| r.id == q.agent));
        }
        // The end of a turn also ends what it still asked.
        if report.reply {
            open.retain(|q| q.agent != agent || q.reply);
        }
        let status = if !open.is_empty() {
            Some(NeedsYou)
        } else {
            report.status.or(if questions.is_empty() { before } else { Some(Working) })
        };
        (status, open)
    }
}
