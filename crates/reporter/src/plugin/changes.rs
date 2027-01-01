//! What is changed in one file and not committed yet: git is asked when somebody clicks that file on a card. Nothing of it is kept.

use crate::restart::{end_all, quiet};
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

/// A page cannot show more anyway.
const MOST: usize = 200_000;
const MOST_LINES: usize = 3000;
const PATIENCE: Duration = Duration::from_secs(5);

const NO_GIT: &str = "There is no Git here that could tell what was changed.";
const SILENT: &str = "Git gave no answer. Go back and try again.";
const NOTHING: &str = "Nothing to show. It is committed already, or Git ignores this file.";

/// The lines of the change, each with its sign: " ", "-" or "+", and "@@" before each place. `file` comes from the session and never from the page.
pub fn of_file(folder: &str, file: &str) -> Result<String, &'static str> {
    let whole = Path::new(folder).join(file);
    let name = whole.file_name().and_then(|n| n.to_str()).ok_or(NOTHING)?;
    // It can belong to another project than the session. Without its folder, it is gone together with that.
    let place = whole.parent().filter(|p| p.is_absolute() && p.is_dir()).ok_or(NOTHING)?;
    let only = format!(":(literal){name}");
    if git(place, &["rev-parse", "--is-inside-work-tree"]).is_none_or(|said| said.words.trim() != "true") {
        return Err(NO_GIT);
    }
    let answer = |words: &[&str]| git(place, words).filter(|said| said.is_fine).ok_or(SILENT);
    let new = answer(&["ls-files", "--others", "--exclude-standard", "--", &only])?.words;
    let mut is_cut = false;
    let words = if new.trim().is_empty() {
        // Before the first commit there is no HEAD, and then everything that is added counts as new.
        let from = if git(place, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok_or(SILENT)?.is_fine { "HEAD" } else { "--cached" };
        let calm = no_filters(place)?;
        let mut words: Vec<&str> = calm.iter().flat_map(|set| ["-c", set]).collect();
        words.extend(["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--ignore-submodules=all", from, "--", &only]);
        let said = answer(&words)?;
        is_cut = said.is_cut;
        let all = said.words;
        // Above the first place stand only the names of the file.
        all.find("\n@@ ").and_then(|at| all.get(at + 1..)).map_or_else(|| if all.contains("\nBinary files ") { "@@ It is no text.".to_owned() } else { String::new() }, str::to_owned)
    } else {
        let mut bytes = Vec::new();
        // Git names no links, pipes or devices as files that can be read like this.
        let is_file = whole.symlink_metadata().is_ok_and(|m| m.is_file());
        std::fs::File::open(&whole).ok().filter(|_| is_file).ok_or(NOTHING)?.take(MOST as u64).read_to_end(&mut bytes).map_err(|_| NOTHING)?;
        is_cut = bytes.len() >= MOST;
        if bytes.contains(&0) { "@@ It is no text.".to_owned() } else { String::from_utf8_lossy(&bytes).lines().fold("@@ A new file".to_owned(), |all, line| all + "\n+" + line) }
    };
    if words.is_empty() {
        return Err(NOTHING);
    }
    let end = words.match_indices('\n').nth(MOST_LINES).map(|(at, _)| at);
    let mut all: String = words.get(..end.unwrap_or(words.len())).unwrap_or_default().chars().map(seen).collect();
    if is_cut || end.is_some() {
        all += "\n@@ There is more. Open the file to see all of it.";
    }
    Ok(all)
}

/// Git starts the filters of a project to compare a file, and those can be any program. What switches them all off, for "-c".
fn no_filters(place: &Path) -> Result<Vec<String>, &'static str> {
    // It answers with an error if there is none.
    let names = git(place, &["config", "--name-only", "-z", "--get-regexp", r"^filter\."]).filter(|said| !said.is_cut).ok_or(SILENT)?.words;
    names.split('\0').filter(|name| !name.is_empty()).map(|name| {
        // The value would begin after the first "=", also inside of a name.
        let (own, last) = name.rsplit_once('.').filter(|_| !name.contains(['=', '\n', '\u{FFFD}'])).ok_or(SILENT)?;
        Ok(format!("{own}.{last}={}", if last.eq_ignore_ascii_case("required") { "false" } else { "" }))
    }).collect()
}

struct Said {
    is_fine: bool,
    words: String,
    /// There was more.
    is_cut: bool,
}

/// Signs that turn the order of the letters around could show something else than what stands there.
fn seen(c: char) -> char {
    if matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}') { '\u{FFFD}' } else { c }
}

