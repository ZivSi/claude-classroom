use crate::session::Aside;
use crate::boost::is_boost;
use crate::listeners::Listeners;
use crate::room_state::hash_without_beats;
use crate::session::clean_agents;
use crate::text::clean;
use crate::{Verdict, Worry, json, plain_task, time, Ask, Clock, Question, ReadDoc, Session, SessionReport, SessionStatus, SubAgent, Time, DAY, HOUR, MINUTE, SECOND};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A status change worth telling the person about.
#[derive(Clone, Debug)]
pub struct StatusChange {
    pub session: Arc<Session>,
    /// None for a new session.
    pub before: Option<SessionStatus>,
}

/// A session that ended or was removed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Goodbye {
    /// Reporter clock: anything up to then is old news.
    #[serde(default = "time::never", with = "time::iso")]
    pub sent_at: Time,
    /// Hub clock: when it was last needed.
    #[serde(default = "time::never", with = "time::iso")]
    pub at: Time,
    /// The person removed it from the room, but it goes on.
    #[serde(default)]
    pub removed: bool,
}

/// What the hub keeps while it is off.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSessions {
    #[serde(default = "time::never", with = "time::iso")]
    pub saved_at: Time,
    #[serde(default, deserialize_with = "json::known")]
    pub sessions: Vec<Session>,
    #[serde(default, deserialize_with = "json::known_map")]
    pub ended: BTreeMap<String, Goodbye>,
    /// Finished tasks of sessions that left.
    #[serde(default, deserialize_with = "json::known")]
    pub completed: Vec<Session>,
    /// In the order of their tables.
    #[serde(default, deserialize_with = "json::known")]
    pub accounts: Vec<String>,
    /// The person sends finished tasks to the sofa. False in files from when they went by themselves.
    #[serde(default)]
    pub dismissals: bool,
    /// The latest last.
    #[serde(default, deserialize_with = "json::known")]
    pub names: Vec<Nickname>,
    /// What the agents of each session do. See `Session::aides`.
    #[serde(default, deserialize_with = "json::known_map")]
    pub aides: BTreeMap<String, Vec<Session>>,
}

/// What the person calls a session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Nickname {
    pub session_id: String,
    pub name: String,
}

/// Everybody in the room.
#[derive(Clone, Debug, Default)]
pub struct Look {
    /// Who sits at the tables, in seat order.
    pub tables: Vec<Arc<Session>>,
    /// The finished tasks, latest first.
    pub sofa: Vec<Arc<Session>>,
    /// Those of them whose chair at the table is kept free, because the session is still open and finished today.
    pub kept: Vec<Arc<Session>>,
    /// Sessions that work as agents of others. They sit with those, whose `agents` have their ids.
    pub helpers: Vec<Arc<Session>>,
}

impl Look {
    /// What the agents of those at the tables do. See `Session::aides`.
    pub fn aides(&self) -> impl Iterator<Item = &Arc<Session>> {
        self.tables.iter().flat_map(|s| &s.aides)
    }
}

const MAX_SESSIONS: usize = 500;
/// So many finished sessions rest at the same time. The oldest leaves first.
pub const MAX_RESTING: usize = 20;

/// The hub's list of sessions. Thread-safe: reports arrive on web server threads.
pub struct SessionStore {
    clock: Arc<dyn Clock>,
    room: Mutex<Room>,
    changed: Listeners<dyn Fn() + Send + Sync>,
    status_changed: Listeners<dyn Fn(&StatusChange) + Send + Sync>,
}

/// What the lock protects.
struct Room {
    accounts: Vec<String>,
    sessions: BTreeMap<String, Arc<Session>>,
    /// So that late reports and heartbeats cannot bring them back.
    ended: BTreeMap<String, Goodbye>,
    /// Ghosts whose time was up. If only their computer slept, the next heartbeat returns them as they were.
    lost: BTreeMap<String, Arc<Session>>,
    /// Finished tasks of sessions that are closed. They rest on the sofa.
    completed: BTreeMap<String, Arc<Session>>,
    names: Vec<Nickname>,
    last_look: Time,
    ghosts_stay_for: Option<i64>,
}

impl SessionStore {
    const FORGET_AFTER: i64 = 24 * HOUR;
    /// How long finished tasks stay on the sofa.
    pub const REST_FOR: i64 = 7 * DAY;
    /// Reports with a clock further off than this are refused, which also limits replays.
    pub const MAX_CLOCK_DIFFERENCE: i64 = 10 * MINUTE;
    /// The longest name that a person can give.
    pub const MAX_NAME: usize = 40;
    const MAX_NAMES: usize = 2000;

    pub fn new(clock: Arc<dyn Clock>) -> Self {
        let room = Room {
            accounts: Vec::new(),
            sessions: BTreeMap::new(),
            ended: BTreeMap::new(),
            lost: BTreeMap::new(),
            completed: BTreeMap::new(),
            names: Vec::new(),
            last_look: clock.now(),
            ghosts_stay_for: Some(10 * MINUTE),
        };
        SessionStore { clock, room: Mutex::new(room), changed: Listeners::default(), status_changed: Listeners::default() }
    }

    fn room(&self) -> MutexGuard<'_, Room> {
        self.room.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn ghosts_stay_for(&self) -> Option<i64> {
        self.room().ghosts_stay_for
    }

    /// How long a ghost stays, or None to wait until someone removes it. 10 minutes at first.
    pub fn set_ghosts_stay_for(&self, ms: Option<i64>) {
        self.room().ghosts_stay_for = ms;
    }

    /// Called after any change, on the caller's thread. Not after a heartbeat that changes nothing to see: whoever shows the sessions has to
    /// `look` now and then anyway, or somebody seems to be lost.
    pub fn on_changed(&self, listener: Box<dyn Fn() + Send + Sync>) {
        self.changed.add(listener);
    }

    /// Called when a session's reported status changes, on the caller's thread.
    pub fn on_status_changed(&self, listener: Box<dyn Fn(&StatusChange) + Send + Sync>) {
        self.status_changed.add(listener);
    }

    /// Only without the lock.
    fn tell(&self, change: Option<StatusChange>) {
        self.changed.all().iter().for_each(|listener| listener());
        if let Some(change) = change {
            self.status_changed.all().iter().for_each(|listener| listener(&change));
        }
    }

    /// Whether a session of T3 Code is among them, whose thread can be settled at any time.
    pub fn knows_t3(&self) -> bool {
        let room = self.room();
        room.sessions.values().chain(room.completed.values()).any(|s| s.t3_thread.is_some())
    }

