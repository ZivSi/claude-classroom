use crate::boost::is_boost;
use crate::plain_task::{plain_task, GO_ON};
use crate::plan::is_order;
use crate::task_name::{task_name, MAX_NAME};
use crate::text::{clean, len, short_number as short};
use crate::{json, time, Plan, PullRequest, Question, ReadDoc, SessionReport, SessionStatus, SubAgent, Time, TokenTotals, Trail, DAY, HOUR, MINUTE, SECOND};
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
    /// Hub clock: so long it counts as running tests. See `is_testing`.
    #[serde(with = "time::iso", skip_serializing_if = "is_never")]
    pub testing_until: Time,
    /// It may only look around and make a plan. See `is_planning`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plan_mode: bool,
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
    /// What it was asked by the way. Only in a `Look`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aside: Option<Aside>,
    /// The person has sent it to the sofa, which settles its thread. So it rests there although it is `hidden`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sent_off: bool,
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
    /// Since when nothing can come from it, because its computer or the helper does not answer. Only the page knows that.
    #[serde(skip)]
    pub cut_off: Option<Time>,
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
    /// Reporter clock: of the last report with a status that was not from an agent.
    #[serde(with = "time::iso", skip_serializing_if = "is_never")]
    pub own_sent_at: Time,
    #[serde(with = "time::iso")]
    pub task_sent_at: Time,
    /// What waits for the person, oldest first.
    #[serde(deserialize_with = "json::list")]
    pub questions: Vec<Question>,
    /// Its commands that go on in the background, and whether it has ended its turn to wait for them.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    pub jobs: Vec<crate::Job>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// Its own turn is over, and it only goes on when its agents or its workflow are done.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub for_others: bool,
    /// That is a workflow, which starts one agent after the other.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub for_workflow: bool,
    /// Its subagents, including some that have just ended.
    #[serde(deserialize_with = "json::list")]
    pub agents: Vec<SubAgent>,
    /// What those do, each like a session with the id of the agent, so that it has the same card. Its title is its real name, and its folder its type.
    /// They stand beside the sessions, for the page in `RoomState::aides` and in the file in `SavedSessions::aides`.
    #[serde(skip)]
    pub aides: Vec<Arc<Session>>,
    /// Only for one of those: what must be true when it is done, as it says itself or its prompt.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "String::is_empty")]
    pub dod: String,
    /// Markdown files that it and its subagents have read, the latest first.
    #[serde(deserialize_with = "json::list")]
    pub docs: Vec<ReadDoc>,
    /// What it wrote around the question that it waits with, or empty: the question alone does not say what it is about.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// Two answers to that question that the person can send with a click, or none.
    #[serde(deserialize_with = "json::list", skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<String>,
    /// What Claude has just written, or empty.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "String::is_empty")]
    pub said: String,
    /// The latest pull request that it has opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<PullRequest>,
    /// Why Claude thinks that its work is right, from its last message. See `proof`.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "String::is_empty")]
    pub proof: String,
    /// What it has not done with its work, as it says there. See `unchecked()`.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "String::is_empty")]
    pub unchecked: String,
    /// What Claude itself says that it needs from the person, since the latest prompt. Never made up here.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tip: String,
    /// The person has answered that one.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "std::ops::Not::not")]
    pub tip_answered: bool,
    /// What holds it up right now, in its own words, or empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub blocker: String,
    /// What it said when it was asked how its work stands. Use `standing()` to know whether that still counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<crate::Standing>,
    /// A short name that Claude itself has given to its task. See `task_name`.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "String::is_empty")]
    pub task_name: String,
    /// How its steps went. See `insight`.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "Trail::is_empty")]
    pub trail: Trail,
    /// What the teacher has seen. Use `worry()` to know whether it still counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worry: Option<crate::Worry>,
    /// A tip of the teacher for this work. Use `idea()` to know whether it still fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idea: Option<crate::Worry>,
    /// What the person would ask it, by their own rules. Use `nudge()` to know whether it still fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nudge: Option<crate::Nudge>,
    /// Whether its task is really done. Use `verdict()` to know whether it still counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<crate::Verdict>,
    /// The steps of its way. See `plan`.
    #[serde(deserialize_with = "json::or_default", skip_serializing_if = "Plan::is_empty")]
    pub plan: Plan,
}

