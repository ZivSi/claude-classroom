//! claude-reporter: tells Claude Classroom what the Claude Code sessions on this computer are doing.
//! Commands: install, test, uninstall and plugin (run by a person), hook and ask (run by Claude Code) and watch (started by hook).

mod action_name;
mod asks;
mod checks;
mod crew;
mod failures;
mod files;
mod fingerprint;
mod guide;
mod gunzip;
mod hook_installer;
mod hook_translator;
mod hub_link;
mod json;
mod local_files;
mod local_name;
mod plugin;
mod plugin_t3;
mod process;
mod reporter_config;
mod restart;
#[cfg(test)]
mod boost_cases;
#[cfg(test)]
#[path = "../../web/src/card.rs"]
#[allow(dead_code)]
mod card;
#[cfg(test)]
mod card_scenarios;
#[cfg(test)]
mod scenarios;
mod sqlite;
mod t3_api;
mod t3_threads;
mod waiting;
#[cfg(test)]
mod teacher_cases;
#[cfg(test)]
mod testing;
mod watcher;

use classroom_core::envelope::{self, MAX_BYTES, REPORT_PATH_TIPS};
use classroom_core::{time, Aside, Ask, AskDesk, SessionReport, SessionStatus};
use failures::log;
use files::{copy_to_stable_place, full_path, paths_equal};
use hub_link::{HubLink, Problem};
use json::Json;
use local_files::{variable, Account, Counted, Transcript};
use plugin::Told;
use reporter_config::ReporterConfig;
use restart::{Known, Restarts};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use t3_threads::{Followed, Threads};
use watcher::{Reply, Watcher};

const HELP: &str = "\
claude-reporter: tells Claude Classroom what the Claude Code sessions on this computer are doing.

  install --hub <name> --key <pairing key>   Connect this computer (copy this from the app)
      --label <name>       Name to show for this account instead of its email address
      --no-text            Do not send prompts, commands or file names
      --text               Send them again after --no-text
      --allow-answers      Let the app allow or deny what Claude asks on this computer
      --no-answers         Stop that again
      --allow-prompts      Let the app start finished sessions of this computer again
      --no-prompts         Stop that again
      --config-dir <dir>   Claude Code config folder, if you use CLAUDE_CONFIG_DIR
  update                   Give the hooks this version, if this computer is connected (the Windows setup does this)
  test                     Check the connection
  uninstall                Remove the hooks
  plugin                   Claude Classroom inside of T3 Code, without the app";

/// What is worth telling a person, or the log.
type Res<T> = Result<T, String>;
/// A command that Claude Code or a hook starts.
type Background = fn(&Program, &[String]) -> Res<()>;

fn main() {
    if plugin::ssh::answer_ssh() {
        return;
    }
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let command = args.first().map_or("help", String::as_str);
    let program = Program { state_dir: local_files::home().join(".claude-classroom") };
    let options = args.get(1..).unwrap_or_default();
    let background: Option<Background> = match command {
        "hook" => Some(Program::hook),
        "ask" => Some(Program::ask),
        "watch" => Some(Program::watch),
        "plugin" => match options.first().map(String::as_str) {
            Some("run") => Some(Program::watch),
            Some("start") => Some(|program, _| plugin::start_quietly(program)),
            _ => None,
        },
        _ => None,
    };
    let Some(run) = background else {
        failures::catch_panics(program.state_dir.clone(), || {
            eprint_line("Error: something is wrong in this program. failures.txt says more.");
            std::process::exit(1)
        });
        std::process::exit(program.run(command, options))
    };
    // These must never disturb Claude Code: they print nothing (for some events, output would be added to the
    // conversation), always exit with 0, and write problems to a log file instead. Also when something is wrong in here.
    let state_dir = program.state_dir.clone();
    let is_watcher = command == "watch" || command == "plugin" && options.first().is_some_and(|o| o == "run");
    let start = Instant::now();
    if is_watcher {
        failures::trace_all();
    }
    failures::catch_panics(program.state_dir.clone(), move || {
        if is_watcher {
            let _ = std::fs::remove_file(failures::Running::file(&state_dir)); // This one has said why.
        }
        // Open pages wait for it, and perhaps no hook runs for hours. Not in circles.
        if is_watcher && start.elapsed() > Duration::from_secs(60) {
            let _ = process::start_watcher(&process::program_in(&state_dir), &[Watcher::AFTER_UPDATE], &state_dir);
        }
        std::process::exit(0);
    });
    if let Err(problem) = run(&program, options) {
        let prefix = if command == "hook" { String::new() } else { format!("{command}: ") };
        log(&program.state_dir, &(prefix + &problem));
    }
    // Lookups of names can still be running, and nobody needs them any more.
    std::process::exit(0);
}

#[derive(Default)]
struct Options {
    hub: Option<String>,
    /// Where the name leads right now.
    address: Option<String>,
    key: Option<String>,
    label: Option<String>,
    config_dir: Option<String>,
    text: bool,
    no_text: bool,
    allow_answers: bool,
    no_answers: bool,
    allow_prompts: bool,
    no_prompts: bool,
}

impl Options {
    fn read(args: &[String]) -> Res<Options> {
        let mut options = Options::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let place = match arg.as_str() {
                "--text" | "--no-text" | "--allow-answers" | "--no-answers" | "--allow-prompts" | "--no-prompts" => {
                    let flag = match arg.as_str() {
                        "--text" => &mut options.text,
                        "--no-text" => &mut options.no_text,
                        "--allow-answers" => &mut options.allow_answers,
                        "--no-answers" => &mut options.no_answers,
                        "--allow-prompts" => &mut options.allow_prompts,
                        _ => &mut options.no_prompts,
                    };
                    *flag = true;
                    continue;
                }
                "--hub" => &mut options.hub,
                "--address" => &mut options.address,
                "--key" => &mut options.key,
                "--label" => &mut options.label,
                "--config-dir" => &mut options.config_dir,
                _ => return Err(format!("Unknown option {arg}.")),
            };
            *place = Some(args.next().filter(|v| !v.starts_with("--")).ok_or_else(|| format!("{arg} needs a value."))?.clone());
        }
        Ok(options)
    }

    fn config_dir(&self) -> Res<String> {
        let dir = match &self.config_dir {
            Some(given) if given == "~" || given.starts_with("~/") || given.starts_with("~\\") => format!("{}{}", local_files::home().display(), &given[1..]),
            Some(given) => given.clone(),
            None => variable("CLAUDE_CONFIG_DIR").unwrap_or_else(local_files::default_config_dir),
        };
        full_path(&dir).map_err(|e| e.to_string())
    }
}

