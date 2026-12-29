//! Makes the few words for a robot's speech bubble, such as "cd · find" or "edit Board.cs".

use crate::json::Json;
use classroom_core::{is_test, test_word};

/// Programs whose next word says what they do: "git push" tells more than "git".
const WITH_SUBCOMMAND: [&str; 16] =
    ["git", "gh", "dotnet", "npm", "pnpm", "yarn", "cargo", "go", "docker", "kubectl", "pip", "uv", "apt", "apt-get", "brew", "winget"];
/// Words in front of the program that matters.
const PREFIXES: [&str; 13] = ["sudo", "time", "nohup", "env", "exec", "command", "then", "do", "else", "if", "while", "!", "&"];
const IGNORED: [&str; 10] = ["fi", "done", "esac", "for", "case", "true", "false", ":", "{", "}"];

pub fn name_for(tool: &str, hook: &Json, include_text: bool) -> String {
    let input = if include_text { hook.get("tool_input").filter(|i| i.is_object()) } else { None };
    if tool == "Bash" || tool == "PowerShell" {
        let names = input.and_then(|i| i.text("command")).map(|c| from_command(&c)).unwrap_or_default();
        return if names.is_empty() { tool.to_lowercase() } else { names };
    }
    let file = input.and_then(|i| i.text("file_path")).map(|p| format!(" {}", file_name(&p))).unwrap_or_default();
    match tool {
        "Read" | "Edit" | "Write" => tool.to_lowercase() + &file,
        "Glob" => "find files".into(),
        "WebFetch" => "read web page".into(),
        "WebSearch" => "search web".into(),
        "Task" | "Agent" => "start agent".into(),
        "AskUserQuestion" => "question".into(),
        "ExitPlanMode" => "plan".into(),
        _ => tool.rfind("__").map_or(tool, |i| &tool[i + 2..]).to_lowercase(),
    }
}

/// What comes after the last slash of either kind.
pub fn file_name(path: &str) -> &str {
    path.rfind(['/', '\\']).map_or(path, |i| &path[i + 1..])
}

/// Program names only, never their arguments, except for the word that says that a test runs. At most three.
pub fn from_command(command: &str) -> String {
    let mut names: Vec<String> = Vec::new();
    split(command, |parts, _| {
        if let Some(name) = program(parts) {
            if names.contains(&name) {
                return true;
            }
            if names.len() < 3 {
                names.push(name);
            } else if is_test(&name) && !names.iter().any(|n| is_test(n)) {
                // After "cd", "npm ci" and "npm run build", the test is what matters.
                names[2] = name;
            }
        }
        names.len() < 3 || !names.iter().any(|n| is_test(n))
    });
    names.join(" · ")
}

pub(crate) fn program(parts: &[String]) -> Option<String> {
    let words: Vec<&str> = parts.iter().map(|w| w.trim_start_matches(QUOTED)).collect();
    let i = place(&words)?;
    let word = words[i];
    if IGNORED.contains(&word) {
        return None;
    }
    // Text in quotes is data, as in 'secret' | Set-Content, unless it is the path of a program.
    let is_path = word.starts_with(['/', '~', '.']) || (word.chars().count() > 2 && word.chars().nth(1) == Some(':'));
    if parts[i].starts_with(QUOTED) && !is_path {
        return None;
    }
    let mut name = file_name(word);
    if let Some(end) = name.len().checked_sub(4).filter(|end| name.get(*end..).is_some_and(|e| e.eq_ignore_ascii_case(".exe"))) {
        name = &name[..end];
    }
    let first = name.chars().next()?;
    if name.encode_utf16().count() > 40 || name.chars().any(char::is_whitespace) || !(first.is_alphanumeric() || first == '.' || first == '_') {
        return None;
    }
    // What says that it runs tests is worth more than the word after the program: "npm test:unit" for "npm run test:unit".
    let plain = parts.iter().skip(i + 1).map(|w| &**w).take_while(|w| !w.starts_with(QUOTED));
    if let Some(word) = test_word(name, plain).filter(|w| *w != name && w.len() <= 40 && w.chars().all(|c| c.is_alphanumeric() || "-_:.".contains(c))) {
        return Some(format!("{name} {word}"));
    }
    if WITH_SUBCOMMAND.contains(&name) {
        if let (Some(next), Some(part)) = (words.get(i + 1), parts.get(i + 1)) {
            if (1..=20).contains(&next.len()) && !part.starts_with(QUOTED) && !next.starts_with('-') && next.bytes().all(|c| c.is_ascii_lowercase() || c == b'-') {
                return Some(format!("{name} {next}"));
            }
        }
    }
    Some(name.into())
}

/// Where the program stands, after "NAME=value", which can also hold secrets, and words such as "sudo".
pub(crate) fn place(words: &[&str]) -> Option<usize> {
    let i = words.iter().position(|w| !PREFIXES.contains(w) && !is_assignment(w))?;
    if words[i] != "timeout" {
        return Some(i);
    }
    // Its options and the time, as in "timeout -k 5 60s npm test"
    let is_own = |w: &&str| w.starts_with(|c: char| c == '-' || c.is_ascii_digit());
    Some(words.iter().skip(i + 1).position(|w| !is_own(w)).map_or(i, |next| i + 1 + next))
}

/// Marks words that begin with a quote.
pub(crate) const QUOTED: char = '\u{1}';

