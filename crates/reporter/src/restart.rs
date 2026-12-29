//! Starts finished sessions again with a prompt that the person wrote in the app. Only on computers where that was allowed,
//! and only sessions that ran here with this reporter. Sessions of T3 Code continue there; others continue in the background.

use crate::files::{paths_equal, write_file_quickly};
use crate::hub_link::Problem;
use crate::process::{self, ProcessId};
use crate::reporter_config::ReporterConfig;
use crate::{fingerprint, local_files};
use classroom_core::{envelope, time, Outcome, Prompt, PromptDesk, Ready, SessionStore, Time};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

/// Tells our own `ask` hook that somebody in the app looks at this session, although it has no terminal.
pub const FROM_APP: &str = "CLAUDE_CLASSROOM_PROMPT";

/// What is needed to start a session again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Known {
    pub session_id: String,
    /// Where the reporter's settings for it are.
    pub installed_in: String,
    /// CLAUDE_CONFIG_DIR, if it was set.
    pub claude_dir: Option<String>,
    pub folder: String,
    pub t3_thread: Option<String>,
    pub t3_home: Option<PathBuf>,
    pub process_id: i32,
    pub process_started: i64,
    /// Which of `SERVERS` and `SILENCERS` were set for it, with a hash of the value, which can hold a password. None: not known.
    pub servers: Option<BTreeMap<String, String>>,
}

