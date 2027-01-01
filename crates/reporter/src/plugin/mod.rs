//! Claude Classroom inside of T3 Code: `claude-reporter plugin ...`. One small background process, the helper, knows the sessions and serves
//! the page on this computer only. docs/plugin/PLAN.md says what the page and the helper say to each other.

/// The start of the name of a chat in which the classroom itself asks something.
pub use remote::QUESTION as OWN_QUESTION;

mod agenda;
mod answers;
mod asked;
mod autostart;
mod changes;
mod chat;
mod day;
mod helper;
mod page;
mod remote;
mod removal;
mod repeats;
mod room;
mod server;
mod settings;
pub mod ssh;
mod itself;
mod missing;
mod sync;
mod way;
mod way_asks;
mod watch;
mod tips;
#[cfg(test)]
mod tests;

use crate::files::{copy_to_stable_place, lock_file, paths_equal};
use crate::reporter_config::ReporterConfig;
use crate::plugin_t3;
use crate::restart::Restarts;
use crate::t3_api;
use crate::{eprint_line, hook_installer, local_files, log, print_line, process, Program, Res};
use classroom_core::{envelope::REPORT_PATH, time, SessionReport};
use settings::{folder, Settings, DEFAULT_PORT};
use std::ops::Range;
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

pub const HELP: &str = "\
claude-reporter plugin: Claude Classroom inside of T3 Code, for the sessions on this computer.

  plugin install           Set everything up. Doing it again repairs it and changes nothing else
      --no-autostart       Do not start with the computer. Then the page opens only while or shortly after Claude Code has run
      --config-dir <dir>   Claude Code config folder, if you use CLAUDE_CONFIG_DIR
  plugin look [on|off]     Show the classroom in the whole window of T3 Code, with a blue button. T3 Code then no longer knows which theme
                           it had. Without on or off: say whether it is on
  plugin url               Print the address of the page. It has a key in it, so keep it to yourself
  plugin status            Say what is installed and whether it runs
  plugin uninstall         Undo the installation
      --leave-t3           Also if T3 Code cannot be asked to take its entry away, for example because it is no longer installed";

/// What `plugin install` ends with when everything is installed, but the helper does not answer yet, or T3 Code did not take the page.
const NOT_RUNNING_YET: i32 = 2;
const NOT_IN_T3: i32 = 3;
/// All is well, but after the next start of the computer nobody is there: Windows was told not to start us.
const NOT_BY_ITSELF: i32 = 5;
/// What `plugin look` ends with. The Windows installer asks only then.
const LOOK_IS_OFF: i32 = 4;
/// What `plugin uninstall` ends with when only the entry in T3 Code is left.
const STILL_IN_T3: i32 = 3;

/// The page is at one of these.
pub const PORTS: Range<u16> = DEFAULT_PORT..DEFAULT_PORT + 50;

/// Held by the helper that runs.
fn lock_of(state_dir: &Path) -> PathBuf {
    folder(state_dir).join("helper.lock")
}

/// False as well if its settings are damaged: then it is as if there was no helper.
pub fn is_installed(state_dir: &Path) -> bool {
    Settings::load(state_dir).is_some()
}

#[cfg(test)]
pub fn install_for_test(state_dir: &Path) {
    std::fs::create_dir_all(folder(state_dir)).unwrap();
    Settings::new(DEFAULT_PORT).save(state_dir).unwrap();
}

fn is_running(state_dir: &Path) -> bool {
    folder(state_dir).is_dir() && matches!(lock_file(&lock_of(state_dir)), Ok(None))
}

/// Whether a plain watcher has to become the helper. `had_plugin`: there was one when it started, so another process had that task.
pub fn needs_helper(state_dir: &Path, had_plugin: bool) -> bool {
    is_installed(state_dir) && !(had_plugin && is_running(state_dir))
}

/// The helper instead of the watcher. False if this one is not needed here.
pub fn watch(program: &Program, restarts: &Restarts, patience: Duration) -> Res<bool> {
    if is_installed(&program.state_dir) { helper::run(program, restarts, patience) } else { Ok(false) }
}

