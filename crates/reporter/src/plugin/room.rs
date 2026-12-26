//! Who is in the room, for everybody who looks at the page.

use super::settings::folder;
use crate::files::write_file;
use crate::process;
use classroom_core::room_state::{RoomAct, RoomState};
use classroom_core::{links, local_doc, text, time, Session, SessionReport, SessionStore, SystemClock, Time};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wakes those who wait for news.
#[derive(Default)]
struct Bell {
    state: Mutex<Bells>,
    rung: Condvar,
}

#[derive(Default)]
struct Bells {
    /// Goes up with every change in the room.
    news: u64,
    /// The helper itself has something to do now.
    nudged: bool,
    /// A session has reported.
    heard: bool,
    /// Pages that are open.
    viewers: usize,
    stopping: bool,
}

/// What the pages were told last.
#[derive(Default)]
struct Told {
    news: u64,
    made: Option<Instant>,
    /// Goes up when somebody would see a difference. 0: there is no text yet.
    number: u64,
    /// What they would see.
    looks: u64,
    text: Arc<str>,
}

pub struct Room {
    store: SessionStore,
    folder: PathBuf,
    bell: Arc<Bell>,
    told: Mutex<Told>,
    theme: Mutex<String>,
    /// Something happened that is not in the file yet.
    unsaved: AtomicBool,
    /// A hash of what the file holds, and when it was compared last.
    saved: Mutex<(u64, Instant)>,
    opened: Mutex<Option<Instant>>,
    open: fn(&str) -> bool,
}

/// Sessions change by themselves as time passes, for example ghosts leave.
const LOOK_AGAIN: Duration = Duration::from_secs(4);
/// Heartbeats alone are not worth more than this.
const SAVE_EVERY: Duration = Duration::from_secs(60);
const MAX_VIEWERS: usize = 16;
const MAX_THEME: usize = 40;
/// Whatever the page does, it cannot open one window after the other.
const OPEN_EVERY: Duration = Duration::from_secs(1);

impl Room {
    pub fn load(state_dir: &Path) -> Room {
        let folder = folder(state_dir);
        let bell: Arc<Bell> = Arc::default();
        let store = SessionStore::new(Arc::new(SystemClock));
        let file = folder.join("sessions.json");
        if let Ok(bytes) = std::fs::read(&file) {
            if serde_json::from_slice::<serde::de::IgnoredAny>(&bytes).is_err() {
                let _ = std::fs::rename(&file, folder.join("sessions.json.damaged")); // The names in it may be worth something.
            }
            store.load(&String::from_utf8_lossy(&bytes));
        }
        let ring = bell.clone();
        store.on_changed(Box::new(move || {
            lock(&ring.state).news += 1;
            ring.rung.notify_all();
        }));
        let theme = std::fs::read_to_string(folder.join("theme")).map(|t| text::clean(&t, MAX_THEME)).unwrap_or_default();
        Room { store, folder, bell, told: Mutex::default(), theme: Mutex::new(theme), unsaved: AtomicBool::new(false), saved: Mutex::new((0, Instant::now())), opened: Mutex::default(), open: links::open_link }
    }

    pub fn is_clock_acceptable(&self, report: &SessionReport) -> bool {
        self.store.is_clock_acceptable(report)
    }

    pub fn apply(&self, report: &SessionReport) {
        if self.store.apply(report) && !report.beat {
            self.unsaved.store(true, Ordering::Relaxed);
            self.ring(|state| state.heard = true);
        }
    }

    pub fn act(&self, act: RoomAct) {
        match act {
            RoomAct::Open { key } => return self.open(&key),
            RoomAct::Dismiss { key } => self.store.dismiss(&key),
            RoomAct::Remove { key } => self.store.remove(&key),
            RoomAct::ClearSofa => self.store.clear_sofa(),
            RoomAct::Rename { key, name } if text::len(&key) <= 80 => self.store.rename(&key, &name),
            RoomAct::Rename { .. } => {}
            RoomAct::Theme { name } => {
                let name = text::clean(&name, MAX_THEME);
                let mut theme = lock(&self.theme);
                let _ = write_file(&self.folder.join("theme"), &name, true); // Otherwise it holds until the helper ends.
                *theme = name;
                drop(theme);
                self.ring(|state| state.news += 1);
            }
        }
        // What a person did is never done again by itself.
        self.unsaved.store(true, Ordering::Relaxed);
        let _ = self.save(false); // Tried again soon.
    }