const QUIET_AFTER: i64 = 15 * MINUTE;
const WAITS_FOR: i64 = 12 * HOUR;
const IDLE_AFTER: i64 = 30 * MINUTE;
const SHOW_ACTION_FOR: i64 = 4 * SECOND;
/// Whoever is cut off for so long is offline, and does not look as if it still worked.
pub const OFFLINE_AFTER: i64 = 3 * MINUTE;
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

fn is_never(at: &Time) -> bool {
    *at == time::MIN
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
            testing_until: time::MIN,
            plan_mode: false,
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
            aside: None,
            sent_off: false,
            nickname: String::new(),
            first_seen: time::MIN,
            last_seen: time::MIN,
            last_beat: None,
            cut_off: None,
            ended_at: None,
            completed_at: None,
            dismissed: false, tip_answered: false, about: String::new(), answers: Vec::new(),
            last_sent_at: time::MIN,
            last_rank: 0,
            own_sent_at: time::MIN,
            task_sent_at: time::MIN,
            questions: Vec::new(),
            jobs: Vec::new(),
            waits: false,
            agents: Vec::new(),
            aides: Vec::new(),
            for_others: false, for_workflow: false,
            dod: String::new(),
            docs: Vec::new(),
            said: String::new(),
            pull: None,
            proof: String::new(), unchecked: String::new(),
            tip: String::new(),
            blocker: String::new(),
            standing: None,
            task_name: String::new(),
            trail: Trail::default(),
            worry: None,
            idea: None,
            nudge: None,
            verdict: None,
            plan: Plan::default(),
        }
    }
}

/// A question by the way (`/btw`), which T3 Code answers in a side chat while the session goes on with its work.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Aside {
    pub question: String,
    /// Empty while there is none, or if only the side chat has it.
    pub answer: String,
    pub busy: bool,
}

impl Aside {
    /// So begins the thread of each side chat that was opened here.
    pub const THREAD: &'static str = "classroom-btw-";
    const BEFORE: &'static str = "By the way: ";
    const AFTER: &'static str = "\n\n(This is a side question. Answer it in at most two short lines, and change nothing.)";

    /// What Claude is told.
    pub fn prompt(question: &str) -> String {
        [Aside::BEFORE, question, Aside::AFTER].concat()
    }

    /// From the session of a side chat. T3 Code can put what happened before in front of the question.
    pub fn of(s: &Session, now: Time) -> Aside {
        let end = s.task.find(Aside::AFTER.trim_start()).unwrap_or(s.task.len());
        let asked = s.task.get(..end).and_then(|t| t.rfind(Aside::BEFORE).and_then(|at| t.get(at + Aside::BEFORE.len()..)));
        let busy = matches!(s.status_at(now), SessionStatus::Working | SessionStatus::Quiet);
        let answer = if busy { "" } else { s.failure().unwrap_or(&s.said) };
        Aside { question: asked.unwrap_or_default().trim().to_owned(), answer: answer.to_owned(), busy }
    }
}

/// For a bar with its parts, in words for people. The old chat is no part of it: that counts again at every step, and looks as if so much was used.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TokenUse {
    /// What is new: what it wrote and what it read.
    pub new: String,
    pub parts: [TokenPart; 2],
    /// The old chat that went along again and again, or empty.
    pub again: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TokenPart {
    pub name: &'static str,
    pub count: String,
    /// Of all, from 0 to 1.
    pub share: f64,
}

/// An answer to a question or tip of Claude's is seldom longer.
const ANSWER: usize = 80;

/// So much of what Claude wrote around a question.
pub const MAX_ABOUT: usize = 1200;
/// So long is an answer to click at most.
pub const MAX_ANSWER: usize = 60;

