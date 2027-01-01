//! The one background process of the plugin. It is the watcher (`watcher.rs`) and the room and the web server in one, so there are never two
//! processes. When nothing is left to do, it rests: it only waits for the page to be opened.

use super::remote;
use super::room::Room;
use super::server::Server;
use super::settings::{folder, Settings};
use super::{add_accounts, autostart, lock_of, removal, trouble};
use crate::files::lock_file;
use crate::plugin_t3::Keeper;
use crate::process;
use crate::local_files;
use crate::reporter_config::ReporterConfig;
use crate::restart::Restarts;
use crate::t3_threads::Threads;
use crate::watcher::{version_of, Reply, Watcher, BEAT_EVERY, LOOK_EVERY};
use crate::failures::Running;
use crate::{log, Program, Res, Undelivered};
use classroom_core::{time, SessionReport};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

/// So long after the last session and the last open page.
const REST_AFTER: Duration = Duration::from_secs(600);
/// T3 Code forgets the page's tab at each start. Whoever opens the thread before the tab is back finds the panel closed, and it stays closed.
/// So a start must be seen at once. Until then this only looks at the date of one file, and later, for `Keeper::guard`, at those of two more.
const TEND: Duration = Duration::from_secs(1);
const TEND_WITHOUT_T3: Duration = Duration::from_millis(500);
/// Somebody who rests still looks after everything now and then, and sees at once that the program was updated or removed.
const LOOK_WHILE_RESTING: Duration = Duration::from_secs(60);
/// So often it reads the settings of Claude Code and T3 Code: is everything still connected?
const CHECK_EVERY: Duration = Duration::from_secs(60);
/// A hook that looks whether we run holds the lock for a moment.
const PATIENCE: Duration = Duration::from_secs(2);
/// It can be waiting for an answer of T3 Code.
const KEEPER_ENDS_WITHIN: Duration = Duration::from_secs(2);
/// The questions to the Claudes about their own work see after 200 ms that nobody wants an answer any more, and then delete their side chats with one call
/// to T3 Code. Whoever needs longer has a T3 Code that hangs, and `tidy_up` does it later. Nobody waits if no question is open.
const SIDE_CHATS_END_WITHIN: Duration = Duration::from_secs(2);
/// Another program, or the classroom of somebody else on this computer, has the port. So long, it can still give it back.
const PORT_PATIENCE: Duration = Duration::from_secs(60);
/// An app that is off costs time with each attempt.
const LEAVE_ALONE: Duration = Duration::from_secs(15);

/// For tests with a real process, which cannot wait for 10 minutes.
fn or_in_tests(usual: Duration, name: &str) -> Duration {
    let given = std::env::var(name).ok().filter(|_| cfg!(debug_assertions)).and_then(|s| s.parse().ok());
    given.map_or(usual, Duration::from_secs)
}

