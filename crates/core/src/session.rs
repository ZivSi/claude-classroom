use crate::plain_task;
use crate::text::{clean, len};
use crate::{json, time, Plan, Question, ReadDoc, SessionReport, SessionStatus, SubAgent, Time, TokenTotals, Trail, DAY, MINUTE, SECOND};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fmt::Write;
use std::sync::Arc;

/// Everything the hub knows about one session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    #[serde(deserialize_with = "json::or_default")]
    pub machine: String,
    #[serde(deserialize_with = "json::or_default")]
    pub session_id: String,
    #[serde(deserialize_with = "account_id")]
    pub account_id: String,
    #[serde(deserialize_with = "account_name")]
    pub account_name: String,
    pub status: SessionStatus,
    #[serde(deserialize_with = "json::or_default")]
    pub folder: String,
    /// Where Claude is now. It follows every "cd" and every worktree, while `folder` stays the project it was started in.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "String::is_empty")]
    pub cwd: String,
    #[serde(deserialize_with = "json::or_default")]
    pub task: String,
    /// What it was started for: the first prompt that the hub knows.
    #[serde(deserialize_with = "json::or_default")]
    pub goal: String,
    #[serde(deserialize_with = "json::or_default")]
    pub activity: String,
    /// The current or latest action. Use `action_at` to know whether to show it.
    #[serde(deserialize_with = "json::or_default")]
    pub action: String,
    /// Hub clock: when `action` first arrived.
    #[serde(with = "time::iso")]
    pub action_since: Time,
    pub action_done: bool,
    #[serde(deserialize_with = "json::or_default")]
    pub model: String,
    #[serde(with = "time::iso")]
    pub started_at: Time,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<TokenTotals>,
    /// Tokens that the main conversation holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<i64>,
    /// How many fit, or None if the reporter does not know.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_size: Option<i64>,
    /// For a session that T3 Code has started: the ids of its computer and thread there. See `t3_link`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t3_environment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t3_thread: Option<String>,
    /// The thread there whose agent it is, and the title of its own thread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t3_parent: Option<String>,
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "String::is_empty")]
    pub t3_title: String,
    /// Settled or archived there. Nobody sees it until it works again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// What the person calls it, or empty. The store keeps these names, also for sessions that are not here.
    #[serde(skip)]
    pub nickname: String,
    /// Hub clock: when the session first appeared. Decides its seat.
    #[serde(with = "time::iso")]
    pub first_seen: Time,
    /// Hub clock: when the last report arrived.
    #[serde(with = "time::iso")]
    pub last_seen: Time,
    /// Hub clock: the last heartbeat, or None if this session sends none.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    pub last_beat: Option<Time>,
    /// Hub clock: when it said goodbye.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Time>,
    /// Hub clock: when it completed its latest task, or None if it has not, or works on another one now.
    #[serde(with = "time::iso::option", skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<Time>,
    /// The person has seen that this task is done and sent the session to the sofa.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dismissed: bool,
    /// Reporter clock: `sent_at` of the last report applied.
    #[serde(with = "time::iso")]
    pub last_sent_at: Time,
    pub last_rank: i32,
    #[serde(with = "time::iso")]
    pub task_sent_at: Time,
    /// What waits for the person, oldest first.
    #[serde(deserialize_with = "json::list")]
    pub questions: Vec<Question>,
    /// Its subagents, including some that have just ended.
    #[serde(deserialize_with = "json::list")]
    pub agents: Vec<SubAgent>,
    /// Markdown files that it and its subagents have read, the latest first.
    #[serde(deserialize_with = "json::list")]
    pub docs: Vec<ReadDoc>,
    /// What Claude has just written, or empty.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "String::is_empty")]
    pub said: String,
    /// What Claude itself says that it needs from the person, since the latest prompt. Never made up here.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tip: String,
    /// How its steps went. See `insight`.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "Trail::is_empty")]
    pub trail: Trail,
    /// The steps of its way. See `plan`.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "Plan::is_empty")]
    pub plan: Plan,
}

const QUIET_AFTER: i64 = 15 * MINUTE;
const IDLE_AFTER: i64 = 30 * MINUTE;
const SHOW_ACTION_FOR: i64 = 4 * SECOND;
/// Several missed heartbeats: that computer is off, asleep or away from the network.
const LOST_AFTER: i64 = 2 * MINUTE;

const UNKNOWN_ACCOUNT: &str = "unknown";
const UNKNOWN_NAME: &str = "Unknown account";

fn account_id<'de, D: serde::Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(from)?.unwrap_or_else(|| UNKNOWN_ACCOUNT.into()))
}