impl Session {
    /// How full the conversation is, from 0 to 1. Older versions of Claude Code do not tell how much fits.
    pub fn fullness(&self) -> Option<f64> {
        let used = self.context.filter(|used| *used > 0)?;
        let size = self.context_size.filter(|size| *size > 0).unwrap_or(if used > 200_000 { 1_000_000 } else { 200_000 });
        Some((used as f64 / size as f64).min(1.0))
    }

    /// The new tokens of its main conversation until now, and what they were. None while nobody has told.
    pub fn new_tokens(&self) -> Option<TokenUse> {
        let t = self.tokens.as_ref()?;
        let read = t.input.saturating_add(t.cache_write);
        let new = read.saturating_add(t.output);
        let part = |name, count: i64| TokenPart { name, count: short(count), share: count as f64 / new as f64 };
        let again = if t.cache_read > 0 { short(t.cache_read) } else { String::new() };
        (new > 0).then(|| TokenUse { new: short(new), parts: [part("Claude wrote", t.output), part("Claude read", read)], again })
    }

    /// The subagents that work right now, in the order in which they came.
    pub fn crew_at(&self, now: Time) -> Vec<&SubAgent> {
        self.crew(now).collect()
    }

    /// Like `crew_at`, without making a list.
    pub fn crew(&self, now: Time) -> impl Iterator<Item = &SubAgent> {
        let is_offline = self.is_offline(now);
        self.agents_at_work(now).filter(move |_| !is_offline)
    }

    /// Also those of whom nothing can be heard.
    fn agents_at_work(&self, now: Time) -> impl Iterator<Item = &SubAgent> {
        let (gone, there) = (self.gone_since(now).is_some(), self.last_sent_at + (now - self.last_seen));
        self.agents.iter().filter(move |a| !gone && !a.done && !a.is_old_at(there))
    }

    /// Session ids are unique by themselves. A computer's name is not part of it, because that can change.
    pub fn key(&self) -> &str {
        &self.session_id
    }

    /// What to call it: the name that the person gave it, that of its chat in T3 Code, or that of its project, which several can share.
    pub fn name(&self) -> &str {
        if !self.nickname.is_empty() {
            &self.nickname
        } else if !matches!(&*self.t3_title, "" | "New thread" | "Untitled thread") {
            &self.t3_title
        } else {
            self.project()
        }
    }

    /// Last part of the folder. Handles both kinds of slash, whatever the hub runs on.
    pub fn project(&self) -> &str {
        let mut parts = self.folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']);
        let last = parts.next().unwrap_or_default();
        // T3 Code makes ".../scratch/2026-12-27-new-logo-12345678" for a chat without a project. That code can also have no letter in it.
        let coded = last.rsplit_once('-').filter(|(_, code)| code.len() == 8 && code.bytes().all(|b| b.is_ascii_hexdigit()));
        let name = clean_name(coded.filter(|_| parts.clone().next() == Some("scratch")).map_or(last, |(rest, _)| rest));
        // T3 Code makes ".../worktrees/shop/t3code-1a2b3c4d" for work beside the project "shop".
        if name != last && matches!(name, "" | "t3code" | "t3") {
            if let (Some(project), Some("worktrees")) = (parts.next().filter(|p| !p.is_empty()), parts.next()) {
                return project;
            }
        }
        // Claude Code itself makes "shop/.claude/worktrees/new-door".
        let mut above = self.folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).skip(1);
        if let (Some("worktrees"), Some(".claude"), Some(project)) = (above.next(), above.next(), above.next().filter(|p| !p.is_empty())) {
            return project;
        }
        match name {
            "" if last.is_empty() => "session",
            "" => "New chat",
            _ => name,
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

    /// Its chat has a name, or another one.
    pub(crate) fn set_title(&mut self, title: &Option<String>) {
        set(&mut self.t3_title, title, 200);
    }

    /// The first name that Claude gave to its task stays.
    pub(crate) fn name_task(&mut self, name: &Option<String>) {
        if self.task_name.is_empty() {
            set(&mut self.task_name, name, MAX_NAME);
        }
    }

    /// The short name of its task, or empty. The name of its chat is one for the first task, but often stands above it already.
    pub fn task_title(&self) -> &str {
        let is_seen = self.nickname.is_empty() || self.task != self.goal || matches!(&*self.t3_title, "New thread" | "Untitled thread");
        if self.task_name.is_empty() && !is_seen { &self.t3_title } else { &self.task_name }
    }

    /// Its task in a few words, or else as the person wrote it.
    pub fn task_in_short(&self) -> &str {
        Some(self.task_title()).filter(|name| !name.is_empty()).unwrap_or(&self.task)
    }

    /// It only answers a question by the way.
    pub fn is_aside(&self) -> bool {
        self.t3_thread.as_deref().is_some_and(|thread| thread.starts_with(Aside::THREAD))
    }

    /// Nobody sees it: its thread was settled or archived in T3 Code itself.
    pub fn is_away(&self) -> bool {
        self.hidden && !self.sent_off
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
            SessionStatus::Working if self.is_offline(now) => SessionStatus::Quiet,
            // Whoever waits for a long download says nothing.
            SessionStatus::Working if now - self.last_heard() > if self.waits { WAITS_FOR } else { QUIET_AFTER } => SessionStatus::Quiet,
            // Its agents go on. New versions of Claude Code say so themselves.
            SessionStatus::Finished if self.agents_at_work(now).next().is_some() => if self.is_offline(now) { SessionStatus::Quiet } else { SessionStatus::Working },
            SessionStatus::Finished if !self.waits_to_be_seen() && now - self.last_seen > IDLE_AFTER => SessionStatus::Idle,
            status => status,
        }
    }

