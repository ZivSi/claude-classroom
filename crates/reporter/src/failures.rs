//! `failures.txt`, next to the installed program: everything that goes wrong, with the place in the code and the way there, so that somebody can
//! send it to whoever repairs it. It stays on this computer. No prompts, chats or keys: whoever calls `log` leaves them out.

use crate::process;
use classroom_core::{text, time, Time};
use std::backtrace::Backtrace;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::Write;
use std::panic::{Location, PanicHookInfo};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

pub const FILE: &str = "failures.txt";
/// Then only the newer half stays.
const MAX: usize = 1024 * 1024;
/// The same one again so soon is only one more line.
const SAME: Duration = Duration::from_secs(600);
/// So much of the end is looked at for that. One that goes on for ever thus cannot push the others out.
const END: usize = 8 * 1024;
const MAX_FRAMES: usize = 40;
const MAX_MESSAGE: usize = 6000;
const HEAD: &str = "=== ";

/// Hooks have no time to look for names, and they do so little that the place is enough.
static IS_LONG: AtomicBool = AtomicBool::new(false);
/// What was done last, for whoever wants to do the same again. Only names, never what was written.
static STEPS: Mutex<VecDeque<(Time, String)>> = Mutex::new(VecDeque::new());

pub fn path(state_dir: &Path) -> PathBuf {
    process::program_in(state_dir).with_file_name(FILE)
}

/// This process stays, so its failures also get the way through the code.
pub fn trace_all() {
    IS_LONG.store(true, Ordering::Relaxed);
}

pub fn step(name: &str) {
    if let Ok(mut steps) = STEPS.try_lock() {
        if steps.len() >= 12 {
            steps.pop_front();
        }
        steps.push_back((time::now(), name.to_owned()));
    }
}

#[track_caller]
pub fn log(state_dir: &Path, message: &str) {
    let place = Location::caller();
    let trace = if IS_LONG.load(Ordering::Relaxed) { trace() } else { String::new() };
    write(state_dir, message, &format!("{}:{}", place.file(), place.line()), &trace);
}

pub fn log_panic(state_dir: &Path, panic: &PanicHookInfo) {
    let place = panic.location().map_or_else(String::new, |place| format!("{}:{}", place.file(), place.line()));
    write(state_dir, &format!("Panic: {}", panic.payload_as_str().unwrap_or("without words")), &place, &trace());
}

/// Lies there while the helper runs. If it is still there at the next start, the helper has ended without a word.
pub struct Running(PathBuf);

impl Running {
    pub fn file(state_dir: &Path) -> PathBuf {
        state_dir.join("plugin").join("running")
    }

    pub fn begin(state_dir: &Path) -> Running {
        let (file, now) = (Self::file(state_dir), time::now());
        let last = std::fs::read_to_string(&file).ok().and_then(|text| text.trim().parse::<Time>().ok());
        // Whoever turns the computer off ends everything.
        let was_on = |last: &Time| process::uptime().is_some_and(|on| *last > now - on);
        if let Some(last) = last.filter(was_on) {
            let why = "it was killed, or it had no memory or no room on the stack left, or you have signed out of the computer";
            write(state_dir, &format!("The helper ended without a word. Perhaps {why}. It had started at {}.", moment(last)), "the start after that", "");
        }
        let _ = std::fs::write(&file, now.to_string());
        Running(file)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Something that went wrong in the page, in its own words.
pub fn log_page(state_dir: &Path, said: &str) {
    write(state_dir, &format!("Page: {}", said.trim()), "the page", "");
}

/// The end of the file, for the page.
pub fn latest(state_dir: &Path) -> String {
    let all = std::fs::read(path(state_dir)).unwrap_or_default();
    String::from_utf8_lossy(newer(&all, 60_000)).into_owned()
}

/// Whole entries from the end that have at most so many bytes, or a part of the last one.
fn newer(all: &[u8], most: usize) -> &[u8] {
    let end = all.get(all.len().saturating_sub(most)..).unwrap_or_default();
    if end.len() == all.len() {
        return end;
    }
    let at = end.windows(HEAD.len() + 1).position(|part| part[0] == b'\n' && &part[1..] == HEAD.as_bytes()).map_or(0, |at| at + 1);
    end.get(at..).unwrap_or_default()
}

/// Only our own functions, if it knows their names.
fn trace() -> String {
    let all = Backtrace::force_capture().to_string();
    let mut frames: Vec<String> = Vec::new();
    for line in all.lines() {
        match line.trim_start().split_once(": ").filter(|(number, _)| number.parse::<u32>().is_ok()) {
            Some((_, name)) => frames.push(name.to_owned()),
            None => if let Some(frame) = frames.last_mut() { *frame += &format!("  {}", line.trim()) },
        }
    }
    let is_ours = |frame: &&String| ["claude_reporter", "classroom"].iter().any(|name| frame.contains(name)) && !frame.contains("failures::");
    let ours: Vec<&String> = frames.iter().filter(is_ours).collect();
    let shown = if ours.is_empty() { frames.iter().collect() } else { ours };
    shown.iter().take(MAX_FRAMES).fold(String::new(), |all, frame| all + "  " + frame + "\n")
}

fn write(state_dir: &Path, message: &str, place: &str, trace: &str) {
    if process::is_removed(state_dir) {
        return;
    }
    let path = path(state_dir);
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let message: String = message.chars().filter(|c| *c == '\n' || !c.is_control()).take(MAX_MESSAGE).collect();
    let what = format!("What: {}\n", message.replace('\n', "\n      "));
    let entry = again(&path, &what).unwrap_or_else(|| {
        let mut entry = format!("{HEAD}{}\n{what}Where: {place}\n", moment(time::now()));
        let args = std::env::args().skip(1).take(2).collect::<Vec<_>>().join(" ");
        let build = option_env!("CLASSROOM_BUILD").unwrap_or("of a developer");
        let _ = writeln!(entry, "Program: Claude Classroom {} (build {build}), {} {}, \"{args}\", process {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS,
            std::env::consts::ARCH, std::process::id());
        if let Ok(steps) = STEPS.try_lock() {
            if !steps.is_empty() {
                let steps: Vec<String> = steps.iter().map(|(at, name)| format!("{} {name}", moment(*at).get(11..).unwrap_or_default())).collect();
                let _ = writeln!(entry, "Before: {}", steps.join(", "));
            }
        }
        if !trace.is_empty() {
            let _ = write!(entry, "Traceback:\n{trace}");
        }
        entry + "\n"
    });
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX as u64) {
        let _ = std::fs::read(&path).and_then(|all| std::fs::write(&path, newer(&all, MAX / 2)));
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
        let _ = file.write_all(entry.as_bytes()); // There is nowhere left to report to.
    }
}

/// What to write if the last entry is the same one. None: it is another one, or long ago.
fn again(path: &Path, what: &str) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let about = file.metadata().ok()?;
    if about.modified().ok()?.elapsed().is_ok_and(|age| age > SAME) {
        return None;
    }
    file.seek(SeekFrom::Start(about.len().saturating_sub(2 * END as u64))).ok()?;
    let mut end = Vec::new();
    file.read_to_end(&mut end).ok()?;
    let end = String::from_utf8_lossy(&end);
    let last = end.get(end.rfind(&format!("\n{HEAD}")).map(|at| at + 1).or_else(|| end.starts_with(HEAD).then_some(0))?..)?;
    // Two that take turns must not fill the file either, so the ones before the last count too. Those need a word on which one it was.
    let which = if last.contains(what) { "" } else { what.lines().next().unwrap_or_default() };
    let is_full = last.len() > END;
    end.contains(what).then(|| if is_full { String::new() } else { format!("Again: {} {}\n", moment(time::now()), text::clean(which, 100)).replace(" \n", "\n") })
}