fn account_name<'de, D: serde::Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(from)?.unwrap_or_else(|| UNKNOWN_NAME.into()))
}

impl Default for Session {
    fn default() -> Self {
        Session {
            machine: String::new(),
            session_id: String::new(),
            account_id: UNKNOWN_ACCOUNT.into(),
            account_name: UNKNOWN_NAME.into(),
            status: SessionStatus::Idle,
            folder: String::new(),
            cwd: String::new(),
            task: String::new(),
            goal: String::new(),
            activity: String::new(),
            action: String::new(),
            action_since: time::MIN,
            action_done: false,
            model: String::new(),
            started_at: time::MIN,
            tokens: None,
            context: None,
            context_size: None,
            t3_environment: None,
            t3_thread: None,
            t3_parent: None,
            t3_title: String::new(),
            hidden: false,
            nickname: String::new(),
            first_seen: time::MIN,
            last_seen: time::MIN,
            last_beat: None,
            ended_at: None,
            completed_at: None,
            dismissed: false,
            last_sent_at: time::MIN,
            last_rank: 0,
            task_sent_at: time::MIN,
            questions: Vec::new(),
            agents: Vec::new(),
            docs: Vec::new(),
            said: String::new(),
            tip: String::new(),
            trail: Trail::default(),
            plan: Plan::default(),
        }
    }
}

impl Session {
    /// How full the conversation is, from 0 to 1. Older versions of Claude Code do not tell how much fits.
    pub fn fullness(&self) -> Option<f64> {
        let used = self.context.filter(|used| *used > 0)?;
        let size = self.context_size.filter(|size| *size > 0).unwrap_or(if used > 200_000 { 1_000_000 } else { 200_000 });
        Some((used as f64 / size as f64).min(1.0))
    }

    /// The subagents that work right now, in the order in which they came.
    pub fn crew_at(&self, now: Time) -> Vec<&SubAgent> {
        self.crew(now).collect()
    }

    /// Like `crew_at`, without making a list.
    pub fn crew(&self, now: Time) -> impl Iterator<Item = &SubAgent> {
        let (gone, there) = (self.gone_since(now).is_some(), self.last_sent_at + (now - self.last_seen));
        self.agents.iter().filter(move |a| !gone && !a.done && !a.is_old_at(there))
    }

    /// Session ids are unique by themselves. A computer's name is not part of it, because that can change.
    pub fn key(&self) -> &str {
        &self.session_id
    }

    /// What to call it: the name that the person gave it, or that of its project. Agents share the project, but each has its own task.
    pub fn name(&self) -> &str {
        if !self.nickname.is_empty() {
            &self.nickname
        } else if self.t3_parent.is_some() && !self.t3_title.is_empty() {
            &self.t3_title
        } else {
            self.project()
        }
    }

    /// Last part of the folder. Handles both kinds of slash, whatever the hub runs on.
    pub fn project(&self) -> &str {
        match self.folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next() {
            Some(name) if !name.is_empty() => name,
            _ => "session",
        }
    }

    /// The action for the speech bubble, or empty while Claude thinks. Many commands take only
    /// milliseconds, so each one stays long enough to be read.
    pub fn action_at(&self, now: Time) -> &str {
        if self.action_done && now - self.action_since > SHOW_ACTION_FOR { "" } else { &self.action }
    }

    /// The error that stopped it, until it goes on.
    pub fn failure(&self) -> Option<&str> {
        let last = self.questions.last().filter(|_| self.status == SessionStatus::NeedsYou)?;
        last.error.as_deref().filter(|e| !e.is_empty())
    }

    /// Claude ended its turn with a question. A new prompt answers it.
    pub fn waits_for_reply(&self) -> bool {
        self.status == SessionStatus::NeedsYou && self.questions.last().is_some_and(|q| q.reply)
    }

    /// Its task is done, and the person has not sent it to the sofa yet. Until then it stays at the table, also when it is closed.
    pub fn waits_to_be_seen(&self) -> bool {
        self.completed_at.is_some() && !self.dismissed && matches!(self.status, SessionStatus::Finished | SessionStatus::Idle)
    }

    /// Closed after an error, a question to the person or a task that is done. It waits instead of becoming a ghost.
    pub fn waits_closed(&self) -> bool {
        self.ended_at.is_some() && (self.failure().is_some() || self.waits_for_reply() || self.waits_to_be_seen())
    }

