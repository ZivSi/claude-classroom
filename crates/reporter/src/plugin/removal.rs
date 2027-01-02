//! What goes when the plugin goes. Only files that we make ourselves, by their names: anything else stays, and so does its folder.

use super::room::COPY;
use super::settings::folder;
use crate::reporter_config::ReporterConfig;
use crate::{hook_installer, process};
use serde::Deserialize;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

/// Whether hooks still run the program, for example because the app was connected after the plugin. `known`: config folders to look at,
/// besides those that a session on this computer had, and those that have a usual name. When in doubt, it is still used.
pub fn is_program_used(state_dir: &Path, home: &Path, known: &[String]) -> bool {
    // Beside the folders there is a file with such a name, .claude.json.
    let is_used = |dir: &str| Path::new(dir).is_dir() && (ReporterConfig::path_in(dir).exists() || hook_installer::is_installed(dir));
    let usual = names_in(home).into_iter().filter(|name| name.starts_with(".claude")).map(|name| home.join(name).to_string_lossy().into_owned());
    known.iter().cloned().chain(usual).chain(dirs_of_sessions(state_dir)).any(|dir| is_used(&dir))
}

fn dirs_of_sessions(state_dir: &Path) -> Vec<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Noted {
        config_dir: String,
    }
    let sessions = state_dir.join("sessions");
    let files = names_in(&sessions).into_iter().map(|name| sessions.join(name)).flat_map(|computer| names_in(&computer).into_iter().map(move |name| computer.join(name)));
    let mut dirs: Vec<_> = files.filter_map(|file| serde_json::from_slice::<Noted>(&std::fs::read(file).ok()?).ok()).map(|noted| noted.config_dir).filter(|dir| !dir.is_empty()).collect();
    dirs.sort_unstable();
    dirs.dedup();
    dirs
}

/// The helper's own folder, with its settings and what it knew about the sessions.
pub fn remove_helper_files(state_dir: &Path) {
    clear(&folder(state_dir), |name| matches!(name, "settings.json" | "helper.lock" | "sessions.json" | "sessions.json.damaged" | COPY | "theme" |
        "timeline.json" | "day.json" | "notes.json" | "no-notes" | "no-suggestions" | "monitoring" | "productive" | "knows-sofa" | "unfinished" | "running" |
        "computers.json" | "no-start" | "serious" | "no-sofa" | "teacher-checks" | "changed-files" | super::way::SWITCH | super::way::FILE | super::way::DAMAGED | super::agenda::FILE | super::agenda::BEFORE | super::agenda::WAITING));
}

/// An installation that failed leaves only the reason.
pub fn remove_lone_log(state_dir: &Path) {
    if let Some(bin) = process::program_in(state_dir).parent().filter(|bin| names_in(bin) == [crate::failures::FILE]) {
        clear(bin, |name| name == crate::failures::FILE);
        let _ = std::fs::remove_dir(state_dir); // Only if it is empty.
    }
}

