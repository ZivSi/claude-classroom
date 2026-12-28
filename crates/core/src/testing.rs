//! Whether a session runs tests right now. The page then shows it in a laboratory.

use crate::{trouble, Session, SessionStatus, Time, DAY, SECOND};

/// Tests are often quick, and between two of them Claude thinks for a moment. The look stays for so long, or it would flicker.
const HOLD: i64 = 20 * SECOND;
const HOLD_WHILE_IT_THINKS: i64 = 45 * SECOND;

/// Programs that only test, and names of tests.
const TESTS: [&str; 23] = [
    "test", "tests", "testing", "e2e", "pytest", "jest", "vitest", "playwright", "cypress", "mocha", "karma", "rspec", "phpunit", "nextest",
    "unittest", "ctest",
    "gtest", "nunit", "xunit", "junit", "pester", "tox", "doctest",
];
/// Programs that run what the words after them say.
const RUNNERS: [&str; 41] = [
    "npm", "pnpm", "yarn", "bun", "deno", "npx", "pnpx", "bunx", "nx", "turbo", "node", "cargo", "cross", "go", "dotnet", "python", "python3", "py",
    "uv", "uvx",
    "poetry", "pipenv", "hatch", "ruby", "bundle", "rails", "php", "composer", "artisan", "mix", "swift", "flutter", "dart", "zig", "bazel", "stack", "cabal",
    "bash", "sh",
    "pwsh", "powershell",
];
/// These can do several things in a row, such as "gradle clean test".
const MANY: [&str; 11] = ["make", "just", "task", "mvn", "mvnw", "gradle", "gradlew", "rake", "sbt", "lein", "xcodebuild"];
/// Words between a runner and what it runs.
const BETWEEN: [&str; 9] = ["run", "run-script", "exec", "x", "dlx", "tool", "manage.py", "artisan", "--"];
/// Options with a word after them that says nothing.
const WITH_VALUE: [&str; 9] = ["-C", "-c", "-w", "-F", "--prefix", "--cwd", "--dir", "--filter", "--workspace"];

/// "test:unit", "run-tests.sh" and "testDebugUnitTest", but not "latest" or "contest".
fn names_a_test(word: &str) -> bool {
    let is_big = |c: Option<char>| c.is_some_and(char::is_uppercase);
    let is_test = |part: &str| {
        TESTS.iter().any(|t| part.eq_ignore_ascii_case(t)) || part.ends_with("Test") || part.ends_with("Tests")
            || part.strip_prefix("test").is_some_and(|rest| is_big(rest.chars().next()))
    };
    word.split(|c: char| !c.is_alphanumeric()).any(is_test)
}

/// The word of a command that says that it runs tests: "test:unit" for "npm run test:unit", and the program itself for "pytest".
/// `words`: what comes after the program, without data in quotes.
pub fn test_word<'a>(program: &'a str, mut words: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let name = program.split_once('.').map_or(program, |(name, _)| name);
    let many = MANY.contains(&name);
    if many || RUNNERS.contains(&name) {
        while let Some(word) = words.next() {
            // An address or a folder can have any name.
            let last = word.rsplit(['/', '\\']).next().unwrap_or(word);
            if WITH_VALUE.contains(&word) {
                words.next();
            } else if !(word.starts_with(['-', '+']) || BETWEEN.contains(&last)) {
                if names_a_test(last) {
                    return Some(last);
                }
                if !many {
                    return None;
                }
            }
        }
        return None;
    }
    // "test" alone only looks whether a file is there, as "Test-Path" does.
    let looks = program == "test" || !program.contains('.') && program.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("test-"));
    (!looks && names_a_test(program)).then_some(program)
}

/// Whether one of the programs of an action such as "cd · npm test" runs tests. What is only read or changed has a name of two words, too.
pub fn is_test(action: &str) -> bool {
    trouble::parts(action).any(|part| {
        let mut words = part.split(' ');
        let program = words.next().unwrap_or_default();
        test_word(program, words).is_some()
    })
}

/// "Run the tests" and "Test the login", but not "Write tests".
fn is_test_step(words: &str) -> bool {
    let is = |word: &str, all: &[&str]| all.iter().any(|w| word.eq_ignore_ascii_case(w));
    let mut all = words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    let first = all.next().unwrap_or_default();
    is(first, &["test", "testing", "retest"]) || is(first, &["run", "running", "rerun", "repeat"]) && all.any(|w| is(w, &TESTS))
}

