use crate::hidden::is_hidden;
use crate::listeners::Listeners;
use crate::{json, text, time, Clock, SessionStore, Time, SECOND};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::fmt::Write;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// A permission question that the person may answer in the app. Sent again and again while it waits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    /// Random, made by the reporter. The answer repeats it, so that no old answer fits a new question.
    pub id: String,
    #[serde(default = "time::never", with = "time::iso")]
    pub sent_at: Time,
    pub session_id: String,
    /// As in SessionReport.
    pub agent: String,
    /// As in SessionReport.
    pub call: String,
    pub tool: String,
    /// Everything that the tool would get.
    pub text: String,
    /// Reporter clock: when the question came up. `time::MIN` if not known.
    #[serde(default = "time::never", with = "time::iso")]
    pub asked_at: Time,
}

/// What the person chose, for exactly one question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    #[serde(default, deserialize_with = "json::or_default")]
    pub id: String,
    #[serde(default)]
    pub allow: bool,
}

impl Ask {
    /// Longer ones can only be answered at the computer: nobody should allow what they cannot see in full.
    /// In UTF-16 units, see `text::len`.
    pub const MAX_TEXT: usize = 20_000;
    pub const PATH: &'static str = "/ask";

    /// The input of a tool (JSON as it came) as text, or None if it is too long or not understood. Everything is in it,
    /// also what the terminal does not show.
    pub fn describe(input: &str) -> Option<String> {
        let mut result = String::new();
        if input.trim_start().starts_with('{') {
            let Fields(mut fields) = serde_json::from_str(input).ok()?;
            // The command itself comes first.
            fields.sort_by_key(|(name, _)| name != "command");
            for (name, value) in fields {
                if !result.is_empty() {
                    result.push_str("\n\n");
                }
                if name != "command" {
                    result.push_str(&name);
                    result.push_str(": ");
                }
                if value.get().starts_with('"') {
                    result.push_str(&serde_json::from_str::<String>(value.get()).ok()?);
                } else {
                    result.push_str(value.get());
                }
            }
        } else {
            result.push_str(serde_json::from_str::<&RawValue>(input).ok()?.get());
        }
        (text::len(&result) <= Self::MAX_TEXT).then_some(result)
    }

    /// Shows characters that could hide or reorder something, instead of obeying them.
    pub fn visible(text: &str) -> String {
        let mut result = String::with_capacity(text.len());
        let mut rest = text.chars().peekable();
        while let Some(c) = rest.next() {
            if c == '\r' && rest.peek() == Some(&'\n') {
                continue;
            }
            if is_hidden(c) {
                let _ = write!(result, "[U+{:04X}]", u32::from(c));
            } else {
                result.push(c);
            }
        }
        result
    }
}

/// The fields of a JSON object in their order. All of them, even if a name comes twice.
struct Fields<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Fields<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Reader;
        impl<'de> serde::de::Visitor<'de> for Reader {
            type Value = Fields<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Fields<'de>, A::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(Fields(fields))
            }
        }
        from.deserialize_map(Reader)
    }
}

/// The question and the report about it come from two processes, in any order.
const GRACE: i64 = 8 * SECOND;
const MAX: usize = 100;
/// The same command, started twice at once: both wait.
const TOGETHER: i64 = 800;

struct Entry {
    ask: Arc<Ask>,
    since: Time,
    last_asked: Time,
    allow: Option<bool>,
}

impl Entry {
    fn is_about(&self, ask: &Ask) -> bool {
        (&self.ask.session_id, &self.ask.agent, &self.ask.call) == (&ask.session_id, &ask.agent, &ask.call)
    }
}

/// The questions that wait for an answer in the app. Thread-safe.
pub struct AskDesk {
    store: Arc<SessionStore>,
    clock: Arc<dyn Clock>,
    /// Oldest first.
    entries: Mutex<Vec<Entry>>,
    /// Somebody answered something.
    news: Condvar,
    changed: Listeners<dyn Fn() + Send + Sync>,
}

fn find<'a>(entries: &'a mut [Entry], id: &str) -> Option<&'a mut Entry> {
    entries.iter_mut().find(|e| e.ask.id == id)
}

impl AskDesk {
    /// A reporter asks again at once after each wait. If it stays away, nobody waits any more.
    pub const WAIT: i64 = 20 * SECOND;
    pub const LOST_AFTER: i64 = 40 * SECOND;

    pub fn new(store: Arc<SessionStore>, clock: Arc<dyn Clock>) -> Self {
        AskDesk { store, clock, entries: Mutex::default(), news: Condvar::new(), changed: Listeners::default() }
    }