    fn find(&self, key: &str) -> Option<Arc<Session>> {
        let look = self.store.look();
        [look.tables, look.sofa, look.helpers].into_iter().flatten().find(|s| s.key() == key)
    }

    /// The text of a file that Claude has read, by its place in the list of its session. A path never comes from the page.
    pub fn doc(&self, key: &str, number: usize) -> Option<String> {
        let session = self.find(key).filter(|s| s.machine == process::machine_name())?;
        session.docs.get(number).map(|doc| local_doc::read(&doc.path))
    }

    /// Only the link that we make for a session that we know. Nothing of the request gets into it.
    fn open(&self, key: &str) {
        let Some(link) = self.find(key).and_then(|s| s.t3_link()) else { return };
        let mut opened = lock(&self.opened);
        if opened.is_none_or(|at| at.elapsed() >= OPEN_EVERY) {
            *opened = Some(Instant::now());
            (self.open)(&link);
        }
    }

    /// Writes the sessions to the disk if there is news. `all`: also if it is only that somebody is still there.
    pub fn save(&self, all: bool) -> io::Result<()> {
        // One at a time: they would share the temporary file.
        let mut saved = lock(&self.saved);
        if !self.unsaved.swap(false, Ordering::Relaxed) && !all && (saved.1.elapsed() < SAVE_EVERY || self.store.sizes().0 == 0) {
            return Ok(());
        }
        let json = self.store.save();
        // It begins with the time of saving, which alone is no news.
        let mut hasher = DefaultHasher::new();
        json.find(',').and_then(|at| json.get(at..)).unwrap_or(&json).hash(&mut hasher);
        let hash = hasher.finish();
        saved.1 = Instant::now();
        if hash != saved.0 {
            write_file(&self.folder.join("sessions.json"), &json, true).inspect_err(|_| self.unsaved.store(true, Ordering::Relaxed))?;
            saved.0 = hash;
        }
        Ok(())
    }

    /// The whole room as JSON, with a number that changes when the text does.
    pub fn latest(&self) -> (u64, Arc<str>) {
        let mut told = lock(&self.told);
        let news = lock(&self.bell.state).news;
        if told.number == 0 || told.news != news || told.made.is_none_or(|at| at.elapsed() >= LOOK_AGAIN) {
            let theme = lock(&self.theme).clone();
            let mut state = RoomState::new(&self.store.look(), self.store.table_order(), theme);
            // Always the newest, for whoever comes now: with old heartbeats, everybody would be a ghost to them.
            told.text = serde_json::to_string(&state).unwrap_or_default().into();
            let looks = looks(&mut state, time::now());
            if told.number == 0 || told.looks != looks {
                told.looks = looks;
                told.number += 1;
            }
            (told.news, told.made) = (news, Some(Instant::now()));
        }
        (told.number, told.text.clone())
    }

    fn ring(&self, change: impl FnOnce(&mut Bells)) {
        change(&mut lock(&self.bell.state));
        self.bell.rung.notify_all();
    }

    /// The helper shall look at everything now.
    pub fn nudge(&self) {
        self.ring(|state| state.nudged = true);
    }

    pub fn stop(&self) {
        self.ring(|state| state.stopping = true);
    }

    pub fn is_stopping(&self) -> bool {
        lock(&self.bell.state).stopping
    }

    /// Waits that long, or until the helper ends. Returns whether it goes on.
    pub fn sleep(&self, time: Duration) -> bool {
        let state = lock(&self.bell.state);
        let (state, _) = self.bell.rung.wait_timeout_while(state, time, |s| !s.stopping).unwrap_or_else(PoisonError::into_inner);
        !state.stopping
    }

    pub fn viewers(&self) -> usize {
        lock(&self.bell.state).viewers
    }

