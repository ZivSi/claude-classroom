//! Questions about the program itself, behind the "?" of the page: a new Claude reads docs/GUIDE.md and answers. This place
//! asks a model when the person clicks "Ask" or "How can I improve?", and for the "Teacher checks" and the rules of the person, two
//! switches that are off at first (`plugin/watch.rs`, `plugin/way_asks.rs`). The program itself opens no connection for it: it starts Claude Code, which has its own.
//!
//! That Claude has no tools, no MCP servers and none of the person's settings and hooks. So it can touch nothing, costs little and does not
//! sit in the room itself.

use crate::files::paths_equal;
use crate::plugin::folders_of;
use crate::restart::{end_all, find_claude, has_own_key, inherited_from, own_servers, quiet};
use crate::{local_files, log};
use classroom_core::text;
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::thread::{sleep, Builder};
use std::time::{Duration, Instant};

pub const GUIDE: &str = include_str!("../../../docs/GUIDE.md");

pub const MAX_QUESTION: usize = 2000;
pub const MAX_ANSWER: usize = 12_000;
/// So many questions and answers from before go along.
const MAX_BEFORE: usize = 3;
const PATIENCE: Duration = Duration::from_secs(90);

const RULES: &str = "You are the help of the program Claude Classroom. Below is its guide, and then a question of the person who uses it. Answer from the \
    guide only. If the guide does not say it, say that you do not know it, and never guess. Use simple, short words and at most about 120 words. Begin with \
    the answer itself. Use the names of buttons as the guide has them, in bold. Plain Markdown is fine, but no links and no headings. Answer in the \
    language of the question. Do not speak of \"the guide\" unless something is missing in it.";
/// The guide tells of the room as it is without this switch.
const SERIOUS: &str = "The person has switched on \"Serious mode\" in Settings. Now there is no sofa, no high five, no waving and no game controller, and everybody \
    walks normally. The button \"Send to sofa\" is called \"Remove Claude\": that Claude leaves the room, and its thread in T3 Code is settled. If the person \
    brings the thread back in T3 Code, the Claude is back at its table. So never write the word sofa, unless the person asks about it.";
/// The same with only the sofa switched off.
const NO_SOFA: &str = "The person has switched off the sofa in Settings. The button \"Send to sofa\" is called \"Remove Claude\": that Claude leaves the room, and its \
    thread in T3 Code is settled. If the person brings the thread back in T3 Code, the Claude is back at its table. So never write the word sofa, unless the person asks about it.";

/// How the room differs from the guide.
#[derive(Clone, Copy, PartialEq)]
pub enum Mood {
    Usual,
    NoSofa,
    Serious,
}

impl Mood {
    pub fn of(is_serious: bool, is_bare: bool) -> Mood {
        if is_serious { Mood::Serious } else if is_bare { Mood::NoSofa } else { Mood::Usual }
    }
}

/// Who is asked, and for what.
pub struct Job {
    pub model: &'static str,
    role: &'static str,
}

pub const HELP: Job = Job { model: "haiku", role: ROLE };
/// It has to understand a whole day, and the person said that it may cost more.
pub const TEACH: Job = Job { model: "sonnet", role: "You look at how somebody works with Claude Code and give them short, useful tips. You have no tools." };

/// It judges the work of another Claude.
pub const WATCH: Job = Job { model: "sonnet", role: "You watch over the work of an AI that writes code, and judge whether it gets on. You have no tools." };

/// It words what the person would ask, by their own rules, and hears what they decide (`plugin/way_asks.rs`).
pub const WAY: Job = Job { model: "sonnet", role: "You know how a person likes the work of their AIs to be done, and help them to say so. You have no tools." };

/// Without quotes, percent signs or line breaks: on Windows, Claude Code can be a script, and those can change on their way into it.
const ROLE: &str = "You explain the program Claude Classroom to the person who uses it. You have no tools. Answer briefly, in simple words.";

/// What the page sends.
#[derive(Deserialize)]
pub struct Question {
    question: String,
    #[serde(default)]
    before: Vec<Before>,
}

#[derive(Deserialize)]
struct Before {
    q: String,
    a: String,
}

