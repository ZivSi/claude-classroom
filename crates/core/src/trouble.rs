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
    /// In small letters. The first kind that fits counts.
    signs: &'static [&'static str],
    /// Goes on after "Seems to struggle".
    words: &'static str,
    /// What the person can do.
    help: &'static str,
    /// Claude cannot solve this alone, so already the first time counts.
    needs_person: bool,
    /// Also means something in the output of a command that went well, such as "git log | head".
    is_clear: bool,
}

const fn kind(name: &'static str, signs: &'static [&'static str], words: &'static str, help: &'static str) -> Kind {
    Kind { name, signs, words, help, needs_person: false, is_clear: false }
}

const KINDS: [Kind; 16] = [
    Kind { is_clear: true, ..kind("gitRepo", &["not a git repository"], "to find the git repository", "Tell it which folder the project is in.") },
    kind("conflict", &["conflict (", "fix conflicts", "unmerged files", "needs merge"], "with a merge conflict", "You may have to say which version is right.") ,
    kind("package", &["cannot find module", "no module named", "modulenotfounderror", "unresolved import", "could not resolve dependency"],
        "with a missing package", "It may have to be installed first."),
    kind("build", &["error[e", "could not compile", "error ts", "error cs", "syntaxerror", "syntax error", "build failed", "compilation failed", "fatal error:"],
        "to get the code to build", ""),
    kind("tests", &["test result: failed", "tests failed", "test failed", "failed tests", " failed, ", " failed in ", "failing", "assertionerror", "failures:"],
        "to get the tests to pass", ""),
    kind("push", &["failed to push", "[rejected]", "non-fast-forward"], "to push its work", "Somebody else may have pushed first."),
    Kind { needs_person: true, is_clear: true, ..kind("login", &["authentication failed", "permission denied (publickey", "invalid api key", "not logged in", "could not read username",
        "401 unauthorized", "bad credentials"], "to sign in somewhere", "You may have to sign in first.") },
    Kind { is_clear: true, ..kind("program", &["command not found", "is not recognized as", "executable file not found", "exit code 127"],
        "with a missing program", "Install it, or tell it what to use instead.") },
    Kind { needs_person: true, ..kind("refused", &["the user doesn't want to", "user rejected", "permission to use", "requires approval"],
        "with an action that is not allowed", "Tell it what to do instead.") },
    Kind { needs_person: true, is_clear: true, ..kind("disk", &["no space left on device", "not enough space on the disk"], "with a full disk", "Make some room on the disk.") },
    kind("port", &["address already in use", "eaddrinuse", "port is already allocated"], "with a port that is in use", "Another program may still be running."),
    kind("edit", &["string to replace not found", "file has not been read yet", "modified since read", "matches of the string to replace"], "to change a file", ""),
    kind("file", &["no such file or directory", "file does not exist", "cannot find the file", "cannot find the path", "cannot find path", "enoent"],
        "to find a file", "Tell it where the file is."),
    kind("access", &["permission denied", "access is denied", "access to the path", "eacces", "operation not permitted"], "with missing rights to a file or folder",
        "You may have to allow it."),
    kind("network", &["could not resolve host", "connection refused", "econnrefused", "enotfound", "network is unreachable", "connection reset", "connection timed out", "etimedout"],
        "to reach a server", "Check that the server is running and can be reached."),
    kind("time", &["command timed out", "timed out after"], "with a command that takes too long", ""),
];

/// So much of the start and of the end of an output is looked at.
const LOOKED_AT: usize = 4000;

impl Trouble {
    /// What the output of a failed step says. None if nothing went wrong: a search that finds nothing also counts as failed.
    pub fn of_failure(said: &str) -> Option<Trouble> {
        let first = said.trim();
        let rest = first.strip_prefix("Exit code ").map_or(first, |r| r.trim_start_matches(|c: char| c.is_ascii_digit()).trim());
        if rest.is_empty() && !first.starts_with("Exit code 127") {
            return None;
        }
        Some(Self::find(first, false).unwrap_or_default())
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
        let (kind, sign) = KINDS.iter().filter(|k| k.is_clear || !only_clear).find_map(|k| Some((k, k.signs.iter().find(|s| looked.contains(**s))?)))?;
        let about = if matches!(kind.name, "program" | "package") { name_beside(said, sign) } else { "" };
        Some(Trouble { kind: kind.name.into(), about: text::clean(about, 40) })
    }

    fn known(&self) -> Option<&'static Kind> {
        KINDS.iter().find(|k| k.name == self.kind)
    }

    /// Goes on after "Seems to struggle". `action`: what it did, for trouble without a name.
    pub(crate) fn words(&self, action: &str) -> String {
        let words = match self.known() {
            Some(known) => known.words.to_owned(),
            None if action.is_empty() => "with its last step".into(),
            None => return format!("with “{action}”"),
        };
        if self.about.is_empty() { words } else { format!("{words} ({})", self.about) }
    }

    pub(crate) fn help(&self) -> &'static str {
        self.known().map_or("", |k| k.help)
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
