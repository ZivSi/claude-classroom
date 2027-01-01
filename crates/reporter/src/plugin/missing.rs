//! The same program can be missing for one Claude after the other, and each of them finds out by itself. Once two chats of a computer have needed it, the
//! person hears of it, as a tip on the card of one that works. It asks no model. Nothing but the name of a program is kept: what stands behind it can be a secret.

use crate::action_name::{program, split};
use crate::process;
use classroom_core::{text, Mood, Session, SessionReport, Time, Trouble, Worry, MINUTE};
use std::sync::Arc;

/// So many chats make it worth a word.
const CHATS: usize = 2;
/// As long as a tip of the teacher.
const FRESH: Time = 10 * MINUTE;
/// Whatever was there for a shorter time was not read, and may come again.
const READ: Time = MINUTE;
const MAX_NAME: usize = 20;
/// The reporter cuts a command here, so the end of a longer one is not known.
const MAX_COMMAND: usize = 300;
const MOST: usize = 100;
/// Each shell has some of these, or the system brings them. Whoever misses one has taken the wrong shell.
const OF_SHELLS: [&str; 37] = ["alias", "awk", "cat", "chmod", "cls", "copy", "cp", "cut", "date", "del", "dir", "env", "export", "find", "grep", "head", "ls", "mkdir", "move", "mv", "rm", "sed",
    "set", "sort", "source", "tail", "test", "touch", "tr", "type", "uniq", "unset", "wc", "where", "which", "xargs", "command"];

/// Where a Claude works. The Linux in Windows has the same name, but programs of its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    id: String,
    /// "on this computer"
    words: String,
}

impl Place {
    /// `is_far`: T3 Code of another computer tells about it.
    pub fn of(session: &Session, is_far: bool) -> Place {
        if is_far || session.machine != process::machine_name() {
            let id = session.t3_environment.as_ref().filter(|_| is_far).unwrap_or(&session.machine);
            return Place { id: format!("far {id}"), words: format!("on {}", text::clean(&session.machine, 20)) };
        }
        let is_linux = if session.cwd.is_empty() { !cfg!(windows) } else { session.cwd.starts_with('/') };
        let words = if is_linux && cfg!(windows) { "in the Linux of this computer" } else { "on this computer" };
        Place { id: format!("here {is_linux}"), words: words.into() }
    }
}

/// A program that was missing.
#[derive(Debug)]
struct Need {
    place: Place,
    name: String,
    /// The chats that needed it and the keys of their sessions, the latest one last.
    chats: Vec<(String, String)>,
    /// On whose card the hint is, and since when.
    shown: Option<(String, Time)>,
    /// The person knows it. Never twice.
    is_told: bool,
}

impl Need {
    fn hint(&self, task_sent_at: Time) -> Worry {
        let head = format!("{}{IS_MISSING}{}: {} Claudes needed it. Install it once", self.name, self.place.words, self.chats.len());
        Worry { head, seen: String::new(), say: message(&self.name), task_sent_at, is_over: false }
    }
}

const IS_MISSING: &str = " is missing ";

fn message(name: &str) -> String {
    format!("{name} is not installed here, and other Claudes ran into that too. Do not try it again and do not install it yourself: do this step in another way. If only {name} can do it, tell me so.")
}

/// The program that a tip is about, if it is one of ours.
pub fn program_of(idea: &Worry) -> Option<&str> {
    idea.head.split_once(IS_MISSING).map(|(name, _)| name).filter(|name| idea.say == message(name))
}

/// What is missing on all computers.
#[derive(Debug, Default)]
pub struct Programs(Vec<Need>);

impl Programs {
    /// After a restart: what the cards of before still say. Call this once for each session.
    pub fn recall(&mut self, session: &Session, place: &Place, now: Time) {
        let Some((idea, name)) = session.idea.as_ref().and_then(|idea| Some((idea, program_of(idea)?))) else { return };
        let need = self.need(place, name);
        need.is_told |= idea.is_over;
        if !idea.is_over {
            need.shown = Some((session.key().into(), now));
            need.chats = vec![(chat_of(session).into(), session.key().into())];
        }
    }