    pub fn is_clock_acceptable(&self, report: &SessionReport) -> bool {
        (report.sent_at - self.clock.now()).abs() <= Self::MAX_CLOCK_DIFFERENCE
    }

    /// Merges a report. Returns false if it was too late to matter.
    pub fn apply(&self, report: &SessionReport) -> bool {
        let mut change = None;
        let is_news;
        {
            let mut room = self.room();
            let key = clean(&report.session_id, 80);
            let now = self.clock.now();
            let title = (report.t3_title.is_some() || report.task_name.is_some()) && report.if_working && !report.ended;
            if title {
                let room = &mut *room;
                [&mut room.sessions, &mut room.completed, &mut room.lost].into_iter().filter_map(|p| p.get_mut(&key)).for_each(|s| {
                    let s = Arc::make_mut(s);
                    s.set_title(&report.t3_title);
                    s.name_task(&report.task_name);
                });
            }
            if title && report.hidden.is_none() {
                drop(room);
                self.tell(None);
                return true;
            }
            if let Some(hidden) = report.hidden.filter(|_| !report.ended) {
                room.hide(&key, hidden, report.archived, now);
                drop(room);
                self.tell(None);
                return true;
            }
            let mut only_beat = false;
            // It happened after all that is known here.
            let is_missed = report.beat && room.sessions.get(&key).zip(report.happened_at).is_some_and(|(s, at)| (s.last_sent_at + 1..=report.sent_at).contains(&at));
            let mut applied = if report.beat {
                room.apply_beat(&key, report, now, &mut change, &mut only_beat)
            } else {
                room.apply_event(&key, report, now, &mut change)
            };
            let mut has_more = false;
            // A thread of T3 Code that was settled together with its session.
            if let (true, Some(hidden)) = (applied, report.hidden) {
                has_more = true;
                room.hide(&key, hidden, report.archived, now);
                change = change.filter(|_| !hidden);
            }
            // Also from a report that is too late for anything else.
            if let (Some(session), Some(news)) = (room.sessions.get_mut(&key), &report.docs) {
                if let Cow::Owned(docs) = ReadDoc::after(&session.docs, news) {
                    Arc::make_mut(session).docs = docs;
                    has_more = true;
                }
            }
            let is_words = report.status.is_none() && report.todo.is_some();
            // Many steps end at the same moment, and each of them counts.
            if let Some(session) = room.sessions.get_mut(&key).filter(|s| !report.ended && (report.sent_at == s.task_sent_at || report.is_after(s.task_sent_at))) {
                if applied || has_more || report.action_done || report.own.is_some() {
                    let at = now - (now - report.sent_at).clamp(0, 5 * SECOND);
                    let session = Arc::make_mut(session);
                    let is_between = report.steers && session.trail.goes_on;
                    has_more |= session.trail.follow(report, &session.folder);
                    has_more |= session.follow_pull(report);
                    let before = session.plan.present().map(str::to_owned);
                    has_more |= if is_missed { session.plan.catch_up(report, at) } else { session.plan.follow(report, is_between, at) };
                    // What it said about that step is over as well.
                    if report.standing.is_none() && before.is_some() && session.plan.present() != before.as_deref() {
                        session.standing = None;
                    }
                    has_more |= session.follow_agent(report, at, now);
                    // The app was off or could not be reached when the turn ended, or the words of a quick turn came after its end.
                    let (is_over, is_stopped) = (session.status == SessionStatus::Finished, session.status == SessionStatus::Idle);
                    let can_miss = report.beat && is_over || is_words && (is_over || is_stopped);
                    has_more |= can_miss && session.plan.missed_end(is_stopped, session.last_sent_at, at);
                }
            }
            applied |= has_more;
            if !applied {
                return false;
            }
            change = change.filter(|c| room.is_for_the_person(&c.session, now));
            is_news = !only_beat || has_more;
        }
        if is_news {
            self.tell(change);
        }
        true
    }

    /// Whether a session still waits for the person to answer about a tool call.
    pub fn is_waiting(&self, key: &str, agent: &str, call: &str) -> bool {
        self.room().sessions.get(key).is_some_and(|s| s.ended_at.is_none() && s.questions.iter().any(|q| q.is_about(agent, call)))
    }

    /// The report about a question can be overtaken by another one from the same moment. A computer that waits for the answer
    /// is proof enough. An old question may have been answered while the app was off.
    pub fn asked(&self, ask: &Ask) {
        let mut change = None;
        {
            let mut room = self.room();
            let Some(session) = room.sessions.get_mut(&ask.session_id) else { return };
            if ask.sent_at - ask.asked_at > 5 * SECOND
                || session.ended_at.is_some()
                || session.questions.iter().any(|q| q.is_about(&ask.agent, &ask.call))
            {
                return;
            }
            let before = session.status;
            let s = Arc::make_mut(session);
            s.status = SessionStatus::NeedsYou;
            s.completed_at = None;
            s.activity = clean(&format!("Allow {}?", ask.tool), 200);
            s.action = clean(&ask.tool.to_lowercase(), 60);
            s.action_done = false;
            s.action_since = self.clock.now();
            s.questions.push(Question {
                agent: ask.agent.clone(),
                call: ask.call.clone(),
                at: ask.asked_at,
                activity: Some(s.activity.clone()),
                action: Some(s.action.clone()),
                error: None,
                reply: false,
            });
            if before != SessionStatus::NeedsYou {
                change = Some(StatusChange { session: session.clone(), before: Some(before) });
            }
        }
        self.tell(change);
    }

    /// The person answered in the app. Claude Code itself only tells when the tool has finished.
    pub fn answered(&self, key: &str, agent: &str, call: &str) {
        let mut change = None;
        {
            let mut room = self.room();
            let Some(session) = room.sessions.get_mut(key).filter(|s| s.questions.iter().any(|q| q.is_about(agent, call))) else { return };
            let before = session.status;
            let s = Arc::make_mut(session);
            s.questions.retain(|q| !q.is_about(agent, call));
            if s.questions.is_empty() {
                s.go_on(self.clock.now());
            } else {
                s.show_question();
            }
            if s.status != before {
                change = Some(StatusChange { session: session.clone(), before: Some(before) });
            }
        }
        self.tell(change);
    }

