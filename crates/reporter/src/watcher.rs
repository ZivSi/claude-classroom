//! One small background process per computer, started by the first hook. A session that is killed runs no hook, so
//! something has to look whether its process still exists. It also repeats what the app missed while it was off.
//! It ends by itself when no session is left.

use crate::files::{is_settled, lock_in_folder, write_file_quickly};
use crate::fingerprint;
use crate::local_files::{Account, Counted};
use crate::process::{self, ProcessId};
use crate::reporter_config::ReporterConfig;
use classroom_core::{time, Job, Question, ReadDoc, SessionReport, SessionStatus, SubAgent, Time};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

/// What the watcher knows about a session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WatchedSession {
    /// Its latest state, as one report.
    state: SessionReport,
    /// Where the reporter's settings for it are.
    config_dir: String,
    /// The Claude Code process, or 0 if unknown.
    #[serde(default)]
    process_id: i32,
    /// Only to compare: what it counts depends on the system.
    #[serde(default)]
    process_started: i64,
    /// The app knows that it ended. Kept for a while, so that a slow hook does not open it again.
    #[serde(default)]
    done: bool,
    /// The app did not get a report, so the next heartbeat has to correct what it shows.
    #[serde(default)]
    missed: bool,
    /// When the session itself last told a status, and not one of its agents.
    #[serde(default)]
    own: Time,
    /// For whom it waits since then, such as "Waiting for 2 agents", or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    others: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    learnt: Option<Learnt>,
}

/// What a hook has read elsewhere, so that the next one only has to look for what is new.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Learnt {
    pub account: Option<Account>,
    pub counted: Option<Counted>,
}

impl WatchedSession {
    fn process(&self) -> ProcessId {
        (self.process_id, self.process_started)
    }
}

pub const LOOK_EVERY: Duration = Duration::from_secs(5);
pub const BEAT_EVERY: i64 = 20 * time::SECOND;
const A_MINUTE: Duration = Duration::from_secs(60);
const AN_HOUR: Duration = Duration::from_secs(3600);

/// What the app said to a report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    Accepted,
    Refused,
    /// It did not answer.
    Silent,
}

pub struct Watcher {
    state_dir: PathBuf,
    folder: PathBuf,
    /// Between two heartbeats only the processes matter, so a file that has not changed is not read again.
    known: Mutex<HashMap<PathBuf, Known>>,
}

/// An open session, and the date of its file.
struct Known {
    changed: SystemTime,
    process: ProcessId,
    config_dir: String,
}

impl Watcher {
    /// The option for a watcher that waits until the one before it has ended.
    pub const AFTER_UPDATE: &str = "--after-update";

    pub fn new(state_dir: &Path) -> Self {
        // A home folder can be shared with other computers and containers, whose processes we cannot see.
        let computer: String = process::machine_name().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        Watcher { state_dir: state_dir.into(), folder: state_dir.join("sessions").join(computer + &process::namespace()), known: Mutex::default() }
    }

    /// Another one for each computer and each container.
    pub fn name(&self) -> &str {
        self.folder.file_name().and_then(|name| name.to_str()).unwrap_or_default()
    }