impl Question {
    /// All that the Claude is told, whichever way it is asked. None: there is no question, or a much too long one.
    pub fn text(&self, mood: Mood) -> Option<String> {
        let question = readable(&self.question, usize::MAX);
        if question.is_empty() || text::len(&question) > MAX_QUESTION {
            return None;
        }
        // The guide comes first and is the same each time, which makes the next question cheaper.
        let mut all = format!("{RULES}\n\n<guide>\n{GUIDE}\n</guide>\n");
        for one in self.before.iter().skip(self.before.len().saturating_sub(MAX_BEFORE)) {
            all += &format!("\nEarlier question: {}\nYour answer: {}\n", readable(&one.q, MAX_QUESTION), readable(&one.a, MAX_ANSWER / 3));
        }
        match mood {
            Mood::Usual => {}
            Mood::NoSofa => all += &format!("\n{NO_SOFA}\n"),
            Mood::Serious => all += &format!("\n{SERIOUS}\n"),
        }
        Some(format!("{all}\nQuestion: {question}\n"))
    }
}

/// Only what the person can see.
pub fn readable(words: &str, most: usize) -> String {
    words.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| *c == '\n' || !c.is_control() && !text::is_unseen(*c)).take(most).collect::<String>().trim().to_owned()
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// There is no Claude Code here.
    NoClaude,
    SignedOut,
    /// It works with a server of its own, and only its settings have the key for that.
    OwnServer,
    /// It cannot promise to leave everything alone.
    TooOld,
    UsedUp,
    NoConnection,
    Slow,
    /// Nobody waits for the answer any more.
    Left,
    /// For the log. It never has words of the person in it.
    Other(String),
}

impl Problem {
    /// Another way to ask can still work.
    fn is_about_this_way(&self) -> bool {
        !matches!(self, Problem::Left | Problem::Slow)
    }

    fn words(&self) -> &'static str {
        match self {
            Problem::NoClaude => "No Claude Code was found on this computer. Connect another one in Settings, and a Claude there answers.",
            Problem::SignedOut => "Claude Code is signed out on this computer. Sign in there, then ask again.",
            Problem::OwnServer => "Claude Code on this computer works with a server of its own, so it was not asked. Connect another computer in Settings, and a Claude there answers.",
            Problem::TooOld => "Claude Code on this computer is too old for this. Update it, then ask again.",
            Problem::UsedUp => "Your Claude limit is used up. Ask again when it resets.",
            Problem::NoConnection => "Claude cannot be reached right now. Try again.",
            Problem::Slow => "Claude took too long. Try again.",
            Problem::Left | Problem::Other(_) => "Claude gave no answer. Try again.",
        }
    }
}

/// One way to ask a Claude: (our folder, what it is asked, its job, whether somebody still waits for the answer).
pub type Way = fn(&Path, &str, &Job, &dyn Fn() -> bool) -> Result<String, Problem>;

/// The same with the Claudes of T3 Code on another computer: often, this one has no Claude Code. None: no computer is connected.
pub type Elsewhere<'a> = &'a dyn Fn(&str, &Job, &dyn Fn() -> bool) -> Option<Result<String, Problem>>;

/// Takes one question at a time.
pub struct Desk {
    /// Tried one after the other, until one of them has an answer.
    pub ways: Vec<Way>,
    is_busy: AtomicBool,
}

impl Default for Desk {
    fn default() -> Desk {
        Desk { ways: vec![ask_here], is_busy: AtomicBool::new(false) }
    }
}

/// Free again, whatever happens.
struct Turn<'a>(&'a AtomicBool);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Desk {
    /// Before the helper ends: the Claude that it has started, or the chat on another computer, would stay behind without it.
    pub fn finish(&self, patience: Duration) {
        let end = Instant::now() + patience;
        while self.is_busy.load(Ordering::Acquire) && Instant::now() < end {
            sleep(Duration::from_millis(20));
        }
    }

