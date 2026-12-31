//! Finds out whether Claude, at the end of its turn, waits for a command in the background. A server that runs on is no reason to wait.

use classroom_core::{Job, Time};

/// Something that runs in the background when a turn ends, except for agents.
#[derive(Default)]
pub struct Task<'a> {
    pub id: &'a str,
    pub words: &'a str,
    /// Empty if it is not known.
    pub command: &'a str,
    /// It only looks at something, perhaps for ever.
    pub is_monitor: bool,
    /// Claude itself says that it waits for this one.
    pub is_awaited: bool,
}

impl Task<'_> {
    pub fn job(&self, at: Time) -> Job {
        Job { id: self.id.to_owned(), words: if self.words.is_empty() { self.command } else { self.words }.to_owned(), at }
    }

    fn is_server(&self) -> bool {
        const NAMES: [&str; 10] = ["dev", "serve", "server", "watch", "watcher", "preview", "runserver", "http.server", "nodemon", "uvicorn"];
        const COMMANDS: [&str; 7] = ["npm start", "yarn start", "pnpm start", "run start", "tail -f", "compose up", "--watch"];
        let is_one = |text: &str| {
            let text = text.to_lowercase();
            text.split_whitespace().any(|word| NAMES.contains(&word)) || COMMANDS.iter().any(|c| text.contains(c))
        };
        is_one(self.command) || is_one(self.words)
    }
}

/// `said`: the last words of Claude.
pub fn is_waiting(tasks: &[Task], said: &str) -> bool {
    let said = said.to_lowercase();
    let says_so = says_it_waits(&said);
    let is_at_an_address = ["localhost:", "127.0.0.1:", "0.0.0.0:"].iter().any(|a| said.contains(a));
    tasks.iter().any(|t| t.is_awaited || says_so || !t.is_monitor && !t.is_server() && !is_at_an_address)
}

/// `said`: in small letters.
fn says_it_waits(said: &str) -> bool {
    const SAYS: [&str; 18] = ["waiting for", "waiting on", "wait for", "i'll wait", "i will wait", "once it finishes", "once it's done", "once it is done", "once it completes", "when it finishes",
        "when it's done", "when it is done", "when it completes", "be notified", "get notified", "still running", "still downloading", "in progress"];
    // Its end only: what was said before that is about other things. "Waiting for you" is no command, and "without waiting" none either.
    let end = said.char_indices().rev().nth(500).map_or(said, |(at, _)| &said[at..]);
    let is_other = |at: usize, words: &str| {
        let (before, after) = (end[..at].trim_end(), end[at + words.len()..].trim_start());
        after.starts_with("you") || ["without", "don't", "not", "no need to", "instead of", "didn't", "never"].iter().any(|no| before.ends_with(no))
    };
    SAYS.iter().any(|words| end.match_indices(words).any(|(at, _)| !is_other(at, words)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_is_waited_for_and_a_server_is_not() {
        let one = |words, command| [Task { id: "a", words, command, ..Task::default() }];
        let load = || one("Download the model", "curl -o m.bin http://x/m 2>/dev/null");
        for said in ["", "I started it.", "I'm waiting for the download to finish.", "Everything else is done."] {
            assert!(is_waiting(&load(), said), "{said}");
        }
        assert!(!is_waiting(&[], "I'm waiting for the download to finish."));
        for (words, command) in [("Start dev server", ""), ("", "npm run dev"), ("", "python3 -m http.server 80"), ("Run the app", "npm start"), ("", "docker compose up")] {
            for said in ["Done.", "It runs without waiting for anything.", "The page is ready, and I'm waiting for your answer."] {
                assert!(!is_waiting(&one(words, command), said), "{words}{command} {said}");
            }
            assert!(is_waiting(&one(words, command), "The build is still running. I'll look again when it's done."), "{words}{command}");
        }
        assert!(!is_waiting(&one("Run the app", "./app"), "Open http://localhost:3000 to see it."));
        let monitor = |is_awaited| [Task { id: "a", is_monitor: true, is_awaited, ..Task::default() }];
        assert!(!is_waiting(&monitor(false), "Done.") && is_waiting(&monitor(true), "Done.") && is_waiting(&monitor(false), "I'll wait for it."));
    }
}
