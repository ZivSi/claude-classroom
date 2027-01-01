//! Recognises what went wrong in a step of Claude. Only looks for well-known words, and asks no service.

use crate::text;
use serde::{Deserialize, Serialize};

/// What went wrong in one step.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Trouble {
    /// One of the names below, or empty for anything else. A newer reporter can know more of them.
    pub kind: String,
    /// The program, package or file that it is about, or empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub about: String,
}

struct Kind {
    name: &'static str,
    /// What went wrong, in exactly three words: for the cross of one step.
    short: &'static str,
    /// In small letters. The first kind that fits counts.
    signs: &'static [&'static str],
    /// What is the matter, in a few words.
    head: &'static str,
    /// What the person can do, in a few words, or empty.
    help: &'static str,
    /// Claude cannot solve this alone, so already the first time counts.
    needs_person: bool,
    /// Also means something in the output of a command that went well, such as "git log | head".
    is_clear: bool,
}

const fn kind(name: &'static str, short: &'static str, signs: &'static [&'static str], head: &'static str, help: &'static str) -> Kind {
    Kind { name, short, signs, head, help, needs_person: false, is_clear: false }
}

const KINDS: [Kind; 18] = [
    Kind { is_clear: true, ..kind("gitRepo", "Git project missing", &["not a git repository"],
        "Can't find the git project", "Tell it which folder to use.") },
    kind("conflict", "Two versions clash", &["conflict (", "fix conflicts", "unmerged files", "needs merge"],
        "Two versions clash", "Tell it which one to keep."),
    kind("folder", "Project not found", &["could not find `cargo.toml`", "could not read package.json", "specify a project or solution file", "no makefile found", "cannot find main module", "go.mod file not found"],
        "Can't find the project", "Tell it which folder to use."),
    kind("package", "Package is missing", &["cannot find module", "no module named", "modulenotfounderror", "unresolved import", "could not resolve dependency"],
        "Missing a package", "Give it a copy, or name another."),
    kind("build", "The build failed", &["error[e", "could not compile", "error ts", "error cs", "syntaxerror", "syntax error", "build failed", "compilation failed", "fatal error:"],
        "The code doesn't build", ""),
    kind("tests", "The tests failed", &["test result: failed", "tests failed", "test failed", "failed tests", " failed, ", " failed in ", "failing", "--- fail: ", "assertionerror", "failures:"],
        "The tests fail", ""),
    kind("push", "The push failed", &["failed to push", "[rejected]", "non-fast-forward"],
        "Can't push its work", "Someone else may have pushed first."),
    Kind { needs_person: true, is_clear: true, ..kind("login", "Sign-in was refused", &["authentication failed", "permission denied (publickey", "invalid api key", "not logged in", "could not read username", "401 unauthorized", "bad credentials", "gh auth login"],
        "Can't sign in", "You may need to sign in.") },
    Kind { is_clear: true, ..kind("program", "Program is missing", &["command not found", "is not recognized as", "executable file not found", "exit code 127"],
        "Missing a program", "Install it, or suggest another.") },
    Kind { needs_person: true, ..kind("refused", "Step not allowed", &["the user doesn't want to", "user rejected", "permission to use", "requires approval"],
        "A step was not allowed", "Tell it what to do instead.") },
    Kind { needs_person: true, is_clear: true, ..kind("disk", "Disk is full", &["no space left on device", "not enough space on the disk"],
        "The disk is full", "Free up some space.") },
    kind("port", "Port already used", &["address already in use", "eaddrinuse", "port is already allocated"],
        "Its port is already in use", "Is another copy still running?"),
    kind("edit", "File change failed", &["string to replace not found", "file has not been read yet", "modified since read", "matches of the string to replace"],
        "Can't change a file", ""),
    kind("file", "File not found", &["no such file or directory", "file does not exist", "cannot find the file", "cannot find the path", "cannot find path", "enoent"],
        "Can't find a file", "Tell it where the file is."),
    kind("access", "Access was denied", &["permission denied", "access is denied", "access to the path", "eacces", "operation not permitted"],
        "No access to a file", "You may need to allow it."),
    kind("internet", "Server not found", &["could not resolve host", "enotfound", "network is unreachable", "name resolution", "eai_again"],
        "Can't reach a server", "It may need the internet."),
    kind("network", "Server not answering", &["connection refused", "econnrefused", "connection reset", "connection timed out", "etimedout"],
        "Can't reach a server", "Check that the server is running."),
    kind("time", "Took too long", &["command timed out", "timed out after"],
        "A command takes too long", ""),
];

