//! Who is in the room, for everybody who looks at the page.

use super::asked::{self, Asked, Way};
use super::changes;
use super::remote::{self, Remote};
use super::sync::{Really, Sync};
use crate::json::Json;
use super::settings::{folder, Settings};
use super::day::Day;
use super::agenda::{self, Agenda};
use super::answers::Answers;
use super::itself::{self, Itself};
use super::missing::{self, Place, Programs};
use super::repeats::Repeats;
use super::way;
use super::watch::{self, Checks};
use super::way_asks::{self, Asks, News, Stale};
use crate::guide::{self, Desk, Question};
use crate::files::{read_patiently, write_file, write_file_quickly};
use crate::{failures, hook_translator, local_files, log, plugin_t3, process, t3_api, t3_threads};
use classroom_core::room_state::{hash_without_beats, LookAt, RoomAct, RoomState};
use crate::t3_api::T3Api;
use classroom_core::links::{self, Opened};
use classroom_core::{duration, local_doc, text, time, Share, SystemClock, Time, Timeline, HOUR, MINUTE, SECOND};
use classroom_core::{Look, Rule, Session, SessionReport, SessionStatus, SessionStore};
use classroom_note::Notes;
use classroom_scene::figure::FigureTheme;
use serde_json::value::RawValue;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Many hooks can run at the same moment. A page gets their news together, so late at most. Not those of the Claude whose card is open.
const GATHER: Duration = Duration::from_millis(40);
/// Also when all of it is urgent. No screen shows more pictures than this in a second.
const AT_LEAST: Duration = Duration::from_millis(5);

/// What stands in for a session in the note that says that our thread is not in T3 Code.
const MISSING: &str = "classroom-missing";
const NOT_IN_LIST: &str = "It is not in the list of T3 Code.";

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
    /// Somebody waits, has finished or goes on, so the entry in T3 Code can need another name.
    named: bool,
    /// Goes up with news that no page may hear later than it can: somebody waits, has finished or goes on, or the person did something.
    urgent: u64,
    /// Pages that are open.
    viewers: usize,
    /// The folder with the sessions that the helper watches. Empty: it is not known, or the helper is about to end.
    watched: String,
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
    written: Written,
}

/// The sessions as JSON, by their places in memory. Mostly one of them has changed, so only that one is written again.
#[derive(Default)]
struct Written(HashMap<usize, Text>);

struct Text {
    /// Kept, so that no other session can come to the same place in memory, and nobody changes this one.
    _of: Arc<Session>,
    json: Box<RawValue>,
    /// Without its heartbeat.
    looks: u64,
}

impl Written {
    /// Those who left are forgotten.
    fn update(&mut self, look: &Look) {
        let mut before = std::mem::take(&mut self.0);
        for session in look.tables.iter().chain(&look.sofa).chain(&look.helpers).chain(look.aides()) {
            let place = Arc::as_ptr(session) as usize;
            let text = before.remove(&place).unwrap_or_else(|| {
                let json = serde_json::value::to_raw_value(&**session).unwrap_or_default();
                let mut hasher = DefaultHasher::new();
                hash_without_beats(json.get(), &mut hasher);
                Text { _of: session.clone(), json, looks: hasher.finish() }
            });
            self.0.insert(place, text);
        }
    }

    /// The whole room as JSON, and a number for all that the page shows. Another heartbeat alone does not change it, but what time does to a
    /// session does: it is lost, or has become quiet, or an agent has been silent for too long.
    fn room(&mut self, look: &Look, state: &RoomState<&Session>, now: Time) -> (Arc<str>, u64) {
        self.update(look);
        let of = |session: &Session| self.0.get(&(std::ptr::from_ref(session) as usize));
        let mut hasher = DefaultHasher::new();
        for s in look.tables.iter().chain(&look.sofa).chain(&look.helpers).chain(look.aides()) {
            (s.status_at(now) as u8, s.gone_since(now).is_some(), s.crew(now).count()).hash(&mut hasher);
        }
        serde_json::to_string(&state.with(|s| of(s).map(|text| text.looks))).unwrap_or_default().hash(&mut hasher);
        let json = serde_json::to_string(&state.with(|s| of(s).map(|text| &*text.json))).unwrap_or_default();
        (json.into(), hasher.finish())
    }
}

/// How words get to a Claude: as the next message, after a stop of what it does now, or in a side chat.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Say,
    Stop,
    Aside,
}

pub struct Room {
    /// Itself, for what goes on in threads of its own.
    me: Weak<Room>,
    /// The computers whose Claudes T3 Code tells about.
    remote: Remote,
    store: SessionStore,
    folder: PathBuf,
    bell: Arc<Bell>,
    told: Mutex<Told>,
    theme: Mutex<String>,
    /// Says on the screen who waits, if the person wants that.
    notes: Notes,
    wants_notes: AtomicBool,
    /// Advanced monitoring is on.
    monitoring: AtomicBool,
    no_suggestions: AtomicBool,
    /// T3 Code begins with its own page, and not here.
    no_start: AtomicBool,
    /// Without a sofa and jokes.
    serious: AtomicBool,
    /// Only without a sofa.
    no_sofa: AtomicBool,
    /// The cards have a button for the files that a Claude has changed.
    changed_files: AtomicBool,
    /// The rules of the person, and whether the classroom asks by them.
    pub way: way::Way,
    /// Who worked and who waited, and when that was saved last.
    timeline: Mutex<(Timeline, Instant)>,
    /// What the teacher knows about the last day, and which tips it has given.
    day: Mutex<Day>,
    /// What the page says about a problem, and whether it stays there.
    trouble: Mutex<(String, bool)>,
    /// Why our thread is not in T3 Code. Empty: it is, or T3 Code is only closed.
    missing: Mutex<String>,
    /// Something happened that is not in the file yet. `is_urgent`: more than the next step of somebody who works.
    unsaved: AtomicBool,
    is_urgent: Arc<AtomicBool>,
    /// A number for what the file holds, and when it was compared last.
    saved: Mutex<(u64, Instant)>,
    /// The link that was opened last, and when.
    opened: Mutex<Option<(String, Instant)>>,
    open: fn(&str) -> Opened,
    browse: fn(&str) -> Opened,
    /// The last one: whether what it does now is stopped first.
    say: fn(&str, &str, &str, bool) -> Result<(), String>,
    settle: fn(&Path, &str) -> Result<(), String>,
    unsettle: fn(&Path, &str) -> Result<(), String>,
    ask: fn(&Path, &str, &str, &str) -> Result<(), String>,
    /// Answers questions about the program itself.
    pub guide: Desk,
    /// The teacher looks at the work of the Claudes, if the person wants that.
    pub checks: Checks,
    /// It asks the Claudes what the person would ask, by their own rules, if the person wants that.
    pub asks: Asks,
    /// What the person is after: a file that grows with what they write, while the same switch is on.
    agenda: Agenda,
    /// What those on other computers say about their own work.
    itself: Itself,
    repeats: Repeats,
    /// What several Claudes needed and did not find.
    programs: Mutex<Programs>,
    sync: Sync,
    answers: Answers,
    /// What they wait for in T3 Code.
    asked: Asked,
    /// The person knows what the sofa means for a chat.
    knows_sofa: AtomicBool,
    /// One at a time: they share a key of T3 Code.
    uncovering: Arc<Turns>,
    /// Whom the page is to show, because the person has clicked a note.
    look_at: Mutex<Option<LookAt>>,
}

/// The last day and the tips that were given.
const DAY: &str = "day.json";
/// This file is there if the person wants no notes.
const NO_NOTES: &str = "no-notes";
/// This file is there once somebody was sent to the sofa.
const KNOWS_SOFA: &str = "knows-sofa";
/// This file is there while advanced monitoring is on.
pub const MONITORING: &str = "monitoring";
/// This file is there if the person wants no boosts.
const NO_SUGGESTIONS: &str = "no-suggestions";
/// This file is there if T3 Code is not to begin in the classroom.
const NO_START: &str = "no-start";
/// This file is there while serious mode is on.
const SERIOUS: &str = "serious";
/// This file is there if the person wants no sofa.
const NO_SOFA: &str = "no-sofa";
/// This file is there while the cards have a button for changed files.
const CHANGED_FILES: &str = "changed-files";
/// This file is there while the teacher checks on the Claudes. Without it, no model is ever asked by itself.
const WATCHES: &str = "teacher-checks";
/// So long a page that comes late still goes to whom the person has clicked on the screen: T3 Code may have to start first.
const LOOK_AT_FOR: Time = 2 * MINUTE;
/// Whoever has just opened a chat from here wants to see that chat, also if T3 Code had to start for it.
const WANTS_A_CHAT: Duration = Duration::from_secs(90);
/// The sessions at the last start, if the file with those of now is damaged. Names are given for good.
pub const COPY: &str = "sessions.json.before";
/// Sessions change by themselves as time passes, for example ghosts leave.
const LOOK_AGAIN: Duration = Duration::from_secs(4);
/// Steps are not worth more than this: the next report tells them anyway. A new status is saved at once.
const SAVE_EVERY: Duration = Duration::from_secs(20);
/// So often it looks whether time itself has changed somebody.
const SAVE_WITHOUT_NEWS_EVERY: Duration = Duration::from_secs(60);
/// Whoever ends the helper by force loses no more than this of the timeline.
const SAVE_TIMELINE_EVERY: Duration = Duration::from_secs(5 * 60);
const MAX_VIEWERS: usize = 16;
const MAX_THEME: usize = 40;
/// Whatever the page does, it cannot open one window after the other.
const OPEN_EVERY: Duration = Duration::from_secs(1);
/// A line that breaks says so within this time.
const INSIST: Duration = Duration::from_secs(4);

/// Lets a few pieces of work wait for each other. More than that are left out.
#[derive(Default)]
struct Turns {
    now: Mutex<plugin_t3::Tabs>,
    count: AtomicUsize,
}

impl Turns {
    const MOST: usize = 8;

    fn take(self: &Arc<Turns>) -> Option<Turn> {
        // Counted first: it is given back when it is dropped, also if it is one too many.
        let turn = Turn(self.clone());
        (self.count.fetch_add(1, Ordering::Relaxed) < Turns::MOST).then_some(turn)
    }
}

struct Turn(Arc<Turns>);

impl Turn {
    fn wait(&self) -> MutexGuard<'_, plugin_t3::Tabs> {
        lock(&self.0.now)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.count.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The line on the page takes less, but several boosts together can be longer.
const MAX_SAID: usize = classroom_core::Prompt::MAX_TEXT;
const NOT_SENT: &str = "T3 Code did not take it. Open the chat and write there.";
const NOT_REACHED: &str = "T3 Code cannot be reached there right now. Nothing was sent. Try again in a moment.";
const NOT_SURE: &str = "T3 Code does not answer. Send it once more: it cannot arrive twice.";
const NOT_SETTLED: &str = "It is on the sofa, but T3 Code did not settle its chat. Settle it there.";
/// The same without a sofa.
const NOT_SETTLED_EITHER: &str = "It is removed here, but T3 Code did not settle its chat. Settle it there.";
const NOT_BACK: &str = "It is back at its desk, but its chat is still settled in T3 Code. Un-settle it there.";
const GONE: &str = "This session is no longer here.";
const NOT_FROM_T3: &str = "This session was not started in T3 Code. Look for it in its own window.";
const TOO_FAST: &str = "That was too fast. Click again.";
const BEHIND: &str = "This chat is behind this page. Make the page smaller with the two arrows at the top right.";
const DELETED: &str = "This chat was deleted in T3 Code.";
const NOT_OPENED: &str = "T3 Code could not be opened. Close it, start it again and click once more.";
const NO_ADDRESS: &str = "Its address is not known. Open its chat instead.";
const NOT_BROWSED: &str = "It did not open. Copy the address into your browser.";

/// The last part of the folder of the whole project, also for a worktree of it.
fn project_name(folder: &str) -> String {
    let project = way::project_of(folder);
    project.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default().to_owned()
}

impl Room {
    /// `me`: the room itself, for the clicks on its notes.
    pub fn load(state_dir: &Path, me: Weak<Room>) -> Room {
        let folder = folder(state_dir);
        let bell: Arc<Bell> = Arc::default();
        let store = SessionStore::new(Arc::new(SystemClock));
        let (file, copy) = (folder.join("sessions.json"), folder.join(COPY));
        let bytes = read_patiently(&file);
        if !matches!(&bytes, Err(e) if e.kind() == io::ErrorKind::NotFound) {
            let mut text = bytes.map_or(String::new(), |bytes| String::from_utf8_lossy(&bytes).into_owned());
            if serde_json::from_str::<serde::de::IgnoredAny>(&text).is_ok() {
                // In one step: a full disk must not cost the copy of before.
                let _ = write_file_quickly(&copy, &text, true);
            } else {
                let _ = std::fs::rename(&file, folder.join("sessions.json.damaged"));
                text = std::fs::read_to_string(copy).unwrap_or(text);
            }
            store.load(&text);
        }
        let mut timeline = Timeline::new();
        if let Ok(bytes) = read_patiently(&folder.join("timeline.json")) {
            timeline.load(&String::from_utf8_lossy(&bytes), time::now());
        }
        let day = read_patiently(&folder.join(DAY)).map_or_else(|_| Day::default(), |bytes| Day::load(&String::from_utf8_lossy(&bytes)));
        let ring = bell.clone();
        store.on_changed(Box::new(move || {
            lock(&ring.state).news += 1;
            ring.rung.notify_all();
        }));
        let is_urgent: Arc<AtomicBool> = Arc::default();
        let (ring, urgent) = (bell.clone(), is_urgent.clone());
        store.on_status_changed(Box::new(move |_| {
            urgent.store(true, Ordering::Relaxed);
            let mut state = lock(&ring.state);
            state.named = true;
            state.urgent += 1;
            drop(state);
            ring.rung.notify_all();
        }));
        let theme = std::fs::read_to_string(folder.join("theme")).map(|t| text::clean(&t, MAX_THEME)).unwrap_or_default();
        let itself = me.clone();
        let notes = Notes::new(Some(folder.join("notes.json")), Box::new(move |key| {
            let (room, key) = (me.clone(), key.map(str::to_owned));
            let work = move || if let Some(room) = room.upgrade() { room.noticed(key.as_deref()) };
            let _ = std::thread::Builder::new().stack_size(512 * 1024).spawn(work);
        }));
        let wants_notes = AtomicBool::new(!folder.join(NO_NOTES).exists());
        let monitoring = AtomicBool::new(folder.join(MONITORING).exists());
        let knows_sofa = AtomicBool::new(folder.join(KNOWS_SOFA).exists());
        let no_suggestions = AtomicBool::new(folder.join(NO_SUGGESTIONS).exists());
        let no_start = AtomicBool::new(folder.join(NO_START).exists());
        let serious = AtomicBool::new(folder.join(SERIOUS).exists());
        let no_sofa = AtomicBool::new(folder.join(NO_SOFA).exists());
        let changed_files = AtomicBool::new(folder.join(CHANGED_FILES).exists());
        let checks = Checks::new(folder.join(WATCHES).exists());
        let way = way::Way::load(&folder);
        let agenda = Agenda::load(&folder, time::now());
        let room = Room {
            me: itself, remote: Remote::load(&folder), notes, wants_notes, monitoring, no_suggestions, no_start, serious, no_sofa, changed_files,
            store, folder, bell, told: Mutex::default(), theme: Mutex::new(theme), timeline: Mutex::new((timeline, Instant::now())), day: Mutex::new(day),
            trouble: Mutex::default(), missing: Mutex::default(), unsaved: AtomicBool::new(false), is_urgent,
            saved: Mutex::new((0, Instant::now())), opened: Mutex::default(), uncovering: Arc::default(), look_at: Mutex::default(),
            open: links::open_link_and_wait, browse: links::open_pull, say: plugin_t3::say, settle: plugin_t3::settle, unsettle: plugin_t3::unsettle, ask: plugin_t3::ask, guide: Desk::default(),
            asked: Asked::default(), knows_sofa, checks, asks: Asks::default(), agenda, way, itself: Itself::default(), repeats: Repeats::default(), sync: Sync::default(), answers: Answers::default(), programs: Mutex::default(),
        };
        room.asks.set_on(room.way.is_on());
        let look = room.store.look();
        for session in look.tables.iter().chain(&look.sofa).chain(&look.helpers) {
            room.asks.recall(session);
            lock(&room.programs).recall(session, &room.place(session), time::now());
        }
        room
    }