/// Only reads. None: there is no git, or it takes too long.
fn git(place: &Path, words: &[&str]) -> Option<Said> {
    let mut command = quiet(Path::new("git"));
    // Nothing of the project is started, and nobody who works there has to wait for a lock.
    command.arg("--no-pager").args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"]).arg("-C").arg(place).args(words).env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0");
    // In a clone without all old files, it would fetch them: nothing here goes to the internet, and an address can be a program.
    command.env("GIT_ALLOW_PROTOCOL", "").env("GIT_NO_LAZY_FETCH", "1");
    // `quiet` adds the folder of the program, and that would be wherever we are.
    command.env("PATH", std::env::var_os("PATH").unwrap_or_default());
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_EXTERNAL_DIFF"] {
        command.env_remove(name);
    }
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    let (tell, told) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let is_read = out.take(MOST as u64).read_to_end(&mut bytes).is_ok();
        let _ = tell.send(is_read.then_some(bytes));
    });
    let Ok(Some(bytes)) = told.recv_timeout(PATIENCE) else {
        end_all(&mut child);
        let _ = child.wait();
        return None;
    };
    // It would wait for ever to tell the rest.
    let is_cut = bytes.len() >= MOST;
    if is_cut {
        end_all(&mut child);
    }
    let is_fine = child.wait().is_ok_and(|s| s.success()) || is_cut;
    Some(Said { is_fine, words: String::from_utf8_lossy(&bytes).into_owned(), is_cut })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn what_is_not_committed_is_shown_with_its_signs() {
        let temp = TempDir::new();
        let here = temp.path("");
        let run = |words: &[&str]| assert!(git(Path::new(&here), words).unwrap().is_fine, "{words:?}");
        let write = |name: &str, text: &str| std::fs::write(temp.path(name), text).unwrap();
        write("a.rs", "one\ntwo\n");
        assert_eq!(Err(NO_GIT), of_file(&here, "a.rs"));
        run(&["init", "-q"]);
        assert_eq!(Ok("@@ A new file\n+one\n+two".to_owned()), of_file(&here, "a.rs"));
        run(&["add", "a.rs"]);
        assert!(of_file(&here, "a.rs").unwrap().ends_with("+one\n+two\n"), "before the first commit");
        run(&["-c", "user.name=a", "-c", "user.email=a@b.c", "commit", "-qm", "x"]);
        assert_eq!(Err(NOTHING), of_file(&here, "a.rs"));
        write("a.rs", "one\n<b>2</b>\u{202E}\n");
        assert_eq!(Ok("@@ -1,2 +1,2 @@\n one\n-two\n+<b>2</b>\u{FFFD}\n".to_owned()), of_file(&here, "a.rs"));
        assert!(of_file("/", &temp.path("a.rs")).is_ok(), "a whole path");
        // A name is only ever a name, and what git ignores can be a secret.
        write(".gitignore", ".env\n");
        write(".env", "KEY=1");
        write("*.rs", "star");
        for (name, says) in [("*.rs", Ok("@@ A new file\n+star".to_owned())), (".env", Err(NOTHING)), ("none/b.rs", Err(NOTHING)), ("--output=x", Err(NOTHING)), ("..", Err(NOTHING))] {
            assert_eq!(says, of_file(&here, name), "{name}");
        }
        assert!(of_file(&here, "").is_err() && of_file("", "a.rs").is_err());
        std::fs::remove_file(temp.path("a.rs")).unwrap();
        assert_eq!(Ok("@@ -1,2 +0,0 @@\n-one\n-two\n".to_owned()), of_file(&here, "a.rs"));
        // Nothing that the project brings along is started.
        run(&["config", "diff.external", "touch bad"]);
        run(&["config", "core.fsmonitor", "touch bad"]);
        for (name, value) in [("filter.x.y.clean", "touch bad; cat"), ("filter.x.y.smudge", "touch bad; cat"), ("filter.x.y.required", "true"), ("filter.p.process", "touch bad")] {
            run(&["config", name, value]);
        }
        write(".gitattributes", "a.rs filter=x.y\nc.rs filter=p\n");
        write("a.rs", "three\n");
        assert_eq!(Ok("@@ -1,2 +1 @@\n-one\n-two\n+three\n".to_owned()), of_file(&here, "a.rs"));
        // A long one says so.
        write("long.rs", &"x\n".repeat(MOST_LINES + 9));
        let long = of_file(&here, "long.rs").unwrap();
        assert!(long.ends_with("\n+x\n@@ There is more. Open the file to see all of it.") && long.lines().count() == MOST_LINES + 2, "{}", long.lines().count());
        write("b.bin", "\0\0");
        assert_eq!(Ok("@@ It is no text.".to_owned()), of_file(&here, "b.bin"));
        assert!(of_file(&here, "a.rs").is_ok() && !Path::new(&temp.path("bad")).exists());
    }
}