/// Programs that only show something. What they print can be about anything.
pub(crate) const LOOKS: [&str; 12] = ["read", "grep", "glob", "find", "ls", "cat", "rg", "search", "head", "tail", "tree", "sed"];
/// Programs that say nothing about what a command was for.
pub(crate) const MINOR: [&str; 5] = ["cd", "sleep", "echo", "pwd", "mkdir"];
/// Their exit code only says that nothing was found, or that two things differ.
const SEARCHES: [&str; 10] = ["grep", "rg", "find", "diff", "cmp", "test", "[", "which", "where", "findstr"];
/// What a tool says while the person uses the screen themself.
const PAUSED: &str = "PAUSED: the user took control";

/// The programs of a command, such as "git status" and "head" in "git status · head".
pub(crate) fn parts(action: &str) -> impl Iterator<Item = &str> {
    action.split(" · ").filter(|part| !part.is_empty())
}

/// So long is what a step was, below what went wrong in it.
const STEP_LENGTH: usize = 40;

/// The start of some words, without what nobody can see.
pub(crate) fn few_words(words: &str) -> String {
    text::clean(&text::head(words, 200).chars().filter(|c| !text::is_unseen(*c)).collect::<String>(), STEP_LENGTH)
}

/// What a step was, from its action: "cargo test" for "cd · cargo test · tail". Empty if that says nothing.
pub(crate) fn step_in_short(action: &str) -> String {
    let all = || parts(action).filter(|part| !matches!(*part, "bash" | "powershell"));
    let weight = |part: &str| if MINOR.contains(&program(part)) { 0 } else if LOOKS.contains(&program(part)) { 1 } else { 2 };
    let most = all().map(weight).max().unwrap_or(0);
    few_words(&all().filter(|part| weight(part) == most).collect::<Vec<_>>().join(" · "))
}

pub(crate) fn program(part: &str) -> &str {
    part.split(' ').next().unwrap_or_default()
}

/// It tests, and nothing in it signs in anywhere. In "cargo test && git push", the push can be what was refused.
fn only_tests(action: &str) -> bool {
    const SIGN_IN: [&str; 13] = ["git", "gh", "glab", "docker", "podman", "aws", "az", "gcloud", "kubectl", "ssh", "scp", "curl", "wget"];
    crate::is_test(action) && !parts(action).any(|part| SIGN_IN.contains(&program(part)) || part.ends_with(" publish") || part.ends_with(" login"))
}

fn is_search(part: &str) -> bool {
    SEARCHES.contains(&program(part)) || matches!(part, "git diff" | "git grep")
}

fn only_shows(part: &str) -> bool {
    is_search(part) || matches!(part, "cut" | "awk" | "wc" | "sort" | "tr" | "uniq") || LOOKS.contains(&program(part)) || MINOR.contains(&program(part))
}

/// The program in "grep: a.rs: No such file or directory" and "/usr/bin/bash: line 1: ...". None for what it shows, such as "a.rs:12: ...".
fn speaker(line: &str) -> Option<&str> {
    let name = line.split_once(':')?.0.trim_end();
    let name = name.strip_prefix("/usr/bin/").unwrap_or(name);
    (!name.is_empty() && name.len() < 40 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then_some(name)
}

/// What a step was for says what went wrong in it, if its output does not.
fn kind_of(action: &str) -> &'static str {
    let has = |words: &[&str]| parts(action).any(|part| part.split([' ', ':']).any(|word| words.contains(&word)));
    if has(&["edit", "write", "multiedit", "notebookedit"]) {
        "edit"
    } else if crate::is_test(action) {
        "tests"
    } else if has(&["build", "check", "tsc", "make", "clippy", "compile"]) {
        "build"
    } else if parts(action).any(|part| part.starts_with("git push")) {
        "push"
    } else {
        ""
    }
}

/// "1 failed, 5 passed" is about tests, but not "request to https://x failed, reason: ...".
fn is_in(looked: &str, sign: &str) -> bool {
    if sign.starts_with(" failed") {
        looked.match_indices(sign).any(|(at, _)| looked[..at].ends_with(|c: char| c.is_ascii_digit()))
    } else {
        looked.contains(sign)
    }
}

/// So much of the start and of the end of an output is looked at.
const LOOKED_AT: usize = 4000;

