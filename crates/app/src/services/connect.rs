//! Connects this computer without a terminal, with the reporter that lies beside the app.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

const REPORTER: &str = if cfg!(windows) { "claude-reporter.exe" } else { "claude-reporter" };

/// The reporter that lies next to this program, for this computer.
pub fn own_reporter() -> Option<PathBuf> {
    let file = std::env::current_exe().ok()?.with_file_name(REPORTER);
    file.is_file().then_some(file)
}

fn quiet(reporter: &Path) -> Command {
    let mut command = Command::new(reporter);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

/// Runs the install command. Takes a few seconds at most. Both results are for people to read.
pub fn connect_here(reporter: &Path, arguments: &[String]) -> Result<String, String> {
    // Not through a pipe: the reporter starts a process that stays, and if that one held the pipe, this would wait forever.
    let path = std::env::temp_dir().join(format!("claude-classroom-connect-{}.log", std::process::id()));
    let errors = File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let result = quiet(reporter).args(arguments).stdout(Stdio::null()).stderr(errors).status();
    let errors = std::fs::read(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    if result.map_err(|e| format!("The reporter could not be started: {e}"))?.success() {
        return Ok("This computer is connected. New Claude Code sessions appear on their own.".into());
    }
    let errors = String::from_utf8_lossy(&errors);
    let first = errors.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("The reporter did not say why it failed.");
    Err(first.strip_prefix("Error: ").unwrap_or(first).to_owned())
}

/// After this computer was restarted, finished sessions can only be started again if the reporter runs.
/// T3 Code ends the one that a hook has started together with that session, but not this one.
/// It ends by itself when there is nothing to do, and when it runs already.
pub fn wake_reporter() {
    static RUNS: AtomicBool = AtomicBool::new(false);
    if RUNS.load(Ordering::Acquire) {
        return;
    }
    let Some(home) = std::env::home_dir() else { return };
    let program: PathBuf = home.join(".claude-classroom/bin").join(REPORTER);
    if !program.is_file() {
        return;
    }
    let mut command = quiet(&program);
    command.arg("watch").current_dir(home).stdout(Stdio::null()).stderr(Stdio::null());
    if let Ok(mut child) = command.spawn() {
        RUNS.store(true, Ordering::Release);
        let wait = move || {
            let _ = child.wait();
            RUNS.store(false, Ordering::Release);
        };
        if std::thread::Builder::new().stack_size(64 * 1024).spawn(wait).is_err() {
            RUNS.store(false, Ordering::Release);
        }
    }
}