    /// Last sign of life of any kind.
    pub fn last_heard(&self) -> Time {
        self.last_beat.map_or(self.last_seen, |beat| beat.max(self.last_seen))
    }

    /// Nothing can come from it for some minutes now.
    pub fn is_offline(&self, now: Time) -> bool {
        self.cut_off.is_some_and(|at| now.saturating_sub(at) >= OFFLINE_AFTER)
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

    /// What was saved about it, with what it has reported since then.
    pub(crate) fn followed_by(self, news: &Session) -> Self {
        let mut now = news.clone();
        (now.first_seen, now.started_at) = (self.first_seen, self.started_at);
        now.docs = ReadDoc::after(&self.docs, &news.docs).into_owned();
        for (old, new) in [(self.folder, &mut now.folder), (self.goal, &mut now.goal)] {
            if !old.is_empty() {
                *new = old;
            }
        }
        if now.task.is_empty() && now.task_name.is_empty() {
            now.task_name = self.task_name;
        }
        for (old, new) in [(self.task, &mut now.task), (self.cwd, &mut now.cwd), (self.model, &mut now.model), (self.t3_title, &mut now.t3_title)] {
            if new.is_empty() {
                *new = old;
            }
        }
        if now.task_sent_at < self.task_sent_at {
            now.task_sent_at = self.task_sent_at;
            now.trail = self.trail;
            now.plan = self.plan;
            if now.tip.is_empty() {
                now.tip = self.tip;
            }
        }
        if now.account_id == UNKNOWN_ACCOUNT {
            (now.account_id, now.account_name) = (self.account_id, self.account_name);
        }
        now.tokens = now.tokens.or(self.tokens);
        now.context = now.context.or(self.context);
        now.context_size = now.context_size.or(self.context_size);
        now.t3_environment = now.t3_environment.or(self.t3_environment);
        now.t3_thread = now.t3_thread.or(self.t3_thread);
        now.t3_parent = now.t3_parent.or(self.t3_parent);
        now
    }

    /// Nothing waits for the person any more.
    pub(crate) fn go_on(&mut self, now: Time) {
        self.status = SessionStatus::Working;
        self.waits = false;
        self.activity = "Thinking".into();
        if self.for_others {
            self.action.clear();
            self.count_agents(now);
        }
        self.action_done = true;
        self.action_since = now;
    }

    /// While it waits for others: for how many.
    pub(crate) fn count_agents(&mut self, now: Time) {
        if self.for_others && self.status == SessionStatus::Working {
            self.activity = if self.for_workflow { WORKFLOW.into() } else { waiting_for(self.agents_at_work(now).count()) };
        }
    }

    /// Its own turn is over, and only its agents go on: what it does then.
    pub fn waits_for_agents(&self, now: Time) -> Option<String> {
        let is_over = self.status == SessionStatus::Finished && self.status_at(now) == SessionStatus::Working;
        is_over.then(|| waiting_for(self.agents_at_work(now).count()))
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
            self.plan.reopen_end();
            self.questions = Vec::new();
            self.activity = waiting_for(team.len());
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
        (self.agents, self.aides) = (Vec::new(), Vec::new());
        (self.jobs, self.waits) = (Vec::new(), false);
    }

    /// Keeps what one of its agents does. Returns whether that was news.
    pub(crate) fn follow_agent(&mut self, report: &SessionReport, at: Time, now: Time) -> bool {
        let agents = &self.agents;
        let known = |id: &str| agents.iter().find(|a| a.id == id);
        self.aides.retain(|aide| known(&aide.session_id).is_some());
        let id = clean(report.agent.as_deref().unwrap_or_default(), 80);
        let works = known(&id).is_some_and(|a| !a.done);
        if known(&id).is_none() {
            // Nobody tells its end when somebody stops it.
            for aide in self.aides.iter_mut().filter(|a| a.status != SessionStatus::Finished && a.failure().is_none() && known(&a.session_id).is_some_and(|a| a.done)) {
                let aide = Arc::make_mut(aide);
                aide.status = SessionStatus::Idle;
                aide.leave_work();
            }
            return false;
        }
        let place = self.aides.iter().position(|a| a.session_id == id).unwrap_or_else(|| {
            if self.aides.len() >= 50 {
                self.aides.remove(self.aides.iter().position(|a| a.status != SessionStatus::Working).unwrap_or(0));
            }
            // The report of its start can come too late to count, and the next one may not say that it works.
            let status = if works { SessionStatus::Working } else { SessionStatus::default() };
            self.aides.push(Arc::new(Session { session_id: id, status, first_seen: now, started_at: report.sent_at, ..Session::default() }));
            self.aides.len() - 1
        });
        let Some(aide) = self.aides.get_mut(place).map(Arc::make_mut) else { return false };
        let own = report.own.as_deref().cloned().unwrap_or_else(|| report.of_agent());
        // Whatever else it says about others belongs to its Claude.
        let own = SessionReport { sent_at: report.sent_at, rank: report.rank, beat: false, happened_at: None, agent: None, agents: None, running: None, questions: None, jobs: None, job: None, own: None, ..own };
        if aide.task.is_empty() {
            set(&mut aide.task, &own.task.as_deref().map(|t| plain_task(t).into_owned()), 300);
        }
        // Each step tells its task again, but it has only this one.
        let mut own = SessionReport { task: None, ..own };
        if own.is_late_after(aide.last_sent_at, aide.last_rank) {
            for (known, news, most) in [(&mut aide.t3_title, &own.t3_title, 200), (&mut aide.dod, &own.dod, 240)] {
                if known.is_empty() {
                    set(known, news, most);
                }
            }
            own = SessionReport { sent_at: own.sent_at, todo: own.todo, ..SessionReport::default() };
        } else {
            aide.set_title(&own.t3_title);
            aide.update(&own, report.sent_at, now);
            aide.trail.follow(&own, "");
        }
        aide.plan.follow(&own, false, at);
        true
    }

    /// Where Claude works now. An older reporter only tells the project.
    pub fn working_dir(&self) -> &str {
        if self.cwd.is_empty() { &self.folder } else { &self.cwd }
    }

    /// Its own turn is over, and it only goes on when its agents or its workflow are done.
    pub fn waits_for_others(&self) -> bool {
        self.status == SessionStatus::Working && self.action.is_empty() && self.activity.starts_with("Waiting for ")
    }

    /// Merges a report that is news.
    pub(crate) fn update(&mut self, report: &SessionReport, at: Time, now: Time) {
        let was = self.status;
        let has_wish = was == SessionStatus::Working && !self.tip.is_empty();
        // Written in the middle of the work, it helps that along. Claude names its task anew if it has changed.
        let is_between = report.task.is_some() && report.steers && !self.task.is_empty() && self.status_at(now) == SessionStatus::Working && !self.waits_for_others();
        self.trail.goes_on = is_between;
        let was_asked = (has_wish || self.waits_for_reply()) && !self.task.is_empty();
        let questions = if self.ended_at.is_none() || report.status == Some(SessionStatus::Idle) { &self.questions[..] } else { &[] };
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
        let task = report.task.as_deref().map(|t| plain_task(t).into_owned()).filter(|t| t != GO_ON && !is_boost(t) && !self.is_hint(t) || self.task.is_empty());
        // "Yes, the blue one" is an answer. A longer text or an order is a new task: many turns end with "Shall I push it?".
        // But "Show 20 results" is what a tip asked for, in the middle of the work.
        // Whatever it offered itself is an answer in any case.
        let is_offered = |t: &str| self.answers.contains(&clean(t, MAX_ANSWER));
        let task = task.filter(|t| !is_between && !is_offered(t) && !(was_asked && len(t) <= ANSWER && (has_wish || !is_order(t))));
        set(&mut self.task, &task, 300);
        if task.is_some() {
            self.task_name.clear();
            // Another task, until it pushes something for this one.
            self.pull.iter_mut().for_each(|pull| pull.waits = false);
        }
        if self.goal.is_empty() {
            set(&mut self.goal, &task, 300);
        }
        if report.task.is_some() {
            self.task_sent_at = at;
            self.said.clear();
            self.proof.clear();
            self.tip.clear();
        }
        let most = if self.is_aside() { 1500 } else { 240 };
        set(&mut self.said, &report.said, most);
        // Whoever has finished anew has other reasons, or none.
        if report.status == Some(SessionStatus::Finished) && report.said.is_some() {
            self.proof.clear();
        }
        set(&mut self.proof, &report.proof, 320);
        self.note_unchecked();
        set(&mut self.dod, &report.dod, 240);
        if report.task_name.is_some() {
            set(&mut self.task_name, &report.task_name, MAX_NAME);
        } else if self.task_name.is_empty() {
            self.task_name = report.said.as_deref().and_then(task_name).unwrap_or_default();
        }
        let tip = std::mem::take(&mut self.tip);
        self.tip = report.tip.as_deref().map_or_else(|| tip.clone(), |news| clean(news, 160));
        // The same words after another prompt are a new wish.
        self.tip_answered &= self.tip == tip && report.task.is_none();
        if status != SessionStatus::NeedsYou || report.reply {
            self.about = report.about.as_deref().map(|about| crate::Ask::visible(crate::text::head(about, MAX_ABOUT))).unwrap_or_default();
            self.answers = report.answers.iter().flatten().take(2).map(|answer| clean(answer, MAX_ANSWER)).filter(|answer| !answer.is_empty()).collect();
        }
        // Its next words say nothing about it: then it is over.
        let only_asks = status == SessionStatus::NeedsYou && open.last().is_some_and(|q| q.error.is_none() && !q.reply);
        if report.said.is_some() || report.task.is_some() || status != SessionStatus::Working && !only_asks {
            self.blocker.clear();
        }
        if report.task.is_some() || status != SessionStatus::Working {
            self.standing = None;
        }
        if let Some(news) = &report.standing {
            self.standing = Some(crate::Standing { words: clean(&news.words, 120), at: now, ..news.clone() });
        }
        set(&mut self.blocker, &report.blocker, 120);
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
        self.set_title(&report.t3_title);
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
        self.sent_off &= self.dismissed;
        // Heartbeats stopped, yet it lives: stop expecting them until the next one.
        self.last_beat = self.last_beat.filter(|beat| now - beat <= LOST_AFTER);
        self.last_seen = now;
        self.last_sent_at = at;
        self.last_rank = report.rank;
        if report.is_own() && report.status.is_some() {
            self.own_sent_at = at;
            self.waits = report.waits && status == SessionStatus::Working;
            let is_empty = report.action.as_ref().is_none_or(String::is_empty);
            self.for_others = report.status == Some(SessionStatus::Working) && is_empty && !report.waits && report.activity.as_ref().is_some_and(|a| a.starts_with("Waiting for "));
            self.for_workflow = self.for_others && report.activity.as_deref() == Some(WORKFLOW);
        }
        if report.is_own() {
            self.jobs = crate::Job::after(&self.jobs, report, now);
        }

        let asked = open.last().filter(|_| still_waiting);
        let shown = open.last().filter(|_| status == SessionStatus::NeedsYou);
        // What an agent does stands on its own card, and its Claude may do something else, or wait for it.
        let is_own = report.is_own() || report.status != Some(SessionStatus::Working);
        set(&mut self.activity, shown.map_or(if is_own { &report.activity } else { &None }, |q| &q.activity), 200);
        if let Some(action) = asked.and_then(|q| q.action.as_deref()) {
            self.action = clean(action, 60);
            self.action_done = false;
        } else if let Some(action) = report.action.as_deref().filter(|_| !still_waiting && is_own) {
            let action = clean(action, 60);
            // The end of an action that is already shown must not restart its display time.
            if !(report.action_done && !self.action_done && self.action == action) {
                self.action_since = now;
            }
            self.action = action;
            self.action_done = report.action_done;
        }
        // Its own turn was over, so it can only wait for that agent.
        let has_stopped = was == SessionStatus::Finished || was == SessionStatus::Idle && !is_never(&self.own_sent_at);
        if status == SessionStatus::Working && (was == SessionStatus::NeedsYou || has_stopped) && !report.is_own() {
            // The person has answered its agent, or that one has left. The question is no longer what it does.
            self.for_others |= has_stopped;
            self.go_on(now);
        }
        self.count_agents(now);
        if report.agent.as_ref().is_none_or(|a| a.is_empty()) {
            self.plan_mode = report.plan_mode.unwrap_or(self.plan_mode);
        }
        self.note_test(report.task.is_some(), report.action.is_some(), now);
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

/// What it does while a workflow goes on.
pub(crate) const WORKFLOW: &str = "Waiting for a workflow";

fn waiting_for(agents: usize) -> String {
    match agents {
        0 => "Thinking".into(), // They are done, and Claude hears of it now.
        1 => "Waiting for 1 agent".into(),
        count => format!("Waiting for {count} agents"),
    }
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

/// The name of a folder without the date and the code that programs put into it: T3 Code calls the folder of a chat without a project
/// "2026-12-27-fix-the-login-1a2b3c4d". Can be empty.
pub(crate) fn clean_name(folder: &str) -> &str {
    const AROUND: [char; 4] = ['-', '_', '.', ' '];
    let is_date = |part: &str| {
        let kinds = |c: char| if c.is_ascii_digit() { '0' } else { c };
        part.chars().map(kinds).eq("0000-00-00".chars()) && matches!(part.get(..2), Some("19" | "20"))
    };
    let is_code = |part: &str| {
        let is_hex = part.len() >= 7 && part.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) && part.bytes().any(|b| b.is_ascii_alphabetic());
        // The whole id of a chat, such as "thread1a2b...".
        let is_id = part.len() >= 24 && part.bytes().all(|b| b.is_ascii_alphanumeric()) && part.bytes().filter(u8::is_ascii_digit).count() >= 4;
        (is_hex || is_id) && part.bytes().any(|b| b.is_ascii_digit())
    };
    // "cafe2020" is a word with a number: a code goes to and fro. Only asked where nothing else would be left.
    let is_word = |part: &str| part.as_bytes().windows(2).filter(|two| matches!(two, [a, b] if a.is_ascii_digit() != b.is_ascii_digit())).count() < 2;
    let is_uuid = |part: &str| part.char_indices().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() });
    let mut name = folder;
    if let Some((rest, _)) = name.len().checked_sub(36).and_then(|at| name.split_at_checked(at)).filter(|(_, id)| is_uuid(id)) {
        name = rest.trim_end_matches(AROUND);
    }
    loop {
        let before = name;
        if let Some((_, rest)) = name.split_at_checked(10).filter(|(date, rest)| is_date(date) && (rest.is_empty() || rest.starts_with(AROUND))) {
            name = rest.trim_start_matches(AROUND);
        }
        let end = name.len().checked_sub(10).and_then(|at| name.split_at_checked(at));
        if let Some((rest, _)) = end.filter(|(rest, date)| is_date(date) && rest.ends_with(AROUND)) {
            name = rest;
        }
        let last = name.rfind(AROUND).map_or(0, |at| at + 1);
        if let Some((rest, _)) = name.split_at_checked(last).filter(|(_, code)| is_code(code) && !(*code == folder && is_word(code))) {
            name = rest;
        }
        name = name.trim_end_matches(AROUND);
        if name == before {
            return name;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_no_date_and_no_code() {
        let all = [
            ("/home/me/.t3/scratch/2026-12-27-fix-the-login-1a2b3c4d", "fix-the-login"),
            ("C:\\Users\\me\\.t3\\scratch\\2026-12-27-1a2b3c4d\\", "New chat"),
            ("/home/me/.t3/scratch/2026-12-27-fix-the-login-12345678", "fix-the-login"),
            ("/home/me/.t3/scratch/2026-12-27-12345678", "New chat"),
            ("/s/2026-12-27-logo-thread1b9d6bcdbbfd4b2d9b5dab8dfbbd4bed-0123abcd", "logo"),
            ("/home/me/.t3/worktrees/shop/t3code-1a2b3c4d", "shop"),
            ("/home/me/.t3/worktrees/shop/t3-1a2b3c4d", "shop"),
            ("/home/me/.t3/worktrees/shop/t3code-new-door", "t3code-new-door"),
            ("/home/me/.t3/worktrees/shop/t3-1b9d6bcd-bbfd-4b2d-9b5d-ab8dfbbd4bed", "shop"),
            ("/home/me/shop/.claude/worktrees/new-door", "shop"),
            ("C:\\shop\\.claude\\worktrees\\agent-a1b2c3d4", "shop"),
            ("/.claude/worktrees/new-door", "new-door"),
            ("/home/me/backup_2026-12-27", "backup"),
            ("/home/me/2026-12-27", "New chat"),
            ("/home/me/1a2b3c4d", "New chat"),
            ("/home/me/2026-12-27-cafe2020", "New chat"),
            // These are names.
            ("/home/me/shop", "shop"),
            ("/home/me/t3code", "t3code"),
            ("/home/me/api-v2", "api-v2"),
            ("/home/me/my-facade", "my-facade"),
            ("/home/me/cafe2020", "cafe2020"),
            ("/home/me/decade90", "decade90"),
            ("/home/me/advent-2026", "advent-2026"),
            ("/home/me/invoice-20261227", "invoice-20261227"),
            ("/home/me/größe-日本語-é", "größe-日本語-é"),
            ("/", "session"),
            ("", "session"),
        ];
        for (folder, name) in all {
            assert_eq!(name, Session { folder: folder.into(), ..Session::default() }.name(), "{folder}");
        }
        assert_eq!("2026-12-27", Session { folder: "/a".into(), nickname: "2026-12-27".into(), ..Session::default() }.name(), "the person chose that");
    }

    #[test]
    fn the_old_chat_is_no_new_token() {
        assert_eq!(None, Session::default().new_tokens());
        let tokens = Some(TokenTotals { input: 1000, output: 2500, cache_read: 1_200_000, cache_write: 500 });
        assert_eq!(("999.9K", "1M"), (&*short(999_949), &*short(999_950)));
        let used = Session { tokens, ..Session::default() }.new_tokens().unwrap();
        assert_eq!(("4K", "1.2M", "2.5K 1.5K"), (&*used.new, &*used.again, &*used.parts.each_ref().map(|p| p.count.as_str()).join(" ")));
        assert!((used.parts.iter().map(|p| p.share).sum::<f64>() - 1.0).abs() < 1e-9);
        assert_eq!(None, Session { tokens: Some(TokenTotals::default()), ..Session::default() }.new_tokens());
    }
}