    /// Where the files of this computer's sessions are.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    fn path_of(&self, session_id: &str) -> PathBuf {
        self.folder.join(fingerprint::of(session_id, 12) + ".json")
    }

    /// Remembers a hook's report. Returns false if there is nothing to watch.
    /// `hurry`: Claude Code waits for this hook.
    pub fn note(&self, report: &SessionReport, config_dir: &str, delivered: bool, hurry: bool) -> io::Result<bool> {
        self.note_with(report, Learnt::default(), config_dir, delivered, hurry)
    }

    /// `learnt`: for the hook after this one.
    pub fn note_with(&self, report: &SessionReport, learnt: Learnt, config_dir: &str, delivered: bool, hurry: bool) -> io::Result<bool> {
        self.note_from(process::claude_process(), report, learnt, config_dir, delivered, hurry)
    }

    /// What the last hook of this session has learnt, and its place in T3 Code.
    pub fn learnt(&self, session_id: &str) -> (Learnt, Option<(String, String)>) {
        let Some(session) = read(&self.path_of(session_id)) else { return Default::default() };
        (session.learnt.unwrap_or_default(), session.state.t3_environment.zip(session.state.t3_thread))
    }

    fn note_from(
        &self, claude: ProcessId, report: &SessionReport, learnt: Learnt, config_dir: &str, delivered: bool, hurry: bool,
    ) -> io::Result<bool> {
        let path = self.path_of(&report.session_id);
        let _turn = self.alone(&path, if hurry { 1 } else { 10 });
        let watch = merge(&path, report, learnt, config_dir, delivered, claude)?;
        // Also from a report that is too late for anything else.
        if let Some(news) = &report.docs {
            if let Some(mut now) = read(&path) {
                let before = now.state.docs.take().unwrap_or_default();
                if let Cow::Owned(docs) = ReadDoc::after(&before, news) {
                    now.state.docs = Some(docs);
                    write(&path, &now)?;
                }
            }
        }
        if !delivered {
            if let Some(latest) = read(&path).filter(|l| !l.missed) {
                write(&path, &WatchedSession { missed: true, ..latest })?;
            }
        }
        Ok(watch)
    }

    #[cfg(test)]
    pub fn note_for_test(&self, report: &SessionReport) {
        let me = std::process::id() as i32;
        self.note_from((me, process::started_for_test(me)), report, Learnt::default(), "", false, false).unwrap();
    }

    #[cfg(test)]
    pub fn note_undelivered_for_test(&self, report: &SessionReport, config_dir: &str) {
        let me = std::process::id() as i32;
        self.note_from((me, process::started_for_test(me)), report, Learnt::default(), config_dir, false, false).unwrap();
    }

    #[cfg(test)]
    pub fn state_for_test(&self, session_id: &str) -> Option<SessionReport> {
        read(&self.path_of(session_id)).map(|s| s.state)
    }

    /// Whether a tool call can still wait for the person, as far as the hooks on this computer tell.
    pub fn is_waiting(&self, session_id: &str, agent: &str, call: &str) -> bool {
        read(&self.path_of(session_id)).is_none_or(|s| !s.state.ended && s.state.questions.iter().flatten().any(|q| q.agent == agent && q.call == call))
    }

    /// The model that a session uses, as far as its hooks have told.
    pub fn model_of(&self, session_id: &str) -> Option<String> {
        read(&self.path_of(session_id))?.state.model
    }

    /// Whether another session works in this thread of T3 Code right now. Then this one is most likely a script that it has
    /// started. What such a script gets from its parent looks exactly like a session of T3 Code.
    pub fn works_for_another(&self, session_id: &str, thread: &str) -> bool {
        self.works_for_another_as(process::claude_process(), session_id, thread)
    }

    fn works_for_another_as(&self, claude: ProcessId, session_id: &str, thread: &str) -> bool {
        let files = std::fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|f| f.path());
        files.filter(|path| path.extension().is_some_and(|e| e == "json")).filter_map(|path| read(&path)).any(|other| {
            let state = &other.state;
            let is_other = state.session_id != session_id && state.t3_thread.as_deref() == Some(thread) && !state.ended;
            // Who came later is a script of this one.
            let was_first = claude.0 == 0 || other.process_started <= claude.1;
            is_other && was_first && state.status == Some(SessionStatus::Working) && process::is_alive(other.process())
        })
    }

    /// Many hooks run at the same time, and each reads, changes and writes the file. So they take turns.
    fn alone(&self, path: &Path, seconds: u64) -> Option<File> {
        // A few locks for all sessions, so that none are left behind.
        let first = path.file_name()?.to_string_lossy().chars().next()?;
        let turn = self.folder.join(format!("turn-{first}.lock"));
        let until = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < until {
            match lock_in_folder(&turn) {
                Ok(Some(file)) => return Some(file),
                Ok(None) => {} // Someone else's turn.
                Err(_) => return None,
            }
            // Not all at the same moment.
            let any = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().subsec_nanos() / 100 + std::process::id();
            sleep(Duration::from_millis(2 + u64::from(any % 10)));
        }
        // Better a small mistake than to hold up Claude Code.
        None
    }

    fn try_lock(&self) -> Option<File> {
        lock_in_folder(&self.folder.join("watcher.lock")).ok()?
    }

    /// Only one process at a time watches. `patience`: how long to wait for another one to end. None if it does not.
    pub fn claim(&self, patience: Duration) -> Option<File> {
        let start = Instant::now();
        loop {
            if process::is_removed(&self.state_dir) {
                return None;
            }
            match self.try_lock() {
                None if start.elapsed() < patience => sleep(Duration::from_millis(200)),
                result => return result,
            }
        }
    }

    /// Starts the background process unless it runs already.
    pub fn ensure_running(&self) -> io::Result<()> {
        if self.try_lock().is_none() {
            return Ok(());
        }
        process::start_watcher(&process::program()?, &[], &self.state_dir)
    }

    /// After an installation. Our own watcher sees that its file has changed and starts the new one itself. That of the old C#
    /// reporter can crash instead, so a new one waits here until the old one is gone, whichever it was.
    pub fn replace(&self) -> io::Result<()> {
        // Without this folder, there was never anything to watch.
        if !self.folder.exists() {
            return Ok(());
        }
        process::start_watcher(&process::program_in(&self.state_dir), &[Self::AFTER_UPDATE], &self.state_dir)
    }

    /// `patience`: how long to wait for another watcher to end.
    /// `gives_way`: ends when somebody else takes over, which `watch` then finds out.
    /// `tend` does what else is to do, and says whether to go on although no session is left.
    /// `send` brings a report to the app that belongs to a config folder. `log` takes problems.
    pub fn run(
        &self, patience: Duration, mut send: impl FnMut(&SessionReport, &str) -> io::Result<Reply>, mut log: impl FnMut(String), tend: impl Fn() -> bool,
        gives_way: impl Fn() -> bool,
    ) -> io::Result<()> {
        let program = process::program()?;
        process::leave_terminal();
        let Some(only) = self.claim(patience) else { return Ok(()) };
        let version = version_of(&program);
        let mut last_beat = 0;
        while version_of(&program) == version && !gives_way() {
            // Also at once after the computer has slept, or after the clock was corrected.
            let beat = time::now().abs_diff(last_beat) >= BEAT_EVERY.unsigned_abs();
            if beat {
                last_beat = time::now();
            }
            let others = tend();
            if !self.look(beat, &mut send, &mut log) && !others {
                return Ok(());
            }
            sleep(LOOK_EVERY);
        }
        drop(only);
        self.hand_over(&program)
    }

    /// The program was updated: let the new version go on. While it is being replaced, it can be missing for a moment.
    pub fn hand_over(&self, program: &Path) -> io::Result<()> {
        for _ in 0..10 {
            if program.exists() {
                return process::start_watcher(program, &[], &self.state_dir);
            }
            sleep(Duration::from_millis(200));
        }
        Ok(())
    }

    /// Goes through all sessions once. Returns false if none is left.
    pub fn look(&self, beat: bool, send: &mut dyn FnMut(&SessionReport, &str) -> io::Result<Reply>, log: &mut dyn FnMut(String)) -> bool {
        let files = match std::fs::read_dir(&self.folder) {
            Ok(files) => files,
            // Or its drive is away for a moment.
            Err(e) => return e.kind() != io::ErrorKind::NotFound,
        };
        let mut any = false;
        if beat {
            self.known().clear(); // All are read again now, also those with a wrong date.
        }
        // Each config folder can belong to another app, and one that is off must not silence the others.
        let mut silent = BTreeSet::new();
        // Dozens of sessions share one or two config folders.
        let mut removed = BTreeMap::new();
        let mut is_removed = |dir: &str| match removed.get(dir) {
            Some(known) => *known,
            None => *removed.entry(dir.to_owned()).or_insert(ReporterConfig::is_removed_from(dir)),
        };
        for file in files.flatten() {
            let path = file.path();
            match path.extension().and_then(|e| e.to_str()) {
                // Left behind by hooks that were killed.
                Some("classroom-tmp") => drop(delete_if_old(&path, AN_HOUR)),
                Some("json") => {
                    // On Windows, this date comes with the list of the files.
                    let changed = file.metadata().and_then(|m| m.modified()).ok();
                    if !beat && self.is_as_before(&path, changed, &mut is_removed) {
                        any = true;
                        continue;
                    }
                    self.known().remove(&path);
                    // One bad file must not end the watch over the others.
                    any |= self.look_at(&path, changed, beat, send, &mut silent, &mut is_removed).unwrap_or_else(|e| {
                        log(format!("watcher: {e}"));
                        delete_if_old(&path, 24 * AN_HOUR);
                        true
                    });
                }
                _ => {}
            }
        }
        any
    }

    fn known(&self) -> MutexGuard<'_, HashMap<PathBuf, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Nothing was written about it since the last look, and it is still open.
    fn is_as_before(&self, path: &Path, changed: Option<SystemTime>, is_removed: &mut dyn FnMut(&str) -> bool) -> bool {
        let known = self.known();
        known.get(path).is_some_and(|k| Some(k.changed) == changed && process::is_alive(k.process) && !is_removed(&k.config_dir))
    }

    /// Returns false if this one needs no watching any more.
    fn look_at(
        &self, path: &Path, changed: Option<SystemTime>, beat: bool, send: &mut dyn FnMut(&SessionReport, &str) -> io::Result<Reply>,
        silent: &mut BTreeSet<String>, is_removed: &mut dyn FnMut(&str) -> bool,
    ) -> io::Result<bool> {
        let Some(mut session) = read(path) else { return Ok(!delete_if_old(path, A_MINUTE)) };
        if session.done {
            delete_if_old(path, A_MINUTE);
            return Ok(false);
        }
        if is_removed(&session.config_dir) {
            let _ = std::fs::remove_file(path);
            return Ok(false);
        }
        // An app that does not answer for this long lets the ghost go by itself.
        if session.state.ended && delete_if_old(path, AN_HOUR) {
            return Ok(false);
        }
        let died = !session.state.ended && !process::is_alive(session.process());
        if died {
            let _turn = self.alone(path, 10);
            // It can have been resumed just now.
            let Some(mut latest) = read(path).filter(|l| l.process() == session.process()) else { return Ok(true) };
            latest.state.ended = true;
            latest.state.sent_at = time::now();
            // Remembered at once: the process number may be used again before the app answers.
            write(path, &latest)?;
            session = latest;
        }
        if let Some(changed) = changed.filter(|at| is_settled(*at) && !session.state.ended) {
            self.known().insert(path.into(), Known { changed, process: session.process(), config_dir: session.config_dir.clone() });
        }
        if !(beat || died) || silent.contains(&session.config_dir) {
            return Ok(true);
        }
        let state = &session.state;
        let is_news = session.missed && !state.ended;
        let repeat = SessionReport { beat: !state.ended, happened_at: Some(state.sent_at + Time::from(is_news)), sent_at: time::now(), ..state.clone() };
        match send(&repeat, &session.config_dir)? {
            Reply::Accepted => {}
            // What is wrong with one session must not hide the others.
            Reply::Refused => return Ok(true),
            Reply::Silent => {
                silent.insert(session.config_dir);
                return Ok(true);
            }
        }
        if state.ended {
            let _turn = self.alone(path, 10);
            // Unless it was resumed in the meantime.
            if read(path).is_some_and(|now| now.state.sent_at == state.sent_at) {
                write(path, &WatchedSession { done: true, ..session })?;
            }
        } else if session.missed {
            let _turn = self.alone(path, 10);
            // Unless something new was missed in the meantime.
            if read(path).is_some_and(|now| now == session) {
                write(path, &WatchedSession { missed: false, ..session })?;
            }
        }
        Ok(true)
    }
}