    /// The status to show, which also depends on how long ago the session was heard from.
    pub fn status_at(&self, now: Time) -> SessionStatus {
        match self.status {
            _ if self.waits_to_be_seen() && self.gone_since(now).is_some() => SessionStatus::Finished,
            _ if !self.waits_closed() && self.gone_since(now).is_some() => SessionStatus::Gone,
            SessionStatus::NeedsYou if self.failure().is_some() => SessionStatus::Failed,
            SessionStatus::Working if now - self.last_heard() > QUIET_AFTER => SessionStatus::Quiet,
            // Its agents go on. New versions of Claude Code say so themselves.
            SessionStatus::Finished if self.crew(now).next().is_some() => SessionStatus::Working,
            SessionStatus::Finished if !self.waits_to_be_seen() && now - self.last_seen > IDLE_AFTER => SessionStatus::Idle,
            status => status,
        }
    }

    /// Last sign of life of any kind.
    pub fn last_heard(&self) -> Time {
        self.last_beat.map_or(self.last_seen, |beat| beat.max(self.last_seen))
    }

    /// When it became a ghost, or None if it is not one. Silence only means something for sessions that send
    /// heartbeats: the others are silent whenever nothing happens.
    pub fn gone_since(&self, now: Time) -> Option<Time> {
        let lost = self.last_heard() + LOST_AFTER;
        self.ended_at.or((self.last_beat.is_some() && now > lost).then_some(lost))
    }