/// Where a session's settings are.
struct Running {
    /// What the session uses.
    config_dir: String,
    /// Where the reporter was installed for it.
    installed_in: String,
    config: ReporterConfig,
}

impl Running {
    /// Several config folders can share one settings.json, so what the session itself uses comes first.
    fn find(options: &Options) -> Res<Running> {
        let installed = options.config_dir()?;
        let actual = match variable("CLAUDE_CONFIG_DIR") {
            Some(dir) => full_path(&dir).map_err(|e| e.to_string())?,
            None => installed.clone(),
        };
        let installed_in = if actual == installed || ReporterConfig::path_in(&actual).exists() { actual.clone() } else { installed };
        let config = ReporterConfig::load(&installed_in).map_err(|e| e.to_string())?;
        Ok(Running { config_dir: actual, installed_in, config })
    }
}

/// Why a report did not arrive.
enum Undelivered {
    /// Nobody answered in time.
    NoAnswer,
    NoConnection(String),
    /// The app answered, or the settings are wrong.
    Refused(String),
}

impl std::fmt::Display for Undelivered {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Undelivered::NoAnswer => f.write_str("No connection: no answer in time."),
            Undelivered::NoConnection(why) => write!(f, "No connection: {why}"),
            Undelivered::Refused(why) => f.write_str(why),
        }
    }
}

/// Such a file is there while an app does not want tips. One for each app, as config folders can belong to different ones.
pub const NO_TIPS: &str = "no-tips-";

#[derive(Clone)]
struct Program {
    state_dir: PathBuf,
}

impl Program {
    /// The commands for people. Returns the exit code.
    fn run(&self, command: &str, args: &[String]) -> i32 {
        if command == "plugin" {
            return plugin::run(self, args).unwrap_or_else(|problem| {
                log(&self.state_dir, &format!("plugin {}: {problem}", args.first().map_or("", String::as_str)));
                eprint_line(&format!("Error: {problem}"));
                1
            });
        }
        let result = Options::read(args).and_then(|options| {
            let dir = options.config_dir()?;
            match command {
                "install" => self.install(&options, &dir),
                "update" => self.update().map(|()| 0),
                "test" if !ReporterConfig::path_in(&dir).exists() => {
                    eprint_line("The reporter is not installed here yet. Run the install command from the app first.");
                    Ok(1)
                }
                "test" => match ReporterConfig::load(&dir).map_err(|e| e.to_string())? {
                    config if config.hub.is_empty() => Err("No app is connected here, only the plugin. See: claude-reporter plugin status".into()),
                    config => Ok(self.test(&config)),
                },
                "uninstall" => {
                    let extra = if options.config_dir.is_none() { self.t3_folders(&dir) } else { Vec::new() };
                    let removed = self.uninstall(&dir)?;
                    for dir in extra {
                        if self.uninstall(&dir)? {
                            print_line(&format!("Removed from {dir}."));
                        }
                    }
                    print_line(&if removed { format!("Removed from {dir}.") } else { format!("Nothing was installed in {dir}.") });
                    Ok(0)
                }
                _ => {
                    print_line(HELP);
                    Ok(if matches!(command, "help" | "--help" | "-h") { 0 } else { 2 })
                }
            }
        });
        result.unwrap_or_else(|problem| {
            log(&self.state_dir, &format!("{command}: {problem}"));
            eprint_line(&format!("Error: {problem}"));
            1
        })
    }

    /// The hooks run a copy of this program. Does nothing if this computer was never connected.
    fn update(&self) -> Res<()> {
        let copy = process::program_in(&self.state_dir);
        let read = |path: &Path| std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
        if !copy.is_file() {
            return Ok(());
        }
        // This version can have other hooks. Also if the copy is new already: last time, a file could be damaged.
        let mut folders = vec![local_files::default_config_dir()];
        folders.extend(variable("CLAUDE_CONFIG_DIR").filter(|dir| !paths_equal(dir, &folders[0])));
        folders.extend(self.t3_folders(&folders[0]));
        let mut problems = Vec::new();
        for dir in folders {
            if let Some(config) = ReporterConfig::load(&dir).ok().filter(|_| Path::new(&dir).join("settings.json").is_file() && hook_installer::is_installed(&dir)) {
                if let Err(e) = hook_installer::install(&dir, &copy.to_string_lossy(), config.allow_answers) {
                    problems.push(e.to_string()); // One damaged folder must not stop the rest.
                }
            }
        }
        let done = if problems.is_empty() { Ok(()) } else { Err(problems.join(" ")) };
        if read(&copy)? == read(&process::program().map_err(|e| e.to_string())?)? {
            return done;
        }
        copy_to_stable_place(&self.state_dir).map_err(|e| e.to_string())?;
        plugin::nudge(self); // If it rests, it would notice only after a while.
        Watcher::new(&self.state_dir).replace().map_err(|e| e.to_string())?;
        done
    }

    fn uninstall(&self, dir: &str) -> Res<bool> {
        if let Some(config) = ReporterConfig::load(dir).ok().filter(|c| c.plugin && plugin::is_installed(&self.state_dir)) {
            if config.hub.is_empty() {
                eprint_line("Only the plugin is connected there. To remove it: claude-reporter plugin uninstall");
                return Ok(false);
            }
            // The plugin needs the hooks, but not the one that waits for answers of the app.
            let alone = ReporterConfig { hub: String::new(), key: String::new(), allow_answers: false, allow_prompts: false, ..config };
            alone.save(dir).map_err(|e| e.to_string())?;
            hook_installer::install(dir, &process::program_in(&self.state_dir).to_string_lossy(), false).map_err(|e| e.to_string())?;
            return Ok(true);
        }
        let removed = hook_installer::uninstall(dir).map_err(|e| e.to_string())?;
        match std::fs::remove_file(ReporterConfig::path_in(dir)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(removed),
        }
    }

