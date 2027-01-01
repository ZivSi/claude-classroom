//! What a step says about tests, and whether it could have changed a file. Only what is sure counts: a card that comes from this must never be wrong.

use crate::action_name::{place, program, split, QUOTED};
use crate::json::Json;
use classroom_core::{pull_link, test_word, PullNews, TestRun};

/// Programs that change no file, as long as their output goes nowhere.
const LOOKS: [&str; 31] = [
    "ls", "cat", "head", "tail", "grep", "rg", "find", "tree", "sed", "wc", "sort", "uniq", "cut", "diff", "cmp", "jq", "file", "stat", "which",
    "du", "df", "date", "test", "cd", "sleep", "echo", "pwd", "printf", "tsc", "mypy", "eslint",
];
/// These words after a program, too. What a build makes is not what the person asked for.
const LOOKS_WITH: [(&str, &[&str]); 7] = [
    ("git", &["status", "diff", "log", "show", "blame", "grep", "ls-files", "rev-parse"]),
    ("cargo", &["check", "clippy", "build", "tree"]),
    ("go", &["vet", "build"]),
    ("dotnet", &["build"]),
    ("npm", &["lint", "typecheck", "build", "check"]),
    ("pnpm", &["lint", "typecheck", "build", "check"]),
    ("yarn", &["lint", "typecheck", "build", "check"]),
];
/// Beginnings of options that make one of them change files after all.
const CHANGES: [&str; 9] = ["--fix", "--write", "--update", "--output", "-delete", "-exec", "-ok", "-fprint", "--in-place"];
/// With one of these, no test runs.
const RUNS_NOTHING: [&str; 7] = ["--no-run", "--list", "--listTests", "--collect-only", "--co", "--help", "--version"];

/// Before the word for the tests, these name none of them. After it, "build" would be the name of a test.
const BEFORE: [&str; 11] = ["run", "run-script", "exec", "x", "dlx", "tool", "manage.py", "clean", "build", "install", "-m"];
/// These name none anywhere. With anything else, it is not sure that all tests run.
const ALL_THE_SAME: [&str; 40] = [
    "--", "run", "all", "test", "tests", ".", "./...",
    "-q", "-v", "-vv", "-s", "-x", "-j", "-n", "-race", "-count", "-timeout", "-B",
    "--workspace", "--all", "--all-targets", "--all-features", "--release", "--locked", "--offline", "--no-fail-fast", "--verbose", "--quiet",
    "--silent", "--ci", "--coverage", "--run", "--watch", "--watchAll", "--no-build", "--nocapture", "--color", "--maxWorkers", "--runInBand", "--tb",
];
const TEST_NAMES: [&str; 17] =
    ["test", "tests", "run", "all", "e2e", "pytest", "jest", "vitest", "playwright", "cypress", "mocha", "rspec", "phpunit", "nextest", "unittest",
        "ctest", "tox"];

/// The tests that a step ran, and whether it surely changed no file.
pub fn of_step(tool: &str, hook: &Json, failed: bool) -> (Option<TestRun>, bool) {
    if tool != "Bash" && tool != "PowerShell" {
        return (None, matches!(tool, "Read" | "Grep" | "Glob" | "WebFetch" | "WebSearch"));
    }
    let Some(command) = hook.get("tool_input").and_then(|input| input.text("command")) else { return (None, false) };
    let mut parts: Vec<(Vec<String>, &str)> = Vec::new();
    split(&command, |words, end| {
        parts.push((words.to_vec(), end));
        parts.len() < 40
    });
    // What comes after the 40th command or a text for one is not known.
    let is_known = parts.len() < 40 && !parts.iter().any(|(words, _)| words.iter().any(|w| w.starts_with("<<")));
    let looks = is_known && !parts.is_empty() && parts.iter().all(|(words, _)| only_looks(words));
    let mut whole = true;
    let mut first = None;
    for (i, (words, _)) in parts.iter().enumerate() {
        if let Some(all) = tests_in(words) {
            whole &= all;
            first = first.or(Some(i));
        }
    }
    let Some(first) = first else { return (None, looks) };
    let answer = hook.get("tool_response").filter(|r| r.is_object());
    // In the background, nobody waits for the end. Without an answer, the person was only asked whether it may run.
    let is_over = answer.is_some_and(|a| a.text("backgroundTaskId").is_none())
        && !hook.get("tool_input").is_some_and(|i| i.is_true("run_in_background"));
    let is_run = !parts.iter().any(|(words, _)| words.iter().any(|w| RUNS_NOTHING.contains(&&**w)));
    let passed = if failed {
        Some(false)
    } else if is_over && is_run && is_known {
        match how_it_ends(&parts, first) {
            End::Code => Some(true),
            End::Tail => answer.and_then(|a| a.text("stdout")).filter(|said| says_passed(said)).map(|_| true),
            End::Unknown => None,
        }
    } else {
        None
    };
    (Some(TestRun { whole: whole && is_run, passed }), looks)
}