impl Session {
    /// It runs tests, or has just done so and thinks about them. Over at once when it needs the person, has finished or is gone.
    pub fn is_testing(&self, now: Time) -> bool {
        self.testing_until.is_some_and(|until| now < until) && self.status_at(now) == SessionStatus::Working
    }

    /// After a report. Worked out here and not in the page, which is small and does not know these words.
    pub(crate) fn note_test(&mut self, is_new_task: bool, has_action: bool, now: Time) {
        let is_last = is_test(&self.action);
        self.testing_until = if self.status != SessionStatus::Working || is_new_task {
            None
        } else if is_last && !self.action_done || self.plan.present().is_some_and(is_test_step) {
            Some(now.saturating_add(DAY)) // Until something else is told
        } else if is_last {
            // What it says meanwhile makes that no longer.
            let until = now.saturating_add(HOLD_WHILE_IT_THINKS);
            Some(self.testing_until.filter(|_| !has_action).map_or(until, |before| before.min(until)))
        } else {
            self.testing_until.map(|until| until.min(now.saturating_add(HOLD)))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionReport;

    #[test]
    fn knows_a_test_by_its_name() {
        for action in [
            "npm test", "npm run test:unit", "cargo test", "cargo nextest", "gradlew test", "cd · npm ci · dotnet test", "pytest", "python test_login.py", "npx playwright",
            "go test", "test.sh",
            "run-tests.sh", "run_tests", "Invoke-Pester", "make test · tail", "gradlew testDebugUnitTest", "bash e2e.sh", "yarn e2e",
        ] {
            assert!(is_test(action), "{action}");
        }
        for action in [
            "", "bash", "latest", "contest", "npm run", "npm install", "git commit", "read test.rs", "edit test_a.py", "write tests.md", "cat · head", "test", "Test-Path",
            "test-connection", "node latest.js",
            "start agent", "cargo build", "grep", "attest",
        ] {
            assert!(!is_test(action), "{action}");
        }
    }

    #[test]
    fn knows_a_step_that_tests() {
        for words in ["Run the tests", "Test the login", "Testing", "Rerun e2e tests"] {
            assert!(is_test_step(words), "{words}");
        }
        for words in ["", "Write tests", "Fix the tests", "Run the latest build", "Contest page", "Read test.rs"] {
            assert!(!is_test_step(words), "{words}");
        }
    }

    /// What happens to a session, second by second.
    struct Life(Session);

    impl Life {
        fn tell(&mut self, second: i64, status: SessionStatus, action: &str, done: bool) {
            let at = second * SECOND;
            let report = SessionReport { sent_at: at, status: Some(status), action: Some(action.into()), action_done: done, ..Default::default() };
            self.0.update(&report, at, at);
        }
        fn is_testing(&self, second: i64) -> bool {
            self.0.is_testing(second * SECOND)
        }
    }

    #[test]
    fn stays_for_a_while_and_ends_at_once() {
        use SessionStatus::{Finished, NeedsYou, Working};
        let mut s = Life(Session::default());
        s.tell(100, Working, "read a.rs", false);
        assert!(!s.is_testing(100));
        s.tell(110, Working, "cargo test", false);
        assert!(s.is_testing(110) && s.is_testing(600), "a long test");
        s.tell(600, Working, "cargo test", true);
        assert!(s.is_testing(640) && !s.is_testing(646), "it thinks about the result");
        let words = SessionReport { sent_at: 605 * SECOND, status: Some(Working), said: Some("It passed.".into()), ..Default::default() };
        s.0.update(&words, 605 * SECOND, 605 * SECOND);
        assert!(s.is_testing(640) && !s.is_testing(646), "it talks about it");
        s.tell(610, Working, "edit a.rs", false);
        assert!(s.is_testing(629) && !s.is_testing(631), "it does something else");
        s.tell(625, Working, "ls", false);
        assert!(!s.is_testing(646), "and nothing makes that longer");
        s.tell(640, Working, "npm test", true);
        assert!(s.is_testing(641), "only its end was heard of");
        for status in [NeedsYou, Finished] {
            s.tell(700, Working, "cargo test", false);
            s.tell(701, status, "", false);
            assert!(!s.is_testing(701));
            s.tell(702, Working, "read a.rs", false);
            assert!(!s.is_testing(702), "that was before");
        }
        s.tell(800, Working, "cargo test", false);
        s.0.ended_at = Some(801 * SECOND);
        assert!(!s.is_testing(801), "it is gone");
    }
}