    fn install(&self, options: &Options, dir: &str) -> Res<i32> {
        let (Some(hub), Some(key)) = (&options.hub, &options.key) else {
            return Err("install needs --hub and --key. Copy the whole command from \"Connect\" in the app.".into());
        };
        envelope::parse_key(key)?;
        if options.text && options.no_text {
            return Err("Use --text or --no-text, not both.".into());
        }
        if !Path::new(dir).is_dir() && !paths_equal(dir, &local_files::default_config_dir()) {
            return Err(format!("There is no folder {dir}. Check --config-dir."));
        }
        if options.allow_answers && options.no_answers {
            return Err("Use --allow-answers or --no-answers, not both.".into());
        }
        if options.allow_prompts && options.no_prompts {
            return Err("Use --allow-prompts or --no-prompts, not both.".into());
        }
        let hub = ReporterConfig::normalize_hub(hub)?;
        ReporterConfig::place_of(&hub)?;
        let extra = if options.config_dir.is_none() && variable("CLAUDE_CONFIG_DIR").is_none() { self.t3_folders(dir) } else { Vec::new() };
        let config = self.install_in(options, dir, &hub, key)?;
        if let Some(address) = &options.address {
            self.link(&config)?.start_with(address);
        }
        print_line(&format!("Installed for {dir}."));
        for dir in extra {
            // One damaged folder must not stop the others.
            match self.install_in(options, &dir, &hub, key) {
                Ok(_) => print_line(&format!("Installed for {dir}, which T3 Code uses.")),
                Err(problem) => eprint_line(&format!("{dir} was left out: {problem}")),
            }
        }
        plugin::keep_program(&self.state_dir);
        plugin::nudge(self);
        if let Err(problem) = Watcher::new(&self.state_dir).replace() {
            log(&self.state_dir, &format!("install: {problem}")); // The next hook tries it again.
        }
        if !config.include_text {
            print_line("Prompts, commands and file names stay on this computer. Use --text to send them.");
        }
        if config.allow_answers {
            print_line("Permission questions of this computer can be answered in the app. Use --no-answers to stop that.");
        }
        if config.allow_prompts {
            print_line("Finished sessions of this computer can be started again from the app. Use --no-prompts to stop that.");
        }
        print_line("Restart Claude Code sessions that are already open if they do not show up after their next prompt.");
        Ok(self.test(&config))
    }

    /// Other config folders in which T3 Code runs Claude.
    fn t3_folders(&self, dir: &str) -> Vec<String> {
        restart::t3_claude_folders(&local_files::t3_home()).into_iter().filter(|f| Path::new(f).is_dir() && !paths_equal(f, dir)).collect()
    }

    fn install_in(&self, options: &Options, dir: &str, hub: &str, key: &str) -> Res<ReporterConfig> {
        // Installing again, for example for a new address, must not undo earlier choices.
        let before = ReporterConfig::load(dir).ok();
        let config = ReporterConfig {
            hub: hub.into(),
            key: key.trim().into(),
            plugin: before.as_ref().is_some_and(|b| b.plugin),
            label: match &options.label {
                Some(label) => Some(label.trim().to_owned()).filter(|l| !l.is_empty()),
                None => before.as_ref().and_then(|b| b.label.clone()),
            },
            include_text: options.text || (!options.no_text && before.as_ref().is_none_or(|b| b.include_text)),
            allow_answers: options.allow_answers || (!options.no_answers && before.as_ref().is_some_and(|b| b.allow_answers)),
            allow_prompts: options.allow_prompts || (!options.no_prompts && before.as_ref().is_some_and(|b| b.allow_prompts)),
        };
        if config.allow_answers && !config.include_text {
            return Err("--allow-answers needs --text: the app has to show the whole command before anybody can allow it. Use --no-answers to keep text on this computer.".into());
        }
        config.save(dir).map_err(|e| e.to_string())?;
        let executable = copy_to_stable_place(&self.state_dir).map_err(|e| e.to_string())?;
        hook_installer::install(dir, &executable.to_string_lossy(), config.allow_answers).map_err(|e| e.to_string())?;
        Ok(config)
    }

    fn test(&self, config: &ReporterConfig) -> i32 {
        let report = SessionReport { sent_at: time::now(), machine: process::machine_name(), ..SessionReport::default() };
        let Err(problem) = self.send(config, &report, Duration::from_secs(5)) else {
            print_line(&format!("Connected to {}.", config.hub));
            return 0;
        };
        eprint_line(&format!("Could not reach the app at {}: {problem}", config.hub));
        if matches!(problem, Undelivered::Refused(_)) {
            return 1; // The app itself said why, so the way there is fine.
        }
        if ReporterConfig::place_of(&config.hub).is_ok_and(|(host, _)| host.parse::<std::net::IpAddr>().is_err()) {
            eprint_line("If this computer cannot find the other one by its name, install again with its address instead, for example --hub 192.168.1.5:47800.");
        }
        // As the command of the app begins: without the folder, neither PowerShell nor a Mac finds it.
        let me = if cfg!(windows) { ".\\claude-reporter.exe" } else { "./claude-reporter" };
        eprint_line(&format!("Check that Claude Classroom is running and that Windows Firewall allows it on private networks, then run: {me} test"));
        1
    }