/// What a step that went well did with a pull request, with GitHub's `gh` and the like, or with a tool of an MCP server.
pub fn pull_of_step(tool: &str, hook: &Json) -> Option<PullNews> {
    let told = || hook.get("tool_response").map(Json::compact).unwrap_or_default();
    if tool.starts_with("mcp__") {
        let does = |what: &str| ["pull_request", "merge_request"].iter().any(|kind| tool.ends_with(&format!("{what}_{kind}")));
        let link = || Some(PullNews::Opened(pull_link(&told()).unwrap_or_default().to_owned()));
        return if does("create") { link() } else { does("merge").then_some(PullNews::Over) };
    }
    if tool != "Bash" && tool != "PowerShell" {
        return None;
    }
    let command = hook.get("tool_input")?.text("command")?;
    let mut news = None;
    let mut count = 0;
    split(&command, |words, _| {
        let plain: Vec<&str> = words.iter().map(|w| plain(w)).collect();
        let rest = place(&plain).and_then(|i| plain.get(i..)).unwrap_or_default();
        let has = |options: &[&str]| rest.iter().any(|w| options.contains(w));
        let found = match rest {
            _ if has(&["--help", "--dry-run"]) => None,
            ["gh" | "tea" | "glab" | "hub", "pr" | "mr" | "pulls" | "pull-request", "create" | "new", ..] | ["az", "repos", "pr", "create", ..] if !has(&["--web", "-w"]) =>
                Some(PullNews::Opened(String::new())),
            ["gh" | "glab", "pr" | "mr", "merge", ..] if !has(&["--auto"]) => Some(PullNews::Over),
            ["gh" | "glab", "pr" | "mr", "close", ..] => Some(PullNews::Over),
            ["git", "push", ..] | ["gh", "pr", "ready" | "reopen", ..] => Some(PullNews::Pushed),
            _ => None,
        };
        // Whoever opens one pushes before that. And its text can have lines that look like a command.
        if !matches!(news, Some(PullNews::Opened(_))) && found.is_some() {
            news = found;
        }
        count += 1;
        count < 40
    });
    match news {
        Some(PullNews::Opened(_)) => {
            // T3 Code leaves out what a command wrote, and the last message says it. But a command that wrote no address has opened none.
            let wrote = hook.get("tool_response").is_some_and(|r| r.get("stdout").is_some());
            let told = told();
            let link = pull_link(&told).unwrap_or_default();
            (!link.is_empty() || !wrote && !hook.get("tool_response").is_some_and(|r| r.is_true("outputIndicatesFailure"))).then(|| PullNews::Opened(link.to_owned()))
        }
        other => other,
    }
}

fn plain(word: &str) -> &str {
    word.trim_start_matches(QUOTED)
}

/// None: this command runs no tests. Otherwise whether it runs all of them.
fn tests_in(words: &[String]) -> Option<bool> {
    let plain: Vec<&str> = words.iter().map(|w| plain(w)).collect();
    let i = place(&plain)?;
    program(words)?;
    let name = crate::action_name::file_name(plain[i]);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    let word = test_word(name, words.iter().skip(i + 1).map(|w| &**w).take_while(|w| !w.starts_with(QUOTED)))?;
    let bare = [".sh", ".ps1", ".bat", ".cmd"].iter().find_map(|end| word.strip_suffix(end)).unwrap_or(word);
    let names_all = !bare.contains([':', '.']) && bare.split(['-', '_']).all(|part| TEST_NAMES.contains(&part));
    let is_same = |w: &str| {
        let (name, value) = w.split_once('=').map_or((w, None), |(name, value)| (name, Some(value)));
        ALL_THE_SAME.contains(&name) && (value.is_none() || name.starts_with('-')) || w.bytes().all(|b| b.is_ascii_digit())
    };
    let mut rest = plain.iter().skip(i + 1);
    let mut is_before = true;
    while let Some(w) = rest.next() {
        let w = w.trim_end_matches('/');
        if w.contains('>') {
            if w.ends_with('>') {
                rest.next();
            }
        } else if w.rsplit(['/', '\\']).next() == Some(word) {
            is_before = false;
        } else if !(is_same(w) || is_before && BEFORE.contains(&w)) {
            return Some(false);
        }
    }
    Some(names_all)
}