    pub fn is_clock_acceptable(&self, report: &SessionReport) -> bool {
        self.store.is_clock_acceptable(report)
    }

    pub fn apply(&self, report: &SessionReport) {
        let news = self.repeats.without(report);
        let is_news = self.store.apply(&news);
        let is_latest = || self.store.at_work(&text::clean(&report.session_id, 80)).is_some_and(|s| s.last_sent_at == report.sent_at);
        // Also with a heartbeat: the hook that wakes the helper finds nobody to tell the prompt.
        if is_news && self.asks.is_on() {
            if let Some(session) = self.store.at_work(&text::clean(&report.session_id, 80)) {
                if let Some(words) = self.asks.note(report, &session) {
                    self.agenda.hear(&words, &project_name(&session.folder), report.sent_at);
                }
            }
        }
        if is_news && !report.beat {
            let is_viewed = self.itself.is_viewed(&report.session_id);
            // Whoever looks at its card sees soon what that means.
            if (report.ended || is_latest()) && self.repeats.note(report) && is_viewed {
                self.ask_themselves();
            }
            if self.checks.is_on() {
                if let Some(session) = self.store.at_work(&text::clean(&report.session_id, 80)) {
                    let is_over = lock(&self.checks.watch).note(report, &session);
                    if is_over && session.has_to_stop(time::now()) {
                        self.store.set_worry(session.key(), None);
                    }
                }
            }
            if let Some(session) = self.store.at_work(&text::clean(&report.session_id, 80)).filter(|s| !s.is_aside()) {
                lock(&self.programs).note(report, &session, &self.place(&session));
            }
            self.tell_what_is_missing();
            self.unsaved.store(true, Ordering::Relaxed);
            if report.ended {
                self.is_urgent.store(true, Ordering::Relaxed);
            }
            self.ring(|state| {
                state.heard = true;
                state.named |= report.ended;
                state.urgent += u64::from(report.ended || is_viewed); // The person reads its card, so its steps wait for nobody.
            });
            self.show_notes();
        }
    }

    /// What waits to be read by a model.
    #[cfg(test)]
    pub fn heard_for_test(&self) -> Vec<String> {
        self.agenda.heard_for_test()
    }

    /// On whose computer it works.
    fn place(&self, session: &Session) -> Place {
        Place::of(session, session.t3_environment.as_deref().is_some_and(|id| self.remote.has(id)))
    }

    /// Puts the hint about a program on a card, or takes it away. No model is asked, so it needs no checks of the teacher.
    fn tell_what_is_missing(&self) {
        let mut programs = lock(&self.programs);
        for (key, hint) in programs.tend(&self.store.snapshot(), self.wants_tips(), time::now()) {
            if self.store.set_idea(&key, hint) {
                self.is_urgent.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Lets the teacher look at whoever is next, if it is time. Call this now and then.
    pub fn look_after(&self) {
        self.tell_what_is_missing();
        self.look_at_way();
        if !self.checks.is_on() {
            return;
        }
        for s in self.store.snapshot().iter().filter(|s| s.idea.as_ref().is_some_and(|idea| !idea.is_over && missing::program_of(idea).is_none())) {
            if (!self.wants_tips() || lock(&self.checks.watch).has_old_tip(s.key(), time::now())) && self.store.set_idea(s.key(), None) {
                self.ring(|state| state.news += 1);
            }
        }
        let Some(look) = self.checks.next(&self.store.snapshot(), self.wants_tips(), time::now()) else { return };
        let room = self.me.upgrade();
        let work = move || if let Some(room) = room { room.check(&look) };
        if std::thread::Builder::new().stack_size(1024 * 1024).spawn(work).is_err() {
            self.checks.is_over(Err("Try again later."));
        }
    }

    /// Looks whether the person has answered in T3 Code itself. Claude Code only tells when the tool has finished, and until then the room would
    /// say that somebody needs them. Only this computer is asked, and no Claude. Call this now and then.
    pub fn see_answers(&self) {
        let look = self.store.look();
        let waiting = look.tables.iter().chain(&look.helpers).filter(|s| s.t3_link().is_some() && self.far(s).is_none() && self.is_here(s));
        let Some(key) = self.answers.next(waiting.map(|s| &**s), time::now()) else { return };
        let room = self.me.upgrade();
        let work = move || if let Some(room) = room { room.see_answer(&key) };
        if std::thread::Builder::new().stack_size(1024 * 1024).spawn(work).is_err() {
            self.answers.is_over();
        }
    }

    /// Somebody waits for the person, who looks at the room and may answer in T3 Code at any moment.
    pub fn may_be_answered(&self) -> bool {
        self.viewers() > 0 && self.store.look().tables.iter().any(|s| s.status == SessionStatus::NeedsYou && self.ours(s))
    }

    fn see_answer(&self, key: &str) {
        // What goes wrong is told when the card asks for the same.
        if let Some(Ok((thread, way))) = self.find(key).and_then(|session| self.way(&session)) {
            let all = self.asked.pending(&thread, &way);
            if let Some(over) = all.ok().and_then(|all| self.answers.learn(key, all, time::now())) {
                self.store.answered_calls(key, &way.calls(&over.calls), over.until);
                self.is_urgent.store(true, Ordering::Relaxed);
                self.show_notes();
            }
        }
        self.answers.is_over();
    }

    /// The Claudes of this computer that T3 Code has started.
    fn ours(&self, s: &Session) -> bool {
        s.t3_link().is_some() && self.far(s).is_none() && self.is_here(s)
    }

    /// Corrects the status of those on this computer, if T3 Code keeps saying something else. Call this now and then.
    pub fn compare(&self) {
        if self.viewers() == 0 || self.is_stopping() || !self.store.snapshot().iter().any(|s| self.ours(s)) || !self.sync.begins(time::now()) {
            return;
        }
        let room = self.me.upgrade();
        let work = move || if let Some(room) = room { room.correct() };
        if std::thread::Builder::new().stack_size(1024 * 1024).spawn(work).is_err() {
            self.sync.is_over();
        }
    }

    fn correct(&self) {
        // Without T3 Code there is nothing to compare, and others say that already.
        if let Ok((api, shell)) = self.asked.here() {
            remote::tidy_up(&api, &shell);
            let mut sessions = self.store.snapshot();
            sessions.retain(|s| self.ours(s));
            for (session, thread, really) in self.sync.compare(&sessions, shell["threads"].as_array().map_or(&[], Vec::as_slice), time::now()) {
                let about = SessionReport { sent_at: time::now(), machine: session.machine.clone(), session_id: session.key().into(), ..Default::default() };
                let report = match really {
                    Really::Works => Some(SessionReport { status: Some(SessionStatus::Working), activity: Some("Thinking".into()), goes_on: true, ..about }),
                    Really::IsOver => remote::end_of(&api, thread).ok().flatten().and_then(|hook| {
                        let hook = hook.to_string();
                        let end = hook_translator::translate(&Json::parse(&hook).ok()?, about.sent_at, &about.machine, true)?;
                        Some(SessionReport { session_id: about.session_id, ..end })
                    }),
                };
                // It has said something itself meanwhile.
                let is_same = || self.store.at_work(session.key()).is_some_and(|s| s.last_sent_at == session.last_sent_at);
                if let Some(report) = report.filter(|_| is_same()) {
                    log(self.state_dir(), &format!("plugin: T3 Code knew better how a chat stands: {really:?}"));
                    self.apply(&report);
                    self.is_urgent.store(true, Ordering::Relaxed);
                    self.show_notes();
                }
            }
        }
        self.sync.is_over();
    }

    /// Asks a Claude how its work stands, if it is time. Call this now and then.
    pub fn ask_themselves(&self) {
        if !self.wants_to_know() {
            return;
        }
        let mut sessions = self.store.snapshot();
        // Without a task, its computer keeps all text for itself.
        sessions.retain(|s| s.t3_environment.as_deref().is_some_and(|there| self.remote.has(there)) || self.ours(s) && !s.task.is_empty());
        let Some(question) = self.itself.next(&sessions, time::now()) else { return };
        let unasked = question.clone();
        let room = self.me.upgrade();
        let work = move || if let Some(room) = room { room.ask_itself(&question) };
        if std::thread::Builder::new().stack_size(1024 * 1024).spawn(work).is_err() {
            self.itself.ends(&unasked, true, time::now());
        }
    }

    fn wants_to_know(&self) -> bool {
        self.monitoring.load(Ordering::Relaxed) && self.viewers() > 0 && !self.is_stopping()
    }

    fn ask_itself(&self, question: &itself::Question) {
        let is_wanted = || self.wants_to_know();
        let said = if self.remote.has(&question.environment) {
            self.remote.ask_itself(&question.environment, &question.thread, &question.text, &is_wanted)
        } else {
            self.asked.key().map_err(guide::Problem::Other).and_then(|api| remote::ask_itself(&api, &question.thread, &question.text, &is_wanted))
        };
        let went_well = !matches!(said, Err(guide::Problem::Other(_) | guide::Problem::Slow));
        match said {
            Ok(said) => {
                let news = self.store.at_work(&question.key).map(|s| itself::learn(question, &s, hook_translator::sort_out(&said), time::now()));
                news.iter().flatten().for_each(|report| self.apply(report));
            }
            // An older T3 Code cannot do that, and says so each time.
            Err(guide::Problem::Other(words)) if words != crate::t3_api::NO_SIDE_CHATS => log(self.state_dir(), &format!("plugin: a chat was not asked about its work: {words}")),
            Err(_) => {}
        }
        self.itself.ends(question, went_well, time::now());
    }

    /// Asks a Claude for a question by the rules of the person, or whether they have decided something for good. Call this now and then.
    fn look_at_way(&self) {
        if !self.asks.is_on() {
            return;
        }
        let (sessions, now) = (self.store.snapshot(), time::now());
        // That can look at the disk, so nobody waits for it meanwhile.
        let known: HashMap<&str, Vec<Rule>> = sessions.iter().map(|s| (&*s.folder, self.way.for_work(&s.folder))).collect();
        let rules = |folder: &str| known.get(folder).cloned().unwrap_or_default();
        for (key, stale) in self.asks.stale(&sessions, &rules, now) {
            let is_news = if stale == Stale::Forgotten { self.store.set_nudge(&key, None) } else { self.store.end_nudge(&key) };
            if is_news {
                self.ring(|state| state.news += 1);
            }
        }
        self.look_at_agenda(now);
        self.asks.refuses(self.never());
        self.asks.knows(self.agenda.told(&self.never()));
        let Some(ask) = self.asks.next(&sessions, &rules, self.around(), now) else { return };
        let room = self.me.upgrade();
        let work = move || if let Some(room) = room { room.ask_by_way(&ask) };
        if std::thread::Builder::new().stack_size(1024 * 1024).spawn(work).is_err() {
            self.asks.is_over(Err("Try again later."));
        }
    }

    /// Adds to the agenda of the person, or makes it shorter, if it is time.
    fn look_at_agenda(&self, now: Time) {
        let never = self.never();
        self.agenda.look(&never);
        let Some(ask) = self.agenda.next(&never, now).map(Arc::new) else { return };
        let (room, same) = (self.me.upgrade(), ask.clone());
        let work = move || if let Some(room) = room { room.ask_for_agenda(&same) };
        if std::thread::Builder::new().stack_size(1024 * 1024).spawn(work).is_err() {
            self.agenda.is_over(&ask, Err("Try again later."));
        }
    }

    fn ask_for_agenda(&self, ask: &agenda::Ask) {
        let is_wanted = || self.asks.is_on() && !self.is_stopping();
        let far = |text: &str, job: &guide::Job, is_wanted: &dyn Fn() -> bool| self.remote.answer(text, job, is_wanted);
        let said = self.agenda.desk.ask(self.state_dir(), &ask.text, &guide::WAY, &far, &is_wanted);
        let result = said.and_then(|said| if is_wanted() { self.agenda.learn(ask, &said, &self.never(), time::now()) } else { Ok(false) });
        self.agenda.is_over(ask, result);
    }

    /// What else can speak on a card.
    fn around(&self) -> way_asks::Around {
        way_asks::Around { boosts: self.wants_tips(), teacher: self.checks.is_on(), is_full: self.way.is_full() }
    }

    fn never(&self) -> Vec<String> {
        self.way.never().into_iter().map(|r| r.words).collect()
    }

    fn ask_by_way(&self, ask: &way_asks::Ask) {
        let is_wanted = || self.asks.is_on() && !self.is_stopping();
        let far = |text: &str, job: &guide::Job, is_wanted: &dyn Fn() -> bool| self.remote.answer(text, job, is_wanted);
        let said = self.asks.desk.ask(self.state_dir(), &ask.text, &guide::WAY, &far, &is_wanted);
        let result = said.and_then(|said| {
            let session = self.store.at_work(&ask.key).filter(|_| is_wanted());
            self.asks.refuses(self.never());
            let news = session.map(|s| self.asks.learn(ask, &said, &s, &self.way.for_work(&s.folder), self.around(), time::now())).transpose()?.flatten();
            Ok(match news {
                Some(News::Nudge(nudge)) if self.store.set_nudge(&ask.key, Some(nudge.clone())) => Some(News::Nudge(nudge)),
                Some(News::Offer(offer)) if self.way.offer(offer.clone()) => Some(News::Offer(offer)),
                _ => None,
            })
        });
        if matches!(result, Ok(Some(_))) {
            self.is_urgent.store(true, Ordering::Relaxed);
        }
        self.asks.is_over(result);
        // It was switched off in this very moment.
        if !self.asks.is_on() {
            self.store.set_nudge(&ask.key, None);
        }
        self.ring(|state| state.news += 1);
    }

    fn check(&self, look: &watch::Look) {
        let is_wanted = || self.checks.is_on() && !self.is_stopping();
        let far = |text: &str, job: &guide::Job, is_wanted: &dyn Fn() -> bool| self.remote.answer(text, job, is_wanted);
        let result = self.checks.desk.ask(self.state_dir(), &look.text, &guide::WATCH, &far, &is_wanted);
        let result = result.and_then(|said| {
            if look.is_end() {
                let verdict = watch::judge(look, &said)?.filter(|_| is_wanted());
                let found = verdict.as_ref().is_some_and(classroom_core::Verdict::is_missing);
                if verdict.is_some() && self.store.set_verdict(&look.key, verdict) {
                    self.is_urgent.store(true, Ordering::Relaxed);
                }
                return Ok(found);
            }
            let news = lock(&self.checks.watch).learn(look, &said)?.filter(|_| is_wanted());
            let found = matches!(news, Some(Some(_)));
            let is_worry = news.is_some_and(|worry| self.store.set_worry(&look.key, worry));
            // The person can have switched them off meanwhile.
            let idea = lock(&self.checks.watch).tip(look, &said, time::now()).filter(|_| is_wanted() && self.wants_tips());
            // One thing at a time: a question by the rules of the person stands there. The next look can say the same tip again.
            let has_nudge = || self.store.at_work(&look.key).is_some_and(|s| s.nudge(time::now()).is_some());
            let idea = idea.filter(|idea| idea.is_none() || !has_nudge());
            if idea.as_ref().is_some_and(|idea| idea.as_ref().is_some_and(|new| self.store.at_work(&look.key).is_some_and(|s| s.idea.as_ref().is_none_or(|old| old.say != new.say)))) {
                self.checks.has_tip();
            }
            let is_tip = idea.is_some_and(|idea| self.store.set_idea(&look.key, idea));
            if is_worry || is_tip {
                self.is_urgent.store(true, Ordering::Relaxed);
            }
            Ok(found)
        });
        self.checks.is_over(result);
        self.ring(|state| state.news += 1);
    }

    /// Tips of the teacher are suggestions, and stand on the card with the rest of the monitoring.
    fn wants_tips(&self) -> bool {
        self.monitoring.load(Ordering::Relaxed) && !self.no_suggestions.load(Ordering::Relaxed)
    }

    /// The person has done something about it. `is_fine`: nothing was wrong.
    fn forget_worry(&self, key: &str, is_fine: bool) {
        lock(&self.checks.watch).is_settled(key, is_fine, time::now());
        if self.store.end_worry(key) | self.store.end_verdict(key) | self.store.end_idea(key) {
            self.ring(|state| state.news += 1);
        }
    }

    /// Nothing of a forgotten rule stays, also not in the copy of the sessions: a question to a Claude has its words.
    fn forget_nudges(&self, rule: &str) {
        self.store.clear_nudges(Some(rule));
        let copy = self.folder.join(COPY);
        if !rule.is_empty() && std::fs::read_to_string(&copy).is_ok_and(|text| text.contains(rule)) {
            let _ = write_file(&copy, &self.store.save(), true).inspect_err(|e| log(self.state_dir(), &format!("plugin: the copy of the sessions could not be written: {e}")));
        }
    }

    /// Looks for rules in the project of this session. The page names only the session, and never a file.
    fn gather(&self, key: &str) -> Option<&'static str> {
        let Some(session) = self.find(key) else { return Some(GONE) };
        if !self.is_here(&session) {
            return Some("This project is on another computer.");
        }
        // Without a task, its computer keeps all text for itself.
        if session.task.is_empty() {
            return Some("This Claude has no task yet, or keeps its texts to itself.");
        }
        self.way.gather(&session.folder).err()
    }

    /// Call this whenever somebody may have begun or stopped to wait.
    /// `name`: the file that is there while it is on.
    fn switch(&self, what: &AtomicBool, name: &str, on: bool) {
        let file = self.folder.join(name);
        let done = if on { write_file(&file, "", true) } else { std::fs::remove_file(file) };
        if let Err(e) = done.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) {
            log(self.state_dir(), &format!("plugin: the switch {name} could not be saved: {e}")); // It holds until the helper ends.
        }
        what.store(on, Ordering::Relaxed);
        self.ring(|state| state.news += 1);
    }

    pub fn show_notes(&self) {
        if Notes::WORK {
            let theme = FigureTheme::parse(&lock(&self.theme)).unwrap_or_default();
            let mut tables = if self.wants_notes.load(Ordering::Relaxed) { self.store.look().tables } else { Vec::new() };
            tables.extend(self.note_of_missing().filter(|_| self.wants_notes.load(Ordering::Relaxed)));
            self.notes.show(&tables, theme, time::now());
        }
    }

    /// Whoever looks for our thread in T3 Code does not see the page, which says why. So this comes on the screen, like somebody who waits.
    fn note_of_missing(&self) -> Option<Arc<Session>> {
        let why = lock(&self.missing).clone();
        let session = || Session { session_id: MISSING.into(), t3_title: "Classroom".into(), status: SessionStatus::NeedsYou, activity: NOT_IN_LIST.into(), task: why.clone(),
            last_seen: time::now(), ..Session::default() };
        (!why.is_empty()).then(|| Arc::new(session()))
    }

    /// T3 Code has just started: shows the classroom, unless the person wants something else.
    pub fn begin_at_home(&self) {
        if let Some(link) = self.begins_here().then(|| plugin_t3::home_link(self.state_dir())).flatten() {
            (self.open)(&link);
        }
    }

    fn begins_here(&self) -> bool {
        let wants_a_chat = || lock(&self.opened).as_ref().is_some_and(|(_, at)| at.elapsed() < WANTS_A_CHAT);
        !self.no_start.load(Ordering::Relaxed) && !wants_a_chat()
    }

    /// The person clicked a note, or "and 2 more" for None: shows the classroom, and in it who waits. Never the chat. Takes seconds.
    fn noticed(&self, key: Option<&str>) {
        if key == Some(MISSING) {
            return; // T3 Code would show an empty page.
        }
        if let Some(key) = key {
            // Before, so that a page that wakes up for this goes there at once.
            *lock(&self.look_at) = Some(LookAt { key: key.to_owned(), at: time::now() });
            self.ring(|state| {
                state.news += 1;
                state.urgent += 1;
            });
        }
        let is_shown = plugin_t3::home_link(self.state_dir()).is_some_and(|link| (self.open)(&link) == Opened::App);
        if let Some(key) = key.filter(|_| !is_shown) {
            self.notes.reopen(key);
        }
    }

    /// What the person should know about it, if there is anything.
    pub fn act(&self, act: RoomAct) -> Option<&'static str> {
        // Before, so that no page is in the middle of a pause when the news comes. After, for what came so late that one began again.
        self.hurry();
        let name = act.name();
        failures::step(name);
        let words = self.do_act(act);
        if let Some(words) = words {
            log(self.state_dir(), &format!("The person clicked \"{name}\" and was told: {words}"));
        }
        self.hurry();
        words
    }

