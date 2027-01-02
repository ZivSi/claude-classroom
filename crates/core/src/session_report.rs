use crate::{json, Doubt, time, Job, PullNews, Question, ReadDoc, SubAgent, TestRun, Time, Todo, Trouble, MINUTE, SECOND};
use serde::{Deserialize, Serialize};

/// What a session is doing. Quiet and Gone are only ever computed by the hub, never sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionStatus {
    /// Open, with nothing running.
    #[default]
    Idle,
    /// Claude is thinking or running a tool.
    Working,
    /// Blocked until the person answers, approves or fixes something.
    NeedsYou,
    /// Claude finished its reply.
    Finished,
    /// An error or a limit of the API stopped it. Only `Session::status_at` says so: in reports, it is a question with an error.
    #[serde(skip)]
    Failed,
    /// Was working, but nothing has been heard for a while.
    Quiet,
    /// Ended, or its computer stopped answering. Shown as a ghost.
    Gone,
}

/// Token totals of a session's main transcript.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TokenTotals {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

/// One message from a reporter to the hub. None means "unchanged", so the hub merges
/// each report into what it already knows. Property names are the wire format: see docs/ARCHITECTURE.md.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionReport {
    /// When the hook process started. Orders reports that arrive out of order.
    #[serde(with = "time::iso")]
    pub sent_at: Time,
    pub machine: String,
    /// Empty for a connection test.
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<SessionStatus>,
    #[serde(default)]
    pub ended: bool,
    /// With `ended`: another session continues in its place (/clear, /resume), so it leaves no ghost.
    #[serde(default)]
    pub replaced: bool,
    /// Only says "still open". It repeats the last state, which counts if the hub missed it.
    #[serde(default)]
    pub beat: bool,
    /// Set when a state is repeated: when it really happened. `sent_at` is then the time of the repeat.
    #[serde(default, with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    pub happened_at: Option<Time>,
    /// Start times are too coarse to order hooks that start together. Above zero, the higher one wins over reports
    /// from nearly the same moment.
    #[serde(default)]
    pub rank: i32,
    /// The subagent this is about; empty for the main one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Tells one tool call from another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call: Option<String>,
    /// Only applies if the session still counts as working: a repair for lost reports.
    #[serde(default)]
    pub if_working: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Where Claude is now, which is not always the folder it was started in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// The start of the latest prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// What is happening right now, such as "Bash: dotnet test".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    /// The whole command, path or prompt that this is about, for the checks of the teacher. A session only keeps the paths of files that were changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// A few words for the speech bubble, such as "cd · find". Empty clears it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// With "needs you": the error that stopped Claude, as Claude Code words it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// With "needs you": Claude ended its turn with a question, so the answer is a new prompt.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reply: bool,
    /// With "working": Claude goes on by itself, because something in the background is done. That is no new task.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub goes_on: bool,
    /// With a task: the person surely wrote it in the middle of a turn, and it helps the work along.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub steers: bool,
    /// With a task: another Claude or a program has sent it, and not the person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_typed: bool,
    /// True when `action` has just ended.
    #[serde(default)]
    pub action_done: bool,
    /// With `action_done`: what went wrong in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<Trouble>,
    /// With `trouble`: how many tests or errors were left, if its output says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<u32>,
    /// With `action_done`: it ran tests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests: Option<TestRun>,
    /// What was done with a pull request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<PullNews>,
    /// With `action_done`: it changed no file, as far as its command says. Not set in doubt.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looks: bool,
    /// What Claude has just written to the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// With `said`: whether that shows that Claude guesses, or does not know something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doubt: Option<Doubt>,
    /// Why Claude thinks that its work is right, from its last message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
    /// What Claude wrote around the question that it ended its turn with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// With that question: two answers to choose from, in its own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Vec<String>>,
    /// News about the to-do list of Claude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub todo: Option<Todo>,
    /// What Claude itself says that it needs from the person, or that it needs nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip: Option<String>,
    /// What holds Claude up right now, in its own words. Empty: nothing does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocker: Option<String>,
    /// How it says that its work stands, after it was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<crate::Standing>,
    /// A short name for the task, from Claude itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_name: Option<String>,
    /// Whether it is in plan mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    pub started_at: Option<Time>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<TokenTotals>,
    /// Tokens that the main conversation holds right now, and how many fit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_size: Option<i64>,
    /// For a session that T3 Code has started: the ids of its computer and thread there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t3_environment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t3_thread: Option<String>,
    /// The thread there that started it as its agent, and the title of its own thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t3_parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t3_title: Option<String>,
    /// The only news in a report: its thread was settled or archived there, or brought back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// With `hidden`: it is archived or deleted. Then it does not even rest on the sofa.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,

    /// The kind of subagent, such as "Explore".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    /// The subagent has ended, and its questions with it.
    #[serde(default)]
    pub agent_done: bool,
    /// Markdown files that were read: the latest one, or all that the reporter knows.
    #[serde(default, deserialize_with = "json::optional_list", skip_serializing_if = "Option::is_none")]
    pub docs: Option<Vec<ReadDoc>>,
    /// At the end of a turn: the subagents that go on in the background. Any others have ended, even if nobody said so.
    #[serde(default, deserialize_with = "json::optional_list", skip_serializing_if = "Option::is_none")]
    pub running: Option<Vec<SubAgent>>,
    /// All commands that go on in the background. None: not known.
    #[serde(default, deserialize_with = "json::optional_list", skip_serializing_if = "Option::is_none")]
    pub jobs: Option<Vec<Job>>,
    /// One more of them, and the id of one that is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Job>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_done: Option<String>,
    /// With "working": the turn has ended, and Claude waits for these commands.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// Only when a whole state is repeated: everything that waits for the person.
    #[serde(default, deserialize_with = "json::optional_list", skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<Question>>,
    /// Only when a whole state is repeated: the subagents.
    #[serde(default, deserialize_with = "json::optional_list", skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<SubAgent>>,
    /// With `agent`: the same as if that agent was a session. Its title is its real name, and its folder its type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Box<SessionReport>>,
    /// Only in `own`: what must be true when it is done, in its own words or those of its prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dod: Option<String>,
}