impl Trouble {
    /// What the output of a failed step says. None if nothing went wrong: a search that finds nothing also counts as failed.
    pub fn of_failure(said: &str) -> Option<Trouble> {
        let first = said.trim();
        if first.starts_with(PAUSED) {
            return None;
        }
        let rest = first.strip_prefix("Exit code ").map_or(first, |r| r.trim_start_matches(|c: char| c.is_ascii_digit()).trim());
        if rest.is_empty() && !first.starts_with("Exit code 127") {
            return None;
        }
        Some(Self::find(first, false).unwrap_or_default())
    }

    /// The same, for a step whose name is known: "cargo test" that fails without a word is trouble, "grep" is not.
    pub fn of_failed_step(action: &str, said: &str) -> Option<Trouble> {
        if Self::found_nothing(action, said.trim()) {
            return None;
        }
        // Whatever it says: that file was not changed.
        let is_silent = kind_of(action) == "edit" || !said.trim().is_empty() && !said.trim().starts_with(PAUSED) && !parts(action).any(is_search);
        let mut trouble = Self::of_failure(said).or_else(|| is_silent.then(Trouble::default))?;
        // "got 401 Unauthorized, want 200": the test is about it.
        if trouble.kind.is_empty() || trouble.kind == "login" && only_tests(action) {
            trouble.kind = kind_of(action).into();
        }
        Some(trouble)
    }

    /// A search at the end that found nothing gives the whole command its exit code. What went wrong before it still counts: after "npm run lint &&", the
    /// search may never have run. So everything before it must only show something, or say that it went well.
    fn found_nothing(action: &str, said: &str) -> bool {
        let Some((code, rest)) = said.strip_prefix("Exit code ").map(|r| r.split_once('\n').unwrap_or((r, ""))) else { return false };
        // The code of "which" is how many it has not found.
        let missing = rest.lines().filter(|line| line.starts_with("which: no ")).count();
        if missing > 0 && code.trim().parse() == Ok(missing) {
            return Self::find(rest, false).is_none();
        }
        if code.trim() != "1" {
            return false;
        }
        if !action.is_empty() && parts(action).all(only_shows) {
            // It shows lines about anything, so only what a program says itself counts. After three names, others can have run.
            let own: Vec<(&str, &str)> = rest.lines().filter_map(|line| Some((speaker(line)?, line))).collect();
            let complains = |name: &str| name.ends_with("sh") || parts(action).any(|part| program(part) == name) || ["error", "exception", "fatal"].iter().any(|sign| name.to_lowercase().ends_with(sign));
            return !rest.contains("Traceback (most recent") && !own.iter().any(|(name, _)| complains(name))
                && Self::find(&own.iter().map(|(_, line)| *line).collect::<Vec<_>>().join("\n"), false).is_none();
        }
        let small = rest.to_lowercase();
        let went_well = |part: &str| only_shows(part) || matches!(part, "npm ci" | "npm install") && small.lines().any(|line| line.starts_with("added "));
        parts(action).last().is_some_and(|part| is_search(part) || part == "ls") && parts(action).all(went_well)
            && !["error", "exception", "traceback", "fatal", "panicked"].iter().any(|sign| small.contains(sign)) && Self::find(rest, false).is_none()
    }

    /// Of a step that failed, as T3 Code of another computer tells it: without its output. What only shows something can show an error of somebody else.
    pub fn of_marked_step(action: &str) -> Option<Trouble> {
        let tells = |part: &str| ![&LOOKS[..], &MINOR[..], &SEARCHES[..]].iter().any(|names| names.contains(&program(part)));
        parts(action).any(tells).then(|| Trouble { kind: kind_of(action).into(), ..Default::default() })
    }

    /// What a step shows that went well. The answers of a web page, or the lines of a file, are not about the step.
    pub fn of_good_step(action: &str, said: &str) -> Option<Trouble> {
        let tells = |part: &str| ![&LOOKS[..], &MINOR[..], &["curl", "wget"]].iter().any(|names| names.contains(&program(part)));
        // Tests that passed can have any name.
        let fits = |trouble: &Trouble| trouble.kind != "login" || !only_tests(action);
        if parts(action).any(tells) { Self::of_success(said).filter(fits) } else { None }
    }

    /// What the output of a step that went well still shows.
    pub fn of_success(said: &str) -> Option<Trouble> {
        Self::find(said, true)
    }