fn moment(at: Time) -> String {
    let t = time::utc(at);
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}Z", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// One panic can come from inside of another one's lock.
pub fn catch_panics(state_dir: PathBuf, then: impl Fn() + Send + Sync + 'static) {
    #[cfg(windows)]
    process::on_crash(|text| write(&crate::local_files::home().join(".claude-classroom"), &text, "outside of Rust", ""));
    static FIRST: Mutex<bool> = Mutex::new(true);
    std::panic::set_hook(Box::new(move |panic| {
        // Several threads at once: the first one is what matters, and the others wait until the process ends.
        let _first = FIRST.lock().unwrap_or_else(PoisonError::into_inner);
        log_panic(&state_dir, panic);
        then();
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn a_failure_says_what_where_and_how_it_came_there() {
        trace_all();
        let mut tries = 0;
        let (_temp, dir, line, text) = loop {
            let temp = TempDir::new();
            let dir = PathBuf::from(temp.path(""));
            step("act say");
            log(&dir, "plugin: no way\u{7} there");
            let line = line!() - 1;
            let text = latest(&dir);
            tries += 1;
            // Other tests take steps at the same time, and only the last ones are kept.
            if text.contains(" act say") || tries == 50 {
                break (temp, dir, line, text);
            }
        };
        assert!(path(&dir).ends_with("bin/failures.txt") && text.starts_with("=== 2"), "{text}");
        assert!(text.contains("\nWhat: plugin: no way there\n") && text.contains(&format!("failures.rs:{line}\n")), "{text}");
        assert!(text.contains(" act say") && text.contains("Traceback:\n  claude_reporter::"), "{text}");
        for _ in 0..3 {
            log(&dir, "plugin: no way there");
        }
        log_page(&dir, "TypeError: x\n at room.js:7");
        let text = latest(&dir);
        assert_eq!((2, 3), (text.matches(HEAD).count(), text.matches("\nAgain: ").count()), "{text}");
        assert!(text.contains("What: Page: TypeError: x\n       at room.js:7\n"));
        log(&dir, "plugin: no way there");
        assert!(latest(&dir).ends_with(" What: plugin: no way there\n") && latest(&dir).matches(HEAD).count() == 2, "{}", latest(&dir));
    }

    #[test]
    fn it_never_grows_for_ever_and_keeps_the_latest() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        for _ in 0..600 {
            log(&dir, "the same");
        }
        assert!(latest(&dir).len() < 2 * END);
        let old = "=== 2020-01-01 00:00:00Z\nWhat: old \u{e9}\n\n".repeat(MAX / 30);
        std::fs::write(path(&dir), old).unwrap();
        log(&dir, "new");
        let all = std::fs::read_to_string(path(&dir)).unwrap();
        assert!(all.len() < MAX * 2 / 3 && all.starts_with(HEAD) && all.contains("What: new\n"));
        assert!(latest(&dir).len() <= 60_000 && latest(&dir).starts_with(HEAD));
    }

    #[test]
    fn whoever_ends_without_a_word_is_told_at_the_next_start() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        std::fs::create_dir_all(dir.join("plugin")).unwrap();
        drop(Running::begin(&dir));
        drop(Running::begin(&dir));
        assert_eq!("", latest(&dir));
        std::mem::forget(Running::begin(&dir));
        drop(Running::begin(&dir));
        assert_eq!(1, latest(&dir).matches("ended without a word").count());
        // The computer was off meanwhile.
        std::fs::write(Running::file(&dir), "1000").unwrap();
        drop(Running::begin(&dir));
        assert!(!latest(&dir).contains("Again") && !Running::file(&dir).exists());
    }
}