    fn hurry(&self) {
        self.ring(|state| state.urgent += 1);
    }

    fn do_act(&self, act: RoomAct) -> Option<&'static str> {
        let (mut to_settle, mut to_unsettle, mut not_done) = (None, None, None);
        match act {
            RoomAct::Open { key } => return self.open(&key),
            RoomAct::Review { key } => return self.review(&key),
            RoomAct::Uncover { key } => {
                self.uncover(&key);
                return None;
            }
            RoomAct::Say { key, text, id, brief, stop } => {
                let is_nudge = self.store.at_work(&key).is_some_and(|s| s.nudge.as_ref().is_some_and(|n| n.say == text::clean(&text, 300)));
                let text = if brief && !text.trim().is_empty() { classroom_core::small_chat(text::head(text.trim(), MAX_SAID / 2)) } else { text };
                let problem = self.say(&key, &text, &id, if stop { How::Stop } else { How::Say });
                if problem.is_none() {
                    self.forget_worry(&key, false);
                    if is_nudge && self.store.end_nudge(&key) {
                        self.ring(|state| state.news += 1);
                    }
                }
                return problem;
            }
            RoomAct::Viewed { key } => {
                self.itself.view(key);
                self.nudge();
                return None;
            }
            RoomAct::Heard { key, tip } => self.store.answer_tip(&key, &tip),
            RoomAct::Ask { key, text, id } => return self.say(&key, &text, &id, How::Aside),
            RoomAct::Respond { key, request, allow, answers } => return self.respond(&key, |thread, way, log| self.asked.answer(&key, thread, way, &request, (allow, &answers), log)),
            RoomAct::Auto { key, request } => return self.respond(&key, |thread, way, log| self.asked.auto(&key, thread, way, &request, log)),
            RoomAct::Link { text, user, password } => {
                let result = self.remote.link(&text, &user, &password);
                self.follow_computers();
                self.tell_page();
                return result.err();
            }
            RoomAct::Unlink { key } => {
                not_done = self.remote.unlink(&key).err();
                self.forget_computer(&key);
            }
            RoomAct::Dismiss { key } => to_settle = self.store.dismiss(&key),
            RoomAct::Return { key } => to_unsettle = self.store.bring_back(&key),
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
            RoomAct::Notes { on } => {
                let file = self.folder.join(NO_NOTES);
                let _ = if on { std::fs::remove_file(file) } else { write_file(&file, "", true) };
                self.wants_notes.store(on, Ordering::Relaxed);
                self.ring(|state| state.news += 1);
            }
            RoomAct::Monitoring { on } => self.switch(&self.monitoring, MONITORING, on),
            RoomAct::Suggestions { on } => self.switch(&self.no_suggestions, NO_SUGGESTIONS, !on),
            RoomAct::Start { on } => self.switch(&self.no_start, NO_START, !on),
            RoomAct::Serious { on } => self.switch(&self.serious, SERIOUS, on),
            RoomAct::Sofa { on } => self.switch(&self.no_sofa, NO_SOFA, !on),
            RoomAct::Files { on } => self.switch(&self.changed_files, CHANGED_FILES, on),
            RoomAct::Watch { on } => {
                self.switch(&self.checks.is_on, WATCHES, on);
                if !on {
                    self.checks.stop();
                    for session in self.store.snapshot() {
                        self.store.set_worry(session.key(), None);
                        self.store.set_idea(session.key(), None);
                        self.store.set_verdict(session.key(), None);
                    }
                }
            }
            RoomAct::NotNow { key } => {
                if let Some(nudge) = self.store.at_work(&key).and_then(|s| s.nudge.clone()).filter(|_| self.store.end_nudge(&key)) {
                    self.asks.is_refused(&nudge.rule);
                }
            }
            RoomAct::Way { on } => {
                self.switch(&self.way.is_on, way::SWITCH, on);
                self.asks.set_on(on);
                self.asks.begins(time::now());
                if !on {
                    self.store.clear_nudges(None);
                    self.agenda.stop(time::now());
                }
            }
            // The page shows none of this then.
            RoomAct::Keep { .. } | RoomAct::Drop { .. } | RoomAct::Rule { .. } | RoomAct::Forget { .. } | RoomAct::Back { .. } | RoomAct::Gather { .. } if !self.way.is_on() => {}
            RoomAct::Keep { id } => {
                not_done = self.way.keep(&id).err();
                if not_done.is_none() {
                    self.store.clear_nudges(Some(&id)); // They came from the rule that it replaces.
                }
            }
            RoomAct::Drop { id } => {
                not_done = self.way.drop(&id).err();
                self.agenda.look(&self.never());
            }
            RoomAct::Rule { text } => not_done = self.way.write(&text).err(),
            RoomAct::Back { id } => not_done = self.way.back(&id).err(),
            RoomAct::Forget { id } => {
                // What says the same goes from the agenda too.
                not_done = self.way.forget(&id).err();
                self.agenda.look(&self.never());
                self.forget_nudges(&id);
            }
            RoomAct::Gather { key } => not_done = self.gather(&key),
            RoomAct::Fine { key } => self.forget_worry(&key, true),
        }
        self.show_notes();
        self.ring(|state| {
            state.news += 1;
            state.named = true;
            state.urgent += 1;
        });
        // What a person did is never done again by itself.
        self.is_urgent.store(true, Ordering::Relaxed);
        let _ = self.save(false); // Tried again soon.
        let settled = || to_settle.and_then(|session| self.settle(&session));
        not_done.or_else(settled).or_else(|| to_unsettle.and_then(|session| self.unsettle(&session)))
    }

    #[cfg(test)]
    pub fn with_remote_for_test(self, remote: Remote, me: Weak<Room>) -> Room {
        Room { me, remote, ..self }
    }

    pub fn remote(&self) -> &Remote {
        &self.remote
    }

    /// Call this now and then, too: somebody can have come while the last thread for that computer was about to end.
    pub fn follow_computers(&self) {
        if let Some(room) = self.me.upgrade() {
            Remote::follow(&room);
        }
        if self.viewers() > 0 && self.remote.look_for_offers() {
            self.tell_page();
        }
    }

    /// Its Claudes leave.
    pub fn forget_computer(&self, environment: &str) {
        self.store.remove_account(environment);
        self.is_urgent.store(true, Ordering::Relaxed);
        self.tell_page();
    }

    /// Something besides the sessions has changed.
    pub fn tell_page(&self) {
        self.ring(|state| state.news += 1);
    }

    /// Its card is open.
    pub fn is_viewed(&self, key: &str) -> bool {
        self.itself.is_viewed(key)
    }

    /// When a session has last said something, whether nobody sees it, and whether its last turn is over. None: nobody knows it.
    pub fn last_word(&self, key: &str) -> Option<(Time, bool, bool)> {
        self.store.last_word(key)
    }

    pub fn chats_of(&self, environment: &str) -> Vec<String> {
        self.store.chats_of(environment)
    }

    /// The T3 Code of another computer, if this session runs there.
    fn far(&self, session: &Session) -> Option<Result<T3Api, String>> {
        self.remote.api(session.t3_environment.as_deref()?)
    }

    /// Does something there. If the line breaks in the middle, it is tried once more: T3 Code does the same thing only once.
    /// `first`: what `far` gave.
    fn insist(&self, session: &Session, first: Result<T3Api, String>, work: impl Fn(&T3Api) -> Result<(), String>) -> Result<(), String> {
        let start = Instant::now();
        let Err(problem) = first.and_then(|api| work(&api)) else { return Ok(()) };
        let is_line = [t3_api::NO_ANSWER, t3_api::NOT_REACHED, super::remote::NOT_FOUND].iter().any(|line| problem.starts_with(line));
        // Whoever was silent for long would be silent again, and the person waits.
        if !is_line || start.elapsed() > INSIST {
            return Err(problem);
        }
        std::thread::sleep(OPEN_EVERY);
        let again = self.far(session).unwrap_or(Err(problem.clone())).and_then(|api| work(&api));
        // The first one can have arrived.
        again.map_err(|other| if problem.starts_with(t3_api::NO_ANSWER) { problem } else { other })
    }