    fn find(said: &str, only_clear: bool) -> Option<Trouble> {
        let mut looked = text::head(said, LOOKED_AT).to_lowercase();
        if looked.len() < said.len() {
            let from = (said.len().saturating_sub(LOOKED_AT)..said.len()).find(|at| said.is_char_boundary(*at))?;
            looked.push('\n');
            looked += &said.get(from..)?.to_lowercase();
        }
        let (kind, sign) = KINDS.iter().filter(|k| k.is_clear || !only_clear).find_map(|k| Some((k, k.signs.iter().find(|s| is_in(&looked, s))?)))?;
        let about = if matches!(kind.name, "program" | "package") { name_beside(said, sign) } else { "" };
        // "unresolved import `crate::net`" is a mistake in its own code.
        if ["crate::", "self::", "super::"].iter().any(|own| about.starts_with(own)) {
            return Some(Trouble { kind: "build".into(), ..Default::default() });
        }
        Some(Trouble { kind: kind.name.into(), about: text::clean(about, 40) })
    }

    fn known(&self) -> Option<&'static Kind> {
        KINDS.iter().find(|k| k.name == self.kind)
    }

    /// What is the matter: "Missing a program: jq".
    pub fn head(&self) -> String {
        let head = self.known().map_or("The same step keeps failing", |k| k.head);
        if self.about.is_empty() { head.to_owned() } else { format!("{head}: {}", text::clean(&self.about, 16)) }
    }

    /// The same for one step, in exactly three words.
    pub(crate) fn in_short(kind: &str) -> &'static str {
        KINDS.iter().find(|k| k.name == kind).map_or("This step failed", |k| k.short)
    }

    pub(crate) fn help(&self) -> &'static str {
        self.known().map_or("", |k| k.help)
    }

    /// So often it has to go wrong before it is worth a word. Tests and builds fail all the time while somebody works on them.
    pub(crate) fn patience(&self) -> u32 {
        match &*self.kind {
            _ if self.needs_person() => 1,
            "gitRepo" | "folder" | "time" => 2,
            "tests" | "build" => 4,
            _ => 3,
        }
    }

    /// Whoever stops with this has not reached the end.
    pub(crate) fn is_lasting(&self) -> bool {
        matches!(&*self.kind, "tests" | "build" | "push" | "conflict" | "login")
    }

    pub(crate) fn needs_person(&self) -> bool {
        self.known().is_some_and(|k| k.needs_person)
    }
}

/// The name in "bash: jq: command not found", "command not found: jq", "'jq' is not recognized as" or "No module named 'yaml'".
fn name_beside<'a>(said: &'a str, sign: &str) -> &'a str {
    let is_quote = |c: char| matches!(c, '\'' | '"' | '`');
    let is_name = |name: &str| !name.is_empty() && name.len() <= 60 && !name.contains(char::is_whitespace);
    // Small letters can take another number of bytes, so the place is looked for in the text itself.
    let find = |line: &'a str| {
        let at = (0..line.len()).find(|at| line.get(*at..at + sign.len()).is_some_and(|part| part.eq_ignore_ascii_case(sign)))?;
        Some((line.get(..at)?, line.get(at + sign.len()..)?))
    };
    let Some((before, after)) = said.lines().take(200).filter(|l| l.len() < 500).find_map(find) else { return "" };
    let quoted = |part: &'a str| part.split(is_quote).nth(1).filter(|n| is_name(n));
    let follows = after.trim_start_matches([':', ' ']).trim();
    let ahead = before.trim_end_matches([':', ' ']).rsplit([':', ' ']).next().map(|n| n.trim_matches(is_quote)).unwrap_or_default();
    let found = if sign == "is not recognized as" || sign == "command not found" && after.trim().is_empty() {
        Some(ahead)
    } else {
        quoted(after).or(Some(follows))
    };
    found.filter(|n| is_name(n)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_cross_says_has_exactly_three_words() {
        for kind in KINDS.iter().map(|k| k.name).chain(["", "something new"]) {
            let short = Trouble::in_short(kind);
            assert_eq!(3, short.split(' ').filter(|word| !word.is_empty()).count(), "{kind}: {short}");
        }
        assert_eq!("The tests failed", Trouble::in_short("tests"));
    }

    #[test]
    fn a_step_is_told_in_a_few_words() {
        for (action, words) in [("cd · cargo test · tail", "cargo test"), ("cd · grep · head", "grep · head"), ("cd", "cd"), ("edit a.rs", "edit a.rs"), ("npm ci · npm test:unit", "npm ci · npm test:unit"),
            ("bash", ""), ("", ""), (" · ", ""), ("git\u{202E} \u{200B}push\n", "git push")] {
            assert_eq!(words, step_in_short(action), "{action:?}");
        }
        for text in ["ß", "\u{1F600}", "a ", "\u{200B}"] {
            assert!(text::len(&few_words(&text.repeat(5000))) <= STEP_LENGTH);
        }
    }
}