    fn hook(&self, args: &[String]) -> Res<()> {
        if let Some((_, args)) = args.split_last().filter(|(last, _)| *last == hook_translator::TIP_OPTION) {
            return self.tip(args);
        }
        // The start time, not the current time: several hooks can run at once and finish in any order.
        let sent_at = process::own_start().unwrap_or_else(time::now);
        // Closing the terminal also signals this process, but the goodbye still has to get out.
        process::ignore_goodbyes(true);
        let options = Options::read(args)?;
        let Running { config_dir, installed_in, config } = Running::find(&options)?;
        let input = read_input()?;
        let hook = parse_input(&input)?;
        let Some(mut report) = hook_translator::translate(&hook, sent_at, &process::machine_name(), config.include_text) else { return Ok(()) };
        let event = hook.text("hook_event_name").unwrap_or_default();
        let is_turn = matches!(&*event, "SessionStart" | "UserPromptSubmit" | "Stop");
        let watcher = Watcher::new(&self.state_dir);
        let (mut learnt, place) = if report.ended { Default::default() } else { watcher.learnt(&report.session_id) };
        // In the middle of a turn, it still is where it was.
        let place = place.filter(|(_, thread)| !is_turn && variable("T3CODE_THREAD_ID").is_some_and(|now| now.trim() == thread));
        if let Some((environment, thread)) = place.or_else(|| if is_turn { local_files::t3_place_for(&report.session_id) } else { local_files::t3_place() }) {
            if thread.starts_with(plugin::OWN_QUESTION) {
                return Ok(()); // The classroom asks something there, and that is nobody at a table.
            }
            if matches!(&*event, "SessionStart" | "UserPromptSubmit") {
                if let Some(known) = t3_threads::look_up(&local_files::t3_home(), &thread) {
                    (report.t3_parent, report.t3_title) = (known.parent, config.include_text.then_some(known.title));
                }
            }
            // T3 Code closes the session of a thread that gets settled, and with it often the watcher that would tell.
            if let Some(known) = report.ended.then(|| t3_threads::look_up(&local_files::t3_home(), &thread)).flatten().filter(|known| known.is_away) {
                (report.hidden, report.archived) = (Some(true), known.is_archived);
            }
            // A side chat has nothing but its answer, which the card of the one who was asked shows.
            if let (true, "Stop", Some(said)) = (config.include_text && thread.starts_with(Aside::THREAD), &*event, hook.text("last_assistant_message")) {
                report.said = Some(classroom_core::text::clean(&hook_translator::sort_out(&said).said, 1500));
            }
            report.t3_environment = Some(environment);
            report.t3_thread = Some(thread);
        }
        let is_agent = report.agent.as_ref().is_some_and(|a| !a.is_empty());
        if is_agent {
            crew::add(&mut report, &hook, config.include_text);
        }
        let transcript = hook.text("transcript_path").unwrap_or_default();
        let is_own_step = report.agent.as_ref().is_none_or(String::is_empty) && report.call.is_some() && config.include_text;
        let tool_use = hook.text("tool_use_id").unwrap_or_default();
        // To read a long one takes longer than all the rest, and the status must not wait for it.
        let mut is_long = true;
        if !report.ended {
            add_place(&mut report, &config_dir, &config, &mut learnt.account);
            if let Some(transcript) = Transcript::open(&transcript) {
                is_long = !transcript.is_small();
                report.steers = report.task.is_some() && transcript.is_in_turn();
                if is_own_step {
                    add_words(&mut report, &transcript, &tool_use);
                }
                if !is_long {
                    add_facts(&mut report, &transcript, is_turn, &config, &mut learnt.counted);
                }
            }
        }
        // Claude Code waits for these two.
        let blocking = report.ended || event == "Interrupt";
        let (delivered, is_watched) = self.tell(&config, &report, blocking, watcher.name());
        let mut kept = Ok(());
        if config.allow_prompts && is_turn {
            kept = restart::remember(watcher.folder(), &Known::of_hook(&report.session_id, &installed_in, report.folder.as_deref().unwrap_or_default()));
        }
        if let (Some(thread), true) = (&report.t3_thread, is_turn || report.hidden == Some(true)) {
            let known = Followed { session_id: report.session_id.clone(), installed_in: installed_in.clone(), t3_home: local_files::t3_home(), thread: thread.clone(), is_away: report.hidden == Some(true), is_archived: report.archived, title: report.t3_title.clone() };
            kept = kept.and(t3_threads::follow(watcher.folder(), known));
        }
        let noted = watcher.note_with(&report, learnt, &installed_in, delivered, blocking);
        // Also if nothing can be written, for example because the disk is full: the page needs the helper all the same.
        if !is_watched && !matches!(noted, Ok(false)) {
            watcher.ensure_running().map_err(|e| e.to_string())?;
        }
        kept.and(noted).map_err(|e| e.to_string())?;
        // From the same moment, so that whatever overtakes this one overtakes the rest of it too.
        let (machine, session_id) = (report.machine.clone(), report.session_id.clone());
        let more = SessionReport { sent_at, rank: report.rank, machine, session_id, ..Default::default() };
        let tell_more = |more: &SessionReport| {
            let (delivered, _) = self.tell(&config, more, false, watcher.name());
            watcher.note(more, &installed_in, delivered, false).map(drop).map_err(|e| e.to_string())
        };
        if is_agent && event == "SubagentStart" && config.include_text {
            let mut late = SessionReport { sent_at: sent_at + 1, agent: report.agent.clone(), ..more };
            return if crew::wait(&mut late, &hook) { tell_more(&late) } else { Ok(()) };
        }
        if is_agent && matches!(&*event, "PreToolUse" | "PermissionRequest") && config.include_text {
            let mut late = SessionReport { sent_at: sent_at + 1, agent: report.agent.clone(), ..more };
            return if crew::wait_for_words(&mut late, &report, &hook) { tell_more(&late) } else { Ok(()) };
        }
        if is_turn && is_long {
            let mut facts = SessionReport { model: report.model.clone(), ..more.clone() };
            if Transcript::open(&transcript).is_some_and(|transcript| add_facts(&mut facts, &transcript, is_turn, &config, &mut None)) {
                tell_more(&facts)?;
            }
        }
        if matches!(&*event, "PreToolUse" | "PermissionRequest") && is_own_step {
            // Claude Code writes the words in front of a step a moment later, and the step itself can take long, or wait for the person.
            // Only the later one of these two still counts then.
            let mut late = SessionReport { sent_at: sent_at + 1, ..more };
            if wait_for_words(&mut late, &report, &transcript, &tool_use) {
                tell_more(&late)?;
            }
        }
        Ok(())
    }

    /// Tells the helper and the app about a session, and only the helper what the teacher may read. The helper is on this computer, so it comes first. False if one of the two did not
    /// get it: then the watcher tells both again. The second: whether the helper watches the sessions in the folder with this name, so that
    /// nobody has to look for a watcher.
    fn tell(&self, config: &ReporterConfig, report: &SessionReport, blocking: bool, folder: &str) -> (bool, bool) {
        let helper = config.plugin.then(|| plugin::tell_from(self, report, folder));
        let is_told = !matches!(helper, Some(Told::Nobody));
        ((config.hub.is_empty() || self.deliver(config, &SessionReport { detail: None, ..report.clone() }, blocking)) && is_told, matches!(helper, Some(Told::Watcher)))
    }