    /// Opens this session in T3 Code. None if it was not started there.
    pub fn t3_link(&self) -> Option<String> {
        let environment = self.t3_environment.as_deref().filter(|id| is_t3_id(id))?;
        let thread = self.t3_thread.as_deref().filter(|id| is_t3_id(id))?;
        let mut link = String::from("t3code://threads");
        for id in [environment, thread] {
            link.push('/');
            // The ids come from the network. Nothing in them may have a meaning in a link, not even a dot.
            for b in id.bytes() {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'~') {
                    link.push(char::from(b));
                } else {
                    let _ = write!(link, "%{b:02X}");
                }
            }
        }
        Some(link)
    }

    /// A file from another version can miss fields.
    pub(crate) fn without_gaps(mut self) -> Self {
        if self.goal.is_empty() {
            self.goal.clone_from(&self.task);
        }
        // From before these were made readable.
        for text in [&mut self.task, &mut self.goal] {
            if let Cow::Owned(plain) = plain_task(text) {
                *text = plain;
            }
        }
        self.docs = ReadDoc::after(&[], &self.docs).into_owned();
        self
    }

    /// Shows the latest open question.
    pub(crate) fn show_question(&mut self) {
        if let Some(asking) = self.questions.last() {
            set(&mut self.activity, &asking.activity, 200);
            set(&mut self.action, &asking.action, 60);
        }
    }

    /// For the picture only: other sessions work as its agents.
    pub(crate) fn lead(&mut self, team: &[Arc<Session>], now: Time) {
        // They are as new as the session itself, because each of them is watched on its own.
        let at = self.last_sent_at.saturating_add(365 * DAY);
        self.agents.extend(team.iter().map(|s| SubAgent { id: s.session_id.clone(), name: s.name().into(), at, done: false }));
        if matches!(self.status, SessionStatus::Finished | SessionStatus::Idle) || self.waits_for_reply() {
            self.status = SessionStatus::Working;
            self.questions = Vec::new();
            self.activity = if team.len() == 1 { "Waiting for 1 agent".into() } else { format!("Waiting for {} agents", team.len()) };
            (self.ended_at, self.completed_at, self.last_beat) = (None, None, None);
        }
        // What the team does is a sign of life of the session, too.
        let seen = team.iter().map(|s| s.last_seen).fold(self.last_seen, Time::max);
        // Both clocks go on together, because the times of its questions are read with them.
        self.last_sent_at = self.last_sent_at.saturating_add(seen - self.last_seen);
        self.last_seen = seen;
        for s in team.iter().filter(|s| s.status_at(now) == SessionStatus::NeedsYou) {
            self.status = SessionStatus::NeedsYou;
            let shown = |text: &String| Some(text.clone());
            self.questions.push(Question { agent: s.session_id.clone(), call: String::new(), at: s.last_sent_at, activity: shown(&s.activity), action: shown(&s.action), error: None, reply: false });
            self.show_question();
        }
    }

    /// Nobody works here any more.
    pub(crate) fn leave_work(&mut self) {
        self.activity = String::new();
        self.action = String::new();
        self.questions.retain(|q| q.error.is_some() || q.reply);
        self.show_question();
        self.agents = Vec::new();
    }

    /// Where Claude works now. An older reporter only tells the project.
    pub fn working_dir(&self) -> &str {
        if self.cwd.is_empty() { &self.folder } else { &self.cwd }
    }

    /// Merges a report that is news.
    pub(crate) fn update(&mut self, report: &SessionReport, at: Time, now: Time) {
        let was = self.status;
        let questions = if self.ended_at.is_none() { &self.questions[..] } else { &[] };
        let (next, mut open) = Question::after(Some(was), questions, report, at);
        let status = next.unwrap_or(was);
        // Others go on working: show the question that is still open instead.
        let still_waiting = status == SessionStatus::NeedsYou && report.status != Some(status) && !open.is_empty();
        self.status = status;
        self.machine = clean(&report.machine, 80);
        set(&mut self.account_id, &report.account_id, 200);
        set(&mut self.account_name, &report.account_name, 100);
        // The first folder names the project. Later ones follow every "cd" that Claude runs.
        if self.folder.is_empty() {
            set(&mut self.folder, &report.folder, 400);
        }
        set(&mut self.cwd, &report.cwd, 400);
        let task = report.task.as_deref().map(|t| plain_task(t).into_owned());
        set(&mut self.task, &task, 300);
        if self.goal.is_empty() {
            set(&mut self.goal, &task, 300);
        }
        if report.task.is_some() {
            self.task_sent_at = at;
            self.said.clear();
            self.tip.clear();
        }
        set(&mut self.said, &report.said, 240);
        set(&mut self.tip, &report.tip, 160);
        self.agents = clean_agents(&SubAgent::after(&self.agents, report, at));
        set(&mut self.model, &report.model, 80);
        self.started_at = report.started_at.unwrap_or(self.started_at);
        self.tokens = report.tokens.or(self.tokens);
        self.context = report.context.or(self.context);
        self.context_size = report.context_size.or(self.context_size);
        for (known, news) in [(&mut self.t3_environment, &report.t3_environment), (&mut self.t3_thread, &report.t3_thread), (&mut self.t3_parent, &report.t3_parent)] {
            if let Some(id) = news.as_ref().filter(|id| is_t3_id(id)) {
                *known = Some(id.clone());
            }
        }
        set(&mut self.t3_title, &report.t3_title, 200);
        // Whoever works is back, whatever T3 Code says about the thread.
        self.hidden &= report.status != Some(SessionStatus::Working) || report.agent.as_ref().is_some_and(|a| !a.is_empty());
        self.ended_at = None;
        let completed = self.completed_at;
        self.completed_at = match status {
            SessionStatus::Finished => self.completed_at.filter(|_| was == SessionStatus::Finished).or(Some(now)),
            SessionStatus::Idle => self.completed_at,
            _ => None,
        };
        self.dismissed &= self.completed_at.is_some() && self.completed_at == completed;
        // Heartbeats stopped, yet it lives: stop expecting them until the next one.
        self.last_beat = self.last_beat.filter(|beat| now - beat <= LOST_AFTER);
        self.last_seen = now;
        self.last_sent_at = at;
        self.last_rank = report.rank;

        let asked = open.last().filter(|_| still_waiting);
        set(&mut self.activity, asked.map_or(&report.activity, |q| &q.activity), 200);
        if let Some(action) = asked.and_then(|q| q.action.as_deref()) {
            self.action = clean(action, 60);
            self.action_done = false;
        } else if let Some(action) = report.action.as_deref().filter(|_| !still_waiting) {
            let action = clean(action, 60);
            // The end of an action that is already shown must not restart its display time.
            if !(report.action_done && !self.action_done && self.action == action) {
                self.action_since = now;
            }
            self.action = action;
            self.action_done = report.action_done;
        }
        open.drain(..open.len().saturating_sub(20));
        for error in open.iter_mut().filter_map(|q| q.error.as_mut()) {
            *error = clean(error, 300);
        }
        self.questions = open;
    }
}

/// Never shortened: a part of an id would open something else. Links take dots alone for a step back, even percent-encoded.
fn is_t3_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..") && len(id) <= 200 && !id.chars().any(char::is_control)
}

/// None means "unchanged".
fn set(field: &mut String, news: &Option<String>, max: usize) {
    if let Some(news) = news {
        *field = clean(news, max);
    }
}

pub(crate) fn clean_agents(agents: &[SubAgent]) -> Vec<SubAgent> {
    let named = agents.iter().filter(|a| !a.id.is_empty());
    let count = named.clone().count();
    named.skip(count.saturating_sub(200)).map(|a| SubAgent { id: clean(&a.id, 80), name: clean(&a.name, 60), ..*a }).collect()
}