/// The program, and what its hooks noted. Only if nothing uses it any more.
pub fn remove_program(state_dir: &Path) {
    let file = process::program_in(state_dir);
    // The helper that has just let go of its lock can still be there for a moment. Windows never deletes the program that runs this.
    for _ in 0..10 {
        if std::fs::remove_file(&file).is_ok() || !file.exists() {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    if let (Some(bin), Some(program)) = (file.parent(), file.file_name()) {
        let program = program.to_string_lossy();
        // Also what earlier updates left behind: claude-reporter.exe.123.old
        clear(bin, |name| name.strip_prefix(&*program).is_some_and(|end| end.is_empty() || end == ".new" || end.ends_with(".old")) || name == crate::failures::FILE);
    }
    let sessions = state_dir.join("sessions");
    for computer in names_in(&sessions) {
        let computer = sessions.join(computer);
        let is_note = |name: &str| name.strip_suffix(".json").is_some_and(|id| is_hex(id, 24));
        // Also what Claude Code said when a session was started again.
        let is_log = |name: &str| name == "last-start.log" || name.strip_suffix(".log").is_some_and(|id| is_hex(id, 24));
        for more in ["threads", "known"] {
            clear(&computer.join(more), |name| is_note(name) || is_log(name));
        }
        let is_turn = |name: &str| name.strip_prefix("turn-").and_then(|n| n.strip_suffix(".lock")).is_some_and(|n| is_hex(n, 1));
        clear(&computer, |name| is_note(name) || is_turn(name) || matches!(name, "watcher.lock"));
    }
    let _ = std::fs::remove_dir(&sessions);
    clear(state_dir, |name| {
        // "no-tips" was one for all apps.
        let of_an_app = ["offline-", "address-", crate::NO_TIPS].iter().any(|kind| name.strip_prefix(kind).is_some_and(|id| is_hex(id, 8)));
        of_an_app || matches!(name, "install.lock" | "reporter.log" | "no-tips")
    });
}

/// Windows keeps the lock of an installation as long as somebody holds it. So this comes after everything else, and only if nothing else is left.
pub fn remove_last(state_dir: &Path) {
    if names_in(state_dir) == ["install.lock"] {
        clear(state_dir, |name| name == "install.lock");
    }
}

fn is_hex(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn names_in(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|f| f.file_name().into_string().ok()).collect()
}

/// Removes our files from a folder, never a folder in it, and then the folder itself if nothing is left.
fn clear(folder: &Path, is_ours: impl Fn(&str) -> bool) {
    for name in names_in(folder) {
        // A crash can leave a file behind that was not complete yet: name.123.classroom-tmp
        let whole = name.strip_suffix(".classroom-tmp").and_then(|n| n.rsplit_once('.')).map_or(&*name, |n| n.0);
        if is_ours(whole) {
            let _ = std::fs::remove_file(folder.join(&name)); // Fails for a folder.
        }
    }
    let _ = std::fs::remove_dir(folder); // Fails if something is in it.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::path::PathBuf;

    fn fill(dir: &Path, files: &[&str]) {
        for file in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "{}").unwrap();
        }
    }

    #[test]
    fn everything_of_ours_goes_and_nothing_else() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path("state"));
        let program = process::program_in(&dir).file_name().unwrap().to_string_lossy().into_owned();
        let id = "0123456789ABCDEF01234567";
        let ours = [
            format!("bin/{program}"),
            format!("bin/{program}.123.old"),
            "bin/failures.txt".into(),
            format!("sessions/pc/{id}.json"),
            format!("sessions/pc/{id}.json.77.classroom-tmp"),
            format!("sessions/pc/threads/{id}.json"),
            format!("sessions/pc/known/{id}.json"),
            format!("sessions/pc/known/{id}.log"),
        ];
        let ours: Vec<&str> = ours.iter().map(String::as_str).collect();
        let more = ["sessions/pc/turn-A.lock", "sessions/pc/watcher.lock", "sessions/pc/known/last-start.log", "install.lock", "reporter.log", "no-tips",
            "no-tips-0A1B2C3D", "address-0A1B2C3D", "offline-0A1B2C3D", "plugin/settings.json", "plugin/theme", "plugin/timeline.json", "plugin/day.json", "plugin/notes.json", "plugin/no-notes",
            "plugin/monitoring", "plugin/no-suggestions", "plugin/productive", "plugin/knows-sofa", "plugin/computers.json", "plugin/no-start", "plugin/serious", "plugin/no-sofa", "plugin/teacher-checks", "plugin/changed-files", "plugin/way", "plugin/way.json", "plugin/way.json.damaged", "plugin/agenda.md", "plugin/agenda.before.md", "plugin/agenda.json", "plugin/way.json.77.classroom-tmp", "plugin/running", "plugin/sessions.json.damaged", "plugin/sessions.json.before"];
        fill(&dir, &ours);
        fill(&dir, &more);
        remove_helper_files(&dir);
        remove_program(&dir);
        assert!(!dir.exists());

        let foreign = ["notes.txt", "bin/other", "bin/claude-reporter-notes", "sessions/pc/diary.json", "sessions/mine.txt", "plugin/photo.png", "offline-holiday", "reporter.log.d/x", "photos/a.jpg"];
        fill(&dir, &ours);
        fill(&dir, &more);
        fill(&dir, &foreign);
        remove_helper_files(&dir);
        remove_program(&dir);
        assert!(foreign.iter().all(|f| dir.join(f).exists()));
        assert!(ours.iter().chain(&more).all(|f| !dir.join(f).exists()));
    }

    #[test]
    fn the_program_is_used_as_long_as_any_hook_runs_it() {
        let temp = TempDir::new();
        let (home, state, elsewhere) = (PathBuf::from(temp.path("")), PathBuf::from(temp.path(".claude-classroom")), temp.path("elsewhere"));
        let is_used = |known: &[String]| is_program_used(&state, &home, known);
        fill(&home, &[".claude/settings.json", ".claude.json", "elsewhere/settings.json"]);
        assert!(!is_used(std::slice::from_ref(&elsewhere)));
        hook_installer::install(&elsewhere, "/x/claude-reporter", false).unwrap();
        assert!(is_used(std::slice::from_ref(&elsewhere)) && !is_used(&[]));
        fill(&state, &["sessions/pc/bad.json"]);
        std::fs::write(state.join("sessions/pc/a.json"), format!(r#"{{"configDir":{elsewhere:?}}}"#)).unwrap();
        assert!(is_used(&[]), "a session had it");
        hook_installer::uninstall(&elsewhere).unwrap();
        assert!(!is_used(&[]));
        // With a folder of its own name, and settings that nobody can read.
        fill(&home, &[".claude-work/settings.json"]);
        assert!(!is_used(&[]));
        std::fs::write(home.join(".claude-work/settings.json"), "{ /x/claude-reporter").unwrap();
        assert!(is_used(&[]));
    }
}