    /// The answer as Markdown, or what the person should know.
    pub fn answer(&self, state_dir: &Path, question: &Question, mood: Mood, elsewhere: Elsewhere, is_wanted: &dyn Fn() -> bool) -> Result<String, &'static str> {
        self.ask(state_dir, &question.text(mood).ok_or("Write a question of up to 2,000 letters.")?, &HELP, elsewhere, is_wanted)
    }

    pub fn ask(&self, state_dir: &Path, text: &str, job: &Job, elsewhere: Elsewhere, is_wanted: &dyn Fn() -> bool) -> Result<String, &'static str> {
        if self.is_busy.swap(true, Ordering::Acquire) {
            return Err("Claude still answers another question. Ask again in a moment.");
        }
        let _turn = Turn(&self.is_busy);
        let mut problem = Problem::NoClaude;
        for way in &self.ways {
            match way(state_dir, text, job, is_wanted) {
                Ok(answer) => return Ok(answer),
                Err(why) => problem = why,
            }
            if !problem.is_about_this_way() {
                break;
            }
        }
        if problem.is_about_this_way() {
            match elsewhere(text, job, is_wanted) {
                Some(Ok(answer)) => return Ok(answer),
                Some(Err(why)) => problem = why,
                None => {}
            }
        }
        match &problem {
            Problem::Left => {}
            Problem::Other(why) => log(state_dir, &format!("guide: {why}")),
            other => log(state_dir, &format!("guide: {other:?}")),
        }
        Err(problem.words())
    }
}

/// An option of Claude Code with its value, and whether it has to be there. An older version may not know the others.
type Choice = (&'static str, Option<&'static str>, bool);
const CHOICES: [Choice; 7] = [
    ("--print", None, true),
    ("--output-format", Some("json"), true),
    // Without these two, it could touch something, or our own hooks would show it in the room.
    ("--tools", Some(""), true),
    ("--setting-sources", Some(""), true),
    ("--strict-mcp-config", None, false),
    ("--no-session-persistence", None, false),
    ("--disable-slash-commands", None, false),
];

/// With the Claude Code of this computer.
fn ask_here(state_dir: &Path, text: &str, job: &Job, is_wanted: &dyn Fn() -> bool) -> Result<String, Problem> {
    let claude = find_claude().ok_or(Problem::NoClaude)?;
    let mut folders = folders_of(state_dir);
    if folders.is_empty() {
        folders.push(local_files::default_config_dir());
    }
    let end = Instant::now() + PATIENCE;
    let mut result = Err(Problem::SignedOut);
    // T3 Code can have accounts of its own, and only one of them may be signed in.
    for folder in &folders {
        result = ask_with(&claude, folder, state_dir, (text, job), end, is_wanted);
        if !matches!(result, Err(Problem::SignedOut | Problem::OwnServer)) {
            break;
        }
    }
    result
}

fn ask_with(claude: &Path, config: &str, state_dir: &Path, (text, job): (&str, &Job), end: Instant, is_wanted: &dyn Fn() -> bool) -> Result<String, Problem> {
    if has_own_key(config) {
        return Err(Problem::OwnServer);
    }
    let mut choices = CHOICES.to_vec();
    choices.extend([("--model", Some(job.model), true), ("--system-prompt", Some(job.role), false)]);
    loop {
        let (said, errors) = run(claude, config, &choices, state_dir, text, end, is_wanted)?;
        // It says so at once, before it asks anybody.
        let unknown = errors.lines().filter_map(|l| l.split_once("unknown option '")).find_map(|(_, rest)| choices.iter().position(|c| rest.split('\'').next() == Some(c.0)));
        match unknown {
            Some(at) if choices[at].2 => return Err(Problem::TooOld),
            Some(at) => drop(choices.remove(at)),
            None => return understand(&said, &errors),
        }
    }
}