    /// The person answered it in T3 Code, on the card or there. `others`: something else still waits, and the oldest question was the answered one.
    /// Otherwise nothing is left that came until `at`.
    pub fn answered_there(&self, key: &str, others: bool, at: Time) {
        self.end_questions(key, &|q, oldest| if others { Some(q.at) == oldest } else { q.at <= at });
    }

    /// The same for the questions about these calls, and for all that came until `until`.
    pub fn answered_calls(&self, key: &str, calls: &[String], until: Time) {
        self.end_questions(key, &|q, _| q.at <= until || !q.call.is_empty() && calls.contains(&q.call));
    }

    /// `is_answered` gets a question that can be answered in T3 Code, and when the oldest of them came.
    fn end_questions(&self, key: &str, is_answered: &dyn Fn(&Question, Option<Time>) -> bool) {
        let mut change = None;
        {
            let mut room = self.room();
            let Some(session) = room.sessions.get_mut(key).filter(|s| s.status == SessionStatus::NeedsYou && s.ended_at.is_none()) else { return };
            let oldest = session.questions.iter().filter(|q| q.waits_in_t3()).map(|q| q.at).min();
            let is_over = |q: &Question| q.waits_in_t3() && is_answered(q, oldest);
            if !session.questions.iter().any(is_over) {
                return;
            }
            let s = Arc::make_mut(session);
            s.questions.retain(|q| !is_over(q));
            if s.questions.is_empty() {
                s.go_on(self.clock.now());
                change = Some(StatusChange { session: session.clone(), before: Some(SessionStatus::NeedsYou) });
            } else {
                s.show_question();
            }
        }
        self.tell(change);
    }

    /// Takes a session off the table or the sofa. It comes back when something happens in it.
    /// When a session has last said something, whether nobody sees it, and whether its last turn is over. None: nobody knows it.
    pub fn last_word(&self, key: &str) -> Option<(Time, bool, bool)> {
        let room = self.room();
        let known = room.sessions.get(key).or_else(|| room.completed.get(key)).or_else(|| room.lost.get(key));
        known.map(|s| (s.last_sent_at, s.hidden, matches!(s.status, SessionStatus::Finished | SessionStatus::Idle)))
    }

    /// The chats of a T3 Code with somebody who is in the room, also on the sofa.
    pub fn chats_of(&self, environment: &str) -> Vec<String> {
        let room = self.room();
        let all = room.sessions.values().chain(room.completed.values()).filter(|s| (!s.hidden || s.sent_off) && s.t3_environment.as_deref() == Some(environment));
        all.filter_map(|s| s.t3_thread.clone()).collect()
    }

    /// Everybody of an account goes, wherever they are.
    pub fn remove_account(&self, account: &str) {
        let keys: Vec<String> = {
            let room = self.room();
            let all = [&room.sessions, &room.completed, &room.lost].into_iter().flat_map(|place| place.iter());
            all.filter(|(_, s)| s.account_id == account).map(|(key, _)| key.clone()).collect()
        };
        for key in keys {
            self.remove(&key);
            let mut room = self.room();
            room.lost.remove(&key);
            room.ended.remove(&key); // They all come back if that account does.
        }
    }

    pub fn remove(&self, key: &str) {
        {
            let mut room = self.room();
            let now = self.clock.now();
            room.completed.remove(key);
            if let Some(old) = room.sessions.remove(key) {
                room.ended.insert(key.into(), Goodbye { sent_at: old.last_sent_at, at: now, removed: old.ended_at.is_none() });
            }
        }
        self.tell(None);
    }

    /// Removes all who rest there, also those for whom there was no place.
    pub fn clear_sofa(&self) {
        loop {
            let sofa = self.look().sofa;
            if sofa.is_empty() {
                break;
            }
            sofa.iter().for_each(|s| self.remove(s.key()));
        }
    }

    /// The person has seen that its task is done: it goes to the sofa. It comes back when something happens in it. Returns it if it has a
    /// thread in T3 Code, which the caller settles: whoever brings that back there brings it back to its table.
    pub fn dismiss(&self, key: &str) -> Option<Arc<Session>> {
        let gone = self.room().sessions.get_mut(key).filter(|s| s.waits_to_be_seen()).map(|s| {
            let session = Arc::make_mut(s);
            (session.dismissed, session.sent_off) = (true, true);
            s.clone()
        });
        self.tell(None);
        gone.filter(|s| s.t3_link().is_some())
    }

    /// Whoever rests goes back to its table, where it waits as before. Returns it if it has a thread in T3 Code, which the caller brings back there.
    pub fn bring_back(&self, key: &str) -> Option<Arc<Session>> {
        let back = {
            let now = self.clock.now();
            let mut guard = self.room();
            let room = &mut *guard;
            let rested = if room.sessions.contains_key(key) { None } else { room.completed.remove(key) };
            let is_closed = rested.is_some();
            if let Some(mut rested) = rested {
                Arc::make_mut(&mut rested).first_seen = now;
                room.sessions.insert(key.into(), rested);
            }
            room.sessions.get_mut(key).filter(|s| s.dismissed || is_closed).map(|s| {
                let session = Arc::make_mut(s);
                (session.dismissed, session.sent_off, session.hidden) = (false, false, false);
                s.clone()
            })
        };
        self.tell(None);
        back.filter(|s| s.t3_link().is_some())
    }

    /// The person calls it by this name from now on, also when it comes back after a restart. Empty: by its own name again.
    pub fn rename(&self, key: &str, name: &str) {
        {
            let mut guard = self.room();
            let room = &mut *guard;
            let name = clean(name, Self::MAX_NAME);
            room.names.retain(|n| n.session_id != key);
            if !name.is_empty() {
                room.names.push(Nickname { session_id: key.into(), name: name.clone() });
                let too_many = room.names.len().saturating_sub(Self::MAX_NAMES);
                room.names.drain(..too_many);
            }
            for people in [&mut room.sessions, &mut room.completed, &mut room.lost] {
                if let Some(s) = people.get_mut(key) {
                    Arc::make_mut(s).nickname.clone_from(&name);
                }
            }
        }
        self.tell(None);
    }