enum End {
    /// The exit code of the whole is that of the tests.
    Code,
    /// Only the last lines tell.
    Tail,
    Unknown,
}

fn how_it_ends(parts: &[(Vec<String>, &str)], first: usize) -> End {
    // "a || npm test" runs none if a went well, and "! npm test" turns the code around.
    let is_sure = |(words, end): &(Vec<String>, &str)| *end != "||" && !matches!(words.first().map(|w| &**w), Some("!" | "if" | "while" | "until"));
    if !parts.iter().all(is_sure) {
        return End::Unknown;
    }
    let tells = parts.iter().take(first).any(|(words, _)| words.first().is_some_and(|w| w == "set") && words.iter().any(|w| w == "pipefail"));
    let mut piped = false;
    for (i, (_, end)) in parts.iter().enumerate().skip(first) {
        let is_last = i + 1 == parts.len();
        match *end {
            "" | "\n" | ";" if is_last => {}
            "&&" if !is_last && !piped => {}
            "|" if parts.get(i + 1).is_some_and(|(next, _)| next.first().is_some_and(|w| w == "tail")) => piped = true,
            _ => return End::Unknown,
        }
    }
    if piped && !tells { End::Tail } else { End::Code }
}

/// "5 passed; 0 failed", but not "5 passed, 1 failed". In doubt no.
fn says_passed(said: &str) -> bool {
    let from = (said.len().saturating_sub(4000)..=said.len()).find(|at| said.is_char_boundary(*at)).unwrap_or_default();
    let said = said[from..].to_lowercase();
    let words: Vec<&str> = said.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let is_none = |at: Option<usize>| at.and_then(|at| words.get(at)) == Some(&"0");
    let is_bad = |(i, w): (usize, &&str)| {
        matches!(*w, "failed" | "failure" | "failures" | "failing" | "fail" | "error" | "errors" | "panicked") && !is_none(i.checked_sub(1))
            && !is_none(Some(i + 1))
    };
    words.contains(&"passed") && !words.iter().enumerate().any(is_bad)
}

/// How many tests or errors a step that failed says are left: "1 failed | 11 passed", "due to 9 previous errors", "Failed: 2", or else its lines with errors.
pub fn left_in(said: &str) -> Option<u32> {
    let said = said.to_lowercase();
    let is_bad = |w: &str| matches!(w, "failed" | "failing" | "failures" | "failure" | "error" | "errors" | "problems" | "problem");
    let in_line = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().filter(|w| !matches!(*w, "previous" | "tests" | "test")).collect();
        let number = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).parse::<u32>().ok().filter(|n| *n > 0);
        words.windows(2).rev().find_map(|pair| {
            let is_named = is_bad(pair[1].trim_matches(|c: char| !c.is_alphanumeric()));
            if is_named && !pair[0].ends_with([',', ':', ';', ')']) { number(pair[0]) } else { pair[0].strip_suffix(':').filter(|w| is_bad(w)).and(number(pair[1])) }
        })
    };
    let lines = || said.lines().filter(|line| line.len() < 500 && !line.starts_with("exit code "));
    lines().rev().find_map(in_line)
        .or_else(|| u32::try_from(lines().filter(|line| [": error", "--- fail", "error["].iter().any(|sign| line.contains(sign))).count()).ok().filter(|n| *n > 0))
}