    fn need(&mut self, place: &Place, name: &str) -> &mut Need {
        let at = self.0.iter().position(|n| n.place.id == place.id && n.name == name).unwrap_or_else(|| {
            if self.0.len() >= MOST {
                // A hint that is on a card has to be taken away first.
                let oldest = self.0.iter().position(|n| n.shown.is_none()).unwrap_or(0);
                self.0.remove(oldest);
            }
            self.0.push(Need { place: place.clone(), name: name.into(), chats: Vec::new(), shown: None, is_told: false });
            self.0.len() - 1
        });
        &mut self.0[at]
    }

    /// Call this with every report. `session`: whom it is about.
    pub fn note(&mut self, report: &SessionReport, session: &Session, place: &Place) {
        if !report.action_done || report.beat {
            return;
        }
        if let Some(name) = missing_in(report) {
            let chat = chat_of(session);
            let need = self.need(place, &name);
            need.chats.retain(|(known, _)| known != chat);
            need.chats.push((chat.into(), session.key().into()));
            let more = need.chats.len().saturating_sub(MOST);
            need.chats.drain(..more);
        } else if let Some(name) = used_in(report) {
            self.0.iter_mut().filter(|n| n.place.id == place.id && n.name == name).for_each(|n| n.chats.clear());
        }
    }

    /// What changes on which cards. `is_wanted`: the person wants tips.
    pub fn tend(&mut self, sessions: &[Arc<Session>], is_wanted: bool, now: Time) -> Vec<(String, Option<Worry>)> {
        let mut news = Vec::new();
        let find = |key: &str| sessions.iter().find(|s| s.key() == key);
        for need in &mut self.0 {
            let Some((key, since)) = need.shown.clone() else { continue };
            let session = find(&key);
            let hint = session.and_then(|s| s.idea.as_ref()).filter(|idea| program_of(idea) == Some(&need.name));
            let is_open = hint.is_some_and(|hint| !hint.is_over);
            // Without chats, somebody has used it since then.
            let fits = session.is_some_and(|s| is_free_for(s, &need.name, now)) && (0..FRESH).contains(&(now - since)) && !need.chats.is_empty();
            if is_open && fits && is_wanted {
                continue;
            }
            need.shown = None;
            need.is_told |= !is_open && hint.is_some() || now - since >= READ;
            if let Some(hint) = hint.filter(|_| is_open) {
                // Its words stay, so that it is still known after a restart.
                news.push((key, need.is_told.then(|| Worry { is_over: true, ..hint.clone() })));
            }
        }
        for need in self.0.iter_mut().filter(|n| is_wanted && !n.is_told && n.shown.is_none() && n.chats.len() >= CHATS) {
            let takes = |key: &str| {
                let mut session = Session::clone(find(key).filter(|_| !news.iter().any(|(other, _)| other == key))?);
                // The message of an earlier tip may be on its way, and would count as a new task if nobody knew it any more.
                if session.idea.as_ref().is_some_and(|idea| !idea.is_over || idea.task_sent_at == session.task_sent_at) {
                    return None;
                }
                let hint = need.hint(session.task_sent_at);
                session.idea = Some(hint.clone());
                is_free_for(&session, &need.name, now).then_some(hint)
            };
            if let Some((key, hint)) = need.chats.iter().rev().find_map(|(_, key)| Some((key.clone(), takes(key)?))) {
                need.shown = Some((key.clone(), now));
                news.push((key, Some(hint)));
            }
        }
        news
    }
}

/// A chat in T3 Code stays the same one when its session changes.
fn chat_of(session: &Session) -> &str {
    session.t3_thread.as_deref().unwrap_or(session.key())
}

/// Its card shows the tip that it has, and nothing else is wrong that the tip would hide.
fn is_free_for(session: &Session, name: &str, now: Time) -> bool {
    let about_it = Trouble { kind: "program".into(), about: name.into() }.head();
    session.idea(now).is_some() && session.insight(now).is_none_or(|i| i.mood != Mood::Stuck || i.head == about_it)
}