/// Runs until there is nothing left to do, or until a new version takes over. False if this one needs a plain watcher: another
/// computer or container that shares this folder has the helper, or the plugin was removed.
pub fn run(program: &Program, restarts: &Restarts, patience: Duration) -> Res<bool> {
    let state_dir = &program.state_dir;
    let file = process::program_in(state_dir);
    let version = version_of(&file);
    process::leave_terminal();
    let watcher = Watcher::new(state_dir);
    let Some(only) = watcher.claim(patience.max(PATIENCE)) else { return Ok(true) };
    // The name of a computer can change, and the lock of the watcher has it in it. This one has not.
    let start = Instant::now();
    let alone = loop {
        match lock_file(&lock_of(state_dir)) {
            Ok(Some(lock)) => break lock,
            Ok(None) if start.elapsed() < PATIENCE => sleep(Duration::from_millis(100)),
            Ok(None) => return Ok(false),
            Err(e) => return Err(format!("{}: {e}", folder(state_dir).display())),
        }
    };
    let Some(settings) = Settings::load(state_dir) else {
        return Ok(false);
    };
    let running = Running::begin(state_dir);
    let is_current = || version_of(&file) == version && Settings::load(state_dir).is_some_and(|now| (now.port, &now.secret, &now.key) == (settings.port, &settings.secret, &settings.key));

    let room = Arc::new_cyclic(|me| Room::load(state_dir, me.clone()));
    room.watch(watcher.name());
    let threads = Threads::new(watcher.folder());
    let quiet = Quiet::default();
    let mut last_problem = String::new();
    // It looks every few seconds, so the same problem would fill the log.
    let mut log_once = |problem: String| {
        if problem != last_problem {
            log(state_dir, &problem);
            last_problem = problem;
        }
    };
    let mut server = None;
    let without_port = Instant::now();
    let mut keeper = None;
    let mut last_beat = 0;
    let mut busy_at = Instant::now();
    let mut is_first = true;
    let mut checked: Option<Instant> = None;
    let mut goes_on = false;
    while is_current() {
        if server.is_none() {
            // The address stays the same, because T3 Code knows it. So this waits until the other program lets go of the port.
            match Server::start(room.clone(), &settings) {
                Ok(started) => server = Some(started),
                Err(e) => {
                    log_once(format!("plugin: port {} cannot be used: {e}. Another one is taken soon.", settings.port));
                    if without_port.elapsed() >= or_in_tests(PORT_PATIENCE, "CLASSROOM_PORT_PATIENCE") {
                        match super::move_to_free_port(state_dir) {
                            Ok(()) => continue, // The settings are new, so the next helper takes over.
                            Err(problem) => log_once(format!("plugin: {problem}")),
                        }
                    }
                }
            }
        }
        // The page has to answer before T3 Code shows it.
        if server.is_some() && keeper.is_none() {
            keeper = keep_in_t3(program, &room, settings.url());
        }
        if checked.is_none_or(|at| at.elapsed() >= or_in_tests(CHECK_EVERY, "CLASSROOM_CHECK_EVERY")) {
            checked = Some(Instant::now());
            if let Err(problem) = add_accounts(program) {
                log_once(format!("plugin: {problem}"));
            }
            room.set_trouble(trouble(state_dir));
        }
        // Also at once after the computer has slept, or after the clock was corrected.
        let beat = time::now().abs_diff(last_beat) >= BEAT_EVERY.unsigned_abs();
        if beat {
            last_beat = time::now();
        }
        let mut send = |report: &SessionReport, dir: &str| {
            room.apply(report);
            let config = ReporterConfig::load(dir)?;
            Ok(quiet.send(program, &config, report))
        };
        let mut is_busy = watcher.look(beat, &mut send, &mut log_once);
        if std::mem::take(&mut is_first) {
            // They were told to the helper before this one, or to the app before there was a helper.
            for away in threads.all().into_iter().filter(|t| t.is_away) {
                room.apply(&hidden(away.session_id, away.is_archived));
            }
        }
        let tell = |report: &SessionReport, dir: &str| {
            room.apply(report);
            ReporterConfig::load(dir).is_ok_and(|config| quiet.send(program, &config, report) == Reply::Accepted)
        };
        threads.tend(tell);
        room.follow_computers();
        room.show_notes();
        room.look_after();
        room.compare();
        room.ask_themselves();
        room.see_answers();
        is_busy |= restarts.tend() | (room.viewers() > 0);
        // Only an app on another computer has to hear about its threads although nobody looks here.
        let folders = || threads.all().into_iter().map(|t| t.installed_in).collect::<BTreeSet<_>>();
        is_busy = is_busy || folders().iter().any(|dir| ReporterConfig::load(dir).is_ok_and(|c| !c.hub.is_empty()));
        if is_busy {
            busy_at = Instant::now();
        }
        if let Err(e) = room.note_time(false).and(room.save(false)) {
            log_once(format!("plugin: the sessions could not be saved: {e}"));
        }
        let rests = busy_at.elapsed() >= or_in_tests(REST_AFTER, "CLASSROOM_REST_AFTER");
        // Nothing of another computer could wake us up again.
        if rests && !autostart::is_set() && room.remote().is_empty() && room.leave() {
            goes_on = true; // The next hook starts it again.
            break;
        }
        let rested = Instant::now();
        loop {
            let is_nudged = if rests || !room.may_be_answered() {
                room.wait_for_nudge(LOOK_EVERY, rests)
            } else {
                (0..LOOK_EVERY.as_secs()).any(|_| {
                    room.see_answers();
                    room.wait_for_nudge(Duration::from_secs(1), false)
                })
            };
            if is_nudged {
                busy_at = Instant::now();
                break;
            }
            // Nobody can wake it up without the port, or with a new key. Then an installation or a removal would wait for it in vain.
            if !rests || server.is_none() || !is_current() || rested.elapsed() >= LOOK_WHILE_RESTING {
                break;
            }
        }
    }
    drop(server);
    if let Err(e) = room.note_time(true).and(room.save(true)) {
        log_once(format!("plugin: the sessions could not be saved: {e}"));
    }
    room.guide.finish(Duration::from_secs(5));
    room.checks.desk.finish(Duration::from_secs(5));
    room.asks.desk.finish(Duration::from_secs(5));
    remote::finish(SIDE_CHATS_END_WITHIN);
    // A removal goes on when the lock is free. Nothing may put back then what it has taken away.
    let start = Instant::now();
    while keeper.as_ref().is_some_and(|keeper: &JoinHandle<()>| !keeper.is_finished()) && start.elapsed() < KEEPER_ENDS_WITHIN {
        sleep(Duration::from_millis(10));
    }
    let is_needed = Settings::exist(state_dir) || removal::is_program_used(state_dir, &local_files::home(), &settings.folders);
    drop((running, alone, only));
    // The new version, new settings, or after the plugin was removed the plain watcher, if there is an app.
    if !goes_on && is_needed && file.exists() {
        watcher.hand_over(&file).map_err(|e| e.to_string())?;
    }
    Ok(true)
}

