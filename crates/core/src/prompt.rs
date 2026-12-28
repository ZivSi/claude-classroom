//! New prompts for sessions, written in the app. A computer that allows it asks for them all the time, and starts them itself.

use crate::listeners::Listeners;
use crate::{json, text, time, Clock, Time, MINUTE, SECOND};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// What a computer sends again and again while it is ready.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ready {
    /// Random and new each time. The answer repeats it, so that no old answer can start anything again.
    pub id: String,
    /// Random, the same as long as the program runs.
    pub reader: String,
    #[serde(default = "time::never", with = "time::iso")]
    pub sent_at: Time,
    /// The sessions that it can start again.
    #[serde(default, deserialize_with = "json::or_default")]
    pub sessions: Vec<String>,
    /// What became of the last prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<Outcome>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Of the prompt.
    pub id: String,
    /// For people to read. Empty if it was started.
    #[serde(default, deserialize_with = "json::or_default")]
    pub problem: String,
}

/// What the person wrote, for exactly one session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    /// Of the `Ready` that this answers.
    pub to: String,
    pub id: String,
    pub session_id: String,
    /// Empty with `settle` or `aside`, so that a reporter that does not know that yet starts nothing.
    pub text: String,
    /// Nothing to start: its thread in T3 Code is settled, because the person has sent it to the sofa.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settle: bool,
    /// A question by the way, also without a `text`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub aside: String,
}

impl Prompt {
    /// In UTF-16 units, see `text::len`.
    pub const MAX_TEXT: usize = 8_000;
    pub const PATH: &'static str = "/prompt";
    /// The most sessions that a `Ready` names.
    pub const MAX_SESSIONS: usize = 100;
}

/// What the card of a session shows about its last prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// On the way to its computer.
    Sending,
    /// Its computer has started it. It shows up at the table as soon as it works.
    Started,
    /// For people to read.
    Failed(String),
}

struct Entry {
    prompt: Prompt,
    since: Time,
    /// The computer has it. It is never handed out twice, because it would run twice.
    taken: Option<Time>,
    /// The program that has it.
    reader: String,
    progress: Progress,
}

struct Reader {
    /// Of its last message. Older ones are copies that somebody else sends.
    sent_at: Time,
    heard: Time,
    sessions: Vec<String>,
}

#[derive(Default)]
struct State {
    /// At most one for each session.
    entries: Vec<Entry>,
    readers: HashMap<String, Reader>,
}

/// The prompts on their way from the app to the computers. Thread-safe.
pub struct PromptDesk {
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
    news: Condvar,
    changed: Listeners<dyn Fn() + Send + Sync>,
}

const MAX_READERS: usize = 100;
const NOT_SETTLED: &str = "T3 Code did not settle its chat. Settle it there.";

/// Whether that was at most so long ago. Not if it is ahead: then the clock was set back, and nobody knows.
fn is_recent(at: Time, most: i64, now: Time) -> bool {
    (-MINUTE..=most).contains(&now.saturating_sub(at))
}

impl PromptDesk {
    /// Short, because a computer names its new sessions only when it asks again.
    pub const WAIT: i64 = 5 * SECOND;
    /// A computer that was silent for this long cannot be reached.
    pub const LOST_AFTER: i64 = 20 * SECOND;
    /// Starting a session can take a while.
    pub const PATIENCE: i64 = MINUTE;

    pub fn new(clock: Arc<dyn Clock>) -> Self {
        PromptDesk { clock, state: Mutex::default(), news: Condvar::new(), changed: Listeners::default() }
    }

    /// Called on the caller's thread when something changed that a card shows.
    pub fn on_changed(&self, listener: Box<dyn Fn() + Send + Sync>) {
        self.changed.add(listener);
    }