    /// The name alone does not tell: the Linux in Windows has the same one.
    fn is_here(&self, session: &Session) -> bool {
        session.machine == process::machine_name() && !session.t3_environment.as_deref().is_some_and(|id| self.remote.has(id))
    }

    /// Its Claude is on the sofa, so its thread is done as well.
    fn settle(&self, session: &Session) -> Option<&'static str> {
        let far = self.far(session);
        let thread = session.t3_thread.as_deref().filter(|_| far.is_some() || self.is_here(session))?;
        if !self.knows_sofa.load(Ordering::Relaxed) {
            self.switch(&self.knows_sofa, KNOWS_SOFA, true);
        }
        // Our own always stays in the list.
        if plugin_t3::is_home(self.state_dir(), thread) {
            return None;
        }
        let is_far = far.is_some();
        let here = || (self.settle)(&local_files::t3_home(), thread);
        let result = far.map_or_else(here, |first| self.insist(session, first, |api| plugin_t3::settle_to(api, thread)));
        let Err(problem) = result else {
            if is_far {
                return None;
            }
            t3_threads::settled(crate::watcher::Watcher::new(self.state_dir()).folder(), session.key());
            return None;
        };
        log(self.state_dir(), &format!("plugin: {problem}"));
        Some(if self.is_bare() { NOT_SETTLED_EITHER } else { NOT_SETTLED })
    }

    /// It is back at its table, so its thread is open again.
    fn unsettle(&self, session: &Session) -> Option<&'static str> {
        let far = self.far(session);
        let thread = session.t3_thread.as_deref().filter(|_| far.is_some() || self.is_here(session))?;
        let here = || (self.unsettle)(&local_files::t3_home(), thread);
        let problem = far.map_or_else(here, |first| self.insist(session, first, |api| plugin_t3::unsettle_to(api, thread))).err()?;
        log(self.state_dir(), &format!("plugin: {problem}"));
        Some(NOT_BACK)
    }

    fn is_serious(&self) -> bool {
        self.serious.load(Ordering::Relaxed)
    }

    /// Serious mode has no sofa either.
    fn is_bare(&self) -> bool {
        self.is_serious() || self.no_sofa.load(Ordering::Relaxed)
    }

    fn find(&self, key: &str) -> Option<Arc<Session>> {
        let look = self.store.look();
        [look.tables, look.sofa, look.helpers].into_iter().flatten().find(|s| s.key() == key)
    }

    /// The text of a file that Claude has read, by its place in the list of its session. A path never comes from the page.
    pub fn doc(&self, key: &str, number: usize) -> Option<String> {
        let session = self.find(key).filter(|s| self.is_here(s))?;
        session.docs.get(number).map(|doc| local_doc::read(&doc.path))
    }

    /// What is changed in a file that Claude has edited. The page only names one of those: what it says is compared, and never used as a path.
    pub fn changes(&self, key: &str, file: &str) -> Result<String, &'static str> {
        let session = self.find(key).filter(|s| s.trail.edits_of(file).is_some()).ok_or("This file is not on the list any more.")?;
        if !self.is_here(&session) {
            return Err("This file is on another computer. Open the chat in T3 Code to see it.");
        }
        if file.starts_with('…') {
            return Err("The path of this file is too long to look it up here.");
        }
        changes::of_file(&session.folder, file)
    }

    /// Only the link that we make for a session that we know. Nothing of the request gets into it.
    fn open(&self, key: &str) -> Option<&'static str> {
        let Some(session) = self.find(key) else { return Some(GONE) };
        let Some(link) = session.t3_link() else { return Some(NOT_FROM_T3) };
        // T3 Code would show an empty page, as if everything in it was lost.
        let thread = session.t3_thread.as_deref().filter(|_| self.is_here(&session));
        if thread.and_then(|thread| t3_threads::look_up(&local_files::t3_home(), thread)).is_some_and(|thread| thread.is_deleted) {
            return Some(DELETED);
        }
        self.notes.close(key);
        if let Err(words) = self.may_open(&link) {
            return words;
        }
        match (self.open)(&link) {
            // The page hides that chat, and it has to stay there.
            Opened::App if session.t3_thread.as_deref().is_some_and(|thread| plugin_t3::is_home(self.state_dir(), thread)) => Some(BEHIND),
            Opened::App => {
                // The page asks for this as well, but only after all that it has asked for before, which can take seconds.
                self.uncover(key);
                None
            }
            Opened::Nobody => {
                *lock(&self.opened) = None; // The next click is no second half of this one.
                Some(NOT_OPENED)
            }
        }
    }

    /// The address is the one that we know. Nothing of the request gets into it.
    fn review(&self, key: &str) -> Option<&'static str> {
        let Some(session) = self.find(key) else { return Some(GONE) };
        let Some(link) = session.pull.as_ref().map(|pull| &*pull.link).filter(|link| !link.is_empty()) else { return Some(NO_ADDRESS) };
        if let Err(words) = self.may_open(link) {
            return words;
        }
        (self.browse)(link).eq(&Opened::Nobody).then(|| {
            *lock(&self.opened) = None;
            NOT_BROWSED
        })
    }

    /// The error is what `open` answers. Another chat than the last one only has to wait for a moment: no click is lost.
    fn may_open(&self, link: &str) -> Result<(), Option<&'static str>> {
        let mut has_waited = false;
        loop {
            let mut opened = lock(&self.opened);
            let Some((last, rest)) = opened.as_ref().and_then(|(last, at)| Some((last, OPEN_EVERY.checked_sub(at.elapsed())?))) else {
                *opened = Some((link.to_owned(), Instant::now()));
                return Ok(());
            };
            if last == link {
                return Err(None);
            }
            if has_waited {
                return Err(Some(TOO_FAST));
            }
            drop(opened);
            std::thread::sleep(rest);
            has_waited = true;
        }
    }

    /// Only what the person wrote on the page, into the chat that belongs to the session. The answer is for the person.
    fn say(&self, key: &str, words: &str, id: &str, how: How) -> Option<&'static str> {
        let words: String = words.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| *c == '\n' || !c.is_control() && !text::is_unseen(*c)).take(MAX_SAID).collect();
        let Some(session) = self.find(key) else { return Some(GONE) };
        let far = self.far(&session);
        let Some(thread) = session.t3_thread.as_deref().filter(|_| session.t3_link().is_some() && (far.is_some() || self.is_here(&session))) else {
            return Some(NOT_FROM_T3);
        };
        let words = words.trim();
        if words.is_empty() {
            return None;
        }
        let result = if let Some(api) = far {
            // The same one for both attempts.
            let id = if id.is_empty() { &plugin_t3::new_id() } else { id };
            self.insist(&session, api, |api| match how {
                How::Aside => plugin_t3::ask_to(api, thread, words, id),
                _ => plugin_t3::say_to(api, thread, words, id, how == How::Stop),
            })
        } else if how == How::Aside {
            (self.ask)(&local_files::t3_home(), thread, words, id)
        } else {
            (self.say)(thread, words, id, how == How::Stop)
        };
        match result {
            Ok(()) => None,
            Err(problem) => {
                // Its words can repeat what the person wrote, and that is nobody else's business.
                log(self.state_dir(), &format!("plugin: {}", problem.replace(words, "...")));
                let is_away = [t3_api::NOT_REACHED, super::remote::NOT_FOUND].iter().any(|line| problem.starts_with(line)) || problem == plugin_t3::NOT_OPEN;
                Some(if problem.starts_with(t3_api::NO_ANSWER) { NOT_SURE } else if is_away { NOT_REACHED } else { NOT_SENT })
            }
        }
    }

    /// The thread of a session in T3 Code, and the way to it.
    fn way(&self, session: &Session) -> Option<Result<(String, Way), String>> {
        let far = self.far(session);
        let thread = session.t3_thread.clone().filter(|_| session.t3_link().is_some() && (far.is_some() || self.is_here(session)))?;
        let folders = || Settings::load(self.state_dir()).map_or(Vec::new(), |s| s.folders.iter().map(PathBuf::from).collect());
        let way = far.map_or_else(|| Ok(Way::Here { session: session.session_id.clone(), folders: folders() }), |api| api.map(Way::There));
        Some(way.map(|way| (thread, way)))
    }

    /// What a session waits for, as JSON for its card. None: nothing, or not in T3 Code. Only asked for while that card is open.
    pub fn asks(&self, key: &str) -> Result<Option<String>, &'static str> {
        let Some(way) = self.find(key).and_then(|session| self.way(&session)) else { return Ok(None) };
        way.and_then(|(thread, way)| self.asked.show(key, &thread, &way)).map_err(|problem| {
            log(self.state_dir(), &format!("plugin: {problem}"));
            asked::NOT_NOW
        })
    }

    /// The latest messages of a session, as JSON for its small chat. Only asked for while that is open.
    pub fn chat(&self, key: &str) -> Result<Option<String>, &'static str> {
        let Some(way) = self.find(key).and_then(|session| self.way(&session)) else { return Ok(None) };
        way.and_then(|(thread, way)| self.asked.chat(&thread, &way)).map(Some).map_err(|problem| {
            log(self.state_dir(), &format!("plugin: {problem}"));
            NOT_REACHED
        })
    }

    /// The person answered on the card.
    fn respond(&self, key: &str, answer: impl Fn(&str, &Way, &dyn Fn(&str)) -> Result<asked::Done, &'static str>) -> Option<&'static str> {
        let Some(session) = self.find(key) else { return Some(GONE) };
        let note = |problem: &str| log(self.state_dir(), &format!("plugin: {problem}"));
        // Without a way to its chat, nothing was sent, and the person has to know that.
        let Some(way) = self.way(&session) else { return Some(NOT_FROM_T3) };
        let (thread, way) = match way {
            Ok(way) => way,
            Err(problem) => {
                note(&problem);
                return Some(asked::UNSURE);
            }
        };
        match answer(&thread, &way, &note) {
            Err(words) => Some(words),
            Ok(done) => {
                // It goes on at once: Claude Code itself only tells when the tool has finished.
                self.store.answered_there(key, done.others, done.at);
                self.is_urgent.store(true, Ordering::Relaxed);
                self.show_notes();
                done.words
            }
        }
    }

    /// Takes time, and nobody waits for it. One after the other: a click on the page asks for a look and for closing at about the same time,
    /// and if one of the two were left out, the chat could open behind the page.
    fn uncover(&self, key: &str) {
        // Our page stands only beside chats of this computer.
        let Some(thread) = self.find(key).filter(|s| s.t3_link().is_some() && self.is_here(s)).and_then(|s| s.t3_thread.clone()) else { return };
        let state_dir = self.state_dir().to_owned();
        let Some(turn) = self.uncovering.take() else { return };
        let work = move || {
            let mut t3 = turn.wait();
            let tabs = Settings::load(&state_dir).map_or(Ok(Vec::new()), |settings| t3.covers(&settings.url(), &thread));
            let result = tabs.and_then(|tabs| t3.uncover(&thread, &tabs));
            if let Err(problem) = result {
                log(&state_dir, &format!("plugin: {problem}"));
            }
        };
        drop(std::thread::Builder::new().stack_size(512 * 1024).spawn(work));
    }

    /// A question about the program itself.
    pub fn answer(&self, question: &Question, is_wanted: &dyn Fn() -> bool) -> Result<String, &'static str> {
        self.guide.answer(self.state_dir(), question, guide::Mood::of(self.is_serious(), self.is_bare()), &|text, job, is_wanted| self.remote.answer(text, job, is_wanted), is_wanted)
    }

    pub fn state_dir(&self) -> &Path {
        self.folder.parent().unwrap_or(&self.folder)
    }

    /// Remembers who works and who waits now. Call this often: it is not known what happens in between.
    pub fn note_time(&self, is_last: bool) -> io::Result<()> {
        let look = self.store.look();
        let (timeline, saved) = &mut *lock(&self.timeline);
        let everybody = || look.tables.iter().chain(look.sofa.iter().filter(|s| s.ended_at.is_none()));
        timeline.note(everybody(), time::now());
        lock(&self.day).note(everybody(), time::now());
        if timeline.is_empty() || !is_last && saved.elapsed() < SAVE_TIMELINE_EVERY {
            return Ok(());
        }
        *saved = Instant::now();
        write_file(&self.folder.join("timeline.json"), &timeline.save(), false)?;
        self.save_day()
    }

    fn save_day(&self) -> io::Result<()> {
        let day = lock(&self.day);
        write_file(&self.folder.join(DAY), &day.save(), true)
    }

    fn together(&self) -> (i64, i64) {
        lock(&self.timeline).0.together(time::now())
    }

    /// "How can I improve?": the next tip as JSON. None: there is no new one yet.
    pub fn next_tip(&self) -> Option<String> {
        let together = self.together();
        let tip = lock(&self.day).next(together)?;
        if let Err(e) = self.save_day() {
            log(self.state_dir(), &format!("plugin: the day could not be saved: {e}")); // It is known until the helper ends.
        }
        serde_json::to_string(&tip).ok()
    }

    /// Lets a new Claude look at the last day. Returns how many new tips wait then.
    pub fn learn(&self, is_wanted: &dyn Fn() -> bool) -> Result<usize, &'static str> {
        let together = self.together();
        let question = {
            let day = lock(&self.day);
            match day.has_ready() {
                0 => day.question(together, time::now()),
                count => return Ok(count),
            }
        };
        let Some(question) = question else { return Ok(0) };
        let far = |text: &str, job: &guide::Job, is_wanted: &dyn Fn() -> bool| self.remote.answer(text, job, is_wanted);
        let said = self.guide.ask(self.state_dir(), &question, &guide::TEACH, &far, is_wanted)?;
        Ok(lock(&self.day).learn(&said))
    }

    /// Who worked how long in the last hours, for the page. `here`: it is still in the room.
    pub fn work(&self, hours: i64) -> String {
        let shares = lock(&self.timeline).0.shares(time::now() - hours.clamp(1, 12) * HOUR);
        let words = |time: i64| if time < SECOND { String::new() } else { duration(time) };
        // Without a sofa, nobody sees those who rest.
        let look = self.store.look();
        let is_here = |key: &str| look.tables.iter().chain(&look.helpers).any(|s| s.key() == key) || !self.is_bare() && look.sofa.iter().any(|s| s.key() == key);
        let row = |s: &Share| serde_json::json!({ "key": &*s.key, "name": &*s.name, "worked": s.worked, "waited": s.waited, "workedFor": duration(s.worked), "waitedFor": words(s.waited), "here": is_here(&s.key) });
        serde_json::Value::Array(shares.iter().map(row).collect()).to_string()
    }

    /// How much got done in the last day, for the teacher.
    pub fn cheer(&self) -> String {
        lock(&self.timeline).0.cheer(time::now())
    }

    /// Writes the sessions to the disk if there is news. `all`: also if it is only that somebody is still there.
    pub fn save(&self, all: bool) -> io::Result<()> {
        // One at a time: they would share the temporary file.
        let mut saved = lock(&self.saved);
        let patience = if self.unsaved.load(Ordering::Relaxed) { SAVE_EVERY } else { SAVE_WITHOUT_NEWS_EVERY };
        if !self.is_urgent.swap(false, Ordering::Relaxed) && !all && (saved.1.elapsed() < patience || self.store.sizes().0 == 0) {
            return Ok(());
        }
        self.unsaved.store(false, Ordering::Relaxed);
        let (json, hash) = self.store.save_with_hash();
        saved.1 = Instant::now();
        if hash != saved.0 {
            write_file(&self.folder.join("sessions.json"), &json, true).inspect_err(|_| self.is_urgent.store(true, Ordering::Relaxed))?;
            saved.0 = hash;
        }
        Ok(())
    }

    /// The whole room as JSON, with a number that changes when the text does.
    pub fn latest(&self) -> (u64, Arc<str>) {
        let mut told = lock(&self.told);
        let news = lock(&self.bell.state).news;
        if told.number == 0 || told.news != news || told.made.is_none_or(|at| at.elapsed() >= LOOK_AGAIN) {
            let look = self.store.look();
            let mut state = RoomState::new(&look, self.store.table_order(), lock(&self.theme).clone());
            state.notes = Notes::WORK.then(|| self.wants_notes.load(Ordering::Relaxed));
            state.monitoring = self.monitoring.load(Ordering::Relaxed);
            state.computers = self.remote.list();
            state.knows_sofa = self.knows_sofa.load(Ordering::Relaxed);
            state.no_suggestions = self.no_suggestions.load(Ordering::Relaxed);
            state.look_at = lock(&self.look_at).clone().filter(|to| (0..LOOK_AT_FOR).contains(&(time::now() - to.at)));
            state.serious = self.is_serious();
            state.no_sofa = self.no_sofa.load(Ordering::Relaxed);
            state.changed_files = self.changed_files.load(Ordering::Relaxed);
            state.watch = self.checks.is_on();
            if state.watch {
                state.watched = self.checks.words();
            }
            state.no_start = self.no_start.load(Ordering::Relaxed);
            state.knows_way = self.way.is_on();
            if state.knows_way {
                (state.way, state.offers, state.never) = (self.way.rules(), self.way.offers(), self.way.never());
                state.way_says = self.asks.words();
            }
            // Always the newest, for whoever comes now: with old heartbeats, everybody would be a ghost to them.
            let looks;
            (told.text, looks) = told.written.room(&look, &state, time::now());
            if told.number == 0 || told.looks != looks {
                told.looks = looks;
                told.number += 1;
            }
            (told.news, told.made) = (news, Some(Instant::now()));
        }
        (told.number, told.text.clone())
    }

    pub fn trouble(&self) -> (String, bool) {
        let trouble = lock(&self.trouble).clone();
        let missing = lock(&self.missing).clone();
        if trouble.0.is_empty() && !missing.is_empty() {
            return (format!("{NOT_IN_LIST} {missing}"), true);
        }
        if !trouble.0.is_empty() || !self.store.look().tables.is_empty() {
            return trouble;
        }
        // The reason why nobody is here.
        let away = self.remote.list().into_iter().find(|c| !c.fine);
        away.map_or(trouble, |c| (format!("{}: {}", c.name, c.state), true))
    }

    /// `why`: from `Keeper::missing`.
    pub fn set_missing(&self, why: Option<&str>) {
        let why = why.unwrap_or_default();
        if std::mem::replace(&mut *lock(&self.missing), why.to_owned()) != why {
            self.ring(|state| state.news += 1);
        }
    }

    pub fn set_trouble(&self, trouble: (String, bool)) {
        let is_new = std::mem::replace(&mut *lock(&self.trouble), trouble.clone()) != trouble;
        if is_new {
            self.ring(|state| state.news += 1);
        }
    }

    /// What the entry in T3 Code says: who waits for the person, or else who has finished and was not sent to the sofa yet.
    /// Both also when their Claude Code is closed: they stay at the table.
    pub fn title(&self) -> String {
        let now = time::now();
        let sessions = self.store.look().tables;
        let count = |status| sessions.iter().filter(|s| s.status_at(now) == status).count();
        let (waiting, stopped) = (count(SessionStatus::NeedsYou), count(SessionStatus::Failed));
        plugin_t3::title(waiting, stopped, count(SessionStatus::Finished))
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

    /// The helper looks after the sessions in the folder with this name.
    pub fn watch(&self, folder: &str) {
        lock(&self.bell.state).watched = folder.into();
    }

    /// Whether the helper looks after them, and goes on doing so.
    pub fn watches(&self, folder: &str) -> bool {
        lock(&self.bell.state).watched == folder
    }

    /// The helper wants to end, until the next hook starts it again. False if a session has just reported: that hook relies on it.
    pub fn leave(&self) -> bool {
        let mut state = lock(&self.bell.state);
        if !state.heard {
            state.watched.clear();
        }
        !state.heard
    }

    pub fn is_stopping(&self) -> bool {
        lock(&self.bell.state).stopping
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
        Some(Viewer { room: self, seen: 0, hurried: 0 })
    }

    /// Waits until then. True if the entry in T3 Code can need another name before that.
    pub fn wait_for_name(&self, until: Instant) -> bool {
        let state = lock(&self.bell.state);
        let time = until.saturating_duration_since(Instant::now());
        let (mut state, _) = self.bell.rung.wait_timeout_while(state, time, |s| !s.named && !s.stopping).unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut state.named) && !state.stopping
    }

    /// Waits until the helper itself is needed. True if somebody woke it up. `any`: also by the report of a session.
    pub fn wait_for_nudge(&self, patience: Duration, any: bool) -> bool {
        let state = lock(&self.bell.state);
        let (mut state, _) = self.bell.rung.wait_timeout_while(state, patience, |s| !(s.nudged || any && s.heard)).unwrap_or_else(PoisonError::into_inner);
        let heard = std::mem::take(&mut state.heard) && any;
        std::mem::take(&mut state.nudged) || heard
    }
}