    /// Called on the caller's thread when a question comes or goes.
    pub fn on_changed(&self, listener: Box<dyn Fn() + Send + Sync>) {
        self.changed.add(listener);
    }

    /// Only without the lock.
    fn tell(&self) {
        self.changed.all().iter().for_each(|listener| listener());
    }

    fn entries(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_open(&self, entry: &Entry, now: Time) -> bool {
        now - entry.since < GRACE || self.store.is_waiting(&entry.ask.session_id, &entry.ask.agent, &entry.ask.call)
    }

    /// Blocks for up to `WAIT` for the person. The bool says whether to ask again. `stop` is asked about once per second
    /// whether nobody listens any more; then the result is `(None, false)`.
    pub fn receive(&self, ask: Ask, stop: &dyn Fn() -> bool) -> (Option<Answer>, bool) {
        let ask = Arc::new(ask);
        let answer = |allow| (Some(Answer { id: ask.id.clone(), allow }), true);
        let is_new;
        {
            let mut entries = self.entries();
            let now = self.clock.now();
            entries.retain(|e| now - e.last_asked <= Self::LOST_AFTER * 2);
            is_new = !entries.iter().any(|e| e.ask.id == ask.id);
            if is_new {
                // Claude tries the same once more after a refusal at the computer, which nobody told the one that asked before. An
                // answer to that one would get lost.
                entries.retain(|e| !(e.allow.is_none() && e.is_about(&ask) && ask.asked_at.saturating_sub(e.ask.asked_at) > TOGETHER));
                if entries.len() >= MAX {
                    return (None, false);
                }
                entries.push(Entry { ask: ask.clone(), since: now, last_asked: now, allow: None });
            }
            let Some(entry) = find(&mut entries, &ask.id) else { return (None, false) };
            entry.last_asked = now;
            if let Some(allow) = entry.allow {
                return answer(allow);
            }
            if !self.is_open(entry, now) {
                entries.retain(|e| e.ask.id != ask.id);
                return (None, false);
            }
        }
        if is_new {
            self.store.asked(&ask);
            self.tell();
        }
        let waits = |entries: &mut Vec<Entry>| find(entries, &ask.id).is_some_and(|e| e.allow.is_none());
        for _ in 0..Self::WAIT / SECOND {
            if stop() {
                return (None, false);
            }
            let waited = self.news.wait_timeout_while(self.entries(), Duration::from_secs(1), waits);
            let (mut entries, _) = waited.unwrap_or_else(PoisonError::into_inner);
            // Also looks whether somebody answered at the computer itself.
            let now = self.clock.now();
            if !find(&mut entries, &ask.id).is_some_and(|e| e.allow.is_none() && self.is_open(e, now)) {
                break;
            }
        }
        {
            let mut entries = self.entries();
            let now = self.clock.now();
            let Some(entry) = find(&mut entries, &ask.id) else { return (None, false) };
            entry.last_asked = now;
            if let Some(allow) = entry.allow {
                return answer(allow);
            }
            if self.is_open(entry, now) {
                return (None, true);
            }
            entries.retain(|e| e.ask.id != ask.id);
        }
        self.tell();
        (None, false)
    }

    /// What a session asks right now, oldest first.
    pub fn for_session(&self, session_id: &str) -> Vec<Arc<Ask>> {
        let entries = self.entries();
        let now = self.clock.now();
        let waits = |e: &&Entry| e.ask.session_id == session_id && e.allow.is_none() && now - e.last_asked < Self::LOST_AFTER && self.is_open(e, now);
        entries.iter().filter(waits).map(|e| e.ask.clone()).collect()
    }

    /// Returns false if nobody waits for it any more.
    pub fn answer(&self, id: &str, allow: bool) -> bool {
        let (ask, has_twin) = {
            let mut entries = self.entries();
            let now = self.clock.now();
            let waits = |e: &Entry| e.allow.is_none() && now - e.last_asked <= Self::LOST_AFTER;
            let Some(entry) = find(&mut entries, id).filter(|e| waits(e)) else { return false };
            entry.allow = Some(allow);
            let ask = entry.ask.clone();
            let has_twin = entries.iter().any(|e| waits(e) && e.is_about(&ask));
            (ask, has_twin)
        };
        self.news.notify_all();
        if !has_twin {
            self.store.answered(&ask.session_id, &ask.agent, &ask.call);
        }
        self.tell();
        true
    }
}