/// These decide where Claude Code sends everything. A session that worked with a server of its own must never go on with another one.
const SERVERS: [&str; 13] = [
    "ANTHROPIC_BASE_URL", "ANTHROPIC_BEDROCK_BASE_URL", "ANTHROPIC_VERTEX_BASE_URL", "ANTHROPIC_FOUNDRY_BASE_URL", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY", "HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY", "https_proxy", "http_proxy", "all_proxy",
];
/// With these it sends less.
const SILENCERS: [&str; 2] = ["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "DISABLE_TELEMETRY"];

fn print_of(value: &str) -> String {
    fingerprint::of(value, 8)
}

fn settings_in(config_dir: &str) -> serde_json::Value {
    std::fs::read(Path::new(config_dir).join("settings.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// The settings in this config folder choose a server of its own together with the key for it. Without that key, which is not ours to read,
/// Claude Code would send the person's Claude login to that server.
pub fn has_own_key(config_dir: &str) -> bool {
    let settings = settings_in(config_dir);
    let env = &settings["env"];
    env["ANTHROPIC_BASE_URL"].is_string() && (["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY"].iter().any(|key| !env[*key].is_null()) || !settings["apiKeyHelper"].is_null())
}

/// What this process has from a session with this config folder, whose hook started it: Claude Code gives its hooks all that its settings set.
/// Only the names. It is from there if it is the server that these settings choose.
pub fn inherited_from(config_dir: &str) -> Vec<String> {
    let is_proxy = |name: &str| name.to_ascii_lowercase().ends_with("proxy");
    if !own_servers(config_dir).iter().any(|(name, value)| SERVERS.contains(name) && !is_proxy(name) && local_files::variable(name).as_ref() == Some(value)) {
        return Vec::new();
    }
    // A proxy can be the one of the whole computer, and without its path Claude Code may not start.
    let stays = |name: &str| is_proxy(name) || name.eq_ignore_ascii_case("path");
    settings_in(config_dir)["env"].as_object().into_iter().flatten().map(|(name, _)| name.clone()).filter(|name| !stays(name) && !name.is_empty() && !name.contains(['=', '\0'])).collect()
}

/// Which servers the settings in this config folder of Claude Code choose, and which model is the small one there. No passwords.
pub fn own_servers(config_dir: &str) -> Vec<(&'static str, String)> {
    let settings = settings_in(config_dir);
    SERVERS.iter().chain(&SILENCERS).chain(&["ANTHROPIC_DEFAULT_HAIKU_MODEL"]).filter_map(|name| Some((*name, settings["env"][*name].as_str()?.to_owned()))).collect()
}

impl Known {
    /// Of the session that this hook belongs to.
    pub fn of_hook(session_id: &str, installed_in: &str, folder: &str) -> Known {
        let (process_id, process_started) = process::claude_process();
        let t3_thread = local_files::variable("T3CODE_THREAD_ID");
        Known {
            session_id: session_id.into(),
            installed_in: installed_in.into(),
            claude_dir: local_files::variable("CLAUDE_CONFIG_DIR"),
            folder: folder.into(),
            t3_home: t3_thread.as_ref().map(|_| local_files::t3_home()),
            t3_thread,
            process_id,
            process_started,
            servers: Some(SERVERS.iter().chain(&SILENCERS).filter_map(|name| Some(((*name).into(), print_of(&local_files::variable(name)?)))).collect()),
        }
    }

    /// What Claude Code itself would set, from its own settings: those of the project count more.
    fn in_settings(&self, name: &str) -> Option<String> {
        let own = self.claude_dir.clone().unwrap_or_else(local_files::default_config_dir);
        let project = Path::new(&self.folder).join(".claude");
        [project.join("settings.local.json"), project.join("settings.json"), Path::new(&own).join("settings.json")].iter().find_map(|file| {
            let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
            match &settings["env"][name] {
                serde_json::Value::String(value) => Some(value.clone()),
                serde_json::Value::Null => None,
                other => Some(other.to_string()),
            }
        })
    }

    /// Gives the command the same servers as before, or refuses.
    fn keep_servers(&self, command: &mut Command) -> Result<(), String> {
        let Some(then) = &self.servers else { return Ok(()) };
        for name in SERVERS {
            let set = self.in_settings(name);
            match then.get(name) {
                // It can have come from another session, which started this process.
                None => drop(command.env_remove(name)),
                Some(print) if set.or_else(|| local_files::variable(name)).is_some_and(|now| print_of(&now) == *print) => {}
                Some(_) => return Err(format!("It worked with a server of its own ({name}), which is only known in its terminal. Start it again there, so that nothing goes to another one.")),
            }
        }
        for name in SILENCERS.iter().filter(|name| then.contains_key(**name) && local_files::variable(name).is_none()) {
            command.env(name, "1");
        }
        Ok(())
    }

    fn process(&self) -> ProcessId {
        (self.process_id, self.process_started)
    }
}

/// Posts a message to the app: (settings, path, body, timeout).
pub type Post = Arc<dyn Fn(&ReporterConfig, &str, &[u8], Duration) -> Result<(u16, Vec<u8>), Problem> + Send + Sync>;
type Log = Arc<dyn Fn(&str) + Send + Sync>;

pub struct Restarts {
    folder: PathBuf,
    post: Post,
    log: Log,
    /// The apps that somebody asks right now, as address and key.
    busy: Arc<Mutex<BTreeSet<(String, String)>>>,
}

/// Like the finished sessions in the app.
const KEEP: Duration = Duration::from_millis(SessionStore::REST_FOR.unsigned_abs());

/// Remembers a session. `watched` is the folder of this computer's session files.
pub fn remember(watched: &Path, known: &Known) -> io::Result<()> {
    if !is_name(&known.session_id) {
        return Ok(());
    }
    let folder = folder_in(watched);
    std::fs::create_dir_all(&folder)?;
    write_file_quickly(&file_of(&folder, &known.session_id), &serde_json::to_string(known)?, true)
}

fn file_of(folder: &Path, session_id: &str) -> PathBuf {
    folder.join(fingerprint::of(session_id, 12) + ".json")
}

fn folder_in(watched: &Path) -> PathBuf {
    watched.join("known")
}

impl Restarts {
    pub fn new(watched: &Path, post: Post, log: Log) -> Self {
        Restarts { folder: folder_in(watched), post, log, busy: Arc::default() }
    }

    /// Looks who may be started again, and asks their apps for prompts in the background. Returns false if there is nobody.
    pub fn tend(&self) -> bool {
        let mut apps = BTreeSet::new();
        for (_, config) in all(&self.folder) {
            apps.insert((config.hub, config.key));
        }
        for app in &apps {
            if !lock(&self.busy).insert(app.clone()) {
                continue;
            }
            let (folder, post, log, busy, mine) = (self.folder.clone(), self.post.clone(), self.log.clone(), self.busy.clone(), app.clone());
            let work = move || {
                ask_app(&folder, &mine, &post, &log);
                lock(&busy).remove(&mine);
            };
            if std::thread::Builder::new().stack_size(256 * 1024).spawn(work).is_err() {
                lock(&self.busy).remove(app); // Tried again at the next look.
            }
        }
        !apps.is_empty()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Those that may be started again, latest first, with the settings of now.
fn all(folder: &Path) -> Vec<(Known, ReporterConfig)> {
    let mut found: Vec<(SystemTime, PathBuf)> = Vec::new();
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(at) = file.metadata().and_then(|m| m.modified()) else { continue };
        if at.elapsed().is_ok_and(|age| age > KEEP) {
            let _ = std::fs::remove_file(file.path());
        } else if file.path().extension().is_some_and(|e| e == "json") {
            found.push((at, file.path()));
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, old) in found.drain(found.len().min(Prompt::MAX_SESSIONS)..) {
        let _ = std::fs::remove_file(old);
    }
    let read = |path: &Path| -> Option<(Known, ReporterConfig)> {
        let known: Known = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let config = ReporterConfig::load(&known.installed_in).ok().filter(|c| c.allow_prompts)?;
        Some((known, config))
    };
    found.iter().filter_map(|(_, path)| read(path)).collect()
}

/// Who asks. The app takes nothing from a reader that is not newer than its last message, so one with a clock that was set back is new.
struct Me {
    reader: String,
    last: Time,
}

impl Me {
    fn new() -> Me {
        Me { reader: envelope::hex(&envelope::random_bytes::<16>()), last: time::MIN }
    }

    /// For the next message, at this time.
    fn next(&mut self, now: Time) -> (String, Time) {
        if now <= self.last {
            *self = Me::new();
        }
        self.last = now;
        (self.reader.clone(), now)
    }
}

/// Asks one app until none of its sessions may be started any more.
fn ask_app(folder: &Path, app: &(String, String), post: &Post, log: &Log) {
    let Ok(key) = envelope::parse_key(&app.1) else { return };
    let mut me = Me::new();
    let mut done = None;
    let mut pause = 1;
    loop {
        let mine: Vec<(Known, ReporterConfig)> = all(folder).into_iter().filter(|(_, c)| (&c.hub, &c.key) == (&app.0, &app.1)).collect();
        let Some((_, config)) = mine.first() else { return };
        let (reader, sent_at) = me.next(time::now());
        let ready = Ready {
            id: envelope::hex(&envelope::random_bytes::<16>()),
            reader,
            sent_at,
            sessions: mine.iter().map(|(known, _)| known.session_id.clone()).collect(),
            done: done.clone(),
        };
        let start = Instant::now();
        let timeout = Duration::from_millis(PromptDesk::WAIT.unsigned_abs()) + Duration::from_secs(10);
        match post(config, Prompt::PATH, &envelope::seal_ready(&ready, &key), timeout) {
            Ok((200, answer)) => {
                (done, pause) = (None, 1);
                // Only the app knows the key, and only this message has this id: an old answer cannot start anything again.
                let Some(prompt) = envelope::open_prompt(&answer, &key).filter(|p| p.to == ready.id) else {
                    sleep(Duration::from_secs(5));
                    continue;
                };
                // Looked up again: the person can have forbidden it while we waited.
                let known = all(folder).into_iter().find(|(k, c)| k.session_id == prompt.session_id && (&c.hub, &c.key) == (&app.0, &app.1));
                let result = known.map_or(Err("This computer does not know this session any more.".into()), |(known, _)| if prompt.settle { settle(&known, folder) } else if !prompt.aside.is_empty() { ask(&known, &prompt) } else { start_again(&known, &prompt.text, folder) });
                if let Err(problem) = &result {
                    log(&format!("restart: {problem}"));
                }
                done = Some(Outcome { id: prompt.id, problem: result.err().unwrap_or_default() });
            }
            Ok((204, _)) => {
                (done, pause) = (None, 1);
                // Not in circles, whatever the app does.
                sleep(Duration::from_secs(1).saturating_sub(start.elapsed()));
            }
            // It has too much to do right now. After a longer silence, it would think that nobody is here.
            Ok((503, _)) => sleep(Duration::from_secs(1)),
            // An app that does not know this, or has another key.
            Ok(_) => sleep(Duration::from_secs(30)),
            Err(_) => {
                sleep(Duration::from_secs(pause));
                pause = (pause * 2).min(10);
            }
        }
    }
}

/// The person has sent it to the sofa.
fn settle(known: &Known, folder: &Path) -> Result<(), String> {
    let thread = known.t3_thread.as_deref().filter(|thread| is_name(thread)).ok_or("This session is not from T3 Code.")?;
    crate::plugin_t3::settle(&known.t3_home.clone().unwrap_or_else(local_files::t3_home), thread)?;
    if let Some(watched) = folder.parent() {
        crate::t3_threads::settled(watched, &known.session_id);
    }
    Ok(())
}

fn ask(known: &Known, prompt: &Prompt) -> Result<(), String> {
    let thread = known.t3_thread.as_deref().filter(|thread| is_name(thread)).ok_or("This session is not from T3 Code.")?;
    crate::plugin_t3::ask(&known.t3_home.clone().unwrap_or_else(local_files::t3_home), thread, prompt.aside.trim(), &prompt.id)
}

/// The error is for the person at the app.
fn start_again(known: &Known, text: &str, folder: &Path) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("The prompt is empty.".into());
    }
    match &known.t3_thread {
        Some(thread) => send_to_t3(known, thread, text, folder),
        None => resume(known, text, folder),
    }
}

/// T3 Code's own command starts the next turn in the same thread, as if it was written there.
fn send_to_t3(known: &Known, thread: &str, text: &str, folder: &Path) -> Result<(), String> {
    if !is_name(thread) {
        return Err("This thread has an unusual name.".into());
    }
    let home = known.t3_home.clone().unwrap_or_else(local_files::t3_home);
    let program = find("t3", &[home.join("bin")]).ok_or("T3 Code's command \"t3\" was not found on that computer. Update T3 Code and open it once.")?;
    let mut command = quiet(&program);
    command.args(["thread", "send", thread, "-"]).env("T3CODE_HOME", &home).current_dir(&home);
    let (mut child, errors) = run(command, text, folder, &known.session_id)?;
    // It ends as soon as T3 Code has the prompt.
    let Some(end) = wait_for_end(&mut child, &errors, Duration::from_secs(45)) else {
        end_all(&mut child);
        return Err("T3 Code did not answer. Look there before you send this again.".into());
    };
    end.map_err(|why| if why.contains("No running T3 Code") { "T3 Code is not open on that computer. Open it there, then send this again.".into() } else { format!("T3 Code: {why}") })
}

/// Continues the same conversation without a terminal. What Claude asks there can be answered in the app.
fn resume(known: &Known, text: &str, folder: &Path) -> Result<(), String> {
    if known.process_id != 0 && process::is_alive(known.process()) {
        return Err("It is still open in its terminal. Write there.".into());
    }
    if !is_name(&known.session_id) {
        return Err("This session has an unusual name.".into());
    }
    if !Path::new(&known.folder).is_dir() {
        return Err(format!("Its folder {} does not exist any more.", known.folder));
    }
    let program = find_claude().ok_or("Claude Code was not found on that computer.")?;
    let mut command = quiet(&program);
    command.args(["--resume", &known.session_id, "--print"]).env(FROM_APP, &known.session_id).current_dir(&known.folder);
    match &known.claude_dir {
        Some(dir) => command.env("CLAUDE_CONFIG_DIR", dir),
        None => command.env_remove("CLAUDE_CONFIG_DIR"),
    };
    known.keep_servers(&mut command)?;
    let (mut child, errors) = run(command, text, folder, &known.session_id)?;
    if let Some(end) = wait_for_start(&mut child, &errors, known, folder) {
        return end.map_err(|why| format!("Claude Code: {why}"));
    }
    // Somebody has to take note of its end.
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || child.wait());
    Ok(())
}

/// Claude Code on this computer.
pub fn find_claude() -> Option<PathBuf> {
    let home = local_files::home();
    let mut places = vec![home.join(".local/bin"), home.join(".claude/local")];
    places.extend(local_files::variable("APPDATA").map(|dir| Path::new(&dir).join("npm")));
    places.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    find("claude", &places)
}

/// The first of these that exists: in the usual places, then where the system looks.
pub fn find(name: &str, places: &[PathBuf]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    find_in(name, places).or_else(|| find_in(name, &std::env::split_paths(&path).collect::<Vec<_>>()))
}

fn find_in(name: &str, places: &[PathBuf]) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    places.iter().filter(|p| p.is_absolute()).flat_map(|p| names.iter().map(move |end| p.join(format!("{name}{end}")))).find(|p| p.is_file())
}

/// All ways to run T3 Code's own command, the best first. Its app puts it into its folder, but only since version 0.1. Before that, the app can do
/// the same itself: it is started as Node with its own server, exactly as that command does it.
#[allow(dead_code)] // `new_token` in `t3_api.rs` is to use it.
pub fn t3_commands(home: &Path) -> Vec<Command> {
    let runtime = std::fs::read(home.join("userdata").join("server-runtime.json")).unwrap_or_default();
    let server = serde_json::from_slice::<serde_json::Value>(&runtime).ok().and_then(|r| i32::try_from(r["pid"].as_i64()?).ok());
    let mut all: Vec<Command> = find_in("t3", &[home.join("bin")]).iter().map(|program| quiet(program)).collect();
    all.extend(server.and_then(process::image_of).and_then(|app| app_as_t3(&app)));
    let folders: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    all.extend(find_in("t3", &folders).iter().map(|program| quiet(program)));
    for command in &mut all {
        command.env("T3CODE_HOME", home).current_dir(home);
    }
    all
}

/// The program that runs T3 Code's server: the app, or "t3" itself.
fn app_as_t3(app: &Path) -> Option<Command> {
    if app.file_stem().is_some_and(|name| name.eq_ignore_ascii_case("t3")) {
        return Some(quiet(app));
    }
    let resources = app.parent()?.join("resources");
    // On Windows, the server is in a file of its own. Only Electron can look into these files.
    let archive = ["server.asar", "app.asar"].map(|name| resources.join(name)).into_iter().find(|file| file.exists())?;
    let mut command = quiet(app);
    command.env("ELECTRON_RUN_AS_NODE", "1").arg(archive.join("apps").join("server").join("dist").join("bin.mjs"));
    Some(command)
}

/// Without a window, and without what the session left behind that started this process: it would look like a part of that one.
pub fn quiet(program: &Path) -> Command {
    let mut command = Command::new(program);
    for (name, _) in std::env::vars_os() {
        let text = name.to_string_lossy().to_uppercase();
        if text.starts_with("T3CODE_") || OF_A_SESSION.contains(&text.as_str()) {
            command.env_remove(name);
        }
    }
    // Hooks run with the folders of node in front of all others, but a hook itself may have been started with less.
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    if let Some(folder) = program.parent() {
        path.push(if cfg!(windows) { ";" } else { ":" });
        path.push(OsString::from(folder));
    }
    command.env("PATH", path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

/// Also what it started itself: "t3" is only a script on Windows, and T3 Code would go on without it.
pub fn end_all(child: &mut Child) {
    #[cfg(windows)]
    if let Some(system) = std::env::var_os("SystemRoot") {
        let mut command = quiet(&Path::new(&system).join("System32").join("taskkill.exe"));
        let _ = command.args(["/T", "/F", "/PID", &child.id().to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(child.id()) {
        // SAFETY: no pointers. `quiet` gave it a group of its own.
        unsafe { libc::kill(-group, libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// What Claude Code sets for the programs of one session.
const OF_A_SESSION: [&str; 13] = [
    "CLAUDECODE",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
    "CLAUDE_PROJECT_DIR",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_HOST_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_AGENT_SDK_VERSION",
];

/// The prompt goes in through a pipe: never through a shell, and nobody sees it in the list of processes.
/// Errors go into a file, because this process can end before the other one.
fn run(mut command: Command, text: &str, folder: &Path, session: &str) -> Result<(Child, PathBuf), String> {
    // One for each session: the one before can still run and write. It goes with all else that is old in this folder.
    let errors = file_of(folder, session).with_extension("log");
    let explain = |e: io::Error| format!("It could not be started: {e}");
    let file = File::create(&errors).map_err(explain)?;
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(file).spawn().map_err(explain)?;
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(text.as_bytes()); // If it ended already, its own message says more.
    }
    Ok((child, errors))
}

/// What goes wrong goes wrong at the start. Afterwards, its hooks tell the rest. On a slow computer the start takes longer, and
/// is over once one of them has remembered the new process. Not too long: nobody asks the app in the meantime.
fn wait_for_start(child: &mut Child, errors: &Path, known: &Known, folder: &Path) -> Option<Result<(), String>> {
    let read = || serde_json::from_slice::<Known>(&std::fs::read(file_of(folder, &known.session_id)).ok()?).ok();
    let mut end = wait_for_end(child, errors, Duration::from_secs(5));
    for _ in 0..7 {
        if end.is_some() || read().is_some_and(|now| now.process() != known.process()) {
            break;
        }
        end = wait_for_end(child, errors, Duration::from_secs(1));
    }
    end
}

/// How it ended: well, or with the last thing that it said. None if it still runs after that time.
fn wait_for_end(child: &mut Child, errors: &Path, patience: Duration) -> Option<Result<(), String>> {
    let start = Instant::now();
    while start.elapsed() < patience {
        match child.try_wait() {
            Ok(None) => sleep(Duration::from_millis(100)),
            Ok(Some(status)) if status.success() => return Some(Ok(())),
            _ => return Some(Err(last_line(errors))),
        }
    }
    None
}

fn last_line(path: &Path) -> String {
    let text = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let line = text.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("it did not say why it stopped.");
    line.chars().filter(|c| !c.is_control()).take(250).collect()
}

/// Ids only, so that they can never be read as an option or a path.
fn is_name(text: &str) -> bool {
    (1..=200).contains(&text.len()) && text.starts_with(|c: char| c.is_ascii_alphanumeric()) && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_:.".contains(c))
}

/// Claude's config folders that T3 Code uses besides the normal one. The reporter has to be in each of them.
pub fn t3_claude_folders(t3_home: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read(t3_home.join("userdata").join("settings.json")) else { return Vec::new() };
    let Ok(settings) = serde_json::from_slice::<serde_json::Value>(&text) else { return Vec::new() };
    let instances = settings["providerInstances"].as_object().into_iter().flatten().map(|(_, i)| i).filter(|i| i["driver"] == "claudeAgent").map(|i| &i["config"]);
    let mut folders: Vec<String> = Vec::new();
    for config in instances.chain([&settings["providers"]["claudeAgent"]]) {
        let Some(path) = config["homePath"].as_str().map(str::trim).filter(|p| !p.is_empty()) else { continue };
        let path = match path.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => local_files::home().join(rest.trim_start_matches(['/', '\\'])),
            _ => PathBuf::from(path),
        };
        let path = path.to_string_lossy().into_owned();
        if Path::new(&path).is_absolute() && !folders.iter().any(|f| paths_equal(f, &path)) {
            folders.push(path);
        }
    }
    folders
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::mpsc;

    fn program(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    struct Rig {
        temp: TempDir,
        key: String,
    }

    fn rig(allow: bool) -> Rig {
        let rig = Rig { temp: TempDir::new(), key: envelope::new_key() };
        rig.allow(allow);
        rig
    }

    impl Rig {
        fn allow(&self, allow_prompts: bool) {
            let config = ReporterConfig { hub: "http://pc:1".into(), key: self.key.clone(), plugin: false, label: None, include_text: true, allow_answers: false, allow_prompts };
            config.save(&self.temp.path("config")).unwrap();
        }

        fn watched(&self) -> PathBuf {
            self.temp.path("sessions").into()
        }

        fn t3(&self, session: &str) -> Known {
            Known {
                session_id: session.into(),
                installed_in: self.temp.path("config"),
                t3_thread: Some("thread:1".into()),
                t3_home: Some(self.temp.path("t3").into()),
                ..Known::default()
            }
        }
    }

    #[test]
    fn a_prompt_goes_to_t3_code_as_it_is() {
        let rig = rig(true);
        let out = rig.temp.path("out");
        program(Path::new(&rig.temp.path("t3/bin/t3")), &format!("echo \"$@\" $T3CODE_HOME > {out}; cat >> {out}"));
        remember(&rig.watched(), &rig.t3("s1")).unwrap();
        let known = all(&folder_in(&rig.watched())).remove(0).0;
        assert_eq!(rig.t3("s1"), known);
        let text = "--help $(rm -rf x) \"a\" 'b'\nsecond `line` 😀 %PATH%";
        assert_eq!(Ok(()), start_again(&known, text, &rig.watched()));
        assert_eq!(format!("thread send thread:1 - {}\n{text}", rig.temp.path("t3")), std::fs::read_to_string(out).unwrap());

        program(Path::new(&rig.temp.path("t3/bin/t3")), "echo 'Error: No running T3 Code server uses x. Start T3 Code, then retry.' >&2; exit 1");
        assert!(start_again(&known, text, &rig.watched()).unwrap_err().starts_with("T3 Code is not open"));
        program(Path::new(&rig.temp.path("t3/bin/t3")), "echo 'Thread not found' >&2; exit 1");
        assert_eq!(Err("T3 Code: Thread not found".into()), start_again(&known, text, &rig.watched()));
        assert!(start_again(&Known { t3_thread: Some("--help".into()), ..known }, text, &rig.watched()).is_err());
    }

    #[test]
    fn a_session_in_an_open_terminal_is_left_alone() {
        let rig = rig(true);
        let me = std::process::id() as i32;
        let known = Known { session_id: "s".into(), process_id: me, process_started: process::started_for_test(me), folder: "/".into(), ..Known::default() };
        std::fs::create_dir_all(rig.watched()).unwrap();
        assert!(start_again(&known, "go", &rig.watched()).unwrap_err().contains("terminal"));
        // One with a server of its own goes on only where that is known.
        let own = Known { process_id: 0, servers: Some([("ANTHROPIC_BASE_URL".to_owned(), print_of("http://127.0.0.1:9"))].into()), folder: rig.temp.path(""), ..known.clone() };
        let mut command = Command::new("x");
        assert!(own.keep_servers(&mut command).unwrap_err().contains("ANTHROPIC_BASE_URL"));
        std::fs::create_dir_all(rig.temp.path(".claude")).unwrap();
        for (value, is_same) in [("http://127.0.0.1:9", true), ("https://other.example", false)] {
            std::fs::write(rig.temp.path(".claude/settings.json"), format!(r#"{{"env":{{"ANTHROPIC_BASE_URL":"{value}"}}}}"#)).unwrap();
            assert_eq!(is_same, own.keep_servers(&mut command).is_ok());
        }
        // Nothing of another session comes along, and a silent one stays silent.
        let plain = Known { servers: Some([("DISABLE_TELEMETRY".to_owned(), print_of("1"))].into()), ..own };
        plain.keep_servers(&mut command).unwrap();
        let has = |name: &str| command.get_envs().find(|(n, _)| *n == name).map(|(_, value)| value.is_some());
        assert_eq!((Some(false), Some(true)), (has("ANTHROPIC_BASE_URL"), has("DISABLE_TELEMETRY")));
        let gone = Known { process_id: 0, folder: rig.temp.path("gone"), ..known };
        assert!(start_again(&gone, "go", &rig.watched()).unwrap_err().contains("does not exist"));
    }

    #[test]
    fn only_allowed_and_only_real_names() {
        let rig = rig(false);
        remember(&rig.watched(), &rig.t3("s1")).unwrap();
        for bad in ["", "-x", "a/b", "a b", "../x"] {
            remember(&rig.watched(), &rig.t3(bad)).unwrap();
        }
        assert_eq!(1, std::fs::read_dir(folder_in(&rig.watched())).unwrap().count());
        assert!(all(&folder_in(&rig.watched())).is_empty());
        rig.allow(true);
        assert_eq!(1, all(&folder_in(&rig.watched())).len());
    }

    #[test]
    fn asks_the_app_starts_once_and_tells_how_it_went() {
        let rig = rig(true);
        let out = rig.temp.path("out");
        program(Path::new(&rig.temp.path("t3/bin/t3")), &format!("cat >> {out}"));
        remember(&rig.watched(), &rig.t3("s1")).unwrap();
        let key = envelope::parse_key(&rig.key).unwrap();
        let (tell, told) = mpsc::channel();
        let count = Mutex::new(0);
        let post: Post = Arc::new(move |_, path, body, _| {
            assert_eq!(Prompt::PATH, path);
            let ready = envelope::open_ready(body, &key).unwrap();
            let mut count = lock(&count);
            *count += 1;
            let prompt = Prompt { to: ready.id.clone(), id: "p".into(), session_id: "s1".into(), text: "go".into(), settle: false, aside: String::new() };
            tell.send(ready).unwrap();
            Ok(match *count {
                1 => (200, envelope::seal_prompt(&prompt, &key)),
                2 => (503, Vec::new()), // Too much to do. It is asked again long before it thinks that nobody is here.
                _ => (204, Vec::new()),
            })
        });
        let restarts = Restarts::new(&rig.watched(), post, Arc::new(|_| ()));
        assert!(restarts.tend() && restarts.tend());
        let wait = || told.recv_timeout(Duration::from_secs(10)).unwrap();
        let (first, busy, second, third) = (wait(), wait(), wait(), wait());
        assert_eq!((None, vec!["s1".to_owned()]), (first.done, first.sessions));
        assert_eq!(Some(Outcome { id: "p".into(), problem: String::new() }), second.done);
        assert_eq!(second.done, busy.done);
        assert!(third.done.is_none() && first.id != second.id && first.reader == second.reader && first.sent_at <= second.sent_at);
        assert_eq!("go", std::fs::read_to_string(out).unwrap());
        // Forbidden: it stops by itself.
        rig.allow(false);
        assert!(!restarts.tend());
        let end = Instant::now() + Duration::from_secs(10);
        while !lock(&restarts.busy).is_empty() {
            assert!(Instant::now() < end);
            sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn the_sofa_and_a_side_question_start_nothing_in_the_thread_itself() {
        let rig = rig(true);
        remember(&rig.watched(), &Known { t3_thread: Some("t-1".into()), ..rig.t3("s1") }).unwrap();
        remember(&rig.watched(), &Known { t3_thread: None, ..rig.t3("s2") }).unwrap();
        let home = PathBuf::from(rig.temp.path("t3"));
        let server = crate::plugin_t3::open_chat(&home, &["take", "take", "take"]);
        let key = envelope::parse_key(&rig.key).unwrap();
        let (tell, told) = mpsc::channel();
        let count = Mutex::new(0);
        let post: Post = Arc::new(move |_, _, body, _| {
            let ready = envelope::open_ready(body, &key).unwrap();
            let mut count = lock(&count);
            *count += 1;
            let (session, settle, aside) = match *count {
                1 => ("s1", true, ""),
                2 => ("s1", false, " Which port? "),
                3 => ("s2", true, ""),
                4 => ("s2", false, "Why?"),
                _ => ("", false, ""),
            };
            let (to, id) = (ready.id.clone(), count.to_string());
            let prompt = Prompt { to, id, session_id: session.into(), text: String::new(), settle, aside: aside.into() };
            tell.send(ready.done).unwrap();
            Ok(if *count > 4 { (204, Vec::new()) } else { (200, envelope::seal_prompt(&prompt, &key)) })
        });
        let restarts = Restarts::new(&rig.watched(), post, Arc::new(|_| ()));
        restarts.tend();
        let problems: Vec<_> = (0..5).filter_map(|_| told.recv_timeout(Duration::from_secs(10)).unwrap()).map(|done| done.problem).collect();
        assert_eq!(["", "", "This session is not from T3 Code.", "This session is not from T3 Code."], *problems);
        rig.allow(false);
        let took = server.join().unwrap();
        let words = |name: &str| took.iter().map(|c| c[name].as_str().unwrap_or("").to_owned()).collect::<Vec<_>>();
        assert_eq!(["thread.settle", "thread.fork", "message.dispatch"], *words("type"));
        assert_eq!(["", "t-1", ""], *words("sourceThreadId"));
        assert_eq!(["t-1".to_owned(), String::new(), words("targetThreadId")[1].clone()], *words("threadId"), "its message is not for the thread");
        assert!(words("text")[2].contains("By the way: Which port?\n"));
    }

    /// Starts this script like Claude Code for a session, which was known with this process before.
    fn started(rig: &Rig, script: &str, session: &str, known_as: i32) -> (Child, PathBuf, Known) {
        let known = Known { session_id: session.into(), process_id: known_as, ..Known::default() };
        remember(&rig.watched(), &known).unwrap();
        let path = rig.temp.path(&format!("bin-{session}"));
        program(Path::new(&path), script);
        let (child, errors) = run(quiet(Path::new(&path)), "go", &folder_in(&rig.watched()), session).unwrap();
        (child, errors, known)
    }

    #[test]
    fn a_slow_start_that_fails_is_told() {
        let rig = rig(true);
        let folder = folder_in(&rig.watched());
        let (mut child, errors, known) = started(&rig, "sleep 6; echo 'No conversation found' >&2; exit 1", "slow", 1);
        assert_eq!(Some(Err("No conversation found".into())), wait_for_start(&mut child, &errors, &known, &folder));
        // Once its own hooks have told of it, it runs.
        let (mut child, errors, known) = started(&rig, "sleep 30", "runs", 1);
        remember(&rig.watched(), &Known { process_id: 2, ..known.clone() }).unwrap();
        let start = Instant::now();
        assert_eq!(None, wait_for_start(&mut child, &errors, &known, &folder));
        assert!(start.elapsed() < Duration::from_secs(7));
        end_all(&mut child);
    }

    #[test]
    fn each_session_has_problems_of_its_own() {
        let rig = rig(true);
        let (mut one, _, _) = started(&rig, "sleep 1; echo 'of the first' >&2; exit 1", "one", 0);
        let (mut two, errors, _) = started(&rig, "sleep 2; exit 1", "two", 0);
        assert_eq!(Some(Err("it did not say why it stopped.".into())), wait_for_end(&mut two, &errors, Duration::from_secs(10)));
        let _ = one.wait();
    }

    #[test]
    fn a_clock_that_was_set_back_does_not_silence_it() {
        let mut me = Me::new();
        let (first, at) = me.next(1000);
        assert_eq!((first.clone(), 2000), me.next(2000));
        let (second, back) = me.next(500);
        assert!(first != second && back == 500 && at == 1000);
        assert_eq!((second, 600), me.next(600));
    }

    #[test]
    fn an_old_answer_starts_nothing() {
        let rig = rig(true);
        let out = rig.temp.path("out");
        program(Path::new(&rig.temp.path("t3/bin/t3")), &format!("cat >> {out}"));
        remember(&rig.watched(), &rig.t3("s1")).unwrap();
        let key = envelope::parse_key(&rig.key).unwrap();
        let (tell, told) = mpsc::channel();
        let post: Post = Arc::new(move |_, _, _, _| {
            tell.send(()).unwrap();
            Ok((200, envelope::seal_prompt(&Prompt { to: "another".into(), id: "p".into(), session_id: "s1".into(), text: "go".into(), settle: false, aside: String::new() }, &key)))
        });
        Restarts::new(&rig.watched(), post, Arc::new(|_| ())).tend();
        told.recv_timeout(Duration::from_secs(5)).unwrap();
        sleep(Duration::from_millis(500));
        assert!(!Path::new(&out).exists());
        rig.allow(false);
    }

    #[test]
    fn the_app_itself_can_do_what_t3_does() {
        let temp = TempDir::new();
        let app = PathBuf::from(temp.path("T3 Code/t3-code-desktop"));
        program(&app, "echo \"$ELECTRON_RUN_AS_NODE $@\"");
        assert!(app_as_t3(&app).is_none(), "some other program");
        let resources = app.with_file_name("resources");
        std::fs::create_dir_all(&resources).unwrap();
        for archive in ["app.asar", "server.asar"] {
            std::fs::write(resources.join(archive), "").unwrap();
            let said = app_as_t3(&app).unwrap().arg("auth").output().unwrap().stdout;
            assert_eq!(format!("1 {}/apps/server/dist/bin.mjs auth\n", resources.join(archive).display()), String::from_utf8(said).unwrap());
        }
        // Its own command comes first, then whoever runs the server.
        let home = PathBuf::from(temp.path("t3"));
        std::fs::create_dir_all(home.join("userdata")).unwrap();
        let count = |home: &Path| t3_commands(home).len();
        let none = count(&home);
        std::fs::write(home.join("userdata/server-runtime.json"), format!(r#"{{"pid":{}}}"#, std::process::id())).unwrap();
        assert_eq!(none, count(&home), "we are not T3 Code");
        program(&home.join("bin/t3"), "echo $T3CODE_HOME");
        let mut all = t3_commands(&home);
        assert_eq!((none + 1, format!("{}\n", home.display())), (all.len(), String::from_utf8(all[0].output().unwrap().stdout).unwrap()));
    }

    #[test]
    fn finds_the_claude_folders_of_t3_code() {
        let temp = TempDir::new();
        let home = PathBuf::from(temp.path(""));
        assert!(t3_claude_folders(&home).is_empty());
        std::fs::create_dir(home.join("userdata")).unwrap();
        let settings = r#"{"providers":{"claudeAgent":{"homePath":"/a"}},"providerInstances":{
            "claude_work":{"driver":"claudeAgent","config":{"homePath":" ~/work "}},"again":{"driver":"claudeAgent","config":{"homePath":"/a/"}},
            "codex":{"driver":"codex","config":{"homePath":"/c"}},"bare":{"driver":"claudeAgent"},"odd":7,"rel":{"driver":"claudeAgent","config":{"homePath":"x"}}}}"#;
        std::fs::write(home.join("userdata/settings.json"), settings).unwrap();
        let work = local_files::home().join("work").to_string_lossy().into_owned();
        let mut found = t3_claude_folders(&home);
        found.sort();
        let mut wanted = vec!["/a/".to_owned(), work];
        wanted.sort();
        assert_eq!(wanted, found);
    }
}