/// Changes when the program is replaced.
pub fn version_of(program: &Path) -> Option<SystemTime> {
    std::fs::metadata(program).and_then(|m| m.modified()).ok()
}

/// Merges a report into the file of its session, by the same rules as the app.
fn merge(path: &Path, report: &SessionReport, learnt: Learnt, config_dir: &str, delivered: bool, claude: ProcessId) -> io::Result<bool> {
    let mut before = read(path);
    let own = before.as_ref().map_or(0, |b| b.own);
    let mut others = before.as_ref().map_or(String::new(), |b| b.others.clone());
    let mut kept = None;
    if let Some(before) = &mut before {
        let old = &mut before.state;
        // Agents can go on for a moment after the end. Only the session itself can come back.
        if old.ended && report.agent.as_ref().is_some_and(|a| !a.is_empty()) {
            return Ok(!before.done);
        }
        // The goodbye was quicker than the end of the last turn.
        let was_at_work = matches!(old.status, Some(SessionStatus::Working | SessionStatus::NeedsYou));
        if old.ended && !before.done && was_at_work && report.is_end_of_turn() && report.is_late_after(old.sent_at, old.rank) {
            let (status, open) = Question::after(old.status, old.questions.as_deref().unwrap_or_default(), report, report.sent_at);
            (old.status, old.questions) = (status, Some(open));
            (old.said, old.tip) = (report.said.clone().or(old.said.take()), report.tip.clone().or(old.tip.take()));
            old.proof.clone_from(&report.proof);
            write(path, before)?;
            return Ok(true);
        }
        // A state from the future is from before the clock was set back.
        if old.sent_at <= time::now() && report.is_late_after(old.sent_at, old.rank) {
            if before.done {
                return Ok(false);
            }
            if old.ended || !report.is_overtaken_by_agents(own) {
                if add_late(old, report, &before.others) {
                    write(path, before)?;
                }
                return Ok(true);
            }
            kept = Some((old.sent_at, old.rank));
        }
    }
    if (report.ended && delivered && before.is_none()) || (claude.0 == 0 && !report.ended) {
        return Ok(false);
    }
    let missed = before.as_ref().is_some_and(|b| b.missed);
    let (old, known) = before.map_or((None, None), |b| (Some(b.state), b.learnt));
    let known = known.unwrap_or_default();
    let learnt = Learnt { account: learnt.account.or(known.account), counted: learnt.counted.or(known.counted) };
    // After a minute, Claude Code says that nothing happens. But a command still runs.
    let is_wrong = |old: &SessionReport| old.status != Some(SessionStatus::Working) || (old.waits || others == "Waiting for a workflow") && report.status.is_some();
    if report.if_working && old.as_ref().is_none_or(is_wrong) {
        return Ok(old.is_some());
    }
    let old = old.unwrap_or_default();
    let known = old.questions.as_deref().unwrap_or_default();
    // Closing it only answers what Claude asked at the end of its turn. Whoever was still at work has not finished.
    let is_left = report.ended && !(old.status == Some(SessionStatus::NeedsYou) && known.last().is_some_and(|q| q.reply));
    let (status, open) = if is_left { (old.status, left_open(known, &old)) } else { Question::after(old.status, known, report, report.sent_at) };
    let last = open.last();
    let is_waiting = status == Some(SessionStatus::NeedsYou);
    if report.is_own() && report.status.is_some() {
        others = report.activity.clone().filter(|a| !report.waits && a.starts_with("Waiting for ")).unwrap_or_default();
    } else if matches!(old.status, Some(SessionStatus::Finished | SessionStatus::Idle)) && status == Some(SessionStatus::Working) {
        "Waiting for 1 agent".clone_into(&mut others); // The app counts them itself.
    }
    // What an agent does stands on its own card.
    let activity = match last.filter(|_| is_waiting) {
        Some(asked) => asked.activity.clone().or(old.activity),
        None if report.is_own() => report.activity.clone().or(old.activity),
        None if old.status == status => old.activity,
        None => goes_on(&others),
    };
    // An old action would stay in the bubble.
    let action = last.filter(|_| is_waiting).map_or(Some(String::new()), |q| q.action.clone());
    let agents = SubAgent::after(old.agents.as_deref().unwrap_or_default(), report, report.sent_at).into_owned();
    let known_jobs = old.jobs.as_deref().unwrap_or_default();
    let jobs = if report.is_own() { Job::after(known_jobs, report, report.sent_at) } else { known_jobs.to_vec() };
    let waits = if report.is_own() && report.status.is_some() { report.waits } else { old.waits } && status == Some(SessionStatus::Working);
    let mut todo = old.todo;
    if report.task.is_some() {
        let goes_on = matches!(old.status, Some(SessionStatus::Working | SessionStatus::NeedsYou));
        // Words in the middle of the work change no step.
        todo.iter_mut().filter(|_| !(goes_on && report.steers)).for_each(|todo| todo.next_task(goes_on));
    }
    if let Some(news) = &report.todo {
        todo.get_or_insert_default().add(news, false);
    }
    // What was said before a prompt has nothing to do with it.
    let (said, tip, task_name) = if report.task.is_some() { (None, None, None) } else { (old.said, old.tip, old.task_name) };
    // Why its work is right is only said at the end of a turn.
    let proof = old.proof.filter(|_| report.task.is_none() && report.said.is_none());
    let own = if report.is_own() && report.status.is_some() { report.sent_at } else { own };
    let not_typed = if report.task.is_some() { report.not_typed } else { old.not_typed };
    let mut report = report.clone();
    (report.sent_at, report.rank) = kept.unwrap_or((report.sent_at, report.rank));
    let state = SessionReport {
        account_id: report.account_id.or(old.account_id),
        account_name: report.account_name.or(old.account_name),
        t3_environment: report.t3_environment.or(old.t3_environment),
        t3_thread: report.t3_thread.or(old.t3_thread),
        t3_parent: report.t3_parent.or(old.t3_parent),
        t3_title: report.t3_title.or(old.t3_title),
        status,
        agent: None,
        call: None,
        agent_done: false,
        agent_name: None,
        running: None,
        docs: old.docs,
        questions: Some(open),
        agents: Some(agents),
        jobs: Some(jobs),
        job: None,
        job_done: None,
        waits,
        folder: old.folder.or(report.folder),
        cwd: report.cwd.or(old.cwd),
        task: report.task.or(old.task),
        not_typed,
        activity,
        model: report.model.or(old.model),
        started_at: report.started_at.or(old.started_at),
        tokens: report.tokens.or(old.tokens),
        context: report.context.or(old.context),
        context_size: report.context_size.or(old.context_size),
        action,
        action_done: false,
        trouble: None,
        tests: None,
        pull: None,
        looks: false,
        doubt: None,
        said: report.said.or(said),
        tip: report.tip.or(tip),
        task_name: report.task_name.or(task_name),
        proof: report.proof.or(proof),
        todo,
        // Only news. It stays in no file.
        detail: None,
        own: None,
        dod: None,
        // Both are in the questions.
        error: None,
        reply: false,
        goes_on: false,
        if_working: false,
        ..report
    };
    let done = state.ended && delivered;
    let (process_id, process_started) = claude;
    write(path, &WatchedSession { state, config_dir: config_dir.into(), process_id, process_started, done, missed, own, others, learnt: Some(learnt) })?;
    Ok(!done)
}