    /// Who sits where. Also drops sessions that have been silent too long.
    pub fn look(&self) -> Look {
        let mut room = self.room();
        let now = self.clock.now();
        let mut all = room.snapshot(now);
        room.completed.retain(|_, s| s.completed_at.is_none_or(|at| now - at <= Self::REST_FOR));
        // Whoever has finished stays at the table until the person sends it to the sofa. So only those that end with
        // unfinished work become ghosts.
        let helpers = room.gather_teams(&mut all, now);
        let rests = |s: &Session| s.completed_at.is_some() && s.dismissed && s.crew(now).next().is_none();
        let (mut sofa, mut tables): (Vec<_>, Vec<_>) = all.into_iter().partition(|s| rests(s));
        let mut today = None;
        let mut is_from_today = |s: &Session| {
            let today = *today.get_or_insert_with(|| time::local(now).day_number);
            s.completed_at.is_none_or(|at| time::local(at).day_number >= today)
        };
        let at_tables: Vec<String> = tables.iter().map(|t| t.key().to_owned()).collect();
        let has_a_team = |s: &Session| at_tables.iter().any(|t| t == s.key());
        let rested = room.completed.iter().filter(|(key, _)| !room.sessions.contains_key(*key)).map(|(_, s)| s);
        sofa.extend(rested.filter(|s| !s.is_away() && !s.is_aside() && !has_a_team(s) && room.leader_of(s).is_none()).cloned());
        sofa.sort_by(|a, b| b.completed_at.cmp(&a.completed_at).then_with(|| a.key().cmp(b.key())));
        sofa.truncate(MAX_RESTING);
        let mut asides: Vec<_> = room.sessions.values().chain(room.completed.values()).filter(|s| s.is_aside()).collect();
        asides.sort_by_key(|s| s.started_at);
        for s in asides {
            // The latest one stays.
            let Some(leader) = room.leader_of(s) else { continue };
            if let Some(leader) = tables.iter_mut().chain(&mut sofa).find(|l| l.key() == leader.key()) {
                Arc::make_mut(leader).aside = Some(Aside::of(s, now));
            }
        }
        let kept = sofa.iter().filter(|s| room.sessions.contains_key(s.key()) && s.gone_since(now).is_none() && is_from_today(s)).cloned().collect();
        Look { tables, sofa, kept, helpers }
    }

    /// Every account that had a table, in the order in which they first came. An account keeps its place when it has no
    /// session for a while, and when the app restarts.
    pub fn table_order(&self) -> Vec<String> {
        self.room().accounts.clone()
    }

    /// All sessions in seat order. Also drops sessions that have been silent too long.
    pub fn snapshot(&self) -> Vec<Arc<Session>> {
        self.room().snapshot(self.clock.now())
    }

    /// Whoever is at work or waits, by its key.
    pub fn at_work(&self, key: &str) -> Option<Arc<Session>> {
        self.room().sessions.get(key).cloned()
    }

    /// The person has answered this tip. Not if Claude has asked for something else since then.
    pub fn answer_tip(&self, key: &str, tip: &str) {
        let is_it = |s: &&mut Arc<Session>| !tip.is_empty() && s.tip == tip && !s.tip_answered;
        if self.room().sessions.get_mut(key).filter(is_it).map(|s| Arc::make_mut(s).tip_answered = true).is_some() {
            self.tell(None);
        }
    }

    /// The person has done something about it. Its words are still known: the message can come back as a prompt. Returns whether there was one.
    pub fn end_worry(&self, key: &str) -> bool {
        let worry = self.at_work(key).and_then(|s| s.worry.clone()).filter(|w| !w.is_over);
        worry.is_some_and(|w| self.set_worry(key, Some(Worry { is_over: true, ..w })))
    }

    /// What the teacher has seen, or None: nothing is wrong any more. Returns whether that is news.
    pub fn set_worry(&self, key: &str, worry: Option<Worry>) -> bool {
        let is_news = self.room().sessions.get_mut(key).filter(|s| s.worry != worry).map(|s| Arc::make_mut(s).worry = worry).is_some();
        if is_news {
            self.tell(None);
        }
        is_news
    }

    /// The person has sent the tip, or does not want it. Its words are still known, as with a worry.
    pub fn end_idea(&self, key: &str) -> bool {
        let idea = self.at_work(key).and_then(|s| s.idea.clone()).filter(|i| !i.is_over);
        idea.is_some_and(|i| self.set_idea(key, Some(Worry { is_over: true, ..i })))
    }

    /// The tip of the teacher, or None: there is nothing to say. Returns whether that is news.
    pub fn set_idea(&self, key: &str, idea: Option<Worry>) -> bool {
        let is_news = self.room().sessions.get_mut(key).filter(|s| s.idea != idea).map(|s| Arc::make_mut(s).idea = idea).is_some();
        if is_news {
            self.tell(None);
        }
        is_news
    }

    /// The person has sent the question, or does not want it now.
    pub fn end_nudge(&self, key: &str) -> bool {
        let nudge = self.at_work(key).and_then(|s| s.nudge.clone()).filter(|w| !w.is_over);
        nudge.is_some_and(|w| self.set_nudge(key, Some(crate::Nudge { is_over: true, ..w })))
    }

    /// What the person would ask it, or None. Returns whether that is news.
    pub fn set_nudge(&self, key: &str, nudge: Option<crate::Nudge>) -> bool {
        let is_news = self.room().sessions.get_mut(key).filter(|s| s.nudge != nudge).map(|s| Arc::make_mut(s).nudge = nudge).is_some();
        if is_news {
            self.tell(None);
        }
        is_news
    }

    /// Takes the questions of this rule from everybody, also from those on the sofa. None: all questions.
    pub fn clear_nudges(&self, rule: Option<&str>) {
        let mut room = self.room();
        let room = &mut *room;
        for session in room.sessions.values_mut().chain(room.lost.values_mut()).chain(room.completed.values_mut()) {
            if session.nudge.as_ref().is_some_and(|nudge| rule.is_none_or(|rule| nudge.rule == rule)) {
                Arc::make_mut(session).nudge = None;
            }
        }
    }

    /// The person has done something about what is missing.
    pub fn end_verdict(&self, key: &str) -> bool {
        let verdict = self.at_work(key).and_then(|s| s.verdict.clone()).filter(|v| !v.is_over);
        verdict.is_some_and(|v| self.set_verdict(key, Some(Verdict { is_over: true, ..v })))
    }

    /// Whether its task is really done. Returns whether that is news.
    pub fn set_verdict(&self, key: &str, verdict: Option<Verdict>) -> bool {
        let is_news = self.room().sessions.get_mut(key).filter(|s| s.verdict != verdict).map(|s| Arc::make_mut(s).verdict = verdict).is_some();
        if is_news {
            self.tell(None);
        }
        is_news
    }