    /// None if too many pages are open. Counts until the result is dropped.
    pub fn enter(&self) -> Option<Viewer<'_>> {
        let mut state = lock(&self.bell.state);
        if state.viewers >= MAX_VIEWERS || state.stopping {
            return None;
        }
        state.viewers += 1;
        // What it sees must be right at once.
        state.nudged = true;
        drop(state);
        self.bell.rung.notify_all();
        Some(Viewer { room: self, seen: 0 })
    }

    /// Waits until the helper itself is needed. True if somebody woke it up. `any`: also by the report of a session.
    pub fn wait_for_nudge(&self, patience: Duration, any: bool) -> bool {
        let state = lock(&self.bell.state);
        let (mut state, _) = self.bell.rung.wait_timeout_while(state, patience, |s| !(s.nudged || any && s.heard)).unwrap_or_else(PoisonError::into_inner);
        let heard = std::mem::take(&mut state.heard) && any;
        std::mem::take(&mut state.nudged) || heard
    }
}

/// A number for all that the page shows. Another heartbeat alone does not change it, but what time does to a session does: it is lost, or has
/// become quiet, or an agent has been silent for too long.
fn looks(state: &mut RoomState, now: Time) -> u64 {
    let mut hasher = DefaultHasher::new();
    for s in state.tables.iter_mut().chain(&mut state.sofa).chain(&mut state.helpers) {
        (s.status_at(now) as u8, s.gone_since(now).is_some(), s.crew(now).count()).hash(&mut hasher);
        s.last_beat = s.last_beat.map(|_| s.first_seen);
    }
    serde_json::to_string(state).unwrap_or_default().hash(&mut hasher);
    hasher.finish()
}

/// An open page.
pub struct Viewer<'a> {
    room: &'a Room,
    seen: u64,
}

impl Viewer<'_> {
    /// Waits for a change in the room, but not for longer than it may take until time itself changes something.
    pub fn wait(&mut self) {
        let bell = &self.room.bell;
        let state = lock(&bell.state);
        let seen = self.seen;
        let (state, _) = bell.rung.wait_timeout_while(state, LOOK_AGAIN, |s| s.news == seen && !s.stopping).unwrap_or_else(PoisonError::into_inner);
        self.seen = state.news;
    }
}