/// What it wrote, and what went wrong.
fn run(claude: &Path, config: &str, choices: &[Choice], state_dir: &Path, text: &str, end: Instant, is_wanted: &dyn Fn() -> bool) -> Result<(String, String), Problem> {
    let mut command = quiet(claude);
    for (name, value, _) in choices {
        command.arg(name).args(*value);
    }
    // Thinking and everything on the side would only cost.
    command.env("MAX_THINKING_TOKENS", "0").env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1").env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
    // Nothing of another account, whose hook has started the helper.
    for name in folders_of(state_dir).iter().filter(|other| !paths_equal(other, config)).flat_map(|other| inherited_from(other)) {
        command.env_remove(name);
    }
    // Its settings are left out, but not where they send everything.
    command.envs(own_servers(config));
    if paths_equal(config, &local_files::default_config_dir()) {
        command.env_remove("CLAUDE_CONFIG_DIR");
    } else {
        command.env("CLAUDE_CONFIG_DIR", config);
    }
    // No project, so that no CLAUDE.md of one comes along.
    let place = Some(state_dir.join("plugin")).filter(|dir| dir.is_dir()).unwrap_or_else(std::env::temp_dir);
    command.current_dir(place).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let failed = |e: std::io::Error| Problem::Other(format!("Claude Code could not be started: {e}"));
    let mut child = command.spawn().map_err(failed)?;
    let (said, errors) = (child.stdout.take().map(listen), child.stderr.take().map(listen));
    if let Some(mut input) = child.stdin.take() {
        // Only through the pipe. It may not read at once, and nobody waits for that.
        let text = text.to_owned();
        let _ = Builder::new().stack_size(64 * 1024).spawn(move || input.write_all(text.as_bytes()));
    }
    let problem = loop {
        match child.try_wait() {
            Ok(Some(_)) => break None,
            Err(e) => break Some(failed(e)),
            Ok(None) if !is_wanted() => break Some(Problem::Left),
            Ok(None) if Instant::now() >= end => break Some(Problem::Slow),
            Ok(None) => sleep(Duration::from_millis(50)),
        }
    };
    if let Some(problem) = problem {
        end_all(&mut child);
        return Err(problem);
    }
    // Something that it left behind can hold the pipe open.
    let words = |from: Option<Receiver<String>>| from.and_then(|from| from.recv_timeout(Duration::from_secs(2)).ok()).unwrap_or_default();
    Ok((words(said), words(errors)))
}

fn listen(pipe: impl Read + Send + 'static) -> Receiver<String> {
    let (tell, told) = channel();
    let work = move || {
        let mut all = Vec::new();
        let mut pipe = pipe;
        let _ = pipe.by_ref().take(512 * 1024).read_to_end(&mut all);
        let _ = tell.send(String::from_utf8_lossy(&all).into_owned());
        let _ = std::io::copy(&mut pipe, &mut std::io::sink()); // Or it would wait for us.
    };
    let _ = Builder::new().stack_size(64 * 1024).spawn(work);
    told
}