    /// Everything except ghosts that said goodbye: those end with the program. Whoever waits for the person is no ghost.
    pub fn save(&self) -> String {
        self.save_with_hash().0
    }

    /// Like `save`, with a number for it that a heartbeat does not change, and the time of saving neither. `load` understands an old file:
    /// it asks who was there when it was saved.
    pub fn save_with_hash(&self) -> (String, u64) {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Saving<'a> {
            #[serde(with = "time::iso")]
            saved_at: Time,
            sessions: Vec<&'a Session>,
            ended: &'a BTreeMap<String, Goodbye>,
            completed: Vec<&'a Session>,
            accounts: &'a [String],
            dismissals: bool,
            #[serde(skip_serializing_if = "<[_]>::is_empty")]
            names: &'a [Nickname],
            #[serde(skip_serializing_if = "BTreeMap::is_empty")]
            aides: BTreeMap<&'a str, Vec<&'a Session>>,
        }
        let mut room = self.room();
        let now = self.clock.now();
        let all = room.snapshot(now);
        let finished_ghosts = all.iter().filter(|s| s.ended_at.is_some() && s.completed_at.is_some() && !s.waits_closed());
        let saving = Saving {
            saved_at: now,
            sessions: all.iter().filter(|s| s.ended_at.is_none() || s.waits_closed()).map(|s| &**s).collect(),
            ended: &room.ended,
            // Ghosts that finished their task are remembered for the sofa.
            completed: room.completed.values().chain(finished_ghosts).map(|s| &**s).collect(),
            accounts: &room.accounts,
            dismissals: true,
            names: &room.names,
            aides: all.iter().filter(|s| !s.aides.is_empty()).map(|s| (s.key(), s.aides.iter().map(|aide| &**aide).collect())).collect(),
        };
        let json = serde_json::to_string(&saving).unwrap_or_default();
        let mut hasher = DefaultHasher::new();
        all.iter().for_each(|s| s.gone_since(now).is_some().hash(&mut hasher));
        hash_without_beats(json.find(',').and_then(|at| json.get(at..)).unwrap_or(&json), &mut hasher);
        (json, hasher.finish())
    }

    /// Restores sessions saved earlier. Unreadable data is ignored.
    pub fn load(&self, json: &str) {
        let json = json.trim_start_matches('\u{feff}').trim_start();
        // The first version saved only the list.
        let saved = if json.starts_with('[') {
            serde_json::from_str::<Vec<Option<Session>>>(json).map(|list| SavedSessions {
                saved_at: time::MIN,
                sessions: list.into_iter().flatten().collect(),
                ..Default::default()
            })
        } else {
            serde_json::from_str(json)
        };
        if let Ok(saved) = saved {
            self.load_saved(saved);
        }
    }

    /// How much is kept: sessions, goodbyes, lost ghosts and finished tasks. For tests.
    #[doc(hidden)]
    pub fn sizes(&self) -> (usize, usize, usize, usize) {
        let room = self.room();
        (room.sessions.len(), room.ended.len(), room.lost.len(), room.completed.len())
    }

    /// Like `load`, without a file.
    pub fn load_saved(&self, mut saved: SavedSessions) {
        {
            let mut guard = self.room();
            let room = &mut *guard;
            let now = self.clock.now();
            // Whoever reported while this was still loading comes after those from before.
            let later = std::mem::take(&mut room.accounts);
            let mut seen = HashSet::new();
            room.accounts = saved.accounts.into_iter().chain(later).filter(|a| seen.insert(a.clone())).collect();
            let mut seen: HashSet<String> = room.names.iter().map(|n| n.session_id.clone()).collect();
            let old = saved.names.into_iter().filter(|n| seen.insert(n.session_id.clone()));
            room.names = old.chain(std::mem::take(&mut room.names)).collect();
            for (key, goodbye) in saved.ended {
                // The time while the app was off does not count, but the time before does, or they would pile up.
                let age = if goodbye.at == time::MIN { 0 } else { (saved.saved_at - goodbye.at).max(0) };
                room.ended.entry(key).or_insert(Goodbye { at: now - age, ..goodbye });
            }
            for s in saved.sessions.into_iter().filter(|s| !s.session_id.is_empty() && (s.ended_at.is_none() || s.waits_closed())) {
                // It can have said goodbye while this was still loading.
                let ended = s.ended_at.is_none() && room.ended.get(s.key()).is_some_and(|ended| ended.sent_at >= s.last_sent_at);
                if ended {
                    continue;
                }
                let mut s = s.without_gaps();
                s.aides = saved.aides.remove(s.key()).unwrap_or_default().into_iter().map(|aide| Arc::new(aide.without_gaps())).collect();
                s.dismissed |= !saved.dismissals && s.completed_at.is_some_and(|at| saved.saved_at - at >= MINUTE);
                // It can also have reported something new. That is only a part of what is known about it.
                if let Some(news) = room.sessions.get(s.key()).filter(|news| news.last_sent_at > s.last_sent_at) {
                    s = s.followed_by(news);
                }
                s.nickname = room.name_of(s.key());
                // An older app did not save this by itself.
                s.for_workflow |= s.for_others && s.activity == crate::session::WORKFLOW;
                // Heartbeats could not arrive while the app was off, but ghosts stay ghosts.
                if s.last_beat.is_some() && s.gone_since(saved.saved_at).is_none() {
                    s.last_beat = Some(now);
                }
                room.sessions.insert(s.session_id.clone(), Arc::new(s));
            }
            for s in room.sessions.values_mut().filter(|s| s.nickname.is_empty()) {
                if let Some(known) = room.names.iter().find(|n| n.session_id == s.session_id) {
                    Arc::make_mut(s).nickname.clone_from(&known.name);
                }
            }
            for s in saved.completed.into_iter().filter(|s| !s.session_id.is_empty() && s.completed_at.is_some()) {
                if !room.sessions.contains_key(s.key()) && !room.completed.contains_key(s.key()) {
                    let nickname = room.name_of(s.key());
                    room.complete(Arc::new(Session { nickname, ..s.without_gaps() }), now);
                }
            }
            if now < saved.saved_at {
                room.clock_went_back_to(now);
            }
        }
        self.tell(None);
    }
}

impl Room {
    fn name_of(&self, key: &str) -> String {
        self.names.iter().find(|n| n.session_id == key).map_or(String::new(), |n| n.name.clone())
    }