impl Drop for Viewer<'_> {
    fn drop(&mut self) {
        let mut state = lock(&self.room.bell.state);
        state.viewers = state.viewers.saturating_sub(1);
        let is_last = state.viewers == 0;
        drop(state);
        if is_last {
            lock(&self.room.told).text = Arc::default(); // Not kept for nobody.
            lock(&self.room.told).number = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use classroom_core::{ReadDoc, SessionStatus};

    fn report(id: &str, status: SessionStatus) -> SessionReport {
        SessionReport { sent_at: time::now(), session_id: id.into(), status: Some(status), ..Default::default() }
    }

    fn state(room: &Room) -> RoomState {
        serde_json::from_str(&room.latest().1).unwrap()
    }

    #[test]
    fn remembers_names_dismissals_and_theme() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let room = Room::load(&dir);
        room.apply(&report("a", SessionStatus::Finished));
        room.apply(&report("b", SessionStatus::Working));
        room.act(RoomAct::Rename { key: "b".into(), name: "Rosie\n".into() });
        room.act(RoomAct::Rename { key: "x".repeat(81), name: "No".into() });
        room.act(RoomAct::Theme { name: "Pips".into() });
        room.act(RoomAct::Dismiss { key: "a".into() });
        drop(room);
        let room = Room::load(&dir);
        let now = state(&room);
        assert_eq!((1, 1, "Pips"), (now.tables.len(), now.sofa.len(), &*now.theme));
        assert_eq!(Some("Rosie"), now.names.get("b").map(|n| n.trim()));
        room.act(serde_json::from_str(r#"{"act":"clearSofa"}"#).unwrap());
        assert_eq!((1, 0), (state(&room).tables.len(), state(&room).sofa.len()));
        room.act(RoomAct::Remove { key: "b".into() });
        assert!(state(&room).tables.is_empty());
        std::fs::write(folder(&dir).join("sessions.json"), "{ half").unwrap();
        assert!(state(&Room::load(&dir)).sofa.is_empty());
        assert!(folder(&dir).join("sessions.json.damaged").exists());
    }

    #[test]
    fn opens_only_threads_of_known_sessions_and_not_all_the_time() {
        static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let temp = TempDir::new();
        let room = Room { open: |link| { lock(&OPENED).push(link.into()); true }, ..Room::load(Path::new(&temp.path(""))) };
        room.apply(&report("plain", SessionStatus::Working));
        room.apply(&SessionReport { t3_environment: Some("env".into()), t3_thread: Some("a/../b".into()), ..report("t3", SessionStatus::Working) });
        for key in ["plain", "other", "", "t3code://threads/env/x", "https://evil.example", "t3", "t3"] {
            room.act(RoomAct::Open { key: key.into() });
        }
        assert_eq!(vec!["t3code://threads/env/a%2F%2E%2E%2Fb"], *lock(&OPENED));
        *lock(&room.opened) = Instant::now().checked_sub(OPEN_EVERY);
        room.act(RoomAct::Open { key: "t3".into() });
        assert_eq!(2, lock(&OPENED).len());
    }

    #[test]
    fn time_alone_is_news_only_if_it_changes_somebody() {
        let start = time::now();
        let one = |beat: Option<Time>| Session { session_id: "a".into(), status: SessionStatus::Working, first_seen: start, last_seen: start, last_sent_at: start, last_beat: beat, ..Default::default() };
        let at = |s: Session, now| looks(&mut RoomState { tables: vec![s], ..Default::default() }, now);
        let (minute, hour) = (classroom_core::MINUTE, classroom_core::HOUR);
        assert_eq!(at(one(Some(start)), start), at(one(Some(start + minute)), start + minute), "one more heartbeat");
        assert_ne!(at(one(Some(start)), start), at(one(Some(start)), start + hour), "lost");
        assert_ne!(at(one(None), start), at(one(None), start + hour), "quiet");
        assert_eq!(at(one(None), start), at(one(None), start + minute));
    }

    #[test]
    fn a_heartbeat_reaches_those_who_come_later_and_nobody_else() {
        let temp = TempDir::new();
        let room = Room::load(Path::new(&temp.path("")));
        let start = report("a", SessionStatus::Working);
        room.apply(&start);
        let beat = || SessionReport { beat: true, happened_at: Some(start.sent_at), ..report("a", SessionStatus::Working) };
        room.apply(&beat());
        let first = room.latest();
        std::thread::sleep(Duration::from_millis(20));
        room.apply(&beat());
        let second = room.latest();
        assert_eq!(first.0, second.0);
        assert_ne!(first.1, second.1);
    }

    #[test]
    fn shows_only_documents_that_a_session_here_has_read() {
        let temp = TempDir::new();
        let path = temp.path("a b.md");
        std::fs::write(&path, "# Hello").unwrap();
        let room = Room::load(Path::new(&temp.path("")));
        let docs = vec![ReadDoc { path: path.clone(), at: time::now(), agent: String::new(), agent_name: String::new() }];
        room.apply(&SessionReport { machine: process::machine_name(), docs: Some(docs.clone()), ..report("here", SessionStatus::Working) });
        room.apply(&SessionReport { machine: "elsewhere".into(), docs: Some(docs), ..report("there", SessionStatus::Working) });
        assert_eq!(Some("# Hello"), room.doc("here", 0).as_deref());
        for (key, number) in [("here", 1), ("here", usize::MAX), ("there", 0), ("nobody", 0), ("", 0), (&*path, 0)] {
            assert_eq!(None, room.doc(key, number), "{key} {number}");
        }
    }

    #[test]
    fn numbers_change_only_with_the_text() {
        let temp = TempDir::new();
        let room = Room::load(Path::new(&temp.path("")));
        let first = room.latest().0;
        room.nudge();
        assert_eq!(first, room.latest().0);
        room.apply(&report("a", SessionStatus::Working));
        assert_eq!(first + 1, room.latest().0);
        assert!(room.wait_for_nudge(Duration::ZERO, false) && !room.wait_for_nudge(Duration::ZERO, true));
        room.apply(&report("b", SessionStatus::Working));
        assert!(room.wait_for_nudge(Duration::ZERO, true) && !room.wait_for_nudge(Duration::ZERO, true));
        let all: Vec<_> = (0..MAX_VIEWERS).map(|_| room.enter().unwrap()).collect();
        assert!(room.enter().is_none());
        drop(all);
        assert_eq!(0, room.viewers());
        room.stop();
        assert!(room.enter().is_none());
    }
}