fn is_assignment(word: &str) -> bool {
    word.find('=').is_some_and(|equals| equals > 0 && word[..equals].chars().all(|c| c.is_ascii_alphanumeric() || "_$:+[].-".contains(c)))
}

/// Splits a script into commands and words, until the caller has enough. Each comes with what ends it: "&&", "|", ";" and so on, or "".
/// Good enough for a label; it is not a shell parser.
pub(crate) fn split<'a>(script: &'a str, mut each: impl FnMut(&[String], &'a str) -> bool) {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut i = 0;
    loop {
        // The end counts as the end of a line.
        let next = script[i..].chars().next();
        let c = next.unwrap_or('\n');
        i += c.len_utf8();
        if c == '\'' || c == '"' {
            if word.is_empty() {
                word.push(QUOTED);
            }
            let end = script[i..].find(c).map_or(script.len(), |n| i + n);
            word.push_str(&script[i..end]);
            quoted = true;
            i = (end + 1).min(script.len());
            continue;
        }
        // Escaped, as in "find . -exec rm {} \\;" or at the end of a line. Not after a folder of Windows.
        if (matches!(c, '(' | ')' | ' ') && word.ends_with('\\')) || (matches!(c, ';' | '|' | '&') && word == "\\") {
            word.push(c);
            continue;
        }
        if c == '\n' && word == "\\" && next.is_some() {
            word.clear();
            continue;
        }
        // The & in "2>&1" does not separate commands.
        let separator = matches!(c, '\n' | ';' | '|' | '(' | ')') || (c == '&' && !word.ends_with('>'));
        if !separator && !c.is_whitespace() {
            word.push(c);
            continue;
        }
        if !word.is_empty() || quoted {
            words.push(std::mem::take(&mut word));
        }
        quoted = false;
        if separator {
            let here_document = words.iter().any(|w| w.starts_with("<<"));
            if words.first().is_some_and(|w| !w.starts_with('#')) && !each(&words, end_of(script, i, next)) {
                return;
            }
            words.clear();
            // What follows is text, not commands.
            if here_document {
                return;
            }
        }
        if next.is_none() {
            return;
        }
    }
}

/// The sign that has just been read, before `at`, with its second half.
fn end_of(script: &str, at: usize, sign: Option<char>) -> &str {
    let Some(sign) = sign else { return "" };
    let twice = matches!(sign, '&' | '|') && script[at..].starts_with(sign);
    &script[at - sign.len_utf8()..at + usize::from(twice)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_become_names() {
        for (command, expected) in [
            ("cd /repo && find . -name '*.cs' | head", "cd · find · head"),
            ("TOKEN=secret sudo /usr/bin/git push origin main 2>&1", "git push"),
            ("echo 'a; rm b' ; ls", "echo · ls"),
            ("cat > x <<'E'\nrm -rf /\nE", "cat"),
            ("# list\ndotnet test --no-build", "dotnet test"),
            ("& \"C:\\Program Files\\nodejs\\node.exe\" a.js", "node"),
            ("echo \"unclosed", "echo"),
            ("'hunter2 is the password' | Set-Content x.txt", "Set-Content"),
            ("'hunter2' | Set-Content x.txt", "Set-Content"),
            ("'ab/hunter2' | tee x", "tee"),
            ("DATA+=hunter2", ""),
            ("a[0]=hunter2 ls", "ls"),
            ("git 'hunter'", "git"),
            ("git \"\"", "git"),
            ("\"/usr/bin/git\" push", "git push"),
            ("", ""),
            ("é😀 'é", "é😀"),
            ("\"", ""),
            ("echo é'", "echo"),
            ("a.é b", "a.é"),
            (r"rm -v import/*\ \(1\).jpg && ls", "rm · ls"),
            (r"find . -exec rm {} \; -print | head", "find · head"),
            ("docker run \\\n  -v a:b | cat", "docker run · cat"),
            ("cd C:\\code\\\nls", "cd · ls"),
            (r"cd C:\code\; ls", "cd · ls"),
            ("ls \\", "ls"),
            // What tests says so, wherever it stands
            ("cd app && npm ci && npm run build && CI=1 npm run test:unit -- --watch=false | tail -5", "cd · npm ci · npm test:unit"),
            ("cd app && npm test && npm run build && npm run lint && ls", "cd · npm test · npm run"),
            ("timeout -k 5 110 cargo nextest run --workspace", "cargo nextest"),
            ("timeout 60 ./server", "server"),
            ("timeout", "timeout"),
            ("./gradlew clean :app:testDebugUnitTest", "gradlew :app:testDebugUnitTest"),
            ("python -m pytest tests/ -k 'hunter2'", "python pytest"),
            ("npx playwright test", "npx playwright"),
            ("uv run pytest", "uv pytest"),
            ("make -C test all", "make"),
            ("bash scripts/run-tests.sh hunter2", "bash run-tests.sh"),
            ("./scripts/test.sh", "test.sh"),
            ("npm install jest", "npm install"),
            ("npm run 'test hunter2'", "npm run"),
            ("git commit -m 'test'", "git commit"),
            ("cat src/test.rs", "cat"),
            ("cargo build --test hunter", "cargo build"),
        ] {
            assert_eq!(expected, from_command(command), "{command}");
        }
    }
}