    /// Sends a hook's report. Returns false if the app did not take it.
    fn deliver(&self, config: &ReporterConfig, report: &SessionReport, blocking: bool) -> bool {
        // The app's computer is off: do not pile up processes that all wait for it.
        // One mark for each app, because config folders can belong to different ones.
        let offline = self.state_dir.join(format!("offline-{}", fingerprint::of(&config.hub, 4)));
        let is_off = || std::fs::metadata(&offline).and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|e| e < Duration::from_secs(10)));
        // Without a status, it only adds something to an earlier one.
        if (blocking || report.status.is_none_or(|s| s == SessionStatus::Working)) && is_off() {
            return false;
        }
        let start = Instant::now();
        let Err(problem) = self.send(config, report, Duration::from_millis(if blocking { 1200 } else { 4000 })) else { return true };
        // Some systems say after seconds that there is no way to a computer that is off.
        let took_long = start.elapsed() > Duration::from_secs(1);
        if matches!(problem, Undelivered::NoAnswer) || took_long && matches!(problem, Undelivered::NoConnection(_)) {
            let _ = std::fs::write(&offline, "");
        }
        log(&self.state_dir, &problem.to_string());
        false
    }

    /// Asks Claude, together with a prompt, what it needs from the person, and an agent, when it starts, for its steps. Prints nothing for a script, whose output is for a program.
    fn tip(&self, args: &[String]) -> Res<()> {
        // Claude Code waits until all of it is read.
        let input = read_input()?;
        let hook = parse_input(&input)?;
        // A script that such a session starts has the variable too, but another number.
        let is_from_app = variable(restart::FROM_APP).is_some_and(|id| hook.text("session_id").is_some_and(|mine| mine == id));
        let is_own_news = hook.text("prompt").is_some_and(|p| p.trim_start().starts_with("<task-notification>"));
        let is_script = variable("CLAUDE_CODE_ENTRYPOINT").is_some_and(|e| e.starts_with("sdk"));
        // A script that a session of T3 Code starts has the thread and the entry of that one.
        let session = hook.text("session_id").unwrap_or_default();
        let place = local_files::t3_place_for(&session);
        let watcher = Watcher::new(&self.state_dir);
        if place.as_ref().is_some_and(|(_, thread)| thread.starts_with(plugin::OWN_QUESTION)) {
            return Ok(());
        }
        let is_in_t3 = place.is_some_and(|(_, thread)| !is_script || !watcher.works_for_another(&session, &thread));
        if is_own_news || is_script && !is_from_app && !is_in_t3 {
            return Ok(());
        }
        let is_agent = hook.text("hook_event_name").as_deref() == Some("SubagentStart");
        // Claude Code also has some of its own, which nobody sees.
        if is_agent && !["agent_id", "agent_type"].iter().all(|name| hook.text(name).is_some_and(|text| !text.trim().is_empty())) {
            return Ok(());
        }
        let config = Running::find(&Options::read(args)?)?.config;
        // Nobody would see it while advanced monitoring is off in the app and in T3 Code.
        if config.include_text && (self.wants_tips(&config) || config.plugin && plugin::is_monitoring(&self.state_dir)) {
            // Here Claude Code itself offers a list, also if the person has switched it on.
            let has_list = || variable("CLAUDE_CODE_ENABLE_TODO_TOOLS").is_some() || watcher.model_of(&session).is_some_and(|model| hook_translator::has_list(&model));
            let words = if is_agent { crew::ASK_AGENT.to_owned() } else { hook_translator::ASK_FOR_TIP.to_owned() + hook_translator::ASK_FOR_NAME + hook_translator::ASK_FOR_FINDS + if is_script || is_in_t3 || !has_list() { hook_translator::ASK_FOR_STEPS } else { "" } };
            let event = if is_agent { "SubagentStart" } else { "UserPromptSubmit" };
            let words = Json::string(&words).compact();
            print_line(&format!(r#"{{"hookSpecificOutput":{{"hookEventName":"{event}","additionalContext":{words}}}}}"#));
        }
        Ok(())
    }

    /// Waits until somebody allows or denies a tool in the app, and prints that for Claude Code. The question is on the terminal
    /// at the same time. Whatever goes wrong here, nothing is printed, and the terminal decides.
    fn ask(&self, args: &[String]) -> Res<()> {
        let options = Options::read(args)?;
        // Scripts have nobody at the terminal either, and would wait for an hour instead of going on.
        // A session that was started again from the app has somebody there.
        let (is_script, from_app) = (variable("CLAUDE_CODE_ENTRYPOINT").is_some_and(|e| e.starts_with("sdk")), variable(restart::FROM_APP));
        if is_script && from_app.is_none() {
            return Ok(());
        }
        let config = Running::find(&options)?.config;
        if !config.allow_answers || !config.include_text {
            return Ok(());
        }
        let input = read_input()?;
        let hook = parse_input(&input)?;
        let (Some(tool), Some(session)) = (hook.text("tool_name"), hook.text("session_id").filter(|s| !s.is_empty())) else { return Ok(()) };
        // But a script that such a session starts has not.
        if is_script && from_app.is_some_and(|id| *id != *session) {
            return Ok(());
        }
        // Questions and plans need more than a yes.
        if tool == "AskUserQuestion" || tool == "ExitPlanMode" {
            return Ok(());
        }
        let Some(details) = hook.get("tool_input") else { return Ok(()) };
        let Some(text) = Ask::describe(&details.compact()) else { return Ok(()) };
        let ask = Ask {
            id: envelope::hex(&envelope::random_bytes::<16>()).to_uppercase(),
            sent_at: time::now(),
            session_id: session.into_owned(),
            agent: hook.text("agent_id").unwrap_or_default().into_owned(),
            call: hook_translator::call_id(&tool, Some(details)),
            tool: tool.into_owned(),
            text,
            asked_at: time::now(),
        };
        let claude = process::claude_process();
        let is_there = || claude.0 != 0 && process::is_alive(claude);
        let decision = match self.ask_app(&config, ask, is_there, hook_installer::ASK_TIMEOUT - Duration::from_secs(30))? {
            Some(true) => r#"{"behavior":"allow"}"#,
            Some(false) => r#"{"behavior":"deny","message":"The user denied this in Claude Classroom."}"#,
            None => return Ok(()),
        };
        print_line(&format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PermissionRequest","decision":{decision}}}}}"#));
        Ok(())
    }

    fn ask_app(&self, config: &ReporterConfig, mut ask: Ask, claude_is_there: impl Fn() -> bool, patience: Duration) -> Res<Option<bool>> {
        let link = self.link(config)?;
        let key = envelope::parse_key(&config.key)?;
        let watcher = Watcher::new(&self.state_dir);
        let start = Instant::now();
        while start.elapsed() < patience && claude_is_there() {
            ask.sent_at = time::now();
            let round = Instant::now();
            let timeout = Duration::from_millis(AskDesk::WAIT.unsigned_abs()) + Duration::from_secs(10);
            match link.post(Ask::PATH, &envelope::seal_ask(&ask, &key), timeout) {
                // Only the app knows the key, and only this question has this id.
                Ok((200, answer)) => return Ok(envelope::open_answer(&answer, &key).filter(|a| a.id == ask.id).map(|a| a.allow)),
                // Not yet. The app takes its time before it says so. Whoever is quicker is not the app, or it would never rest.
                Ok((204, _)) => std::thread::sleep(Duration::from_secs(1).saturating_sub(round.elapsed())),
                Ok((503, _)) => std::thread::sleep(Duration::from_secs(1)), // It has too much to do right now.
                Ok(_) => return Ok(None), // Answered elsewhere, or an app that does not know this.
                // Without the app, only the other hooks know whether the terminal was quicker. They can take a while to note the question.
                Err(_) if ask.sent_at - ask.asked_at > 30 * time::SECOND && !watcher.is_waiting(&ask.session_id, &ask.agent, &ask.call) => return Ok(None),
                Err(_) => std::thread::sleep(Duration::from_secs(5)), // The app may come back.
            }
        }
        Ok(None)
    }

    fn watch(&self, args: &[String]) -> Res<()> {
        let patience = if args.iter().any(|a| a == Watcher::AFTER_UPDATE) { Duration::from_secs(15) } else { Duration::ZERO };
        process::ignore_goodbyes(false);
        let mut last_problem = String::new();
        let send = |report: &SessionReport, dir: &str| {
            let config = ReporterConfig::load(dir)?;
            let is_told = !config.plugin || plugin::tell(self, report);
            if config.hub.is_empty() {
                return Ok(if is_told { Reply::Accepted } else { Reply::Refused });
            }
            Ok(match self.send(&config, report, Duration::from_secs(2)) {
                Ok(()) if is_told => Reply::Accepted,
                Ok(()) | Err(Undelivered::Refused(_)) => Reply::Refused,
                Err(_) => Reply::Silent,
            })
        };
        // It looks every few seconds, so the same problem would fill the log.
        let log_once = |problem: String| {
            if problem != last_problem {
                log(&self.state_dir, &problem);
                last_problem = problem;
            }
        };
        let watcher = Watcher::new(&self.state_dir);
        let (poster, logger) = (self.clone(), self.clone());
        let post = move |config: &ReporterConfig, path: &str, body: &[u8], timeout| poster.link(config).map_err(Problem::Failed)?.post(path, body, timeout);
        let restarts = Restarts::new(watcher.folder(), Arc::new(post), Arc::new(move |problem| log(&logger.state_dir, problem)));
        // With the plugin, one process does both.
        // So that a plugin that is installed later gets its helper, and also one whose helper ran elsewhere and has ended.
        let has_plugin = plugin::is_installed(&self.state_dir);
        if plugin::watch(self, &restarts, patience)? {
            return Ok(());
        }
        let threads = Threads::new(watcher.folder());
        let tell = |report: &SessionReport, dir: &str| {
            ReporterConfig::load(dir).is_ok_and(|c| (!c.plugin || plugin::tell(self, report)) && (c.hub.is_empty() || self.send(&c, report, Duration::from_secs(2)).is_ok()))
        };
        // Both, always.
        let tend = || threads.tend(tell) | restarts.tend();
        watcher.run(patience, send, log_once, tend, || plugin::needs_helper(&self.state_dir, has_plugin)).map_err(|e| e.to_string())
    }

    fn link(&self, config: &ReporterConfig) -> Res<HubLink> {
        let (host, port) = ReporterConfig::place_of(&config.hub)?;
        Ok(HubLink::new(&config.hub, &host, port, &self.state_dir))
    }

    fn no_tips_file(&self, config: &ReporterConfig) -> PathBuf {
        self.state_dir.join(format!("{NO_TIPS}{}", fingerprint::of(&config.hub, 4)))
    }

    /// Whether the app of this config folder wants tips. Before it has said anything, it does.
    fn wants_tips(&self, config: &ReporterConfig) -> bool {
        !config.hub.is_empty() && !self.no_tips_file(config).exists()
    }

    /// For the next prompt.
    fn keep_tips(&self, config: &ReporterConfig, wants_them: bool) {
        let note = self.no_tips_file(config);
        if note.exists() == wants_them {
            let _ = if wants_them { std::fs::remove_file(note) } else { std::fs::write(note, "") };
        }
    }

    fn send(&self, config: &ReporterConfig, report: &SessionReport, timeout: Duration) -> Result<(), Undelivered> {
        let status = self.post(config, report, REPORT_PATH_TIPS, timeout)?;
        self.keep_tips(config, status == 204);
        Ok(())
    }

    /// Returns 202 or 204.
    fn post(&self, config: &ReporterConfig, report: &SessionReport, path: &str, timeout: Duration) -> Result<u16, Undelivered> {
        let link = self.link(config).map_err(Undelivered::Refused)?;
        let key = envelope::parse_key(&config.key).map_err(|e| Undelivered::Refused(e.into()))?;
        let mut packet = envelope::seal(report, &key);
        // The status matters more than the lists.
        if packet.len() > MAX_BYTES {
            packet = envelope::seal(&SessionReport { docs: None, todo: None, questions: None, agents: None, running: None, own: None, ..report.clone() }, &key);
        }
        let refused = |why: &str| Err(Undelivered::Refused(why.into()));
        match link.post(path, &packet, timeout) {
            Ok((status @ (202 | 204), _)) => Ok(status),
            Ok((409, _)) => refused("the clocks differ by more than 10 minutes. Turn on automatic time on both computers."),
            Ok((code, _)) => {
                link.forget_address();
                if code == 401 {
                    return refused("the pairing key does not match. Copy the command from the app again.");
                }
                refused(&format!("unexpected answer {code}."))
            }
            Err(Problem::Timeout) => Err(Undelivered::NoAnswer),
            Err(Problem::Failed(why)) => Err(Undelivered::NoConnection(why)),
        }
    }
}

/// Adds whose session it is and where it was started, which the hook's input does not say.
fn add_place(report: &mut SessionReport, config_dir: &str, config: &ReporterConfig, account: &mut Option<Account>) {
    *account = Account::read(config_dir, account.take());
    let (account_id, account_name) = account.as_ref().map(|account| account.who(&report.machine)).unzip();
    report.account_id = account_id;
    report.account_name = config.label.clone().or(account_name);
    // The hook's own "cwd" follows every "cd".
    report.folder = variable("CLAUDE_PROJECT_DIR").or(report.folder.take());
}

/// Adds what the transcript tells. False if it cannot be read. `counted`: what was read of it before, and then until now.
fn add_facts(report: &mut SessionReport, transcript: &Transcript, is_turn: bool, config: &ReporterConfig, counted: &mut Option<Counted>) -> bool {
    let known = counted.take();
    let facts = if config.include_text && is_turn { transcript.facts_with_docs() } else { transcript.facts(known) };
    let Some((facts, until_now)) = facts else { return false };
    *counted = Some(until_now);
    report.started_at = facts.started_at;
    report.model = report.model.take().or(facts.model);
    report.tokens = facts.tokens;
    report.context = facts.context;
    // The whole list only now and then. In between, each file is reported as it is read.
    if config.include_text && is_turn {
        report.docs = Some(facts.docs);
    }
    true
}

/// What Claude has written last. A report of its to-do list keeps that. Returns whether this call stands in the transcript already.
fn add_words(report: &mut SessionReport, transcript: &Transcript, tool_use: &str) -> bool {
    let last = transcript.last_words(tool_use);
    if let Some(said) = last.said {
        let words = hook_translator::sort_out(&said);
        (report.said, report.doubt) = (hook_translator::in_short(&words.said), classroom_core::doubt(&words.said));
        (report.tip, report.task_name, report.blocker) = (words.tip, words.name, words.blocker);
        report.todo = match report.todo.take() {
            Some(todo) => Some(classroom_core::Todo { found: words.todo.and_then(|told| told.found), ..todo }),
            None => words.todo,
        };
    }
    last.has_call
}

/// Looks now and then for words that were not there when the hook began. True if `late` has some.
fn wait_for_words(late: &mut SessionReport, first: &SessionReport, transcript: &str, tool_use: &str) -> bool {
    let mut file = Transcript::open(transcript);
    let mut seen = None;
    for _ in 0..12 {
        if file.is_none() {
            file = Transcript::open(transcript);
        }
        // Only its size, most of the time.
        let now = file.as_ref().map(Transcript::size);
        if let Some(transcript) = file.as_ref().filter(|_| seen != now) {
            seen = now;
            (late.said, late.tip, late.todo, late.task_name, late.blocker) = (None, None, None, None, None);
            let has_call = add_words(late, transcript, tool_use);
            // It can also be nothing but a line for us.
            let has_words = late.said.is_some() || late.tip.is_some() || late.todo.is_some() || late.task_name.is_some() || late.blocker.is_some();
            if has_words && (&late.said, &late.tip, &late.todo, &late.task_name, &late.blocker) != (&first.said, &first.tip, &first.todo, &first.task_name, &first.blocker) {
                return true;
            }
            // The words stand in front of their call, so nothing comes any more.
            if has_call {
                return false;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn read_input() -> Res<String> {
    let mut input = Vec::with_capacity(16 * 1024);
    io::stdin().lock().read_to_end(&mut input).map_err(|e| e.to_string())?;
    Ok(String::from_utf8(input).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

fn parse_input(input: &str) -> Res<Json<'_>> {
    Json::parse(input).map_err(|e| format!("The hook's input is not valid JSON. {e}"))
}

/// Unlike println!, these do not mind if nobody listens any more.
fn print_line(text: &str) {
    let _ = writeln!(io::stdout(), "{text}");
}

fn eprint_line(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use testing::TempDir;

    fn ask() -> Ask {
        let now = time::now();
        Ask { id: "A".repeat(32), sent_at: now, session_id: "s".into(), agent: String::new(), call: "c".into(), tool: "Bash".into(), text: "ls".into(), asked_at: now }
    }

    fn config(port: u16) -> ReporterConfig {
        ReporterConfig { hub: format!("http://127.0.0.1:{port}"), key: "ab".repeat(32), plugin: false, label: None, include_text: true, allow_answers: true, allow_prompts: false }
    }

    #[test]
    fn asking_does_not_spin_when_something_else_answers_at_once() {
        let other = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = other.local_addr().unwrap().port();
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        std::thread::spawn(move || {
            for mut stream in other.incoming().flatten() {
                counter.fetch_add(1, Ordering::Relaxed);
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\n\r\n");
            }
        });
        let temp = TempDir::new();
        let program = Program { state_dir: temp.path("").into() };
        assert_eq!(Ok(None), program.ask_app(&config(port), ask(), || true, Duration::from_millis(1500)));
        assert!((1..=3).contains(&count.load(Ordering::Relaxed)), "{count:?}");
    }

    /// Answers each connection with the same words after some time.
    fn serve(after: Duration, words: &'static [u8]) -> (u16, Arc<AtomicUsize>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let (port, count) = (server.local_addr().unwrap().port(), Arc::new(AtomicUsize::new(0)));
        let counter = count.clone();
        std::thread::spawn(move || {
            for mut stream in server.incoming().flatten() {
                counter.fetch_add(1, Ordering::Relaxed);
                let _ = stream.read(&mut [0; 4096]);
                std::thread::sleep(after);
                let _ = stream.write_all(words);
            }
        });
        (port, count)
    }

    #[test]
    fn hooks_do_not_pile_up_when_a_failure_takes_long() {
        let temp = TempDir::new();
        let program = Program { state_dir: temp.path("").into() };
        let report = SessionReport { session_id: "s".into(), status: Some(SessionStatus::Working), ..Default::default() };
        // Some systems say that there is no way to a computer that is off, but only after seconds.
        for (after, expected) in [(1300, 1), (0, 3)] {
            let (port, count) = serve(Duration::from_millis(after), b"");
            for _ in 0..3 {
                assert!(!program.deliver(&config(port), &report, false));
            }
            assert_eq!(expected, count.load(Ordering::Relaxed), "after {after} ms");
        }
    }

    #[test]
    fn an_app_that_is_there_is_not_off_because_the_clock_went_back() {
        let temp = TempDir::new();
        let program = Program { state_dir: temp.path("").into() };
        let config = config(serve(Duration::ZERO, b"HTTP/1.1 204 No Content\r\n\r\n").0);
        let report = SessionReport { session_id: "s".into(), status: Some(SessionStatus::Working), ..Default::default() };
        let mark = std::fs::File::create(program.state_dir.join(format!("offline-{}", fingerprint::of(&config.hub, 4)))).unwrap();
        assert!(!program.deliver(&config, &report, false), "it was off just now");
        mark.set_modified(std::time::SystemTime::now() + Duration::from_secs(3600)).unwrap();
        assert!(program.deliver(&config, &report, false));
    }

    /// For example two accounts, each with the app of another computer, and the plugin beside them.
    #[test]
    fn each_app_says_for_itself_whether_it_wants_tips() {
        let temp = TempDir::new();
        let program = Program { state_dir: temp.path("").into() };
        let off = config(serve(Duration::ZERO, b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\n\r\n").0);
        let on = config(serve(Duration::ZERO, b"HTTP/1.1 204 No Content\r\n\r\n").0);
        let report = SessionReport { session_id: "s".into(), ..Default::default() };
        assert!(program.wants_tips(&off) && program.wants_tips(&on), "nobody has said anything yet");
        for config in [&on, &off, &on] {
            assert!(program.send(config, &report, Duration::from_secs(3)).is_ok());
        }
        assert_eq!((false, true), (program.wants_tips(&off), program.wants_tips(&on)));
    }

    #[test]
    fn late_words_do_not_wait_for_an_app_that_is_off() {
        let temp = TempDir::new();
        let program = Program { state_dir: temp.path("").into() };
        let config = config(serve(Duration::ZERO, b"HTTP/1.1 204 No Content\r\n\r\n").0);
        std::fs::write(program.state_dir.join(format!("offline-{}", fingerprint::of(&config.hub, 4))), "").unwrap();
        let words = SessionReport { session_id: "s".into(), said: Some("I look at it.".into()), ..Default::default() };
        assert!(!program.deliver(&config, &words, false));
    }

    #[test]
    fn words_are_told_as_soon_as_they_are_there() {
        let temp = TempDir::new();
        let path = temp.path("t.jsonl");
        let say = |text: &str| format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{text}"}}]}}}}"#) + "\n";
        let call = |id: &str| format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"Bash"}}]}}}}"#) + "\n";
        let look = |first: &SessionReport| {
            let (start, mut late) = (Instant::now(), SessionReport::default());
            let has_news = wait_for_words(&mut late, first, &path, "b");
            (has_news.then_some(late), start.elapsed() < Duration::from_millis(500))
        };
        // The words of an earlier step are still there, with a list.
        let before = say("I read it.\\nSTEPS: Read > Fix") + &call("a");
        std::fs::write(&path, &before).unwrap();
        let mut first = SessionReport::default();
        assert!(!add_words(&mut first, &Transcript::open(&path).unwrap(), "b") && first.todo.is_some());
        assert_eq!((None, false), look(&first), "nothing comes");
        let writer = std::thread::spawn({
            let (path, more) = (path.clone(), before.clone() + &say("Now I fix it.\\nSTEP: Fix"));
            move || {
                std::thread::sleep(Duration::from_millis(120));
                std::fs::write(path, more).unwrap();
            }
        });
        let (late, is_quick) = look(&first);
        writer.join().unwrap();
        let late = late.unwrap();
        assert_eq!((Some("Now I fix it."), Some("Fix"), true), (late.said.as_deref(), late.todo.unwrap().now.as_deref(), is_quick));
        // Its call is there, so nothing comes any more.
        std::fs::write(&path, before + &call("b")).unwrap();
        assert_eq!((None, true), look(&first));
    }

    #[test]
    fn asking_goes_on_when_the_app_is_busy() {
        let (port, count) = serve(Duration::ZERO, b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n");
        let temp = TempDir::new();
        let program = Program { state_dir: temp.path("").into() };
        assert_eq!(Ok(None), program.ask_app(&config(port), ask(), || true, Duration::from_millis(1500)));
        assert_eq!(2, count.load(Ordering::Relaxed));
    }

    #[test]
    fn asking_ends_when_the_terminal_answered_while_the_app_is_off() {
        let temp = TempDir::new();
        let program = Program { state_dir: temp.path("").into() };
        let watcher = Watcher::new(&program.state_dir);
        let note = |status, done| {
            let report = SessionReport { sent_at: time::now(), session_id: "s".into(), status: Some(status), call: Some("c".into()), action_done: done, ..Default::default() };
            watcher.note_for_test(&report);
        };
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(); // Nobody is there any more.
        let old = Ask { asked_at: time::now() - 60_000, ..ask() };
        let asks = |ask: Ask| {
            let start = Instant::now();
            assert_eq!(Ok(None), program.ask_app(&config(port), ask, || true, Duration::from_secs(1)));
            start.elapsed() > Duration::from_secs(1)
        };
        note(SessionStatus::NeedsYou, false);
        assert!(asks(old.clone()), "nobody has answered yet");
        note(SessionStatus::Working, true);
        assert!(!asks(old));
        assert!(asks(ask()), "the hook that notes the question can be slower");
    }
}