fn only_looks(words: &[String]) -> bool {
    let is_quoted = |w: &str| w.starts_with(QUOTED);
    if words.iter().any(|w| w.contains('`') || w.contains("$(")) {
        return false;
    }
    let plain: Vec<&str> = words.iter().map(|w| plain(w)).collect();
    // Only into nothing, into the other output or beside the project.
    let goes_away = |i: usize, w: &str| {
        let Some((_, to)) = w.rsplit_once('>') else { return true };
        let to = if to.is_empty() { plain.get(i + 1).copied().unwrap_or_default() } else { to };
        to.starts_with('&') || to == "/dev/null" || to.starts_with("/tmp/") && !to.contains("..")
    };
    if words.iter().enumerate().any(|(i, w)| !is_quoted(w) && !goes_away(i, w)) {
        return false;
    }
    let Some(name) = program(words) else {
        return matches!(plain.first(), Some(&("fi" | "done" | "true" | ":")));
    };
    let (name, _) = name.split_once(' ').unwrap_or((&name, ""));
    let mut after = plain.iter().skip(place(&plain).unwrap_or_default() + 1);
    if after.clone().any(|w| CHANGES.iter().any(|c| w.starts_with(c))) || matches!(name, "sed" | "sort")
        && after.clone().any(|w| w.starts_with("-i") || w.starts_with("-o")) {
        return false;
    }
    if LOOKS.contains(&name) || tests_in(words).is_some() {
        return true;
    }
    let word = after.find(|w| !w.starts_with('-') && **w != "run").copied().unwrap_or_default();
    LOOKS_WITH.iter().any(|(with, all)| *with == name && all.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How a command went that has ended well: whole or not, and whether it passed. `said`: its output, if that is known.
    fn run(command: &str, said: Option<&str>) -> Option<(bool, Option<bool>)> {
        let text = |t: &str| Json::string(t).compact();
        let said = said.map_or(String::new(), |s| format!("\"stdout\":{}", text(s)));
        let hook = format!("{{\"tool_input\":{{\"command\":{}}},\"tool_response\":{{{said}}}}}", text(command));
        of_step("Bash", &Json::parse(&hook).unwrap(), false).0.map(|t| (t.whole, t.passed))
    }

    fn looks(command: &str) -> bool {
        of_step("Bash", &Json::parse(&format!("{{\"tool_input\":{{\"command\":{}}}}}", Json::string(command).compact())).unwrap(), false).1
    }

    #[test]
    fn knows_whether_all_tests_run() {
        for all in ["cargo test", "cargo test --workspace --no-fail-fast 2>&1", "cd app && npm ci && npm test", "npm run test -- --watch=false",
            "go test ./...", "pytest -q",
            "python -m pytest tests/", "npx jest --ci", "npx vitest run", "make -j 4 test", "bash scripts/run-tests.sh",
            "CI=1 timeout 600 pnpm test > /tmp/log", "python manage.py test"] {
            assert_eq!(Some((true, Some(true))), run(all, None), "{all}");
        }
        for some in ["cargo test -p core", "cargo test parser", "cargo test --test plan", "npm test -- login", "npx jest src/a.test.ts",
            "pytest tests/test_a.py", "pytest -k login",
            "go test ./parser", "npm run test:unit", "python test_a.py", "pnpm --filter web test", "npx vitest run 'src/a'",
            "cargo test --features x", "cargo test build", "cargo test x"] {
            assert_eq!(Some((false, Some(true))), run(some, None), "{some}");
        }
        for none in ["cat test.rs", "cargo build", "git commit -m 'cargo test'", ""] {
            assert_eq!(None, run(none, None), "{none}");
        }
    }

    #[test]
    fn tests_passed_only_if_that_is_sure() {
        for unknown in ["npm test | grep -c x", "npm test; echo done", "npm test || true", "! npm test", "npm test & sleep 1", "npm test | tail -5",
            "if npm test; then echo a; fi",
            "ls a || npm test", "cargo test --no-run", "npm test &> log", "npm test <<E\nx\nE", "npm test && ls || ls", "npm test | tail -5; ls"] {
            assert_eq!(None, run(unknown, None).unwrap().1, "{unknown}");
        }
        for sure in ["npm test && git status", "npm test;", "npm test\n", "set -o pipefail; npm test | tail -5"] {
            assert_eq!(Some(true), run(sure, None).unwrap().1, "{sure}");
        }
        for (said, passed) in [("test result: ok. 31 passed; 0 failed; 0 ignored", Some(true)), ("===== 5 passed in 0.31s =====", Some(true)),
            ("Tests: 5 passed, 5 total", Some(true)),
            ("Tests: 1 failed, 5 passed, 6 total", None), ("5 passed\nerror: 1 target failed", None),
            ("test result: FAILED. 9 passed; 1 failed", None), ("", None), ("ok", None)] {
            assert_eq!(passed, run("npm test 2>&1 | tail -20", Some(said)).unwrap().1, "{said}");
        }
        let long = format!("é{} 3 passed", "ß".repeat(5000));
        assert_eq!(Some(true), run("npm test | tail", Some(&long)).unwrap().1);
        let of = |hook: &str, failed: bool| of_step("Bash", &Json::parse(hook).unwrap(), failed).0.unwrap().passed;
        assert_eq!(Some(false), of(r#"{"tool_input":{"command":"npm test"}}"#, true));
        assert_eq!(None, of(r#"{"tool_input":{"command":"npm test"}}"#, false), "it was only allowed");
        assert_eq!(None, of(r#"{"tool_input":{"command":"npm test","run_in_background":true},"tool_response":{}}"#, false));
        assert_eq!(None, of(r#"{"tool_input":{"command":"npm test"},"tool_response":{"backgroundTaskId":"b1"}}"#, false));
    }

    #[test]
    fn how_much_is_left() {
        for (said, left) in [
            ("Exit code 101\nerror: could not compile `shop` (lib) due to 41 previous errors; 2 warnings emitted", Some(41)), ("due to 1 previous error", Some(1)),
            (" Test Files  1 failed | 3 passed (4)\n      Tests  5 failed | 11 passed (16)", Some(5)), ("Tests:       2 failed, 5 passed, 7 total", Some(2)),
            ("  49 passing (1s)\n  5 failing", Some(5)), ("test result: FAILED. 20 passed; 3 failed; 0 ignored", Some(3)), ("2 failed, 8 passed in 0.31s", Some(2)),
            ("Failed!  - Failed:     4, Passed:    10, Skipped:     0", Some(4)), ("\u{2716} 31 problems (30 errors, 1 warning)", Some(30)), ("Found 12 errors in 3 files (checked 4 source files)", Some(12)),
            ("src/a.ts(1,1): error TS7006: x\nsrc/b.ts(1,1): error TS7006: y", Some(2)), ("a.c:12:5: error: no\n1 error generated.", Some(1)), ("--- FAIL: TestA (0.00s)\nFAIL", Some(1)),
            ("Exit code 1\nError: no answer", None), ("Exit code 1", None), ("0 failed", None), ("", None), ("HTTP 500: error", Some(1)), ("99999999999 errors", None),
        ] {
            assert_eq!(left, left_in(said), "{said}");
        }
        for odd in ["\u{df}", "1 failed: ", "\u{130} 3 errors\n", "\n", ": error"] {
            let _ = left_in(&odd.repeat(50_000));
        }
    }

    #[test]
    fn knows_what_changes_no_file() {
        for only in ["git status", "git diff --stat | cat", "cd app && grep -rn 'a > b' src 2>/dev/null | head -5", "sed -n 1,5p a.rs",
            "cargo clippy --all-targets 2>&1 | tail -3",
            "find . -name '*.rs'", "npm run lint", "npm test > /tmp/log"] {
            assert!(looks(only), "{only}");
        }
        for maybe in ["sed -i s/a/b/ a.rs", "cat > a.rs <<E\nx\nE", "cat a <<E\nx\nE", "echo x >> a", "git commit -m x", "git checkout .",
            "find . -name x -delete", "cargo fmt", "cargo clippy --fix",
            "python x.py", "npm install", "rm a", "echo $(rm a)", "echo \"$(rm a)\"", "echo `rm a`", "npm run fix", "tee a", "ls && node x.js",
            "X=1", "npx tsc", "", "git log &> a", "ls > /tmp/../a"] {
            assert!(!looks(maybe), "{maybe}");
        }
        let tool = |name| of_step(name, &Json::parse("{}").unwrap(), false).1;
        assert!(tool("Read") && tool("Grep") && !tool("Edit") && !tool("mcp__x__y") && !tool("Bash"));
    }
}