    fn hide(&mut self, key: &str, hidden: bool, archived: bool, now: Time) {
        let mut is_back = false;
        for people in [&mut self.sessions, &mut self.completed, &mut self.lost] {
            // It can be brought back before anybody has told that it was settled.
            if let Some(s) = people.get_mut(key).filter(|s| s.hidden != hidden || s.sent_off && (archived || !hidden)) {
                let s = Arc::make_mut(s);
                is_back |= s.hidden || s.sent_off;
                s.hidden = hidden;
                s.sent_off &= hidden && !archived;
                // Back to its table, where it waits as before.
                s.dismissed &= hidden;
            }
        }
        if let Some(mut s) = self.completed.remove(key).filter(|_| is_back && !hidden) {
            if !self.sessions.contains_key(key) {
                Arc::make_mut(&mut s).first_seen = now;
                self.sessions.insert(key.into(), s);
            }
        }
    }

    /// The session that a session of T3 Code works for in the end, if it is one that we know.
    fn leader_of(&self, session: &Session) -> Option<&Arc<Session>> {
        let mut leader: Option<&Arc<Session>> = None;
        // Agents can have agents. Not in circles, whatever the reports say.
        for _ in 0..10 {
            let at = leader.map_or(session, |s| s);
            let Some(parent) = at.t3_parent.as_deref() else { break };
            let is_parent = |s: &&Arc<Session>| s.t3_thread.as_deref() == Some(parent) && s.t3_environment == at.t3_environment && s.key() != session.key();
            // A thread that began a new conversation has several sessions.
            let found = self.sessions.values().chain(self.completed.values()).filter(is_parent).max_by_key(|s| s.last_seen);
            leader = Some(found.or(leader)?);
            if found.is_none() {
                break;
            }
        }
        leader
    }

    /// Whether an agent of T3 Code still has something to do. It tells its result to its leader, not to the person.
    fn is_busy(session: &Session, now: Time) -> bool {
        matches!(session.status_at(now), SessionStatus::Working | SessionStatus::Quiet) || Self::asks_the_person(session, now)
    }

    fn asks_the_person(session: &Session, now: Time) -> bool {
        session.status_at(now) == SessionStatus::NeedsYou && !session.waits_for_reply()
    }

    /// Whether a change is worth a notification.
    fn is_for_the_person(&self, session: &Session, now: Time) -> bool {
        if session.is_away() || session.is_aside() && !Self::asks_the_person(session, now) {
            return false;
        }
        if session.t3_parent.is_some() && self.leader_of(session).is_some() {
            return Self::asks_the_person(session, now);
        }
        // Its agents go on, and it will hear from them.
        let has_agents = || self.sessions.values().any(|s| s.t3_parent.is_some() && Self::is_busy(s, now) && self.leader_of(s).is_some_and(|l| l.key() == session.key()));
        session.status != SessionStatus::Finished || session.t3_thread.is_none() || !has_agents()
    }

    /// T3 Code runs agents as sessions of their own. They sit with the one that started them, like all other agents, and
    /// leave when they are done. Returns those who work. Also takes away everybody who is hidden.
    fn gather_teams(&self, all: &mut Vec<Arc<Session>>, now: Time) -> Vec<Arc<Session>> {
        let mut teams: BTreeMap<String, Vec<Arc<Session>>> = BTreeMap::new();
        let mut absent: Vec<Arc<Session>> = Vec::new();
        all.retain(|s| {
            let leader = s.t3_parent.as_ref().and_then(|_| self.leader_of(s));
            if let Some(leader) = leader.filter(|_| !s.is_away() && Self::is_busy(s, now) && (!s.is_aside() || Self::asks_the_person(s, now))) {
                teams.entry(leader.key().into()).or_default().push(s.clone());
                if !self.sessions.contains_key(leader.key()) && !absent.iter().any(|a| a.key() == leader.key()) {
                    absent.push(leader.clone());
                }
            }
            !s.is_away() && !s.is_aside() && leader.is_none()
        });
        // T3 Code closes a session that only waits, and starts it again when its agents are done.
        all.extend(absent.into_iter().filter(|s| !s.is_away()));
        let mut helpers = Vec::new();
        for (key, team) in teams {
            let Some(leader) = all.iter_mut().find(|s| s.key() == key) else { continue };
            Arc::make_mut(leader).lead(&team, now);
            helpers.extend(team);
        }
        all.sort_by_key(|s| s.first_seen);
        helpers
    }

    fn apply_event(&mut self, key: &str, report: &SessionReport, now: Time, change: &mut Option<StatusChange>) -> bool {
        let mut old = self.sessions.get(key).cloned();
        let at = report.happened_at.unwrap_or(report.sent_at);
        // A resend only corrects a session that is still here and did nothing since.
        if report.happened_at.is_some() && old.as_ref().is_none_or(|old| old.last_sent_at > at) {
            // Its saved state may still be loading.
            if old.is_none() && report.ended && !self.ended.contains_key(key) {
                self.ended.insert(key.into(), Goodbye { sent_at: at, at: now, removed: false });
            }
            return false;
        }
        if let Some(goodbye) = self.ended.get(key) {
            if at <= goodbye.sent_at && !SessionReport::is_clock_change(at, goodbye.sent_at) {
                // The last turn ended just before.
                let Some(old) = old.filter(|old| old.ended_at.is_some() && at >= old.task_sent_at && report.is_end_of_turn()) else { return false };
                return self.end_late(key, old, report, at, now, change);
            }
            // Agents can go on for a moment after the end. Only the session itself can come back.
            if !goodbye.removed && report.agent.as_deref().is_some_and(|a| !a.is_empty()) {
                return false;
            }
        }
        if let Some(old) = old.as_ref().filter(|old| report.is_late_after(old.last_sent_at, old.last_rank)) {
            // Or by a tool that runs beside the one that asks.
            let asks = report.is_own() && report.status == Some(SessionStatus::NeedsYou) && old.status == SessionStatus::Working && !old.waits && !old.for_others && at > old.task_sent_at
                && old.last_sent_at - at < 2 * SECOND && report.call.as_ref().is_some_and(|call| *call != old.trail.call);
            if asks || report.is_overtaken_by_agents(old.own_sent_at) {
                let mut late = Session::clone(old);
                late.update(report, at, now);
                (late.last_sent_at, late.last_rank) = (old.last_sent_at, old.last_rank);
                let late = Arc::new(late);
                if late.status != old.status {
                    *change = Some(StatusChange { session: late.clone(), before: Some(old.status) });
                }
                self.sessions.insert(key.into(), late);
                return true;
            }
            return self.apply_late(key, old, report, at, now, change);
        }
        if report.if_working && old.as_ref().is_none_or(|old| old.status != SessionStatus::Working || old.for_workflow || old.waits && report.status.is_some()) {
            return false;
        }

        // Of the Claude Code before this one: the session has a new prompt already.
        if report.ended && old.as_ref().is_some_and(|old| old.task_sent_at > at && !SessionReport::is_clock_change(at, old.task_sent_at)) {
            return false;
        }
        if report.ended {
            self.end(key, old, report, at, now);
            return true;
        }
        if old.is_none() && self.sessions.len() >= MAX_SESSIONS {
            // Those who live come before ghosts.
            let ghosts = self.sessions.values().filter_map(|s| Some((s.gone_since(now)?, s)));
            let Some(ghost) = ghosts.min_by_key(|g| g.0).map(|g| g.1.clone()) else { return false };
            self.sessions.remove(ghost.key());
            self.complete(ghost, now);
        }
        self.ended.remove(key); // Resumed
        if let (Some(mut rested), None) = (self.completed.remove(key), &old) {
            Arc::make_mut(&mut rested).first_seen = now;
            old = Some(rested);
        }
        if let Some(returned) = self.lost.remove(key) {
            old = Some(returned);
        }
        // Not held twice, so that it is changed in place if nobody looks at it.
        self.sessions.remove(key);
        let before = old.as_ref().map(|old| old.status);
        let mut session = old.unwrap_or_else(|| {
            Arc::new(Session { session_id: key.into(), nickname: self.name_of(key), started_at: report.sent_at, first_seen: now, ..Default::default() })
        });
        let s = Arc::make_mut(&mut session);
        s.update(report, at, now);
        if before != Some(s.status) {
            *change = Some(StatusChange { session: session.clone(), before });
        }
        self.sessions.insert(key.into(), session);
        true
    }

