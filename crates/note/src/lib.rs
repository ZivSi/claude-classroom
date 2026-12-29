//! A small window at the bottom right of the screen that says who waits for the person. It stays there, above all other windows, until the
//! question is answered, or until the person clicks it or its ×. For the app and for the helper of the plugin. Only on Windows: on other
//! systems this only keeps the list.

#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(any(windows, test))]
mod paint;
#[cfg(windows)]
mod window;

use classroom_core::{Session, SessionStatus, Time};
use classroom_scene::figure::FigureTheme;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// One session that waits.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub key: String,
    pub name: String,
    /// An error stopped it.
    pub failed: bool,
    /// What it asks, or the error.
    pub what: String,
    pub task: String,
    pub since: Time,
}

impl Note {
    /// None if it does not wait.
    pub fn of(session: &Session, now: Time) -> Option<Note> {
        let failed = match session.status_at(now) {
            SessionStatus::NeedsYou => false,
            SessionStatus::Failed => true,
            _ => return None,
        };
        let what = if failed { session.failure().unwrap_or_default() } else { &session.activity };
        Some(Note { key: session.key().into(), name: session.name().into(), failed, what: what.into(), task: session.task_in_short().into(), since: session.last_seen })
    }

    pub fn title(&self) -> String {
        format!("{} {}", self.name, if self.failed { "stopped" } else { "needs you" })
    }

    pub fn asks(&self) -> &str {
        if self.what.is_empty() { "Waits for your answer" } else { &self.what }
    }

    /// Tells one question from the next.
    fn question(&self) -> String {
        format!("{} {}", u8::from(self.failed), self.what)
    }
}

/// Many questions are answered by a rule at once. Nobody has to see those.
const SETTLE: Duration = Duration::from_millis(1500);

struct Entry {
    note: Note,
    at: Instant,
}

#[derive(Default)]
struct State {
    /// The one that waits longest is the first.
    all: Vec<Entry>,
    /// The question that the person has put away, by session.
    closed: BTreeMap<String, String>,
    file: Option<PathBuf>,
    theme: FigureTheme,
    /// The window of the thread that shows them, once it is there.
    #[cfg(windows)]
    window: isize,
    #[cfg(windows)]
    runs: bool,
}

impl State {
    fn is_closed(&self, note: &Note) -> bool {
        self.closed.get(&note.key) == Some(&note.question())
    }

    fn set(&mut self, notes: Vec<Note>) {
        self.all.retain(|e| notes.iter().any(|n| n.key == e.note.key));
        for note in notes {
            match self.all.iter_mut().find(|e| e.note.key == note.key) {
                Some(old) => {
                    let since = if old.note.question() == note.question() { old.note.since } else { note.since };
                    old.note = Note { since, ..note };
                }
                None => self.all.push(Entry { note, at: Instant::now() }),
            }
        }
        // Whoever was answered can ask the same again later.
        let before = self.closed.len();
        let waiting = &self.all;
        self.closed.retain(|key, question| waiting.iter().any(|e| e.note.key == *key && e.note.question() == *question));
        if self.closed.len() != before {
            self.save();
        }
    }

    fn save(&self) {
        if let Some(file) = &self.file {
            // Without it, they only come once more after the next start.
            let _ = if self.closed.is_empty() { std::fs::remove_file(file) } else { std::fs::write(file, serde_json::to_string(&self.closed).unwrap_or_default()) };
        }
    }

    /// Those to show now, and whether others will follow soon.
    #[cfg(any(windows, test))]
    fn due(&self, now: Instant) -> (Vec<Note>, bool) {
        let (due, later): (Vec<&Entry>, Vec<&Entry>) = self.all.iter().filter(|e| !self.is_closed(&e.note)).partition(|e| now.saturating_duration_since(e.at) >= SETTLE);
        (due.into_iter().map(|e| e.note.clone()).collect(), !later.is_empty())
    }
}

/// What the person clicked: a session, or None for all the others.
type Open = Box<dyn Fn(Option<&str>) + Send + Sync>;

struct Inner {
    state: Mutex<State>,
    open: Open,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close(&self, key: &str) {
        let mut state = self.lock();
        let Some(question) = state.all.iter().find(|e| e.note.key == key).map(|e| e.note.question()) else { return };
        if state.closed.insert(key.into(), question.clone()) != Some(question) {
            state.save();
        }
    }
}

pub struct Notes(Arc<Inner>);

impl Notes {
    /// Whether there is a window on this system.
    pub const WORK: bool = cfg!(windows);

    /// `file` remembers what was put away. `open` is called when the person clicks, and must return soon.
    pub fn new(file: Option<PathBuf>, open: Open) -> Notes {
        let closed = file.as_ref().and_then(|f| serde_json::from_slice(&std::fs::read(f).ok()?).ok()).unwrap_or_default();
        Notes(Arc::new(Inner { state: Mutex::new(State { file, closed, ..State::default() }), open }))
    }

    /// Everybody at the tables, whenever something may have changed.
    pub fn show(&self, sessions: &[Arc<Session>], theme: FigureTheme, now: Time) {
        let mut state = self.0.lock();
        state.theme = theme;
        state.set(sessions.iter().filter_map(|s| Note::of(s, now)).collect());
        self.update(state);
    }

    /// The person has seen this one.
    pub fn close(&self, key: &str) {
        self.0.close(key);
        self.update(self.0.lock());
    }

    /// Shows it again, because the click led to nothing.
    pub fn reopen(&self, key: &str) {
        let mut state = self.0.lock();
        if state.closed.remove(key).is_some() {
            state.save();
        }
        self.update(state);
    }

    #[cfg(windows)]
    fn update(&self, state: MutexGuard<'_, State>) {
        window::update(&self.0, state);
    }

    #[cfg(not(windows))]
    fn update(&self, _state: MutexGuard<'_, State>) {}
}

#[cfg(test)]
mod tests;