/// Tells the helper about a session. False if it does not run right now: then it finds out by itself when it starts.
pub fn tell(program: &Program, report: &SessionReport) -> bool {
    tell_from(program, report, "") != Told::Nobody
}

/// Who has heard about a session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Told {
    Nobody,
    /// The helper, or nobody needs to hear it because there is no plugin.
    Helper,
    /// The helper, and it watches the sessions of this computer and stays.
    Watcher,
}

/// Like `tell`. `folder`: the name of the folder that has the files of the sessions here.
pub fn tell_from(program: &Program, report: &SessionReport, folder: &str) -> Told {
    let Some(settings) = Settings::load(&program.state_dir) else { return Told::Helper };
    // Windows takes two seconds to find out that nobody listens.
    if cfg!(windows) && !is_running(&program.state_dir) {
        return Told::Nobody;
    }
    send(program, &settings, report, folder)
}

fn send(program: &Program, settings: &Settings, report: &SessionReport, folder: &str) -> Told {
    let helper = ReporterConfig { hub: format!("http://127.0.0.1:{}", settings.port), key: settings.key.clone(), ..alone() };
    match program.post(&helper, report, &format!("{REPORT_PATH}?{FOLDER}={folder}"), Duration::from_millis(700)) {
        Ok(202) => Told::Watcher,
        Ok(_) => Told::Helper,
        Err(_) => Told::Nobody,
    }
}

/// A report says with it in which folder its hook keeps the session. The helper answers 202 instead of 204 if it watches that one.
const FOLDER: &str = "folder";

/// Of a config folder without the app.
fn alone() -> ReporterConfig {
    ReporterConfig { hub: String::new(), key: String::new(), plugin: true, label: None, include_text: true, allow_answers: false, allow_prompts: false }
}

/// Without a session. Whoever gets it looks at once whether its program or its settings have changed.
fn hello() -> SessionReport {
    SessionReport { sent_at: time::now(), machine: process::machine_name(), ..Default::default() }
}

/// The config folders of Claude Code whose hooks report to us.
pub fn folders_of(state_dir: &Path) -> Vec<String> {
    Settings::load(state_dir).map(|s| s.folders).unwrap_or_default()
}

/// Whether "Advanced monitoring" is on in the page.
pub fn is_monitoring(state_dir: &Path) -> bool {
    is_installed(state_dir) && folder(state_dir).join(room::MONITORING).is_file()
}

/// Whether the helper answers.
pub fn nudge(program: &Program) -> bool {
    is_installed(&program.state_dir) && tell(program, &hello())
}

/// Another program than this installation uses the reporter too, so it has to stay when the plugin goes.
pub fn keep_program(state_dir: &Path) {
    if let Some(settings) = Settings::load(state_dir).filter(|s| s.own_program) {
        let _ = Settings { own_program: false, ..settings }.save(state_dir); // At worst, the program has to be installed again.
    }
}