/// "jq" for "jq.exe". None for what nobody can install: a path, a script, "$KEY", or something that is no name at all.
fn name_of(word: &str) -> Option<&str> {
    let name = word.strip_suffix(".exe").unwrap_or(word);
    let is_plain = name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_+.".contains(&b)) && name.starts_with(|c: char| c.is_ascii_lowercase());
    // "python3.11" has a dot, too.
    let is_script = name.rsplit_once('.').is_some_and(|(_, end)| !end.starts_with(|c: char| c.is_ascii_digit()));
    (is_plain && !is_script && (2..=MAX_NAME).contains(&name.len()) && !OF_SHELLS.contains(&name)).then_some(name)
}

/// The command of a step, if all of it is known.
fn command(report: &SessionReport) -> Option<&str> {
    let (tool, command) = report.detail.as_deref()?.split_once(": ")?;
    (matches!(tool, "Bash" | "PowerShell") && text::len(command) < MAX_COMMAND).then_some(command)
}

/// The program that this step has called and not found. One that a script, a container or another computer misses is not ours to judge.
fn missing_in(report: &SessionReport) -> Option<String> {
    let trouble = report.trouble.as_ref().filter(|t| t.kind == "program")?;
    let name = name_of(&trouble.about)?;
    let mut is_called = report.action.as_deref().unwrap_or_default().split(" · ").any(|part| is_it(part, name));
    split(command(report).unwrap_or_default(), |words, _| {
        is_called |= program(words).is_some_and(|part| is_it(&part, name));
        !is_called
    });
    is_called.then(|| name.to_owned())
}

/// Whether "cargo test" is "cargo".
fn is_it(part: &str, name: &str) -> bool {
    part.split(' ').next() == Some(name)
}

