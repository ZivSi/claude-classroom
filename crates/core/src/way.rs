//! The way of the person: rules that come from their own decisions, kept on their computer. The classroom asks their Claudes about those, in the
//! words of a question. It never decides anything: the person keeps each rule, and sends each question.

use crate::{time, Session, SessionStatus, Time};
use serde::{Deserialize, Serialize};

/// What the person has decided, for good.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    pub id: String,
    /// One plain sentence.
    pub words: String,
    /// Where it comes from, in the words of the person where possible.
    pub because: String,
    #[serde(with = "time::iso")]
    pub at: Time,
    /// Only for the work in this folder. Empty: everywhere.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
}

/// A rule that the classroom has noticed. It counts only once the person keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Offer {
    /// It becomes this rule, with the same id.
    pub rule: Rule,
    /// The Claude in whose chat the person said so: its card asks. Empty: only the list of the rules does.
    pub key: String,
}

/// A question to a Claude that the person would ask now, because of one of their rules.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Nudge {
    /// The id of the rule, and its words as they were.
    pub rule: String,
    pub because: String,
    pub say: String,
    #[serde(with = "time::iso")]
    pub at: Time,
    /// It is about this prompt, and no later one.
    #[serde(with = "time::iso")]
    pub task_sent_at: Time,
    /// The person has sent it, or does not want it now.
    pub is_over: bool,
}

impl Session {
    /// What the person would ask it now. None: nothing, or it is too late for that.
    pub fn nudge(&self, now: Time) -> Option<&Nudge> {
        let can_hear = matches!(self.status_at(now), SessionStatus::Working | SessionStatus::Finished) && !self.is_offline(now);
        self.nudge.as_ref().filter(|w| can_hear && !w.is_over && !w.say.is_empty() && w.task_sent_at == self.task_sent_at)
    }
}