/// On its own thread, because T3 Code can take its time. None if there is none; then it is tried again.
fn keep_in_t3(program: &Program, room: &Arc<Room>, url: String) -> Option<JoinHandle<()>> {
    let (state_dir, room) = (program.state_dir.clone(), room.clone());
    let work = move || {
        let (mut keeper, mut last_problem) = (Keeper::default(), String::new());
        let mut log_once = |result: Result<(), String>| {
            if let Some(problem) = result.err().filter(|problem| *problem != last_problem) {
                log(&state_dir, &format!("plugin: {problem}"));
                last_problem = problem;
            }
        };
        while !room.is_stopping() {
            let (result, runs) = keeper.tend(&url, || room.viewers(), || room.title());
            log_once(result);
            room.set_missing(keeper.missing());
            if keeper.has_started() {
                room.begin_at_home();
            }
            let next = Instant::now() + if runs { TEND } else { TEND_WITHOUT_T3 };
            // Whoever needs the person is not shown a second later.
            while room.wait_for_name(next) {
                log_once(keeper.name(&room.title()));
            }
        }
    };
    std::thread::Builder::new().stack_size(512 * 1024).spawn(work).ok()
}

fn hidden(session_id: String, archived: bool) -> SessionReport {
    SessionReport { sent_at: time::now(), session_id, hidden: Some(true), archived, if_working: true, ..Default::default() }
}

/// Sends to the app of a config folder, if one is connected, but not all the time while it is off.
#[derive(Default)]
struct Quiet(RefCell<BTreeMap<String, Instant>>);

impl Quiet {
    /// Never says that it was silent: the watcher would then skip the other sessions, which the room needs.
    fn send(&self, program: &Program, config: &ReporterConfig, report: &SessionReport) -> Reply {
        if config.hub.is_empty() {
            return Reply::Accepted;
        }
        if self.0.borrow().get(&config.hub).is_some_and(|at| at.elapsed() < LEAVE_ALONE) {
            return Reply::Refused;
        }
        match program.send(config, report, Duration::from_secs(2)) {
            Ok(()) => Reply::Accepted,
            Err(Undelivered::Refused(_)) => Reply::Refused,
            Err(_) => {
                self.0.borrow_mut().insert(config.hub.clone(), Instant::now());
                Reply::Refused
            }
        }
    }
}