    /// Only without the lock.
    fn tell(&self) {
        self.changed.all().iter().for_each(|listener| listener());
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the computer of this session takes prompts for it right now.
    pub fn can_send(&self, session_id: &str) -> bool {
        let now = self.clock.now();
        let State { entries, readers } = &*self.state();
        // It does not ask while it starts a session. That can take longer than others may be silent.
        let is_busy = |reader: &str| {
            entries.iter().any(|e| e.reader == reader && e.progress == Progress::Sending && e.taken.is_some_and(|at| is_recent(at, Self::PATIENCE, now)))
        };
        readers.iter().any(|(id, r)| r.sessions.iter().any(|s| s == session_id) && (is_recent(r.heard, Self::LOST_AFTER - 1, now) || is_busy(id)))
    }

    /// False if there is nothing to send, it is too long, its computer cannot be reached, or the last one is still on the way.
    pub fn send(&self, session_id: &str, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() || text::len(text) > Prompt::MAX_TEXT || !self.can_send(session_id) || self.progress(session_id) == Some(Progress::Sending) {
            return false;
        }
        self.push(session_id, text, "", false);
        true
    }

    /// Settles its thread in T3 Code, if its computer can be reached. A card only tells if that went wrong.
    /// Returns whether it is on its way.
    pub fn settle(&self, session_id: &str) -> bool {
        let is_free = self.is_free(session_id);
        if is_free {
            self.push(session_id, "", "", true);
        }
        is_free
    }

    /// Asks it something by the way, while it goes on with its work.
    pub fn ask(&self, session_id: &str, question: &str) -> bool {
        let question = question.trim();
        let is_free = !question.is_empty() && text::len(question) <= Prompt::MAX_TEXT && self.is_free(session_id);
        if is_free {
            self.push(session_id, "", question, false);
        }
        is_free
    }

    fn is_free(&self, session_id: &str) -> bool {
        self.can_send(session_id) && self.last(session_id).is_none_or(|(_, progress)| progress != Progress::Sending)
    }

    fn push(&self, session_id: &str, text: &str, aside: &str, settle: bool) {
        let id = crate::envelope::hex(&crate::envelope::random_bytes::<16>());
        let prompt = Prompt { to: String::new(), id, session_id: session_id.into(), text: text.into(), settle, aside: aside.into() };
        {
            let mut state = self.state();
            state.entries.retain(|e| e.prompt.session_id != session_id);
            state.entries.push(Entry { prompt, since: self.clock.now(), taken: None, reader: String::new(), progress: Progress::Sending });
        }
        self.news.notify_all();
        self.tell();
    }

    /// Of the last prompt of this session. Looked at once in a while, because silence is an answer, too.
    pub fn progress(&self, session_id: &str) -> Option<Progress> {
        let (prompt, progress) = self.last(session_id)?;
        match progress {
            _ if !prompt.aside.is_empty() => None,
            Progress::Failed(_) if prompt.settle => Some(Progress::Failed(NOT_SETTLED.into())),
            progress => Some(progress).filter(|_| !prompt.settle),
        }
    }

    /// The same for the last question by the way.
    pub fn ask_progress(&self, session_id: &str) -> Option<Progress> {
        self.last(session_id).filter(|(prompt, _)| !prompt.aside.is_empty()).map(|(_, progress)| progress)
    }

    fn last(&self, session_id: &str) -> Option<(Prompt, Progress)> {
        let now = self.clock.now();
        let mut state = self.state();
        let entry = state.entries.iter_mut().find(|e| e.prompt.session_id == session_id)?;
        if entry.progress == Progress::Sending && !is_recent(entry.taken.unwrap_or(entry.since), Self::PATIENCE, now) {
            // Never handed out later: by then, the person has written it somewhere else.
            entry.progress = Progress::Failed(
                if entry.taken.is_some() { "Its computer did not say whether it worked." } else { "Its computer cannot be reached." }.into(),
            );
            entry.taken.get_or_insert(now);
        }
        Some((entry.prompt.clone(), entry.progress.clone()))
    }

    /// It works again, or the person has read what went wrong.
    pub fn forget(&self, session_id: &str) {
        self.state().entries.retain(|e| e.prompt.session_id != session_id || e.progress == Progress::Sending);
    }

    /// Blocks for up to `WAIT` for a prompt. `stop` is asked about once per second whether nobody listens any more.
    pub fn receive(&self, ready: Ready, stop: &dyn Fn() -> bool) -> Option<Prompt> {
        let mut changed = false;
        {
            let now = self.clock.now();
            let mut state = self.state();
            let State { entries, readers } = &mut *state;
            // Until then, an old copy of its messages has to be recognized.
            readers.retain(|_, r| is_recent(r.heard, 3 * crate::SessionStore::MAX_CLOCK_DIFFERENCE, now));
            if readers.get(&ready.reader).is_some_and(|r| ready.sent_at <= r.sent_at) {
                return None;
            }
            if readers.len() >= MAX_READERS && !readers.contains_key(&ready.reader) {
                return None;
            }
            if let Some(done) = &ready.done {
                if let Some(entry) = entries.iter_mut().find(|e| e.prompt.id == done.id && e.taken.is_some()) {
                    entry.progress = if done.problem.is_empty() { Progress::Started } else { Progress::Failed(text::head(&done.problem, 300).into()) };
                    changed = true;
                }
            }
            let sessions: Vec<String> = ready.sessions.into_iter().take(Prompt::MAX_SESSIONS).collect();
            let before = readers.insert(ready.reader.clone(), Reader { sent_at: ready.sent_at, heard: now, sessions });
            changed |= before.is_none_or(|b| now - b.heard >= Self::LOST_AFTER || Some(&b.sessions) != readers.get(&ready.reader).map(|r| &r.sessions));
        }
        if changed {
            self.tell();
        }
        for _ in 0..Self::WAIT / SECOND {
            if stop() {
                return None;
            }
            let mut state = self.state();
            let State { entries, readers } = &mut *state;
            // It has asked again in the meantime, so nobody reads this any more.
            let reader = readers.get(&ready.reader).filter(|r| r.sent_at == ready.sent_at)?;
            let now = self.clock.now();
            let next = entries.iter_mut().find(|e| e.taken.is_none() && is_recent(e.since, Self::PATIENCE, now) && reader.sessions.contains(&e.prompt.session_id));
            if let Some(entry) = next {
                (entry.taken, entry.reader) = (Some(now), ready.reader);
                return Some(Prompt { to: ready.id, ..entry.prompt.clone() });
            }
            drop(self.news.wait_timeout(state, Duration::from_secs(1)));
        }
        None
    }
}