/// The commands for people. Returns the exit code.
pub fn run(program: &Program, args: &[String]) -> Res<i32> {
    if args.first().is_some_and(|a| a == "look") {
        return look(program, &args[1..]);
    }
    let mut options = crate::Options::default();
    let (mut autostart, mut leave_t3, mut why_file) = (true, false, None);
    let mut rest = args.iter().skip(1);
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--no-autostart" => autostart = false,
            "--leave-t3" => leave_t3 = true,
            // For the Windows setup: its list cuts long lines off, so it shows the reason in a box.
            "--why-file" => why_file = Some(PathBuf::from(rest.next().ok_or("--why-file needs a value.")?)),
            "--config-dir" => options.config_dir = Some(rest.next().filter(|v| !v.starts_with("--")).ok_or("--config-dir needs a value.")?.clone()),
            _ => return Err(format!("Unknown option {arg}.")),
        }
    }
    let dir = options.config_dir()?;
    match args.first().map_or("help", String::as_str) {
        "install" => {
            let is_new = !program.state_dir.exists();
            let why = |problem: &str| {
                if let Some(file) = &why_file {
                    let _ = std::fs::write(file, for_the_setup(problem));
                }
            };
            let turn = take_turn(&program.state_dir).inspect_err(|problem| why(problem))?;
            let result = install(program, &dir, options.config_dir.is_none(), autostart, why);
            if let Err(problem) = &result {
                why(problem);
            }
            // As if nothing had happened.
            if result.is_err() && is_new && !Settings::exist(&program.state_dir) {
                removal::remove_program(&program.state_dir);
            }
            drop(turn);
            removal::remove_last(&program.state_dir);
            result
        }
        "uninstall" => {
            let turn = take_turn(&program.state_dir)?;
            let result = uninstall(program, &dir, leave_t3);
            drop(turn);
            removal::remove_last(&program.state_dir);
            result
        }
        "url" => {
            let settings = Settings::load(&program.state_dir).ok_or(NOT_INSTALLED)?;
            if !nudge(program) {
                start(program)?;
            }
            print_line(&settings.url());
            Ok(0)
        }
        "status" => status(program),
        other => {
            print_line(HELP);
            Ok(if matches!(other, "help" | "--help" | "-h") { 0 } else { 2 })
        }
    }
}

fn look(program: &Program, args: &[String]) -> Res<i32> {
    let wanted = match args {
        [] => None,
        [on] if on == "on" => Some(true),
        [off] if off == "off" => Some(false),
        _ => return Err("Say on or off, or nothing.".into()),
    };
    if !is_installed(&program.state_dir) {
        return Err(NOT_INSTALLED.into());
    }
    if let Some(on) = wanted {
        let _turn = take_turn(&program.state_dir)?;
        plugin_t3::set_look(on)?;
    }
    let is_on = plugin_t3::has_look()?;
    print_line(if is_on {
        "The look is on: in T3 Code, the classroom fills the window."
    } else {
        "The look is off."
    });
    Ok(if is_on || wanted.is_some() { 0 } else { LOOK_IS_OFF })
}

const NOT_INSTALLED: &str = "The plugin is not installed here. Run: claude-reporter plugin install";