    /// The goodbye was quicker than the end of the last turn. `claude --print` says both at nearly the same moment.
    fn end_late(&mut self, key: &str, mut old: Arc<Session>, report: &SessionReport, at: Time, now: Time, change: &mut Option<StatusChange>) -> bool {
        let before = old.status;
        if !matches!(before, SessionStatus::Working | SessionStatus::NeedsYou) || old.waits_closed() {
            return false;
        }
        let s = Arc::make_mut(&mut old);
        let (ended_at, last_sent_at, last_rank) = (s.ended_at, s.last_sent_at, s.last_rank);
        s.update(report, at, now);
        (s.ended_at, s.last_sent_at, s.last_rank) = (ended_at, last_sent_at, last_rank);
        s.leave_work();
        *change = Some(StatusChange { session: old.clone(), before: Some(before) }).filter(|c| c.session.status != before);
        self.sessions.insert(key.into(), old);
        true
    }

    /// It said goodbye.
    fn end(&mut self, key: &str, old: Option<Arc<Session>>, report: &SessionReport, mut at: Time, now: Time) {
        // It can start slightly before the last report, whose duplicate must not count as news.
        if let Some(old) = old.as_ref().filter(|old| old.last_sent_at > at && !SessionReport::is_clock_change(at, old.last_sent_at)) {
            at = old.last_sent_at;
        }
        self.ended.insert(key.into(), Goodbye { sent_at: at, at: now, removed: false });
        self.lost.remove(key);
        let Some(mut old) = old else { return };
        // Repeated with the whole state: the app was off when the last turn ended.
        if old.ended_at.is_none() && report.questions.is_some() && matches!(report.status, Some(SessionStatus::Finished | SessionStatus::NeedsYou)) {
            Arc::make_mut(&mut old).update(report, at, now);
        }
        if report.replaced {
            self.sessions.remove(key);
            self.complete(old, now);
        } else if old.ended_at.is_none() {
            let s = Arc::make_mut(&mut old);
            // The person closed it and left the question open.
            if s.waits_for_reply() && report.status == Some(SessionStatus::Finished) {
                (s.status, s.completed_at) = (SessionStatus::Finished, Some(now));
                s.questions = Vec::new();
            }
            // T3 Code keeps a question with choices when it closes or starts again, and then sends the answer as a new prompt.
            let is_kept = |q: &Question| q.agent.is_empty() && q.call == "AskUserQuestion";
            if s.t3_thread.is_some() && s.status == SessionStatus::NeedsYou && s.questions.iter().any(is_kept) {
                s.questions.retain(is_kept);
                s.questions.iter_mut().for_each(|q| q.reply = true);
            }
            s.ended_at = Some(now);
            s.last_sent_at = at;
            s.leave_work();
            self.sessions.insert(key.into(), old);
        }
    }

    /// A report that was overtaken by another one can still tell something.
    fn apply_late(&mut self, key: &str, old: &Session, report: &SessionReport, at: Time, now: Time, change: &mut Option<StatusChange>) -> bool {
        let mut late = old.clone();
        // The words in front of a quick step come after its end, and nobody tells them again if it was the last one.
        if report.status.is_none() && !report.agent_done && at > old.task_sent_at && (report.tip.is_some() || report.todo.is_some() || report.task_name.is_some()) {
            late.name_task(&report.task_name);
            if let Some(tip) = report.tip.as_deref().filter(|_| late.tip.is_empty()) {
                (late.tip, late.tip_answered) = (clean(tip, 160), false);
            }
        } else if old.status == SessionStatus::NeedsYou && Question::is_answer(&old.questions, report, at) {
            // The answer to a question can be overtaken by what somebody else does.
            let (answered, rest) = Question::after(Some(old.status), &old.questions, report, at);
            late.status = answered.unwrap_or(old.status);
            late.agents = clean_agents(&SubAgent::after(&old.agents, report, at));
            late.questions = rest;
            if late.questions.is_empty() {
                late.action = String::new();
                late.go_on(now);
            } else {
                late.show_question();
            }
        } else if let Cow::Owned(crew) = SubAgent::after(&old.agents, report, at) {
            // Several agents report at the same moment. Late for the session can still be news about one of them.
            late.agents = clean_agents(&crew);
            if report.status == Some(SessionStatus::NeedsYou) || report.agent_done {
                let (after, waiting) = Question::after(Some(old.status), &old.questions, report, at);
                late.status = after.unwrap_or(old.status);
                late.questions = waiting;
                if late.status == SessionStatus::NeedsYou && !late.questions.is_empty() {
                    late.show_question();
                    late.action_done = false;
                } else if (old.status, late.status) == (SessionStatus::NeedsYou, SessionStatus::Working) {
                    late.go_on(now);
                }
            }
            late.count_agents(now);
        } else {
            // The prompt is only in this one report, so keep it even if a tool was quicker.
            let Some(task) = report.task.as_deref().filter(|_| at > old.task_sent_at) else { return false };
            if !is_boost(task) || late.task.is_empty() {
                late.task = clean(&plain_task(task), 300);
                late.task_name.clear();
            }
            late.task_sent_at = at;
            if late.goal.is_empty() {
                late.goal.clone_from(&late.task);
            }
        }
        let late = Arc::new(late);
        if late.status != old.status {
            *change = Some(StatusChange { session: late.clone(), before: Some(old.status) });
        }
        self.sessions.insert(key.into(), late);
        true
    }