/// The program that has surely run: the last one of a command that went well. "jq . | head" and "jq . || true" also go well without it.
fn used_in(report: &SessionReport) -> Option<String> {
    if report.trouble.is_some() || report.job.is_some() {
        return None;
    }
    let (mut last, mut before, mut is_clear) = (None, "", true);
    split(command(report)?, |words, end| {
        last = program(words).filter(|_| before != "||" && matches!(end, "" | ";" | "\n") && words.first().is_some_and(|w| w != "!"));
        is_clear &= end != "(" && !words.iter().any(|w| w.starts_with("<<"));
        before = end;
        true
    });
    let last = last.filter(|_| is_clear)?;
    name_of(last.split(' ').next()?).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::{FakeClock, SessionStatus, SessionStore, SECOND};

    const START: Time = 1_790_000_000_000;

    struct Desk {
        store: SessionStore,
        clock: Arc<FakeClock>,
        programs: Programs,
        now: Time,
        is_wanted: bool,
    }

    impl Desk {
        fn new() -> Desk {
            let clock = Arc::new(FakeClock::new(START));
            Desk { store: SessionStore::new(clock.clone()), clock, programs: Programs::default(), now: START, is_wanted: true }
        }

        fn wait(&mut self, time: Time) {
            self.now += time;
            self.clock.add(time);
        }

        fn tell(&mut self, chat: &str, change: SessionReport) {
            self.wait(SECOND);
            let (machine, key) = chat.split_once(' ').unwrap();
            let report = SessionReport { sent_at: self.now, machine: machine.into(), session_id: key.into(), status: change.status.or(Some(SessionStatus::Working)), ..change };
            self.store.apply(&report);
            let session = self.store.at_work(key).unwrap();
            self.programs.note(&report, &session, &Place::of(&session, false));
            self.tend();
        }

        fn tend(&mut self) {
            for (key, idea) in self.programs.tend(&self.store.snapshot(), self.is_wanted, self.now) {
                self.store.set_idea(&key, idea);
            }
        }

        fn misses(&mut self, chat: &str, name: &str) {
            self.tell(chat, missed(&format!("{name} . a.json"), name));
        }

        fn uses(&mut self, chat: &str, command: &str) {
            self.tell(chat, step(command));
        }

        /// The cards with a hint, and its words.
        fn hints(&self) -> Vec<(String, String)> {
            let mut all: Vec<_> = self.store.snapshot().iter().filter_map(|s| Some((s.key().to_owned(), s.idea(self.now)?.head.clone()))).collect();
            all.sort();
            all
        }
    }

    fn step(command: &str) -> SessionReport {
        SessionReport { action: Some(crate::action_name::from_command(command)), detail: Some(format!("Bash: {command}")), action_done: true, ..Default::default() }
    }

    fn missed(command: &str, name: &str) -> SessionReport {
        SessionReport { trouble: Some(Trouble { kind: "program".into(), about: name.into() }), ..step(command) }
    }

    #[test]
    fn the_second_chat_makes_it_worth_a_word() {
        let mut desk = Desk::new();
        desk.misses("pc a", "jq");
        desk.misses("pc a", "jq");
        assert!(desk.hints().is_empty(), "one chat twice");
        desk.misses("box b", "jq");
        assert!(desk.hints().is_empty(), "two computers");
        desk.misses("pc c", "rg");
        assert!(desk.hints().is_empty(), "two programs");
        desk.misses("pc c", "jq");
        assert_eq!([("c".to_owned(), "jq is missing on pc: 2 Claudes needed it. Install it once".to_owned())], *desk.hints());
        let hint = desk.store.at_work("c").unwrap().idea(desk.now).unwrap().clone();
        assert!(hint.say.starts_with("jq is not installed here") && text::len(&hint.say) <= 240, "{}", hint.say);
        // And never again.
        desk.wait(11 * MINUTE);
        desk.tend();
        for chat in ["pc a", "pc c", "pc d", "pc e"] {
            desk.misses(chat, "jq");
            assert!(desk.hints().is_empty(), "{chat}");
        }
    }

    #[test]
    fn a_chat_that_has_another_session_is_the_same_one() {
        let mut desk = Desk::new();
        let of = |thread: &str| SessionReport { t3_environment: Some("e".into()), t3_thread: Some(thread.into()), ..missed("jq .", "jq") };
        desk.tell("pc a", of("t"));
        desk.tell("pc b", of("t"));
        assert!(desk.hints().is_empty());
        desk.tell("pc c", of("u"));
        assert_eq!("c", desk.hints()[0].0);
    }

    #[test]
    fn a_success_makes_it_good() {
        let mut desk = Desk::new();
        desk.misses("pc a", "jq");
        desk.uses("pc b", "cat a.json | jq .");
        desk.misses("pc c", "jq");
        assert!(desk.hints().is_empty(), "a success in between");
        desk.uses("box x", "jq .");
        desk.misses("pc d", "jq");
        assert_eq!("d", desk.hints()[0].0, "a success on another computer says nothing");
        desk.uses("pc b", "cat a.json | jq . | head");
        assert_eq!("d", desk.hints()[0].0, "head has gone well, and nobody knows about jq");
        desk.uses("pc b", "jq . a.json");
        assert!(desk.hints().is_empty());
    }

    #[test]
    fn what_is_more_important_comes_first() {
        let mut desk = Desk::new();
        let tell = |desk: &mut Desk, change| desk.tell("pc b", change);
        desk.misses("pc a", "jq");
        desk.tell("pc a", SessionReport { status: Some(SessionStatus::Finished), ..Default::default() });
        let worry = |desk: &Desk| Worry { head: "It is off track".into(), seen: String::new(), say: "Stop.".into(), task_sent_at: desk.store.at_work("b").unwrap().task_sent_at, is_over: false };
        tell(&mut desk, step("ls"));
        // A warning or another tip of the teacher.
        let other = worry(&desk);
        desk.store.set_worry("b", Some(other.clone()));
        desk.misses("pc b", "jq");
        assert!(desk.store.at_work("b").unwrap().idea.is_none());
        desk.store.set_worry("b", None);
        desk.store.set_idea("b", Some(other.clone()));
        desk.tend();
        assert_eq!(Some(other), desk.store.at_work("b").unwrap().idea);
        desk.store.set_idea("b", None);
        // Something else goes wrong that only the person can change.
        let full = SessionReport { trouble: Some(Trouble { kind: "disk".into(), about: String::new() }), ..step("make") };
        tell(&mut desk, full.clone());
        assert!(desk.hints().is_empty());
        tell(&mut desk, step("make"));
        assert_eq!("b", desk.hints()[0].0);
        (0..5).for_each(|_| tell(&mut desk, step("ls")));
        // Nobody has read it after some seconds, so it comes back.
        tell(&mut desk, full);
        assert!(desk.hints().is_empty() && desk.store.at_work("b").unwrap().idea.is_none());
        tell(&mut desk, step("make"));
        assert_eq!("b", desk.hints()[0].0);
        // The person wants no tips.
        desk.is_wanted = false;
        desk.tend();
        assert!(desk.hints().is_empty());
    }

    #[test]
    fn it_is_over_once_the_person_has_seen_it() {
        let mut desk = Desk::new();
        ["pc a", "pc b"].iter().for_each(|chat| desk.misses(chat, "jq"));
        // They have sent it, or need it not.
        assert!(desk.store.end_idea("b"));
        desk.tend();
        desk.misses("pc c", "jq");
        assert!(desk.hints().is_empty());
        // Another program on the same card waits until the message has arrived there.
        ["pc a", "pc b"].iter().for_each(|chat| desk.misses(chat, "rg"));
        assert_eq!("a", desk.hints()[0].0);
        // A helper that starts again knows both.
        let mut again = Programs::default();
        desk.store.snapshot().iter().for_each(|s| again.recall(s, &Place::of(s, false), desk.now));
        desk.programs = again;
        ["pc c", "pc d"].iter().for_each(|chat| desk.misses(chat, "jq"));
        assert!(!desk.hints().iter().any(|(_, head)| head.starts_with("jq")), "{:?}", desk.hints());
    }

    #[test]
    fn only_names_of_programs_count() {
        for (word, name) in [("jq", Some("jq")), ("jq.exe", Some("jq")), ("python3.11", Some("python3.11")), ("clang-format", Some("clang-format")), ("g++", Some("g++")), ("./jq", None), ("/opt/jq", None), ("run.sh", None),
            ("C:\\jq", None), ("$KEY", None), ("KEY=abc", None), ("sk-ant-api03-abcdefghijkl", None), ("AbC123", None), ("x", None), ("", None), ("1234", None), ("grep", None), ("jq…", None), ("jq\u{200B}", None)] {
            assert_eq!(name, name_of(word), "{word}");
        }
        for (command, is_ours) in [("jq .", true), ("cat a | jq . | head", true), ("cd a; ls; cat b; wc c; jq .", true), ("sudo jq", true), ("ssh box jq .", false), ("docker exec a jq .", false), ("npm run build", false)] {
            assert_eq!(is_ours, missing_in(&missed(command, "jq")).is_some(), "{command}");
        }
        let other = SessionReport { trouble: Some(Trouble { kind: "package".into(), about: "jq".into() }), ..step("jq .") };
        assert_eq!(None, missing_in(&other));
    }

    #[test]
    fn only_a_program_that_has_surely_run_was_used() {
        for (command, is_used) in [("jq .", true), ("cd a && cat b | jq .", true), ("X=1 jq . 2>/dev/null", true), ("jq .; ", true), ("jq . | head", false), ("jq . || true", false), ("rg a || jq .", false), ("! jq .", false),
            ("echo $(jq .)", false), ("echo \"$(jq .)\"", false), ("jq . &", false), ("if jq .; then ls; fi", false), ("jq . <<E\na\nE\nls", false), ("command -v jq || echo no", false)] {
            assert_eq!(is_used, used_in(&step(command)).as_deref() == Some("jq"), "{command}");
        }
        assert_eq!(None, used_in(&step(&format!("cat {} | jq .", "a".repeat(400)))));
        assert_eq!(None, used_in(&missed("jq .", "jq")));
        assert_eq!(None, used_in(&SessionReport { detail: Some("Read: jq".into()), ..step("jq .") }));
        assert_eq!(None, used_in(&SessionReport { job: Some(classroom_core::Job { id: "1".into(), words: String::new(), at: START }), ..step("jq .") }), "it still runs");
    }
}