fn understand(said: &str, errors: &str) -> Result<String, Problem> {
    let result = said.lines().rev().find_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok()).filter(|r| r["result"].is_string() || r["is_error"].is_boolean());
    let words = result.as_ref().and_then(|r| r["result"].as_str()).unwrap_or_default().trim();
    if result.as_ref().is_some_and(|r| r["is_error"] == false) && !words.is_empty() {
        return Ok(words.chars().take(MAX_ANSWER).collect());
    }
    let why = [words, if result.is_none() { said } else { "" }, errors].join(" ").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| why.contains(w));
    Err(if has(&["logged in", "/login", "authenticat", "oauth", "api key", "401"]) {
        Problem::SignedOut
    } else if has(&["limit", "credit balance", "429"]) {
        Problem::UsedUp
    } else if has(&["overloaded", "connect", "timed out", "timeout", "fetch failed", "unavailable", "server error"]) {
        Problem::NoConnection
    } else {
        // Its own words could repeat the question, which is nobody else's business.
        Problem::Other(format!("Claude Code gave no answer: {}", result.as_ref().map_or("it wrote no JSON", |r| r["subtype"].as_str().unwrap_or("no reason"))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(json: &str) -> Question {
        serde_json::from_str(json).unwrap()
    }

    /// It goes along with each question, so each letter costs tokens.
    #[test]
    fn the_guide_is_short_and_knows_the_buttons() {
        assert!(text::len(GUIDE) <= 16_000, "{}", text::len(GUIDE));
        let page = include_str!("../../../plugin/page/index.html");
        for name in ["Next step", "Suggestions", "Advanced monitoring", "Timeline", "Settings", "Whole room"] {
            assert!(page.contains(name) && GUIDE.contains(&format!("**{name}**")), "{name}");
        }
        let script = include_str!("../../../plugin/page/room.js");
        for name in ["Open in T3 Code", "By the way", "Clear the sofa", "Use its own name"] {
            assert!(script.contains(name) && GUIDE.contains(&format!("**{name}**")), "{name}");
        }
        assert!(!GUIDE.contains("</guide>"));
    }

    #[test]
    fn the_text_has_the_guide_the_last_questions_and_the_question() {
        let text = question(r#"{"question":" What is a\u200b ghost?\u0007 ","before":[{"q":"q1","a":"a1"},{"q":"q2","a":"a2"},{"q":"q3","a":"a3"},{"q":"q4","a":"a4"}]}"#).text(Mood::Usual).unwrap();
        assert!(text.starts_with(RULES) && text.contains(GUIDE) && text.ends_with("Your answer: a4\n\nQuestion: What is a ghost?\n"), "{text}");
        assert!(!text.contains("q1") && text.contains("Earlier question: q2\nYour answer: a2\n"));
        assert!(!text.contains(SERIOUS));
        let serious = question(r#"{"question":"Why?"}"#).text(Mood::Serious).unwrap();
        let bare = question(r#"{"question":"Why?"}"#).text(Mood::of(false, true)).unwrap();
        assert!(bare.contains("switched off the sofa") && !bare.contains("walks normally") && Mood::of(true, true) == Mood::Serious);
        assert!(serious.contains("called \"Remove Claude\"") && serious.ends_with("\nQuestion: Why?\n"));
        let of = |words: String| Question { question: words, before: Vec::new() }.text(Mood::Usual);
        assert!(of(" \n ".into()).is_none() && of("é".repeat(MAX_QUESTION)).is_some() && of("é".repeat(MAX_QUESTION + 1)).is_none());
        assert!(serde_json::from_str::<Question>("{}").is_err());
    }

    #[test]
    fn only_a_real_answer_is_one() {
        assert_eq!(Ok("A **sofa**.".into()), understand(r#"{"type":"result","is_error":false,"result":" A **sofa**. "}"#, "a warning about a limit"));
        let error = |words: &str| understand(&serde_json::json!({ "is_error": true, "subtype": "success", "result": words }).to_string(), "").unwrap_err();
        assert_eq!(Problem::SignedOut, error("Not logged in \u{b7} Please run /login"));
        assert_eq!(Problem::UsedUp, error("You've hit your session limit \u{b7} resets 3:45pm"));
        assert_eq!(Problem::NoConnection, error("API Error: 529 Overloaded."));
        assert!(matches!(error("What about my secret plan?"), Problem::Other(why) if !why.contains("secret")));
        assert!(matches!(understand("", ""), Err(Problem::Other(_))) && matches!(understand("[1]\n\"x\"\n7", ""), Err(Problem::Other(_))));
        assert!(matches!(understand(r#"{"is_error":false,"result":""}"#, ""), Err(Problem::Other(_))));
        assert_eq!(MAX_ANSWER, understand(&serde_json::json!({ "is_error": false, "result": "é".repeat(MAX_ANSWER + 5) }).to_string(), "").unwrap().chars().count());
    }

    #[test]
    fn the_ways_are_tried_one_after_the_other_and_one_question_at_a_time() {
        let ask = question(r#"{"question":"Why?"}"#);
        let yes: Way = |_, text, _, _| Ok(text[text.len() - 15..].to_owned());
        let nobody: Way = |_, _, _, _| Err(Problem::NoClaude);
        let left: Way = |_, _, _, _| Err(Problem::Left);
        let desk = |ways: &[Way]| Desk { ways: ways.to_vec(), ..Desk::default() };
        let here = Path::new("/nowhere");
        assert_eq!(Ok("Question: Why?\n".into()), desk(&[nobody, yes]).answer(here, &ask, Mood::Usual, &|_, _, _| None, &|| true));
        assert_eq!(Err(Problem::NoClaude.words()), desk(&[nobody]).answer(here, &ask, Mood::Usual, &|_, _, _| None, &|| true));
        assert_eq!(Err(Problem::Left.words()), desk(&[left, yes]).answer(here, &ask, Mood::Usual, &|_, _, _| None, &|| true));
        let busy = Desk { ways: vec![yes], is_busy: AtomicBool::new(true) };
        // A computer far away is asked last, and not when nobody waits any more.
        let far = |text: &str, _: &Job, _: &dyn Fn() -> bool| Some(Ok(format!("far {}", text.len() > 100)));
        assert_eq!(Ok("far true".into()), desk(&[nobody]).answer(here, &ask, Mood::Usual, &far, &|| true));
        assert_eq!(Ok("Question: Why?\n".into()), desk(&[yes]).answer(here, &ask, Mood::Usual, &far, &|| true));
        assert!(desk(&[left]).answer(here, &ask, Mood::Usual, &far, &|| true).is_err());
        assert_eq!(Err(Problem::UsedUp.words()), desk(&[nobody]).answer(here, &ask, Mood::Usual, &|_, _, _| Some(Err(Problem::UsedUp)), &|| true));
        assert!(busy.answer(here, &ask, Mood::Usual, &|_, _, _| None, &|| true).unwrap_err().contains("another question"));
    }

    #[cfg(unix)]
    mod with_a_program {
        use super::*;
        use crate::testing::TempDir;
        use std::os::unix::fs::PermissionsExt;

        /// Asks a made-up `claude`. `$out` is a folder for what it was told.
        fn ask(temp: &TempDir, script: &str, patience: Duration, is_wanted: &dyn Fn() -> bool) -> Result<String, Problem> {
            let claude = temp.path("claude");
            std::fs::create_dir_all(temp.path("plugin")).unwrap();
            std::fs::write(&claude, format!("#!/bin/sh\nout='{}'\n{script}\n", temp.path(""))).unwrap();
            std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
            ask_with(Path::new(&claude), &temp.path("config"), Path::new(&temp.path("")), ("Why `rm x` $HOME?", &HELP), Instant::now() + patience, is_wanted)
        }
        const LONG: Duration = Duration::from_secs(20);

        #[test]
        fn the_question_goes_only_through_the_pipe_and_it_can_touch_nothing() {
            let temp = TempDir::new();
            std::fs::create_dir_all(temp.path("config")).unwrap();
            std::fs::write(temp.path("config/settings.json"), r#"{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:9"}}"#).unwrap();
            let script = r#"for a in "$@"; do echo "[$a]"; done > $out/args; cat > $out/in; env > $out/env; pwd > $out/pwd; echo '{"is_error":false,"result":"Yes"}'"#;
            assert_eq!(Ok("Yes".into()), ask(&temp, script, LONG, &|| true));
            let read = |name: &str| std::fs::read_to_string(temp.path(name)).unwrap();
            assert_eq!("Why `rm x` $HOME?", read("in"));
            let args = read("args");
            assert!(args.contains("[--tools]\n[]\n[--setting-sources]\n[]\n[--strict-mcp-config]\n[--no-session-persistence]\n"), "{args}");
            assert!(!args.contains("rm x") && args.contains("[--model]\n[haiku]\n"));
            assert!(read("pwd").trim_end().ends_with("/plugin"));
            let env = read("env");
            assert!(env.contains(&format!("CLAUDE_CONFIG_DIR={}\n", temp.path("config"))) && env.contains("ANTHROPIC_BASE_URL=http://127.0.0.1:9\n"));
            // The person's login would go to that server instead of the key that belongs to it.
            std::fs::remove_file(temp.path("args")).unwrap();
            for own in [r#"{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:9","ANTHROPIC_AUTH_TOKEN":"secret"}}"#, r#"{"apiKeyHelper":"x","env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:9"}}"#] {
                std::fs::write(temp.path("config/settings.json"), own).unwrap();
                assert_eq!(Err(Problem::OwnServer), ask(&temp, script, LONG, &|| true));
            }
            assert!(!Path::new(&temp.path("args")).exists(), "it was not even started");
        }

        #[test]
        fn an_older_version_works_as_long_as_it_stays_harmless() {
            let temp = TempDir::new();
            let without = |option: &str| format!(r#"for a in "$@"; do [ "$a" = {option} ] && echo "error: unknown option '$a'" >&2 && exit 1; done; echo '{{"is_error":false,"result":"Yes"}}'"#);
            for option in ["--no-session-persistence", "--system-prompt"] {
                assert_eq!(Ok("Yes".into()), ask(&temp, &without(option), LONG, &|| true), "{option}");
            }
            for option in ["--tools", "--setting-sources"] {
                assert_eq!(Err(Problem::TooOld), ask(&temp, &without(option), LONG, &|| true), "{option}");
            }
        }

        #[test]
        fn it_ends_when_nobody_waits_or_it_takes_too_long() {
            let temp = TempDir::new();
            let script = "echo $$ > $out/pid; sleep 60 & wait";
            let start = Instant::now();
            assert_eq!(Err(Problem::Slow), ask(&temp, script, Duration::from_millis(400), &|| true));
            assert_eq!(Err(Problem::Left), ask(&temp, script, LONG, &|| start.elapsed() < Duration::from_secs(1)));
            let pid: i32 = std::fs::read_to_string(temp.path("pid")).unwrap().trim().parse().unwrap();
            assert!(!Path::new(&format!("/proc/{pid}")).exists() && start.elapsed() < Duration::from_secs(10));
        }
    }
}