/// An open page.
pub struct Viewer<'a> {
    room: &'a Room,
    seen: u64,
    /// What was urgent is in what this page gets now.
    hurried: u64,
}

impl Viewer<'_> {
    /// The latest, for this page.
    pub fn latest(&mut self) -> (u64, Arc<str>) {
        self.hurried = lock(&self.room.bell.state).urgent; // First: what comes right after that ends the next pause.
        self.room.latest()
    }

    /// A pause after a message: what comes now is told together. Something urgent ends it.
    pub fn pause(&self) {
        std::thread::sleep(AT_LEAST);
        let bell = &self.room.bell;
        let hurried = self.hurried;
        let state = lock(&bell.state);
        drop(bell.rung.wait_timeout_while(state, GATHER - AT_LEAST, |s| s.urgent == hurried && !s.stopping));
    }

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
        // In this order, as in `latest`: another page can come right now, and must not get an empty text.
        let mut told = lock(&self.room.told);
        let mut state = lock(&self.room.bell.state);
        state.viewers = state.viewers.saturating_sub(1);
        if state.viewers == 0 {
            // Not kept for nobody. The number stays: it never means two different texts.
            (told.text, told.made, told.written) = (Arc::default(), None, Written::default());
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
    fn a_missing_thread_waits_for_the_person_like_a_claude() {
        let temp = TempDir::new();
        let room = Room { open: |_| panic!("T3 Code would show an empty page"), ..Room::load(Path::new(&temp.path("")), Weak::new()) };
        assert!(room.note_of_missing().is_none());
        room.set_missing(Some("It refused."));
        let note = classroom_note::Note::of(&room.note_of_missing().unwrap(), time::now()).unwrap();
        assert_eq!(("Classroom needs you", NOT_IN_LIST, "It refused."), (&*note.title(), note.asks(), &*note.task));
        room.noticed(Some(&note.key));
        room.set_missing(None);
        assert!(room.note_of_missing().is_none());
    }

    #[test]
    fn remembers_names_dismissals_and_theme() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let room = Room::load(&dir, Weak::new());
        room.apply(&report("a", SessionStatus::Finished));
        room.apply(&report("b", SessionStatus::Working));
        room.act(RoomAct::Rename { key: "b".into(), name: "Rosie\n".into() });
        room.act(RoomAct::Rename { key: "x".repeat(81), name: "No".into() });
        assert_eq!(("", FigureTheme::Cubes), (&*state(&room).theme, FigureTheme::parse(&state(&room).theme).unwrap_or_default()), "nobody chose one yet");
        room.act(RoomAct::Theme { name: "Robots".into() });
        assert_eq!("Robots", state(&Room::load(&dir, Weak::new())).theme, "the old default, but chosen");
        room.act(RoomAct::Theme { name: "Pips".into() });
        room.act(RoomAct::Dismiss { key: "a".into() });
        drop(room);
        let room = Room::load(&dir, Weak::new());
        let now = state(&room);
        assert_eq!(None, now.notes, "only Windows has them");
        room.act(RoomAct::Notes { on: false });
        assert!(!Room::load(&dir, Weak::new()).wants_notes.load(Ordering::Relaxed));
        room.act(RoomAct::Notes { on: true });
        assert!(Room::load(&dir, Weak::new()).wants_notes.load(Ordering::Relaxed));
        assert!(!now.monitoring);
        for on in [true, false] {
            room.act(RoomAct::Monitoring { on });
            assert_eq!((on, on), (state(&room).monitoring, state(&Room::load(&dir, Weak::new())).monitoring));
        }
        assert!(!now.no_suggestions, "they are on until the person wants none");
        for on in [false, true] {
            room.act(RoomAct::Suggestions { on });
            assert_eq!((!on, !on), (state(&room).no_suggestions, state(&Room::load(&dir, Weak::new())).no_suggestions));
        }
        assert!(!now.no_start);
        for on in [false, true] {
            room.act(RoomAct::Start { on });
            assert_eq!((!on, !on), (state(&room).no_start, state(&Room::load(&dir, Weak::new())).no_start));
        }
        assert_eq!((1, 1, "Pips"), (now.tables.len(), now.sofa.len(), &*now.theme));
        assert_eq!(Some("Rosie"), now.names.get("b").map(|n| n.trim()));
        room.act(serde_json::from_str(r#"{"act":"clearSofa"}"#).unwrap());
        assert_eq!((1, 0), (state(&room).tables.len(), state(&room).sofa.len()));
        room.act(RoomAct::Remove { key: "b".into() });
        assert!(state(&room).tables.is_empty());
        std::fs::write(folder(&dir).join("sessions.json"), "{ half").unwrap();
        let again = state(&Room::load(&dir, Weak::new()));
        assert_eq!((2, Some("Rosie")), (again.tables.len() + again.sofa.len(), again.names.get("b").map(|n| n.trim())), "as they were at the last start");
        assert!(folder(&dir).join("sessions.json.damaged").exists());
    }

    #[test]
    fn an_answer_goes_into_the_chat_of_its_session() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let mut room = Room::load(&dir, Weak::new());
        room.say = |thread, words, id, _| match (thread, words, id) {
            ("t-1", "Use 4242\n<b> x", "7") => Ok(()),
            ("t-1", "Away", _) => Err(format!("{}: x", t3_api::NOT_REACHED)),
            ("t-1", "Slow", _) => Err(format!("{}: x", t3_api::NO_ANSWER)),
            _ => Err(format!("{thread} {words}")),
        };
        let mine = SessionReport { t3_environment: Some("e".into()), t3_thread: Some("t-1".into()), machine: process::machine_name(), ..report("a", SessionStatus::Working) };
        room.apply(&mine);
        room.apply(&SessionReport { machine: process::machine_name(), ..report("b", SessionStatus::Working) });
        room.apply(&SessionReport { session_id: "c".into(), machine: "other".into(), ..mine });
        let say = |key: &str, text: &str| room.act(RoomAct::Say { key: key.into(), text: text.into(), id: "7".into(), brief: false, stop: false });
        assert_eq!([None, None, Some(NOT_SENT)], [say("a", " Use\u{200B} 4242\u{202E}\n\u{1b}<b>\tx\u{E0072}\u{E006D} "), say("a", " \n"), say("a", "Else")]);
        assert_eq!([Some(NOT_SURE), Some(NOT_REACHED)], [say("a", "Slow"), say("a", "Away")]);
        // An answer that has no way to its chat was not sent.
        let allow = |key: &str| room.act(RoomAct::Respond { key: key.into(), request: "r".into(), allow: Some(true), answers: Vec::new() });
        assert_eq!([Some(NOT_FROM_T3), Some(GONE)], [allow("b"), allow("d")]);
        assert_eq!([Some(NOT_FROM_T3), Some(NOT_FROM_T3), Some(GONE)], [say("b", "x"), say("c", "x"), say("d", "x")]);
    }

    #[test]
    fn whoever_goes_to_the_sofa_has_its_chat_settled() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let mut room = Room::load(&dir, Weak::new());
        room.settle = |_, thread| if thread == "t-1" { Ok(()) } else { Err("is still running".into()) };
        for (id, thread) in [("a", Some("t-1")), ("b", Some("t-2")), ("c", None)] {
            let machine = process::machine_name();
            room.apply(&SessionReport { t3_environment: thread.map(|_| "e".into()), t3_thread: thread.map(Into::into), machine, ..report(id, SessionStatus::Finished) });
        }
        assert!(!state(&room).knows_sofa);
        let dismiss = |key: &str| room.act(RoomAct::Dismiss { key: key.into() });
        assert_eq!([None, Some(NOT_SETTLED), None, None], [dismiss("a"), dismiss("b"), dismiss("c"), dismiss("nobody")]);
        assert_eq!(3, state(&room).sofa.len(), "all the same");
        assert!(state(&room).knows_sofa && state(&Room::load(&dir, Weak::new())).knows_sofa);
        // And back to its table, with its thread.
        room.unsettle = |_, thread| if thread == "t-1" { Ok(()) } else { Err("does not know this".into()) };
        let back = |key: &str| room.act(serde_json::from_str(&format!(r#"{{"act":"return","key":"{key}"}}"#)).unwrap());
        assert_eq!([None, Some(NOT_BACK), None, None, None], [back("a"), back("b"), back("c"), back("nobody"), back("b")]);
        assert_eq!((3, 0), (state(&room).tables.len(), state(&room).sofa.len()));
    }

    #[test]
    fn the_sofa_can_be_switched_off_alone() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let room = Room::load(&dir, Weak::new());
        assert!(!state(&room).no_sofa && !room.latest().1.contains("noSofa"));
        room.act(serde_json::from_str(r#"{"act":"sofa","on":false}"#).unwrap());
        for room in [&room, &Room::load(&dir, Weak::new())] {
            assert!(state(room).no_sofa && !state(room).serious && room.is_bare());
        }
        room.act(RoomAct::Sofa { on: true });
        assert!(!state(&room).no_sofa && !state(&Room::load(&dir, Weak::new())).no_sofa);
    }

    #[test]
    fn the_teacher_checks_only_while_the_person_wants_it() {
        use std::sync::atomic::AtomicU32;
        static ASKED: AtomicU32 = AtomicU32::new(0);
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let room = Arc::new_cyclic(|me| {
            let mut room = Room::load(&dir, me.clone());
            room.checks.desk.ways = vec![|_, text, _, _| {
                assert!(text.contains("npm test"));
                // The third one does not work.
                if ASKED.fetch_add(1, Ordering::Relaxed) == 3 {
                    return Err(guide::Problem::UsedUp);
                }
                Ok(r#"{"stepIn": true, "kind": "circles", "step": 2, "sure": true, "seen": "It repeats itself.", "say": "Read the error."}"#.into())
            }];
            room.say = |_, _, _, stops| if stops { Err("stopped".into()) } else { Ok(()) };
            room
        });
        let chat = |status| SessionReport { t3_environment: Some("e".into()), t3_thread: Some("t".into()), machine: process::machine_name(), ..report("a", status) };
        // Each time another Claude: the clock is the real one, so what they did is in the past.
        let work = |key: &str| {
            let chat = |status| SessionReport { session_id: key.into(), ..chat(status) };
            let start = time::now() - 11 * MINUTE;
            room.apply(&SessionReport { sent_at: start, task: Some("Fix it".into()), ..chat(SessionStatus::Working) });
            for step in 1..=6 {
                let action = |at, done| SessionReport { sent_at: start + at, action: Some("npm test".into()), action_done: done, call: Some(step.to_string()), ..chat(SessionStatus::Working) };
                room.apply(&action(step * MINUTE, false));
                room.apply(&action(step * MINUTE + SECOND, true));
            }
        };
        let look = || {
            room.look_after();
            let end = Instant::now() + Duration::from_secs(5);
            while room.checks.is_busy() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let worry = |key: &str| state(&room).tables.iter().find(|s| s.key() == key)?.worry(time::now()).map(|w| w.head.clone());
        work("first");
        look();
        assert_eq!((ASKED.load(Ordering::Relaxed), state(&room).watch, state(&room).watched.is_empty()), (0, false, true), "it is off at first");
        room.act(RoomAct::Watch { on: true });
        assert!(state(&room).watch && state(&Room::load(&dir, Weak::new())).watch);
        look();
        assert_eq!((ASKED.load(Ordering::Relaxed), worry("first")), (0, None), "it has seen nothing yet");
        for (key, act) in [("says", RoomAct::Say { key: "says".into(), text: "Read the error.".into(), id: String::new(), brief: false, stop: false }), ("fine", RoomAct::Fine { key: "fine".into() })] {
            work(key);
            look();
            assert_eq!(worry(key).as_deref(), Some("It goes in circles"), "{key}");
            assert_eq!(room.act(act), None);
            assert_eq!(worry(key), None);
        }
        assert_eq!(state(&room).watched, "2 checks so far, 2 found.");
        work("hangs");
        look();
        let send = |stop| room.act(RoomAct::Say { key: "hangs".into(), text: "Read the error.".into(), id: String::new(), brief: false, stop });
        assert_eq!((send(true), worry("hangs").is_some()), (Some(NOT_SENT), true), "it stops only what the person wants to stop");
        assert_eq!((send(false), worry("hangs")), (None, None));
        work("again");
        look();
        assert!(worry("again").is_none() && state(&room).watched.contains("limit is used up"));
        work("and again");
        look();
        assert_eq!(ASKED.load(Ordering::Relaxed), 4, "it rests after a problem");
        room.act(RoomAct::Watch { on: false });
        assert!(!state(&room).watch && !state(&Room::load(&dir, Weak::new())).watch);
    }

    #[test]
    fn a_question_by_a_rule_waits_for_the_person() {
        use std::sync::atomic::AtomicU32;
        static ASKED: AtomicU32 = AtomicU32::new(0);
        const SAY: &str = "Does this have to be on the card?";
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let room = Arc::new_cyclic(|me| {
            let mut room = Room::load(&dir, me.clone());
            room.asks.desk.ways = vec![|_, text, _, _| {
                ASKED.fetch_add(1, Ordering::Relaxed);
                Ok(if text.contains("<message>") {
                    r#"{"lasting": true, "quote": "Always send PNGs", "words": "Send PNGs of changes.", "here": false, "same": null}"#.into()
                } else {
                    format!(r#"{{"ask": true, "rule": 1, "from": "add a colour picker", "say": "{SAY}"}}"#)
                })
            }];
            room.say = |_, _, _, _| Ok(());
            room
        });
        let count = || ASKED.load(Ordering::Relaxed);
        let chat = |key: &str| SessionReport { t3_environment: Some("e".into()), t3_thread: Some(key.into()), machine: process::machine_name(), folder: Some("/w".into()), ..report(key, SessionStatus::Working) };
        let work = |key: &str| {
            let start = time::now() - MINUTE;
            room.apply(&SessionReport { sent_at: start, task: Some("Add a colour picker".into()), ..chat(key) });
            for step in 1..=3 {
                let action = |at, done| SessionReport { sent_at: start + at, action: Some("edit".into()), detail: Some("Edit: card.js".into()), action_done: done, call: Some(step.to_string()), ..chat(key) };
                room.apply(&action(step * SECOND, false));
                room.apply(&action(step * SECOND + 1, true));
            }
        };
        let look = || {
            room.look_after();
            let end = Instant::now() + Duration::from_secs(5);
            while room.asks.is_busy() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let nudge = |key: &str| state(&room).tables.iter().find(|s| s.key() == key)?.nudge(time::now()).map(|n| n.say.clone());
        work("off");
        look();
        assert_eq!(0, count(), "it is off at first");
        room.act(RoomAct::Way { on: true });
        work("no rules");
        look();
        assert_eq!(0, count(), "without a rule there is nothing to ask");
        room.act(RoomAct::Remove { key: "no rules".into() });
        room.act(RoomAct::Remove { key: "off".into() });
        let rule = classroom_core::Rule { id: "r".into(), words: "The card stays clean".into(), ..Default::default() };
        room.way.keep_for_test(rule);
        for (key, act) in [("says", RoomAct::Say { key: "says".into(), text: SAY.into(), id: String::new(), brief: true, stop: false }), ("not now", RoomAct::NotNow { key: "not now".into() })] {
            work(key);
            look();
            assert_eq!(Some(SAY), nudge(key).as_deref());
            let before = count();
            look();
            assert_eq!(before, count(), "one thing at a time");
            assert_eq!(None, room.act(act));
            assert_eq!(None, nudge(key));
            look();
            assert_eq!(before, count(), "its only rule was asked");
        }
        // The person decides something, without the checks of the teacher.
        work("y");
        look();
        let before = room.way.offers().len();
        room.apply(&SessionReport { task: Some("Nice. Always send PNGs of that".into()), ..chat("y") });
        look();
        assert_eq!((before + 1, Some("Send PNGs of changes.".to_owned())), (room.way.offers().len(), room.way.offers().last().map(|o| o.rule.words.clone())));
        work("z");
        look();
        assert!(nudge("z").is_some());
        room.act(RoomAct::Way { on: false });
        let before = count();
        work("off again");
        look();
        assert_eq!((None, before), (nudge("z"), count()));
    }

    fn with_way(temp: &TempDir) -> Room {
        let _ = std::fs::create_dir(folder(Path::new(&temp.path(""))));
        let room = Room::load(Path::new(&temp.path("")), Weak::new());
        room.act(RoomAct::Way { on: true });
        room.asks.begins(0); // Long ago.
        room
    }

    /// The helper rests, or T3 Code was just started: the hook finds nobody, starts the helper, and its watcher tells the prompt with the next heartbeat.
    #[test]
    fn the_prompt_that_wakes_the_helper_counts() {
        let temp = TempDir::new();
        let room = with_way(&temp);
        let at = time::now() - classroom_core::SECOND;
        let hook = r#"{"session_id":"a","hook_event_name":"UserPromptSubmit","cwd":"/srv/shop","prompt":"I want one room where I see all my Claudes"}"#;
        let state = SessionReport { detail: None, ..hook_translator::translate(&Json::parse(hook).unwrap(), at, "pc", true).unwrap() };
        // As `Watcher::look_at` words it.
        room.apply(&SessionReport { beat: true, happened_at: Some(at + 1), sent_at: time::now(), agent: None, ..state.clone() });
        assert_eq!("I want one room where I see all my Claudes", room.find("a").unwrap().task, "the card knows it");
        assert_eq!(1, room.heard_for_test().len());
        room.agenda.stop(time::now());
        room.asks.begins(time::now());
        room.apply(&SessionReport { beat: true, happened_at: Some(at + 1), sent_at: time::now(), agent: None, ..state });
        assert!(room.heard_for_test().is_empty(), "it was written before the switch was on");
    }

    /// The real watcher and a real file of a session.
    #[test]
    fn so_it_does_through_the_real_watcher() {
        let temp = TempDir::new();
        let room = with_way(&temp);
        let dir = temp.path("claude");
        std::fs::create_dir_all(&dir).unwrap();
        alone_config().save(&dir).unwrap();
        let watcher = crate::watcher::Watcher::new(Path::new(&temp.path("state")));
        let report = SessionReport { task: Some("I want one room where I see all my Claudes".into()), folder: Some("/srv/shop".into()), rank: 2, ..report("a", SessionStatus::Working) };
        watcher.note_undelivered_for_test(&report, &dir);
        watcher.look(true, &mut |r, _| { room.apply(r); Ok(crate::watcher::Reply::Accepted) }, &mut |e| println!("{e}"));
        assert_eq!("I want one room where I see all my Claudes", room.find("a").unwrap().task);
        let heard = room.heard_for_test();
        assert_eq!(1, heard.len());
    }

    fn alone_config() -> crate::reporter_config::ReporterConfig {
        crate::reporter_config::ReporterConfig { hub: String::new(), key: String::new(), plugin: true, label: None, include_text: true, allow_answers: false, allow_prompts: false }
    }

    #[test]
    fn what_waits_for_the_agenda_survives_the_end_of_the_helper() {
        let temp = TempDir::new();
        let room = with_way(&temp);
        let prompt = || SessionReport { task: Some("I want one room where I see all my Claudes".into()), ..report("a", SessionStatus::Working) };
        room.apply(&prompt());
        assert_eq!(1, room.heard_for_test().len());
        room.save(true).unwrap();
        drop(room);
        let again = with_way(&temp).heard_for_test();
        assert_eq!(1, again.len());
    }

    #[test]
    fn a_clicked_answer_after_a_restart_is_not_their_words() {
        let temp = TempDir::new();
        let room = with_way(&temp);
        let ask = |at| SessionReport { sent_at: at, reply: true, answers: Some(vec!["Yes, delete the old page".into(), "No, keep it".into()]), ..report("a", SessionStatus::NeedsYou) };
        let now = time::now();
        room.apply(&SessionReport { sent_at: now - 9000, task: Some("Tidy up".into()), ..report("a", SessionStatus::Working) });
        room.apply(&ask(now - 8000));
        let click = |at| SessionReport { sent_at: at, task: Some("Yes, delete the old page".into()), ..report("a", SessionStatus::Working) };
        room.save(true).unwrap();
        let again = with_way(&temp);
        room.apply(&click(now - 100));
        again.apply(&click(now - 100));
        let (same, after) = (room.heard_for_test(), again.heard_for_test());
        assert!(same.is_empty() && after.is_empty());
    }

    #[test]
    fn a_message_has_the_name_of_its_project() {
        let temp = TempDir::new();
        for dir in ["shop/.git/worktrees/w1", "shop/api", "trees/w1/api", "plain/sub"] {
            std::fs::create_dir_all(temp.path(dir)).unwrap();
        }
        std::fs::write(temp.path("trees/w1/.git"), format!("gitdir: {}", temp.path("shop/.git/worktrees/w1"))).unwrap();
        for (folder, name) in [(temp.path("shop/api"), "shop"), (temp.path("trees/w1/api"), "shop"), (temp.path("plain/sub"), "sub"), (r"C:\code\shop\".into(), "shop"), ("/srv/shop/".into(), "shop"), (String::new(), "")] {
            assert_eq!(name, project_name(&folder), "{folder}");
        }
    }

    #[test]
    fn who_counts_for_the_agenda_and_how_often() {
        let temp = TempDir::new();
        let room = with_way(&temp);
        let now = time::now();
        let tell = |at: i64, change: &dyn Fn(&mut SessionReport)| {
            let mut r = SessionReport { sent_at: now - 60_000 + at, task: Some(format!("I want wish {at} for the whole project")), ..report("a", SessionStatus::Working) };
            change(&mut r);
            room.apply(&r);
        };
        tell(0, &|_| {});
        tell(1000, &|r| r.steers = true);
        tell(2000, &|r| r.detail = r.task.clone());
        // Exactly the same report again.
        tell(2000, &|_| {});
        // A step has overtaken the prompt.
        room.apply(&SessionReport { sent_at: now - 50_000, action: Some("cargo".into()), ..report("a", SessionStatus::Working) });
        tell(9000, &|_| {});
        let before = room.heard_for_test().len();
        for other in [&|r: &mut SessionReport| r.agent = Some("x".into()) as _, &|r: &mut SessionReport| r.not_typed = true, &|r: &mut SessionReport| r.goes_on = true, &|r: &mut SessionReport| r.ended = true,
            &|r: &mut SessionReport| r.task = Some("Continue where you left off".into()), &|r: &mut SessionReport| r.task = Some("Go on where you stopped. First check what is already done.".into())] as [&dyn Fn(&mut SessionReport); 6] {
            tell(20_000, other);
        }
        tell(21_000, &|r| { r.session_id = "side".into(); r.t3_environment = Some("e".into()); r.t3_thread = Some(format!("{}x", classroom_core::Aside::THREAD)); });
        tell(22_000, &|r| { r.session_id = "child".into(); r.t3_parent = Some("p".into()); });
        assert_eq!(before, room.heard_for_test().len());
    }

    #[test]
    fn a_forgotten_rule_goes_from_the_agenda_too_and_no_page_gets_that() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let file = folder(&dir).join(agenda::FILE);
        std::fs::write(&file, "## Goals\n- A page that needs no help (2026-05-04)\n- Zebras everywhere (2026-05-04)\n").unwrap();
        let room = Room::load(&dir, Weak::new());
        room.act(RoomAct::Way { on: true });
        room.act(RoomAct::Rule { text: "The page needs no help".into() });
        assert!(!room.latest().1.contains("Zebras"));
        room.act(RoomAct::Forget { id: state(&room).way[0].id.clone() });
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(state(&room).way.is_empty() && !text.contains("no help") && text.contains("Zebras"));
    }

    fn with_agenda(temp: &TempDir, text: &str) -> (PathBuf, PathBuf) {
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let file = folder(&dir).join(agenda::FILE);
        std::fs::write(&file, text).unwrap();
        (dir, file)
    }

    #[test]
    fn what_is_kept_only_this_time_goes_from_the_agenda_too() {
        let temp = TempDir::new();
        let (dir, file) = with_agenda(&temp, "## Character\n- Wants PNGs of each UI change (2026-05-04)\n- Zebras everywhere (2026-05-04)\n");
        let room = Room::load(&dir, Weak::new());
        room.act(RoomAct::Way { on: true });
        assert!(room.way.offer(classroom_core::Offer { rule: Rule { words: "PNGs of each UI change".into(), ..Default::default() }, key: "a".into() }));
        room.act(RoomAct::Drop { id: room.way.offers()[0].rule.id.clone() });
        assert_eq!(1, room.way.never().len());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("PNG"), "{text}");
    }

    #[test]
    fn the_questions_know_the_agenda_as_it_is_now_and_nobody_else_does() {
        static TEXT: Mutex<String> = Mutex::new(String::new());
        let temp = TempDir::new();
        let (dir, file) = with_agenda(&temp, "## Goals\n- Zebras everywhere (2026-05-04)\n");
        let room = Arc::new_cyclic(|me| {
            let mut room = Room::load(&dir, me.clone());
            room.asks.desk.ways = vec![|_, text, _, _| { *lock(&TEXT) = text.into(); Ok(r#"{"ask": false}"#.into()) }];
            room
        });
        room.act(RoomAct::Way { on: true });
        room.way.keep_for_test(Rule { id: "r".into(), words: "The card stays clean".into(), ..Default::default() });
        for (key, word) in [("a", "Zebras"), ("b", "Giraffes")] {
            std::fs::write(&file, format!("## Goals\n- {word} everywhere (2026-05-04)\n")).unwrap();
            let start = time::now() - MINUTE;
            let chat = SessionReport { folder: Some("/w".into()), ..report(key, SessionStatus::Working) };
            room.apply(&SessionReport { sent_at: start, task: Some("Add a colour picker".into()), ..chat.clone() });
            for step in 1..=3 {
                room.apply(&SessionReport { sent_at: start + step * SECOND, action: Some("edit".into()), detail: Some("Edit: card.js".into()), call: Some(step.to_string()), ..chat.clone() });
                room.apply(&SessionReport { sent_at: start + step * SECOND + 1, action: Some("edit".into()), detail: Some("Edit: card.js".into()), action_done: true, call: Some(step.to_string()), ..chat.clone() });
            }
            room.look_after();
            while room.asks.is_busy() { std::thread::sleep(Duration::from_millis(5)); }
            assert!(lock(&TEXT).contains(&format!("- Goals: \"{word} everywhere\"")), "{}", lock(&TEXT));
            assert!(!room.latest().1.contains(word));
        }
        room.save(true).unwrap();
        for entry in std::fs::read_dir(&dir).unwrap().chain(std::fs::read_dir(folder(&dir)).unwrap()).flatten().filter(|e| e.path().is_file() && e.path() != file) {
            assert!(!String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap()).contains("Giraffes"), "{:?}", entry.path());
        }
    }

    #[test]
    fn changed_files_are_off_at_first_and_remembered() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let room = Room::load(&dir, Weak::new());
        assert!(!state(&room).changed_files && !room.latest().1.contains("changedFiles"), "an older page gets what it knows");
        for on in [true, false] {
            room.act(serde_json::from_str(&format!(r#"{{"act":"files","on":{on}}}"#)).unwrap());
            assert_eq!((on, on), (state(&room).changed_files, state(&Room::load(&dir, Weak::new())).changed_files));
        }
    }

    #[test]
    fn the_rules_of_the_person_are_theirs_alone() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        let project = temp.path("project");
        std::fs::create_dir(folder(&dir)).unwrap();
        std::fs::create_dir(&project).unwrap();
        std::fs::write(Path::new(&project).join("CLAUDE.md"), "# Rules\n- Gathered.\n").unwrap();
        let room = Room::load(&dir, Weak::new());
        let act = |json: &str| room.act(serde_json::from_str(json).unwrap());
        let is_hidden = |room: &Room| ["knowsWay", "\"way\"", "offers", "waySays", "nudge", "Zebra", "Gathered"].iter().all(|word| !room.latest().1.contains(word));
        let here = SessionReport { machine: process::machine_name(), folder: Some(project.clone()), task: Some("Fix it".into()), ..report("a", SessionStatus::Working) };
        room.apply(&here);
        room.apply(&SessionReport { session_id: "far".into(), machine: "other".into(), ..here.clone() });
        room.apply(&SessionReport { session_id: "silent".into(), task: None, ..here });
        for json in [r#"{"act":"rule","text":"Zebra"}"#, r#"{"act":"gather","key":"a"}"#] {
            assert_eq!(None, act(json));
        }
        assert!(is_hidden(&room) && room.way.rules().is_empty() && room.way.offers().is_empty(), "it is off at first");

        act(r#"{"act":"way","on":true}"#);
        assert!(state(&room).knows_way && state(&Room::load(&dir, Weak::new())).knows_way);
        act(r#"{"act":"rule","text":"No Zebra."}"#);
        assert!(act(r#"{"act":"gather","key":"far"}"#).is_some() && act(r#"{"act":"gather","key":"silent"}"#).is_some() && act(r#"{"act":"gather","key":"x"}"#).is_some());
        assert!(state(&room).offers.is_empty());
        assert_eq!(None, act(r#"{"act":"gather","key":"a"}"#));
        let (rule, offer) = (state(&room).way[0].clone(), state(&room).offers[0].clone());
        assert_eq!(("No Zebra.", "Gathered.", 1), (&*rule.words, &*offer.rule.words, state(&room).way.len()));
        act(&format!(r#"{{"act":"keep","id":"{}"}}"#, offer.rule.id));
        assert_eq!((2, 0), (state(&room).way.len(), state(&room).offers.len()));

        let ask = |room: &Room| room.store.set_nudge("a", Some(classroom_core::Nudge { rule: rule.id.clone(), because: rule.words.clone(), say: "Is there a Zebra?".into(), ..Default::default() }));
        assert!(ask(&room));
        act(r#"{"act":"way","on":false}"#);
        assert!(is_hidden(&room) && is_hidden(&Room::load(&dir, Weak::new())));
        act(r#"{"act":"way","on":true}"#);
        assert_eq!(2, state(&room).way.len(), "they were only hidden");

        // Also the copy from the last start forgets it.
        assert!(ask(&room));
        room.save(true).unwrap();
        let room = Room::load(&dir, Weak::new());
        let holds = |name: &str| std::fs::read_to_string(folder(&dir).join(name)).unwrap().contains("Zebra");
        assert!(holds(COPY) && holds("sessions.json") && holds(way::FILE));
        room.act(RoomAct::Forget { id: rule.id.clone() });
        // Its question is gone. The words stay with what is never offered again, until the person brings them back.
        assert!(!holds(COPY) && !holds("sessions.json"));
        let now = state(&room);
        assert_eq!((1, "No Zebra."), (now.way.len(), &*now.never[0].words));
        room.act(RoomAct::Back { id: rule.id.clone() });
        assert_eq!((2, 0), (state(&room).way.len(), state(&room).never.len()));
    }

    #[test]
    fn a_program_that_two_chats_miss_is_told_on_a_card() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let room = Room::load(&dir, Weak::new());
        let step = |id: &str, event: &str, more: &str| {
            let hook = format!(r#"{{"hook_event_name":"{event}","session_id":"{id}","cwd":"/w","tool_name":"Bash","tool_input":{{"command":"jq .key secret.json"}}{more}}}"#);
            room.apply(&hook_translator::translate(&Json::parse(&hook).unwrap(), time::now(), &process::machine_name(), true).unwrap());
            std::thread::sleep(Duration::from_millis(5));
        };
        let miss = |id: &str| step(id, "PostToolUseFailure", r#","error":"Exit code 127\nbash: jq: command not found""#);
        let heads = |room: &Room| state(room).tables.iter().filter_map(|s| Some(s.idea(time::now())?.head.clone())).collect::<Vec<_>>();
        ["a", "b"].iter().for_each(|id| miss(id));
        assert!(heads(&room).is_empty(), "the person wants no monitoring");
        room.act(RoomAct::Monitoring { on: true });
        // Also with the teacher, who takes away old tips of its own.
        room.act(RoomAct::Watch { on: true });
        room.look_after();
        let hint = heads(&room);
        assert!(hint.len() == 1 && hint[0].starts_with("jq is missing ") && !room.latest().1.contains("secret"), "{hint:?}");
        room.save(true).unwrap();
        assert_eq!(hint, heads(&Room::load(&dir, Weak::new())), "after a restart");
        step("c", "PostToolUse", r#","tool_response":{"stdout":"1","stderr":""}"#);
        assert!(heads(&room).is_empty());
    }

    #[test]
    fn serious_mode_is_remembered_and_has_no_sofa_in_its_words() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let mut room = Room::load(&dir, Weak::new());
        room.settle = |_, _| Err("is still running".into());
        let hear = |status: SessionStatus| ["a", "b"].map(|id| {
            room.apply(&SessionReport { t3_environment: Some("e".into()), t3_thread: Some(id.into()), machine: process::machine_name(), ..report(id, status) });
        });
        hear(SessionStatus::Working);
        room.note_time(false).unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        room.note_time(false).unwrap();
        hear(SessionStatus::Finished);
        assert!(!state(&room).serious && !room.latest().1.contains("serious"), "an older page gets what it knows");
        let act = |on: bool| room.act(serde_json::from_str(&format!(r#"{{"act":"serious","on":{on}}}"#)).unwrap());
        act(true);
        assert!(state(&room).serious && state(&Room::load(&dir, Weak::new())).serious);
        let words = room.act(RoomAct::Dismiss { key: "a".into() }).unwrap();
        assert!(!words.contains("sofa"), "{words}");
        // The page leaves out whoever rests, and shows them again later.
        assert_eq!((1, 1), (state(&room).tables.len(), state(&room).sofa.len()));
        let here = || {
            let work: serde_json::Value = serde_json::from_str(&room.work(4)).unwrap();
            work.as_array().unwrap().iter().map(|w| (w["key"].as_str().unwrap().to_owned(), w["here"] == true)).collect::<HashMap<_, _>>()
        };
        let both = |a: bool| HashMap::from([("a".to_owned(), a), ("b".to_owned(), true)]);
        assert_eq!(both(false), here(), "the timeline opens no card of whoever was removed");
        act(false);
        assert_eq!(both(true), here());
        assert!(!state(&room).serious && !state(&Room::load(&dir, Weak::new())).serious);
    }

    #[test]
    fn the_timeline_stays_after_a_restart() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let room = Room::load(&dir, Weak::new());
        room.apply(&report("a", SessionStatus::Working));
        room.note_time(false).unwrap();
        assert_eq!("[]", room.work(4));
        std::thread::sleep(Duration::from_millis(1100));
        room.note_time(false).unwrap();
        assert!(!folder(&dir).join("timeline.json").exists(), "not all the time");
        room.note_time(true).unwrap();
        room.save(true).unwrap();
        let work: serde_json::Value = serde_json::from_str(&Room::load(&dir, Weak::new()).work(i64::MAX)).unwrap();
        assert_eq!(("a", "1 s", "", true), (work[0]["key"].as_str().unwrap(), work[0]["workedFor"].as_str().unwrap(), work[0]["waitedFor"].as_str().unwrap(), work[0]["here"] == true));
    }

    #[test]
    fn a_click_shows_the_pull_request_that_we_know() {
        static SHOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        const LINK: &str = "https://github.com/me/blog/pull/12";
        let temp = TempDir::new();
        let room = Room { browse: |link| { lock(&SHOWN).push(link.into()); Opened::App }, ..Room::load(Path::new(&temp.path("")), Weak::new()) };
        room.apply(&report("plain", SessionStatus::Working));
        room.apply(&SessionReport { action_done: true, pull: Some(classroom_core::PullNews::Opened(LINK.into())), ..report("a", SessionStatus::Working) });
        let review = |key: &str| room.act(RoomAct::Review { key: key.into() });
        assert_eq!([Some(GONE), Some(NO_ADDRESS), None, None], [LINK, "plain", "a", "a"].map(review));
        assert_eq!(vec![LINK], *lock(&SHOWN), "a double click shows it once");
    }

    #[test]
    fn opens_only_threads_of_known_sessions_and_not_all_the_time() {
        static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let temp = TempDir::new();
        let room = Room { open: |link| { lock(&OPENED).push(link.into()); Opened::App }, ..Room::load(Path::new(&temp.path("")), Weak::new()) };
        room.apply(&report("plain", SessionStatus::Working));
        room.apply(&SessionReport { t3_environment: Some("env".into()), t3_thread: Some("a/../b".into()), ..report("t3", SessionStatus::Working) });
        room.apply(&SessionReport { t3_environment: Some("env".into()), t3_thread: Some("b".into()), ..report("t3b", SessionStatus::Working) });
        let open = |key: &str| room.act(RoomAct::Open { key: key.into() });
        for key in ["other", "", "t3code://threads/env/x", "https://evil.example"] {
            assert_eq!(Some(GONE), open(key), "{key}");
        }
        assert_eq!([Some(NOT_FROM_T3), None, None], ["plain", "t3", "t3"].map(open));
        assert_eq!(vec!["t3code://threads/env/a%2F%2E%2E%2Fb"], *lock(&OPENED));
        // Another one soon after is not lost, it only has to wait. But of many at once, only one is opened.
        let start = Instant::now();
        let mut answers = std::thread::scope(|scope| [(); 3].map(|()| scope.spawn(|| open("t3b"))).map(|work| work.join().unwrap()));
        answers.sort_unstable();
        assert_eq!([None; 3], answers, "the same one");
        assert!(start.elapsed() > OPEN_EVERY / 2);
        assert_eq!(vec!["t3code://threads/env/a%2F%2E%2E%2Fb", "t3code://threads/env/b"], *lock(&OPENED));
        room.apply(&SessionReport { t3_environment: Some("env".into()), t3_thread: Some("c".into()), ..report("t3c", SessionStatus::Working) });
        let mut answers = std::thread::scope(|scope| ["t3", "t3c"].map(|key| scope.spawn(move || open(key))).map(|work| work.join().unwrap()));
        answers.sort_unstable();
        assert_eq!([None, Some(TOO_FAST)], answers);
        assert_eq!(3, lock(&OPENED).len());
    }

    #[test]
    fn the_entry_in_t3_code_says_who_waits_or_has_finished() {
        let temp = TempDir::new();
        let room = Room::load(Path::new(&temp.path("")), Weak::new());
        let now = |id: &str, status| room.apply(&SessionReport { sent_at: time::now(), session_id: id.into(), status: Some(status), ..Default::default() });
        assert_eq!("Classroom", room.title());
        now("a", SessionStatus::Working);
        assert_eq!("Classroom", room.title());
        now("b", SessionStatus::Finished);
        assert_eq!("Classroom · 1 finished", room.title());
        now("a", SessionStatus::NeedsYou);
        assert_eq!("Classroom · 1 needs you", room.title());
        now("a", SessionStatus::Working);
        room.act(RoomAct::Dismiss { key: "b".into() });
        assert_eq!("Classroom", room.title(), "on the sofa, nobody waits");
        let close = |id: &str| room.apply(&SessionReport { sent_at: time::now(), session_id: id.into(), ended: true, ..Default::default() });
        close("a");
        assert_eq!("Classroom", room.title(), "a ghost");
        now("c", SessionStatus::Finished);
        close("c");
        assert_eq!("Classroom · 1 finished", room.title(), "it still waves");
    }

    #[test]
    fn nobody_is_left_out_while_another_one_works() {
        let turns: Arc<Turns> = Arc::default();
        let done: Arc<AtomicUsize> = Arc::default();
        let work: Vec<_> = (0..Turns::MOST)
            .map(|_| {
                let (turn, done) = (turns.take().unwrap(), done.clone());
                std::thread::spawn(move || {
                    let _now = turn.wait();
                    let before = done.load(Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                    done.store(before + 1, Ordering::SeqCst);
                })
            })
            .collect();
        work.into_iter().for_each(|w| w.join().unwrap());
        assert_eq!((Turns::MOST, 0), (done.load(Ordering::SeqCst), turns.count.load(Ordering::Relaxed)));
        let all: Vec<_> = (0..Turns::MOST).map(|_| turns.take().unwrap()).collect();
        assert!(turns.take().is_none(), "nobody can pile up work without end");
        drop(all);
        assert!(turns.take().is_some());
    }

    #[test]
    fn a_question_by_the_way_goes_into_a_side_chat_of_its_session() {
        static ASKED: Mutex<Vec<[String; 3]>> = Mutex::new(Vec::new());
        let temp = TempDir::new();
        let ask = |_: &Path, thread: &str, words: &str, id: &str| {
            lock(&ASKED).push([thread, words, id].map(str::to_owned));
            Ok(())
        };
        let room = Room { ask, ..Room::load(Path::new(&temp.path("")), Weak::new()) };
        let place = SessionReport { t3_environment: Some("env".into()), t3_thread: Some("t".into()), machine: process::machine_name(), ..Default::default() };
        room.apply(&SessionReport { sent_at: time::now(), session_id: "a".into(), status: Some(SessionStatus::Working), ..place });
        let say = |key: &str, text: &str| room.act(RoomAct::Ask { key: key.into(), text: text.into(), id: "1".into() });
        assert_eq!([Some(GONE), None, None], [say("b", "Why?"), say("a", "  "), say("a", " Which port? ")]);
        assert_eq!(vec![["t", "Which port?", "1"].map(str::to_owned)], *lock(&ASKED));
    }

    #[test]
    fn a_click_after_a_failure_is_no_double_click() {
        static TIMES: AtomicUsize = AtomicUsize::new(0);
        let temp = TempDir::new();
        let open = |_: &str| if TIMES.fetch_add(1, Ordering::Relaxed) == 0 { Opened::Nobody } else { Opened::App };
        let room = Room { open, ..Room::load(Path::new(&temp.path("")), Weak::new()) };
        room.apply(&SessionReport { t3_environment: Some("env".into()), t3_thread: Some("t".into()), ..report("a", SessionStatus::Working) });
        let click = || room.act(RoomAct::Open { key: "a".into() });
        assert!(room.begins_here());
        assert_eq!([Some(NOT_OPENED), None, None], [click(), click(), click()]);
        assert!(!room.begins_here(), "T3 Code may have started only for that chat");
        *lock(&room.opened) = None;
        room.act(RoomAct::Start { on: false });
        assert!(!room.begins_here());
        assert_eq!(2, TIMES.load(Ordering::Relaxed));
    }

    #[test]
    fn a_note_leads_to_its_claude_in_the_room_and_opens_no_chat() {
        let temp = TempDir::new();
        let open = |link: &str| if link.contains("/t") && !link.contains("classroom") { panic!("a chat") } else { Opened::App };
        let room = Room { open, ..Room::load(Path::new(&temp.path("")), Weak::new()) };
        room.apply(&SessionReport { t3_environment: Some("env".into()), t3_thread: Some("t".into()), ..report("a", SessionStatus::NeedsYou) });
        let whom = || serde_json::from_str::<RoomState>(&room.latest().1).unwrap().look_at;
        assert_eq!(None, whom());
        room.noticed(None);
        assert_eq!(None, whom(), "nobody in particular");
        let before = room.latest().0;
        room.noticed(Some("a"));
        assert_eq!(Some("a"), whom().map(|to| to.key).as_deref());
        assert!(room.latest().0 > before, "the page hears of it");
        // A page that is opened much later stays as it is.
        lock(&room.look_at).as_mut().unwrap().at -= LOOK_AT_FOR;
        room.ring(|state| state.news += 1);
        assert_eq!(None, whom());
    }

    #[test]
    fn says_what_went_wrong_with_a_link() {
        let temp = TempDir::new();
        let load = |open| {
            let room = Room { open, ..Room::load(Path::new(&temp.path("")), Weak::new()) };
            let place = SessionReport { t3_environment: Some("env".into()), t3_thread: Some("classroom-1".into()), ..Default::default() };
            room.apply(&SessionReport { sent_at: time::now(), session_id: "a".into(), status: Some(SessionStatus::Working), ..place });
            room.act(RoomAct::Open { key: "a".into() })
        };
        assert_eq!(Some(NOT_OPENED), load(|_| Opened::Nobody));
        // The person wrote in the thread that holds this page.
        std::fs::write(temp.path("t3-room.json"), r#"{"id":"classroom-1","is_begun":true,"is_made":true}"#).unwrap();
        assert_eq!(Some(BEHIND), load(|_| Opened::App));
    }

    #[test]
    fn time_alone_is_news_only_if_it_changes_somebody() {
        let start = time::now();
        let one = |beat: Option<Time>| Session { session_id: "a".into(), status: SessionStatus::Working, first_seen: start, last_seen: start, last_sent_at: start, last_beat: beat, ..Default::default() };
        let at = |s: Session, now| {
            let look = Look { tables: vec![Arc::new(s)], ..Default::default() };
            Written::default().room(&look, &RoomState::new(&look, Vec::new(), String::new()), now).1
        };
        let (minute, hour) = (classroom_core::MINUTE, classroom_core::HOUR);
        assert_eq!(at(one(Some(start)), start), at(one(Some(start + minute)), start + minute), "one more heartbeat");
        assert_ne!(at(one(Some(start)), start), at(one(Some(start)), start + hour), "lost");
        assert_ne!(at(one(None), start), at(one(None), start + hour), "quiet");
        assert_eq!(at(one(None), start), at(one(None), start + minute));
    }

    #[test]
    fn only_steps_wait_for_the_end_of_a_pause() {
        let temp = TempDir::new();
        let room = Room::load(Path::new(&temp.path("")), Weak::new());
        room.apply(&report("a", SessionStatus::Working));
        let mut viewer = room.enter().unwrap();
        // The shortest of some: this computer can be busy.
        let mut pause = |news: &dyn Fn()| {
            (0..5).map(|_| {
                viewer.latest();
                news();
                let start = Instant::now();
                viewer.pause();
                start.elapsed()
            }).min().unwrap()
        };
        let step = || room.apply(&SessionReport { activity: Some(format!("{:?}", time::now())), ..report("a", SessionStatus::Working) });
        assert!(pause(&|| {}) >= GATHER && pause(&step) >= GATHER);
        room.act(RoomAct::Viewed { key: "b".into() });
        assert!(pause(&step) >= GATHER, "the card of another one is open");
        room.act(RoomAct::Viewed { key: "a".into() });
        let time = pause(&step);
        assert!((AT_LEAST..GATHER).contains(&time), "its card is open: {time:?}");
        room.act(RoomAct::Viewed { key: String::new() });
        let asks = std::cell::Cell::new(false);
        let turn = || {
            asks.set(!asks.get());
            room.apply(&report("a", if asks.get() { SessionStatus::NeedsYou } else { SessionStatus::Working }));
        };
        let click = || { room.act(RoomAct::Rename { key: "a".into(), name: "Bo".into() }); };
        for (what, news) in [("status", &turn as &dyn Fn()), ("click", &click)] {
            let time = pause(news);
            assert!((AT_LEAST..GATHER).contains(&time), "{what}: {time:?}");
        }
    }

    #[test]
    fn only_who_has_changed_is_written_again() {
        let one = |id: &str| Arc::new(Session { session_id: id.into(), nickname: format!("I am {id}"), ..Default::default() });
        let mut look = Look { tables: vec![one("a"), one("b")], sofa: vec![one("c")], ..Default::default() };
        let mut written = Written::default();
        let mut check = |look: &Look| {
            let state = RoomState::new(look, vec!["me".into()], "Smirks".into());
            let before: Vec<_> = written.0.values().map(|text| text.json.get().as_ptr()).collect();
            let (text, looks) = written.room(look, &state, time::now());
            assert_eq!(serde_json::to_string(&state).unwrap(), *text);
            (looks, written.0.len(), written.0.values().filter(|text| !before.contains(&text.json.get().as_ptr())).count())
        };
        let (first, all, new) = check(&look);
        assert_eq!((3, 3), (all, new));
        assert_eq!((first, 3, 0), check(&look));
        // The text that is kept still holds the old one, so this is a new session elsewhere in memory.
        Arc::make_mut(&mut look.tables[1]).activity = "Next".into();
        let (second, all, new) = check(&look);
        assert!(first != second && (all, new) == (3, 1));
        look.sofa.clear();
        assert_eq!(2, check(&look).1, "nobody is kept who left");
    }

    #[test]
    fn a_heartbeat_reaches_those_who_come_later_and_nobody_else() {
        let temp = TempDir::new();
        let room = Room::load(Path::new(&temp.path("")), Weak::new());
        let start = report("a", SessionStatus::Working);
        room.apply(&start);
        let beat = || SessionReport { beat: true, happened_at: Some(start.sent_at), ..report("a", SessionStatus::Working) };
        room.apply(&beat());
        let first = room.latest();
        std::thread::sleep(Duration::from_millis(20));
        room.apply(&beat());
        assert_eq!(first, room.latest(), "nobody is told");
        lock(&room.told).made = None; // Some seconds later.
        let second = room.latest();
        assert_eq!(first.0, second.0);
        assert_ne!(first.1, second.1);
    }

    #[test]
    fn a_new_status_is_saved_soon_and_a_heartbeat_never() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir(folder(&dir)).unwrap();
        let room = Room::load(&dir, Weak::new());
        let file = folder(&dir).join("sessions.json");
        let is_saved = |all| {
            room.save(all).unwrap();
            std::fs::remove_file(&file).is_ok()
        };
        let beat = SessionReport { beat: true, happened_at: Some(time::now()), ..report("a", SessionStatus::Working) };
        room.apply(&report("a", SessionStatus::Working));
        assert!(room.wait_for_name(Instant::now()) && !room.wait_for_name(Instant::now()));
        room.apply(&beat);
        assert_eq!([true, false], [is_saved(false), is_saved(false)]);
        room.apply(&SessionReport { sent_at: time::now(), ..beat });
        assert!(!is_saved(true), "nothing new");
        room.apply(&SessionReport { activity: Some("Next".into()), ..report("a", SessionStatus::Working) });
        assert_eq!([false, true], [is_saved(false), is_saved(true)], "a step can wait");
        assert!(!room.wait_for_name(Instant::now()));
        room.apply(&report("a", SessionStatus::NeedsYou));
        assert!(is_saved(false) && room.wait_for_name(Instant::now()));
    }

    #[test]
    fn shows_only_documents_that_a_session_here_has_read() {
        let temp = TempDir::new();
        let path = temp.path("a b.md");
        std::fs::write(&path, "# Hello").unwrap();
        let room = Room::load(Path::new(&temp.path("")), Weak::new());
        let docs = vec![ReadDoc { path: path.clone(), at: time::now(), agent: String::new(), agent_name: String::new() }];
        room.apply(&SessionReport { machine: process::machine_name(), docs: Some(docs.clone()), ..report("here", SessionStatus::Working) });
        room.apply(&SessionReport { machine: "elsewhere".into(), docs: Some(docs), ..report("there", SessionStatus::Working) });
        assert_eq!(Some("# Hello"), room.doc("here", 0).as_deref());
        for (key, number) in [("here", 1), ("here", usize::MAX), ("there", 0), ("nobody", 0), ("", 0), (&*path, 0)] {
            assert_eq!(None, room.doc(key, number), "{key} {number}");
        }
    }

    #[test]
    fn a_page_that_comes_while_the_last_one_leaves_misses_nothing() {
        let temp = TempDir::new();
        let room = Room::load(Path::new(&temp.path("")), Weak::new());
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    for _ in 0..100_000 {
                        let _viewer = room.enter().unwrap();
                        let (number, text) = room.latest();
                        assert!(number > 0 && text.starts_with('{'), "an empty message");
                    }
                });
            }
        });
        // The same number always means the same people, also after nobody has looked for a while.
        let viewer = room.enter().unwrap();
        room.apply(&report("a", SessionStatus::Working));
        let before = room.latest().0;
        drop(viewer);
        room.apply(&report("b", SessionStatus::Working));
        assert!(room.latest().0 > before);
    }

    #[test]
    fn numbers_change_only_with_the_text() {
        let temp = TempDir::new();
        let room = Room::load(Path::new(&temp.path("")), Weak::new());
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

    #[test]
    fn what_agents_do_goes_to_the_page() {
        let mut one = Session { session_id: "a".into(), ..Default::default() };
        one.aides = vec![Arc::new(Session { session_id: "x".into(), dod: "All is well".into(), ..Default::default() })];
        let mut written = Written::default();
        let mut write = |one: &Session| {
            let look = Look { tables: vec![Arc::new(one.clone())], ..Default::default() };
            written.room(&look, &RoomState::new(&look, Vec::new(), String::new()), 0)
        };
        let (text, before) = write(&one);
        let state: RoomState = serde_json::from_str(&text).unwrap();
        assert_eq!("All is well", state.aides[0].dod);
        Arc::make_mut(&mut one.aides[0]).dod = "Almost".into();
        assert_ne!(before, write(&one).1, "that is news");
    }
}