impl SessionReport {
    /// Hooks run for seconds at most. A bigger step back means that the computer's clock was corrected.
    pub(crate) fn is_clock_change(at: Time, last: Time) -> bool {
        last - at > MINUTE
    }

    /// Whether this happened after that. A clock that was set back does not count.
    pub(crate) fn is_after(&self, last: Time) -> bool {
        self.sent_at > last || Self::is_clock_change(self.sent_at, last)
    }

    /// The end of a turn: its work is done, it asks the person, or an error stopped it. A quick goodbye can overtake it.
    pub fn is_end_of_turn(&self) -> bool {
        let waits = self.status == Some(SessionStatus::NeedsYou) && (self.reply || self.error.is_some());
        !self.ended && self.agent.as_ref().is_none_or(String::is_empty) && (waits || self.status == Some(SessionStatus::Finished) && !self.if_working)
    }

    /// What it says about its agent, as if that was a session.
    pub fn of_agent(&self) -> SessionReport {
        SessionReport {
            sent_at: self.sent_at,
            rank: self.rank,
            status: if self.agent_done { Some(SessionStatus::Finished) } else { self.status.or(Some(SessionStatus::Working)) },
            folder: self.agent_name.clone(),
            activity: self.activity.as_deref().map(|a| a.trim_start_matches("Subagent · ").to_owned()),
            action: self.action.clone(),
            action_done: self.action_done,
            call: self.call.clone(),
            trouble: self.trouble.clone(),
            tests: self.tests,
            looks: self.looks,
            ..SessionReport::default()
        }
    }

    /// An error has stopped it.
    pub fn fail(&mut self, why: String) {
        (self.status, self.activity, self.error) = (Some(SessionStatus::NeedsYou), Some(String::new()), Some(why));
    }

    pub fn is_own(&self) -> bool {
        self.agent.as_ref().is_none_or(String::is_empty)
    }

    /// The session itself stopped or asks, and only its agents were quicker to report. `own`: when it last said something itself.
    pub fn is_overtaken_by_agents(&self, own: Time) -> bool {
        self.is_own() && !self.if_working && self.sent_at > own && (matches!(self.status, Some(SessionStatus::Finished | SessionStatus::NeedsYou)) || self.status == Some(SessionStatus::Idle) && self.rank > 0)
    }

    /// Whether this was overtaken by a report that is already known.
    pub fn is_late_after(&self, last: Time, last_rank: i32) -> bool {
        let behind = last - self.sent_at;
        if self.happened_at.is_some() || Self::is_clock_change(self.sent_at, last) {
            return false;
        }
        if self.ended {
            return behind > 5 * SECOND; // Nothing comes after a goodbye.
        }
        if behind.abs() <= 50 && self.rank.max(last_rank) > 0 && self.rank != last_rank {
            return self.rank < last_rank;
        }
        behind > 0
    }
}