/// T3 Code keeps a question with choices when it closes, and then sends the answer as a new prompt. The app does the same in `SessionStore::end`.
fn left_open(known: &[Question], old: &SessionReport) -> Vec<Question> {
    let is_kept = |q: &Question| old.t3_thread.is_some() && q.agent.is_empty() && q.call == "AskUserQuestion";
    known.iter().map(|q| Question { reply: q.reply || is_kept(q), ..q.clone() }).collect()
}

/// What it does once nothing waits for the person any more. `others`: see `WatchedSession`.
fn goes_on(others: &str) -> Option<String> {
    Some(if others.is_empty() { "Thinking" } else { others }.to_owned())
}

/// What a report that was overtaken still tells. Returns false if nothing.
fn add_late(old: &mut SessionReport, report: &SessionReport, others: &str) -> bool {
    if let Some(news) = &report.todo {
        old.todo.get_or_insert_default().add(news, true);
    }
    let questions = old.questions.take().unwrap_or_default();
    let agents = old.agents.take().unwrap_or_default();
    // Several agents report at the same moment. Late for the session can still be news about one of them.
    let crew = SubAgent::after(&agents, report, report.sent_at);
    let is_news = matches!(crew, Cow::Owned(_));
    old.agents = Some(crew.into_owned());
    // The answer to a question can be overtaken by what somebody else does.
    if old.status == Some(SessionStatus::NeedsYou) && Question::is_answer(&questions, report, report.sent_at) {
        let (status, rest) = Question::after(old.status, &questions, report, report.sent_at);
        old.status = status;
        old.activity = rest.last().map_or_else(|| goes_on(others), |q| q.activity.clone());
        old.action = rest.last().map_or(Some(String::new()), |q| q.action.clone());
        old.questions = Some(rest);
        return true;
    }
    if is_news {
        if report.status == Some(SessionStatus::NeedsYou) || report.agent_done {
            let (status, waiting) = Question::after(old.status, &questions, report, report.sent_at);
            if old.status != status || !waiting.is_empty() {
                old.activity = waiting.last().map_or_else(|| goes_on(others), |q| q.activity.clone());
                old.action = waiting.last().map_or(Some(String::new()), |q| q.action.clone());
            }
            old.status = status;
            old.questions = Some(waiting);
        } else {
            old.questions = Some(questions);
        }
        return true;
    }
    old.questions = Some(questions);
    // The prompt is only in this one report.
    if report.task.is_some() {
        old.task = report.task.clone();
    }
    report.task.is_some() || report.todo.is_some()
}