/// Two installations at once would undo each other. The helper can be waiting for a slow T3 Code meanwhile (`KEY_PATIENCE`).
fn take_turn(state_dir: &Path) -> Res<std::fs::File> {
    std::fs::create_dir_all(state_dir).map_err(|e| format!("{}: {e}", state_dir.display()))?;
    let path = state_dir.join("install.lock");
    let start = Instant::now();
    loop {
        match lock_file(&path) {
            Ok(Some(turn)) => return Ok(turn),
            Ok(None) if start.elapsed() < Duration::from_secs(150) => sleep(Duration::from_millis(200)),
            Ok(None) => return Err("another installation is still running.".into()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
}

/// Starts the helper unless something runs already that becomes the helper.
fn start(program: &Program) -> Res<()> {
    let file = process::program_in(&program.state_dir);
    if !file.is_file() {
        return Err(NOT_INSTALLED.into());
    }
    process::start_watcher(&file, &[], &program.state_dir).map_err(|e| format!("the helper could not be started: {e}"))
}

/// What `plugin start` does, for the start of the computer.
pub fn start_quietly(program: &Program) -> Res<()> {
    if is_installed(&program.state_dir) { start(program) } else { Ok(()) }
}

/// One line in UTF-16, which is what the setup can read. It takes 1023 letters in all, and shows no page "above".
fn for_the_setup(problem: &str) -> Vec<u8> {
    let sentences: Vec<&str> = problem.split(". ").filter(|sentence| !sentence.contains("page above")).collect();
    let line = sentences.join(". ").replace(|c: char| c.is_control(), " ");
    line.encode_utf16().take(900).flat_map(u16::to_le_bytes).collect()
}

/// `why`: is told why the page is not in T3 Code.
fn install(program: &Program, dir: &str, is_usual: bool, autostart: bool, why: impl Fn(&str)) -> Res<i32> {
    let state_dir = &program.state_dir;
    if !Path::new(dir).is_dir() && !paths_equal(dir, &local_files::default_config_dir()) {
        return Err(format!("There is no folder {dir}. Check --config-dir."));
    }
    // Before anything is changed.
    check(dir)?;
    let before = Settings::load(state_dir);
    let is_new = !Settings::exist(state_dir);
    let file = process::program_in(state_dir);
    let had_program = file.exists();
    // After damage, the key is another one. A page that is open knows only the old one, but T3 Code opens it again if the port is new.
    let mut settings = before.clone().unwrap_or_else(|| Settings::new(if is_new { DEFAULT_PORT } else { DEFAULT_PORT + 1 }));
    settings.own_program = if is_new { !had_program || unfinished(state_dir).exists() } else { settings.own_program };
    // A helper that runs can have lost its port to another program. Then it does not answer.
    settings.port = free_port(settings.port, || before.is_some() && is_running(state_dir) && (0..3).any(|_| nudge(program)))?;

    let set_up = || -> Res<()> {
        let me = process::program().map_err(|e| e.to_string())?;
        // Replacing it would start the helper anew for nothing.
        if !had_program || std::fs::read(&file).ok() != std::fs::read(me).ok() {
            copy_to_stable_place(state_dir).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        settings.save(state_dir).map_err(|e| format!("{}: {e}", folder(state_dir).display()))?;
        connect(dir, &file)
    };
    if let Err(problem) = set_up() {
        // As if nothing had happened.
        if is_new {
            removal::remove_helper_files(state_dir);
            if !had_program {
                let _ = std::fs::remove_file(&file);
            }
        } else if let Some(before) = before {
            let _ = before.save(state_dir);
        }
        return Err(problem);
    }
    add_folder(&mut settings, dir);
    settings.only_these = !is_usual || local_files::variable("CLAUDE_CONFIG_DIR").is_some();
    let more = if !settings.only_these { program.t3_folders(dir) } else { Vec::new() };
    for dir in more {
        // One damaged folder must not stop the others.
        match connect(&dir, &file) {
            Ok(()) => add_folder(&mut settings, &dir),
            Err(problem) => eprint_line(&format!("{dir} was left out: {problem}")),
        }
    }
    settings.save(state_dir).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(unfinished(state_dir));
    let set = if autostart { autostart::set(state_dir) } else { autostart::remove(state_dir) };
    if let Err(e) = set {
        let problem = format!("The plugin could not be set to start with the computer: {e}");
        eprint_line(&problem);
        log(state_dir, &problem);
    }

    let runs = wait_for_helper(program);
    if runs {
        print_line("Claude Classroom is installed. The page:");
    } else {
        eprint_line("Claude Classroom is installed, but it does not answer yet. ~/.claude-classroom/bin/failures.txt says why. The page:");
    }
    print_line(&settings.url());
    // The page works without it too, in any browser.
    let placed = plugin_t3::place(&settings.url());
    match &placed {
        Ok(next) => print_line(next),
        Err(problem) => {
            eprint_line(&format!("The page is not in T3 Code yet: {problem}"));
            why(problem);
            log(state_dir, &format!("plugin: the installation could not put the page into T3 Code: {problem}"));
        }
    }
    let is_blocked = autostart && autostart::is_blocked();
    if is_blocked {
        print_line(NO_START);
    }
    if t3_api::home().is_some_and(|home| t3_api::uses_wsl(&home)) {
        print_line(IN_WSL);
    }
    print_line("Claude Code sessions that are already open appear after their next prompt, or when they are started again.");
    // The Windows installer tells these apart. An error has the code 1.
    Ok(match placed {
        Err(_) => NOT_IN_T3,
        Ok(_) if !runs => NOT_RUNNING_YET,
        Ok(_) if is_blocked => NOT_BY_ITSELF,
        Ok(_) => 0,
    })
}

/// Accounts that were added to T3 Code after the installation. Nothing is done while an installation or a removal runs.
fn add_accounts(program: &Program) -> Res<()> {
    let state_dir = &program.state_dir;
    let Some(settings) = Settings::load(state_dir).filter(|s| !s.only_these) else { return Ok(()) };
    let new = |settings: &Settings| -> Vec<String> { program.t3_folders("").into_iter().filter(|dir| !settings.folders.iter().any(|f| paths_equal(f, dir))).collect() };
    if new(&settings).is_empty() {
        return Ok(());
    }
    let Ok(Some(_turn)) = lock_file(&state_dir.join("install.lock")) else { return Ok(()) };
    let Some(mut settings) = Settings::load(state_dir) else { return Ok(()) };
    let mut problems = Vec::new();
    for dir in new(&settings) {
        match connect(&dir, &process::program_in(state_dir)) {
            Ok(()) => {
                add_folder(&mut settings, &dir);
                settings.save(state_dir).map_err(|e| e.to_string())?;
                log(state_dir, &format!("plugin: {dir} is new in T3 Code, and connected now"));
            }
            Err(problem) => problems.push(format!("{dir} could not be connected: {problem}")),
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join(" ")) }
}

/// Why nobody appears from this folder, if something is wrong there.
fn trouble_in(dir: &str) -> Option<String> {
    if !Path::new(dir).is_dir() {
        return None; // That account is gone.
    }
    if hook_installer::is_switched_off(dir) {
        return Some(format!("Claude Code's hooks are switched off, so nobody new appears. Remove \"disableAllHooks\" from {}.", Path::new(dir).join("settings.json").display()));
    }
    let is_connected = ReporterConfig::load(dir).is_ok_and(|config| config.plugin) && hook_installer::is_installed(dir);
    (!is_connected).then(|| format!("Claude Code has lost the classroom, so nobody new appears. Run the setup again. ({dir})"))
}

const NO_START: &str = "Windows does not start the classroom by itself. Switch \"claude-classroom-start\" on in the Task Manager, under Startup apps (Windows 10: Startup).";
const IN_WSL: &str = "Claude Code sessions in WSL cannot appear in T3 Code's classroom. The normal Claude Classroom app shows them.";

/// What the page tells the person, and whether it stays there.
fn trouble(state_dir: &Path) -> (String, bool) {
    let settings = Settings::load(state_dir);
    if let Some(text) = settings.iter().flat_map(|s| &s.folders).find_map(|dir| trouble_in(dir)) {
        return (text, true);
    }
    let text = if autostart::is_blocked() { NO_START } else if t3_api::home().is_some_and(|home| t3_api::uses_wsl(&home)) { IN_WSL } else { "" };
    (text.into(), false)
}

fn add_folder(settings: &mut Settings, dir: &str) {
    if !settings.folders.iter().any(|f| paths_equal(f, dir)) {
        settings.folders.push(dir.into());
    }
}

/// The wanted port if it can be used, otherwise one of the next.
fn free_port(wanted: u16, is_ours: impl Fn() -> bool) -> Res<u16> {
    let is_free = |port: u16| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok();
    if is_free(wanted) || is_ours() {
        return Ok(wanted);
    }
    { PORTS }.find(|port| is_free(*port)).ok_or_else(|| "no free port was found for the page.".into())
}

/// Takes another port, and tells T3 Code where the page is now.
fn move_to_free_port(state_dir: &Path) -> Res<()> {
    let Some(settings) = Settings::load(state_dir) else { return Err("the settings cannot be read".into()) };
    let settings = Settings { port: free_port(settings.port, || false)?, ..settings };
    settings.save(state_dir).map_err(|e| e.to_string())?;
    if plugin_t3::is_placed(state_dir) {
        plugin_t3::place(&settings.url())?;
    }
    Ok(())
}

/// The new helper answers. One that runs already may first have to end, because of its new program or settings.
fn wait_for_helper(program: &Program) -> bool {
    // A plain watcher sees by itself that the plugin is there now.
    let start_time = Instant::now();
    let mut started: Option<Instant> = None;
    let mut good = 0;
    while start_time.elapsed() < Duration::from_secs(15) {
        if nudge(program) {
            good += 1;
            // The first answer can still be from one that is about to end.
            if good > 2 {
                return true;
            }
        } else {
            good = 0;
            if started.is_none_or(|at| at.elapsed() > Duration::from_secs(4)) {
                if let Err(problem) = start(program) {
                    log(&program.state_dir, &format!("plugin install: {problem}"));
                }
                started = Some(Instant::now());
            }
        }
        sleep(Duration::from_millis(150));
    }
    false
}

/// Refuses what `connect` could not deal with.
fn check(dir: &str) -> Res<()> {
    hook_installer::check(dir).map_err(|e| e.to_string())?;
    match ReporterConfig::load(dir) {
        // It may hold the key of the app.
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Lets the hooks of a config folder report to the helper, besides an app that is connected already. All or nothing.
fn connect(dir: &str, program: &Path) -> Res<()> {
    check(dir)?;
    let path = ReporterConfig::path_in(dir);
    let before = std::fs::read_to_string(&path).ok();
    let was_there = Path::new(dir).is_dir();
    let config = match ReporterConfig::load(dir) {
        Ok(config) => ReporterConfig { plugin: true, ..config },
        Err(_) => alone(),
    };
    let set_up = || {
        config.save(dir)?;
        while_busy(|| hook_installer::install(dir, &program.to_string_lossy(), config.allow_answers))
    };
    set_up().map_err(|e: io::Error| {
        let _ = match &before {
            Some(text) => crate::files::write_file(&path, text, true),
            None => std::fs::remove_file(&path),
        };
        if !was_there {
            let _ = std::fs::remove_dir(dir);
        }
        e.to_string()
    })
}

/// Claude Code can write its settings at the same moment.
fn while_busy<T>(mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..5 {
        match act() {
            Err(e) if e.kind() == io::ErrorKind::ResourceBusy => sleep(Duration::from_millis(100)),
            result => return result,
        }
    }
    act()
}

/// The hooks stay if an app is connected too. False if there was nothing to undo.
fn disconnect(dir: &str) -> Res<bool> {
    let config = match ReporterConfig::load(dir) {
        Ok(config) if config.plugin => config,
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => return Ok(false),
    };
    if !config.hub.is_empty() {
        ReporterConfig { plugin: false, ..config }.save(dir).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    while_busy(|| hook_installer::uninstall(dir)).map_err(|e| e.to_string())?;
    hook_installer::remove_if_empty(dir);
    std::fs::remove_file(ReporterConfig::path_in(dir)).map_err(|e| e.to_string())?;
    Ok(true)
}

fn uninstall(program: &Program, dir: &str, leave_t3: bool) -> Res<i32> {
    let state_dir = &program.state_dir;
    let settings = Settings::load(state_dir);
    if let Err(e) = autostart::remove(state_dir) {
        eprint_line(&format!("The start with the computer could not be removed: {e}"));
    }
    // Also where only the settings of the plugin are lost.
    let mut folders = settings.as_ref().map(|s| s.folders.clone()).unwrap_or_default();
    for more in std::iter::once(dir.to_owned()).chain(program.t3_folders(dir)) {
        if !folders.iter().any(|f| paths_equal(f, &more)) {
            folders.push(more);
        }
    }
    let mut any = Settings::exist(state_dir);
    let mut failed = Vec::new();
    for dir in &folders {
        match disconnect(dir) {
            Ok(removed) => any |= removed,
            Err(problem) => {
                eprint_line(&format!("The hooks in {dir} are still there: {problem}"));
                failed.push(dir.clone());
            }
        }
    }
    if !failed.is_empty() {
        // Those hooks still run the program, so it has to stay.
        if let Some(settings) = settings {
            Settings { folders: failed, ..settings }.save(state_dir).map_err(|e| e.to_string())?;
        }
        eprint_line("Repair that, then run this again.");
        return Ok(1);
    }
    // It ends when its settings are gone. To hear that at once, it has to be told with their key.
    Settings::remove(state_dir).map_err(|e| e.to_string())?;
    if let Some(settings) = &settings {
        send(program, settings, &hello(), ""); // It also looks by itself.
    }
    removal::remove_lone_log(state_dir);
    let start = Instant::now();
    while is_running(state_dir) && start.elapsed() < Duration::from_secs(8) {
        sleep(Duration::from_millis(100));
    }
    // Only now, because the helper would put it back.
    let is_brought = settings.is_some_and(|s| s.own_program) || unfinished(state_dir).exists();
    // The app can have been connected since then, also by an older version that does not know the plugin.
    let own_program = is_brought && !removal::is_program_used(state_dir, &local_files::home(), &folders);
    if t3_api::home().is_some() && (any || is_brought || plugin_t3::is_placed(state_dir)) {
        match plugin_t3::unplace() {
            Ok(done) => print_line(&done),
            Err(problem) if leave_t3 => eprint_line(&problem),
            Err(problem) => {
                eprint_line(&problem);
                removal::remove_helper_files(state_dir);
                // The program stays, so that this can be done again, and what it needs to know as well.
                if own_program {
                    let _ = std::fs::create_dir_all(folder(state_dir)).and_then(|()| std::fs::write(unfinished(state_dir), ""));
                }
                print_line("Everything else of Claude Classroom is removed.");
                return Ok(STILL_IN_T3);
            }
        }
    }
    // Also where T3 Code is gone with all that it knew.
    plugin_t3::forget(state_dir);
    removal::remove_helper_files(state_dir);
    if own_program {
        removal::remove_program(state_dir);
    } else if is_brought {
        print_line("The program itself stays, because other hooks still use it.");
    }
    print_line(if any || is_brought { "Claude Classroom is removed." } else { "The plugin was not installed here." });
    Ok(0)
}

/// Marks a removal that has to be done again while T3 Code is open, by an installation that brought the program.
fn unfinished(state_dir: &Path) -> PathBuf {
    folder(state_dir).join("unfinished")
}

fn status(program: &Program) -> Res<i32> {
    let state_dir = &program.state_dir;
    let Some(settings) = Settings::load(state_dir) else {
        print_line(if Settings::exist(state_dir) { "The settings of the plugin are damaged. Run: claude-reporter plugin install" } else { NOT_INSTALLED });
        return Ok(1);
    };
    for dir in &settings.folders {
        let state = match ReporterConfig::load(dir) {
            _ if trouble_in(dir).is_some() => trouble_in(dir).unwrap_or_default(),
            Ok(config) if config.plugin && config.hub.is_empty() => "connected".into(),
            Ok(config) if config.plugin => "connected, as is the app".into(),
            _ => "not connected any more. Run: claude-reporter plugin install".into(),
        };
        print_line(&format!("{dir}: {state}"));
    }
    if t3_api::home().is_some_and(|home| t3_api::uses_wsl(&home)) {
        print_line(IN_WSL);
    }
    print_line(if autostart::is_blocked() {
        NO_START
    } else if autostart::is_set() { "Starts with the computer." } else { "Starts with the next session of Claude Code." });
    // One that has just been started may need a moment.
    let runs = nudge(program);
    print_line(&if runs {
        format!("Runs on port {}.", settings.port)
    } else if is_running(state_dir) {
        format!("Runs, but does not answer on port {0} yet. If another program uses port {0}, the classroom takes another one within a minute.", settings.port)
    } else {
        "Does not run right now. It starts with the next session of Claude Code, or if you run the setup again.".into()
    });
    print_line(&plugin_t3::whereabouts(runs || is_running(state_dir)));
    // Without the autostart, that is as it should be.
    Ok(i32::from(!runs && (autostart::is_set() || is_running(state_dir))))
}