    /// `only_beat`: it is still there, and nobody would see a difference.
    fn apply_beat(&mut self, key: &str, report: &SessionReport, now: Time, change: &mut Option<StatusChange>, only_beat: &mut bool) -> bool {
        let happened = report.happened_at.unwrap_or(report.sent_at);
        // A last heartbeat can cross the goodbye. Something newer means that it was resumed and the app missed it.
        if let Some(goodbye) = self.ended.get_mut(key).filter(|goodbye| happened <= goodbye.sent_at) {
            goodbye.at = now;
            return false;
        }
        let shown = |s: &Session| (s.status_at(now), s.gone_since(now).is_some(), s.last_beat.is_some());
        let before = self.sessions.get(key).map(|s| shown(s));
        if before.is_none() {
            if let Some(old) = self.lost.remove(key) {
                self.sessions.insert(key.into(), old);
                self.completed.remove(key);
            }
        }
        let mut is_news = true;
        if let Some(old) = self.sessions.get_mut(key) {
            // Heartbeats are sent right now. Older than what came before means that the computer's clock was set back.
            if old.last_sent_at - report.sent_at > 3 * SECOND {
                let s = Arc::make_mut(old);
                s.last_sent_at = happened - 1;
                s.last_rank = 0;
                s.task_sent_at = happened - 1;
            }
            // Open before the hub was, or the hub missed something: the state it repeats is news.
            // A state from the future is from before a correction of that computer's clock.
            is_news = happened > old.last_sent_at && happened <= report.sent_at;
        }
        if is_news {
            let news = SessionReport { beat: false, happened_at: None, sent_at: happened, ..report.clone() };
            self.apply_event(key, &news, now, change);
        }
        let Some(session) = self.sessions.get_mut(key) else { return false };
        Arc::make_mut(session).last_beat = Some(now);
        *only_beat = !is_news && before == Some(shown(session));
        true
    }

    /// Remembers a finished task when its session leaves the table.
    fn complete(&mut self, mut session: Arc<Session>, now: Time) {
        if session.completed_at.is_none() {
            return;
        }
        let s = Arc::make_mut(&mut session);
        s.dismissed = true;
        s.ended_at = s.ended_at.or(Some(now));
        s.last_beat = None;
        s.leave_work();
        self.completed.insert(s.session_id.clone(), session);
        while self.completed.len() > MAX_RESTING {
            let Some(oldest) = self.completed.iter().min_by_key(|c| c.1.completed_at).map(|c| c.0.clone()) else { break };
            self.completed.remove(&oldest);
        }
    }

    fn snapshot(&mut self, now: Time) -> Vec<Arc<Session>> {
        let cutoff = now - SessionStore::FORGET_AFTER;
        // If nobody looked for a while, this computer slept: the silence was ours, so give everyone time to report.
        if now - self.last_look > MINUTE {
            self.expect_beats_from(now);
        }
        if now < self.last_look {
            self.clock_went_back_to(now);
        }
        self.last_look = now;
        let stay = self.ghosts_stay_for;
        let leaves = |s: &Session| {
            let gone = s.gone_since(now);
            (s.last_heard() < cutoff && !s.waits_to_be_seen() && (stay.is_some() || gone.is_none()))
                || gone.zip(stay).is_some_and(|(gone, stay)| now - gone > stay && !s.waits_closed() && !s.waits_to_be_seen())
                || s.completed_at.is_some_and(|at| now - at > SessionStore::REST_FOR)
        };
        let leaving: Vec<String> = self.sessions.iter().filter(|(_, s)| leaves(s)).map(|(key, _)| key.clone()).collect();
        for key in leaving {
            let Some(s) = self.sessions.remove(&key) else { continue };
            if s.ended_at.is_none() {
                self.lost.insert(key, s.clone());
            }
            self.complete(s, now);
        }
        self.lost.retain(|_, s| s.last_heard() >= cutoff);
        self.ended.retain(|_, e| e.at >= cutoff - SessionStore::FORGET_AFTER);
        self.sessions.values_mut().for_each(|s| Session::offer_to_go_on(s, now));
        let mut all: Vec<Arc<Session>> = self.sessions.values().cloned().collect();
        all.sort_by_key(|s| s.first_seen); // They come sorted by key.
        for s in &all {
            if !self.accounts.contains(&s.account_id) {
                self.accounts.push(s.account_id.clone());
            }
        }
        let mut too_many = self.accounts.len().saturating_sub(100);
        self.accounts.retain(|a| {
            let goes = too_many > 0 && !all.iter().any(|s| s.account_id == *a);
            too_many -= usize::from(goes);
            !goes
        });
        all
    }

    fn expect_beats_from(&mut self, now: Time) {
        let last_look = self.last_look;
        for s in self.sessions.values_mut().filter(|s| s.last_beat.is_some() && s.gone_since(last_look).is_none()) {
            Arc::make_mut(s).last_beat = Some(now);
        }
    }

    /// What happened after now is from before the clock was corrected.
    fn clock_went_back_to(&mut self, now: Time) {
        self.ended.values_mut().for_each(|goodbye| goodbye.at = goodbye.at.min(now));
        for s in self.sessions.values_mut().chain(self.completed.values_mut()).chain(self.lost.values_mut()) {
            let s = Arc::make_mut(s);
            s.last_seen = s.last_seen.min(now);
            s.last_beat = s.last_beat.map(|t| t.min(now));
            s.ended_at = s.ended_at.map(|t| t.min(now));
            s.completed_at = s.completed_at.map(|t| t.min(now));
            s.action_since = s.action_since.min(now);
        }
    }
}