fn read(path: &Path) -> Option<WatchedSession> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write(path: &Path, session: &WatchedSession) -> io::Result<()> {
    write_file_quickly(path, &serde_json::to_string_pretty(session)?, true)
}

fn delete_if_old(path: &Path, age: Duration) -> bool {
    let is_young = std::fs::metadata(path).and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().map_or(true, |passed| passed < age));
    if !is_young {
        let _ = std::fs::remove_file(path); // Otherwise next time.
    }
    !is_young
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook_translator::translate;
    use crate::json::Json;
    use crate::testing::TempDir;
    use std::cell::RefCell;

    fn hook(at: Time, more: &str) -> SessionReport {
        translate(&Json::parse(&format!("{{\"session_id\":\"s\",{more}}}")).unwrap(), at, "PC", true).unwrap()
    }

    fn tool(at: Time, event: &str, command: &str, agent: &str) -> SessionReport {
        let agent = if agent.is_empty() { String::new() } else { format!(",\"agent_id\":\"{agent}\"") };
        hook(at, &format!(r#""hook_event_name":"{event}","tool_name":"Bash","tool_input":{{"command":"{command}"}}{agent}"#))
    }

    struct Desk(TempDir, Watcher);

    impl Desk {
        fn new() -> Self {
            let temp = TempDir::new();
            std::fs::write(ReporterConfig::path_in(&temp.path("")), "{}").unwrap();
            let watcher = Watcher::new(Path::new(&temp.path("state")));
            Desk(temp, watcher)
        }

        fn note(&self, report: SessionReport) -> bool {
            let me = std::process::id() as i32;
            self.1.note_from((me, process::started_for_test(me)), &report, Learnt::default(), &self.0.path(""), true, false).unwrap()
        }

        fn state(&self) -> WatchedSession {
            read(&self.1.path_of("s")).unwrap()
        }
    }

    #[test]
    fn repeats_a_missed_goodbye_until_it_arrives_and_then_stops() {
        let desk = Desk::new();
        let report = hook(0, r#""hook_event_name":"SessionEnd""#);
        assert!(desk.1.note(&report, &desk.0.path(""), false, false).unwrap());
        let mut sent = Vec::new();
        let send = |r: &SessionReport, _: &str| {
            sent.push(r.clone());
            Ok(Reply::Accepted)
        };
        desk.1.run(Duration::ZERO, send, |e| panic!("{e}"), || false, || false).unwrap();
        assert_eq!(1, sent.len());
        assert_eq!((true, false, Some(0)), (sent[0].ended, sent[0].beat, sent[0].happened_at));
        assert!(!desk.1.note(&report, &desk.0.path(""), true, false).unwrap());
    }

    #[test]
    fn keeps_going_when_one_app_is_off_and_one_file_is_broken() {
        let desk = Desk::new();
        let (off, on) = (desk.0.path("off"), desk.0.path("on"));
        for dir in [&off, &on] {
            std::fs::create_dir(dir).unwrap();
            std::fs::write(ReporterConfig::path_in(dir), "{}").unwrap();
        }
        for i in 0..10 {
            let report = SessionReport { machine: "PC".into(), session_id: format!("s{i}"), ended: true, ..Default::default() };
            desk.1.note(&report, if i % 2 == 0 { &off } else { &on }, false, false).unwrap();
        }
        std::fs::write(desk.1.folder.join("0.json"), r#"{"state":null,"configDir":null}"#).unwrap();
        let (reached, problems) = (RefCell::new(BTreeSet::new()), RefCell::new(0));
        let mut send = |r: &SessionReport, dir: &str| {
            if dir == off {
                return Err(io::Error::other("Damaged settings"));
            }
            reached.borrow_mut().insert(r.session_id.clone());
            Ok(Reply::Accepted)
        };
        assert!(desk.1.look(true, &mut send, &mut |_| *problems.borrow_mut() += 1));
        assert_eq!((5, 5), (reached.borrow().len(), *problems.borrow()));
        std::fs::remove_dir_all(desk.0.path("state")).unwrap();
        assert!(!desk.1.look(true, &mut send, &mut |_| ()));
    }

    #[test]
    fn words_in_the_middle_of_the_work_take_no_step_away() {
        let desk = Desk::new();
        let start = time::now() - 1000;
        let prompt = |at: Time, steers| SessionReport { steers, ..hook(at, r#""hook_event_name":"UserPromptSubmit","prompt":"Fix it""#) };
        desk.note(prompt(start, false));
        desk.note(hook(start + 1, r#""hook_event_name":"PostToolUse","tool_name":"TodoWrite","tool_input":{"todos":[{"content":"A","status":"completed"},{"content":"B","status":"in_progress"}]}"#));
        let count = || desk.state().state.todo.unwrap().steps.len();
        desk.note(prompt(start + 2, true));
        assert_eq!(2, count());
        desk.note(prompt(start + 3, false));
        assert_eq!(1, count());
    }

    #[test]
    fn a_missed_report_becomes_news_once_and_a_dead_session_says_goodbye() {
        let desk = Desk::new();
        let me = std::process::id() as i32;
        let start = time::now() - 1000;
        let claude = (me, process::started_for_test(me));
        assert!(desk.1.note_from(claude, &tool(start, "PermissionRequest", "a", ""), Learnt::default(), &desk.0.path(""), false, false).unwrap());
        assert!(desk.state().missed);
        let sent = RefCell::new(Vec::new());
        let mut send = |r: &SessionReport, _: &str| {
            sent.borrow_mut().push(r.clone());
            Ok(Reply::Accepted)
        };
        for _ in 0..2 {
            assert!(desk.1.look(true, &mut send, &mut |e| panic!("{e}")));
        }
        assert!(desk.1.look(false, &mut send, &mut |e| panic!("{e}")));
        let happened: Vec<_> = sent.borrow().iter().map(|r| (r.beat, r.happened_at)).collect();
        assert_eq!(vec![(true, Some(start + 1)), (true, Some(start))], happened);
        write(&desk.1.path_of("s"), &WatchedSession { process_started: 1, ..desk.state() }).unwrap();
        assert!(desk.1.look(false, &mut send, &mut |e| panic!("{e}")));
        assert!(sent.borrow().last().unwrap().ended && desk.state().done);
        assert!(!desk.1.look(true, &mut send, &mut |e| panic!("{e}")));
    }

    #[test]
    fn a_file_is_read_again_after_a_change_and_for_each_heartbeat() {
        let desk = Desk::new();
        let me = std::process::id() as i32;
        let claude = (me, process::started_for_test(me));
        assert!(desk.1.note_from(claude, &tool(time::now(), "PreToolUse", "a", ""), Learnt::default(), &desk.0.path(""), true, false).unwrap());
        let path = desk.1.path_of("s");
        let set = |text: &str, age: u64| {
            std::fs::write(&path, text).unwrap();
            File::options().write(true).open(&path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
            std::fs::metadata(&path).unwrap().modified().unwrap()
        };
        let good = std::fs::read_to_string(&path).unwrap();
        let sent = RefCell::new(0);
        let look = |beat| {
            desk.1.look(beat, &mut |_, _| { *sent.borrow_mut() += 1; Ok(Reply::Accepted) }, &mut |e| panic!("{e}"));
            let is_known = !desk.1.known().is_empty();
            (is_known, *sent.borrow())
        };
        set(&good, 0);
        assert_eq!((false, 0), look(false), "it can change once more at the same moment");
        let date = set(&good, 9);
        assert_eq!((true, 0), look(false));
        std::fs::write(&path, "x").unwrap();
        File::options().write(true).open(&path).unwrap().set_modified(date).unwrap();
        assert_eq!((true, 0), look(false), "not read");
        assert_eq!((false, 0), look(true), "read for the heartbeat");
        set(&good, 9);
        assert_eq!((true, 1), look(true));
        set(&good.replace(&format!("\"processStarted\": {}", claude.1), "\"processStarted\": 1"), 5);
        assert_eq!((false, 2), look(false), "another date: this one has died");
    }

    #[test]
    fn merges_like_the_app() {
        let desk = Desk::new();
        let at = time::now() - 100_000;
        desk.note(hook(at, r#""hook_event_name":"UserPromptSubmit","prompt":"go","cwd":"/a""#));
        desk.note(tool(at + 1000, "PermissionRequest", "x", "one"));
        // What another agent does must not hide the question.
        desk.note(tool(at + 3000, "PreToolUse", "y", "two"));
        let state = desk.state().state;
        assert_eq!((Some(SessionStatus::NeedsYou), Some("Allow Bash: x?"), Some("x")), (state.status, state.activity.as_deref(), state.action.as_deref()));
        assert_eq!((Some("go"), Some("/a"), 2), (state.task.as_deref(), state.folder.as_deref(), state.agents.unwrap().len()));
        // The answer comes late, and still counts.
        desk.note(tool(at + 2000, "PostToolUse", "x", "one"));
        let state = desk.state().state;
        assert_eq!((Some(SessionStatus::Working), Some("Thinking"), Some(vec![])), (state.status, state.activity.as_deref(), state.questions));
        // Documents are collected, also from late reports.
        desk.note(hook(at + 500, r#""hook_event_name":"PostToolUse","tool_name":"Read","tool_input":{"file_path":"/a.md"}"#));
        desk.note(hook(at + 4000, r#""hook_event_name":"Stop""#));
        assert_eq!(1, desk.state().state.docs.unwrap().len());
        // After the end, only the session itself can come back.
        assert!(!desk.note(hook(at + 5000, r#""hook_event_name":"SessionEnd""#)));
        assert!(!desk.note(tool(at + 6000, "PostToolUse", "y", "two")));
        assert!(desk.note(hook(at + 7000, r#""hook_event_name":"SessionStart""#)));
        assert_eq!((false, Some(SessionStatus::Idle)), (desk.state().state.ended, desk.state().state.status));
    }

    #[test]
    fn who_wrote_the_prompt_stays_known() {
        let desk = Desk::new();
        let at = time::now() - 9000;
        for (i, (prompt, not_typed)) in [("[T3 Code: the agent sent this message, not the user.]\\n\\nAlways", true), ("Always", false)].into_iter().enumerate() {
            let at = at + 2000 * i as i64;
            desk.note(hook(at, &format!(r#""hook_event_name":"UserPromptSubmit","prompt":"{prompt}""#)));
            desk.note(hook(at + 1000, r#""hook_event_name":"PostToolUse","tool_name":"Read","tool_input":{"file_path":"/a.md"}"#));
            assert_eq!(not_typed, desk.state().state.not_typed);
        }
    }

    #[test]
    fn a_goodbye_repeats_how_the_last_turn_ended() {
        let bye = |reason: &str| hook(time::now() - 1000, &format!(r#""hook_event_name":"SessionEnd","reason":"{reason}""#));
        let stop = |at: Time, said: &str| hook(at, &format!(r#""hook_event_name":"Stop","last_assistant_message":"{said}""#));
        let start = time::now() - 9000;
        // The goodbye can be quicker, and the app is off all the time.
        for (is_first, said, reason, expected) in [
            (false, "Done.", "other", SessionStatus::Finished),
            (true, "Done.", "other", SessionStatus::Finished),
            (true, "Shall I go on?", "other", SessionStatus::NeedsYou),
            (false, "Shall I go on?", "prompt_input_exit", SessionStatus::Finished),
        ] {
            let desk = Desk::new();
            let note = |report: &SessionReport| desk.1.note_from((1, 1), report, Learnt::default(), &desk.0.path(""), false, false).unwrap();
            note(&hook(start, r#""hook_event_name":"UserPromptSubmit","prompt":"go""#));
            let both = [bye(reason), stop(time::now() - 1040, said)];
            (if is_first { [0, 1] } else { [1, 0] }).iter().for_each(|i| assert!(note(&both[*i])));
            let state = desk.state().state;
            assert_eq!((true, Some(expected)), (state.ended, state.status), "{is_first} {said} {reason}");
        }
        // Closed in the middle of the work.
        let desk = Desk::new();
        desk.note(tool(start, "PreToolUse", "a", ""));
        desk.1.note_from((1, 1), &bye("prompt_input_exit"), Learnt::default(), &desk.0.path(""), false, false).unwrap();
        assert_eq!(Some(SessionStatus::Working), desk.state().state.status);
    }

    /// For example a network drive, or one that wakes up slower than the computer.
    #[test]
    fn a_folder_that_is_away_for_a_moment_costs_no_session() {
        let desk = Desk::new();
        let (dir, away) = (desk.0.path("drive"), desk.0.path("away"));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(ReporterConfig::path_in(&dir), "{}").unwrap();
        let me = std::process::id() as i32;
        let prompt = hook(time::now(), r#""hook_event_name":"UserPromptSubmit""#);
        desk.1.note_from((me, process::started_for_test(me)), &prompt, Learnt::default(), &dir, true, false).unwrap();
        let look = || desk.1.look(true, &mut |_, dir| ReporterConfig::load(dir).map(|_| Reply::Accepted), &mut |_| ());
        std::fs::rename(&dir, &away).unwrap();
        assert!(look());
        std::fs::rename(&away, &dir).unwrap();
        assert!(look() && desk.1.path_of("s").exists());
        // Without its settings, somebody has removed the reporter.
        std::fs::remove_file(ReporterConfig::path_in(&dir)).unwrap();
        assert!(!look() && !desk.1.path_of("s").exists());
    }

    #[test]
    fn a_script_works_for_the_session_that_started_it_and_not_the_other_way_round() {
        let desk = Desk::new();
        let mut script = hook(time::now(), r#""hook_event_name":"UserPromptSubmit""#);
        script.t3_thread = Some("t".into());
        desk.note(script);
        let (me, start) = (std::process::id() as i32, process::started_for_test(std::process::id() as i32));
        let works = |start: i64| desk.1.works_for_another_as((me, start), "other", "t");
        assert!(works(start + 1), "this one was started by the one that is there");
        assert!(!works(start - 1), "its script goes on while the person writes again");
        assert!(desk.1.works_for_another_as((0, 0), "other", "t"), "nobody knows");
    }

    #[test]
    fn what_a_hook_has_learnt_stays_until_another_one_knows_more() {
        let desk = Desk::new();
        assert_eq!((Learnt::default(), None), desk.1.learnt("s"), "nobody was here");
        let me = std::process::id() as i32;
        std::fs::write(desk.0.path(".claude.json"), r#"{"oauthAccount":{"accountUuid":"u"}}"#).unwrap();
        std::fs::write(desk.0.path("t"), format!("{{\"x\":\"{}\"}}\n", "y".repeat(80))).unwrap();
        let account = Account::read(&desk.0.path(""), None);
        let counted = crate::local_files::Transcript::open(&desk.0.path("t")).unwrap().facts(None).map(|(_, counted)| counted);
        assert!(account.is_some() && counted.is_some());
        let note = |at: Time, learnt: Learnt| {
            desk.1.note_from((me, process::started_for_test(me)), &tool(at, "PreToolUse", "a", ""), learnt, &desk.0.path(""), true, false).unwrap();
            desk.1.learnt("s").0
        };
        let at = time::now() - 1000;
        assert_eq!(Learnt { account: account.clone(), counted: None }, note(at, Learnt { account: account.clone(), counted: None }));
        let both = Learnt { account, counted: counted.clone() };
        assert_eq!(both, note(at + 100, Learnt { account: None, counted }));
        // Neither the watcher nor a report that was overtaken loses it.
        note(at + 50, Learnt::default());
        assert!(desk.1.look(true, &mut |_, _| Ok(Reply::Accepted), &mut |e| panic!("{e}")));
        assert_eq!(both, desk.1.learnt("s").0);
    }

    #[test]
    fn hooks_take_turns() {
        let desk = Desk::new();
        let at = time::now() - 1000;
        desk.note(hook(at, r#""hook_event_name":"UserPromptSubmit""#));
        std::thread::scope(|s| {
            for i in 0..20 {
                let desk = &desk;
                s.spawn(move || desk.note(hook(at + 1 + i, &format!(r#""hook_event_name":"SubagentStart","agent_id":"a{i}""#))));
            }
        });
        assert_eq!(20, desk.state().state.agents.unwrap().len());
    }

    #[test]
    fn an_agent_that_is_quicker_hides_no_end() {
        for (late, expected) in [(r#""hook_event_name":"Interrupt""#, SessionStatus::Idle), (r#""hook_event_name":"Stop","background_tasks":[]"#, SessionStatus::Finished),
            (r#""hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"a"}"#, SessionStatus::NeedsYou)] {
            let desk = Desk::new();
            let at = time::now() - 9000;
            desk.note(hook(at, r#""hook_event_name":"UserPromptSubmit","prompt":"go""#));
            desk.note(hook(at + 10, r#""hook_event_name":"SubagentStart","agent_id":"x""#));
            desk.note(hook(at + 1080, r#""hook_event_name":"SubagentStop","agent_id":"x""#));
            desk.note(hook(at + 1000, late));
            assert_eq!(Some(expected), desk.state().state.status, "{late}");
        }
    }
}
