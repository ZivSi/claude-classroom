//! Ways to make a Claude work better: a message that is ready to be sent, and when it helps. Each comes from Anthropic's own guides or from a
//! paper, and docs/BOOSTS.md says from which. None of them needs the internet: Claude can work where there is none. Which one fits is worked out from the reported steps, so it costs nothing until one is sent.

use crate::insight::{Mood, ALL_TESTS, FAILS_OFTEN, FIXES_BLINDLY, FIXES_FAIL, GUESSES, HANGS, HAS_NO_IDEA, LONG_PART, LONG_STEP, NOT_CLEAR, NO_RESULT, ONE_FILE,
    REPEATS, TESTS_PASSED};
use crate::{text, Session, SessionStatus, Time};
use serde::Serialize;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Boost {
    pub id: &'static str,
    /// At most three words.
    pub name: &'static str,
    /// What it is good for, in one short sentence.
    pub why: &'static str,
    /// What Claude is told.
    pub text: &'static str,
    /// Who found out that it helps. Only the explanation of the suggestions says it, never the card of a Claude.
    #[serde(skip)]
    pub from: &'static str,
    /// The fill of its button in both programs, if it has one of its own. Such a one is always in view, also while the others are folded.
    pub color: &'static str,
}

const PLAIN: Boost = Boost { id: "", name: "", why: "", text: "", from: "", color: "" };

impl Boost {
    /// Between two that go out as one message. The page gets it from here too.
    pub const BETWEEN: &'static str = "\n\n";
}

const TEST: Boost = Boost {
    id: "test", name: "Prove it works",
    why: "A real test finds mistakes that Claude does not see by itself.",
    text: "Check your work by running it: the tests, the build or the program itself. Fix what fails, and show me the command and its output.",
    from: "Anthropic: Claude Code best practices. Papers: CRITIC, Self-Debugging",
    ..PLAIN
};
const REVIEW: Boost = Boost {
    id: "review", name: "Fresh eyes",
    why: "Claude is too kind to its own work. A helper that has not seen the chat is not.",
    text: "Let a subagent with a fresh context review your changes against what I asked for. It should report only gaps that make the result wrong, \
        and skip style. Then fix the real ones.",
    from: "Anthropic: Harness design for long-running apps. Paper: DeepSeekMath-V2",
    ..PLAIN
};
const RETHINK: Boost = Boost {
    id: "rethink", name: "Stop and rethink",
    why: "Writing down why each try failed keeps it from trying the same again.",
    text: "Stop changing things for a moment. List what you have tried and why each try failed. Then name three other possible causes, and test the \
        most likely one first.",
    from: "Paper: Reflexion",
    ..PLAIN
};
const CAUSE: Boost = Boost {
    id: "cause", name: "No shortcuts",
    why: "It should fix the cause, and not bend the test until it passes.",
    text: "Fix the cause of the failure, not the test. Don't change, skip or delete tests, and don't write code that only fits the test's values. \
        If a test itself is wrong, tell me.",
    from: "Anthropic: Prompting best practices. Paper: Qwen3-Coder-Next",
    ..PLAIN
};
const FRESH: Boost = Boost {
    id: "fresh", name: "Sum up, restart",
    why: "In a long chat Claude gets lost. A new chat with one clear summary works better.",
    text: "Put everything into one message that I can paste into a new chat: all that I asked for, what is done, what you have learned, what did not \
        work, and what comes next.",
    from: "Anthropic: Claude Code best practices. Paper: LLMs Get Lost in Multi-Turn Conversation",
    ..PLAIN
};
const STEPS: Boost = Boost {
    id: "steps", name: "Step by step",
    why: "Claude makes fewer mistakes when it finishes one part before the next.",
    text: "Do one part at a time. Check that it works before you begin the next one, and go on until all parts are done.",
    from: "Anthropic: Effective harnesses for long-running agents",
    ..PLAIN
};
const ASK: Boost = Boost {
    id: "ask", name: "Ask me first",
    why: "Claude seldom asks by itself. It guesses, and a wrong guess costs you time.",
    text: "If something that I asked for is unclear, ask me now, at most three short questions, before you change anything. If all is clear, go on.",
    from: "Paper: Ambig-SWE",
    ..PLAIN
};
const NOTES: Boost = Boost {
    id: "notes", name: "Keep notes",
    why: "Its memory is limited. Notes in a file stay.",
    text: "Write into a file progress.md what is done, what is still open, what you decided and how to test it. Keep it up to date while you work.",
    from: "Anthropic: Effective harnesses for long-running agents",
    ..PLAIN
};
const FAN_OUT: Boost = Boost {
    id: "fan-out", name: "Fan out agents",
    why: "Several agents at once are done sooner, and each has its own memory.",
    text: "Split the parts that don't depend on each other among several agents that work at the same time. Never give two agents the same files. \
        At the end, put their results together and check that all of it works.",
    from: "Anthropic: Prompting best practices, Effective context engineering",
    color: "#C9E8F2",
};
const LOOK: Boost = Boost {
    id: "look", name: "Look, don't guess",
    why: "It should read the code before it says something about it.",
    text: "Don't guess. Open the files that matter before you say or change anything, and tell me which lines show that you are right.",
    from: "Anthropic: Prompting best practices",
    ..PLAIN
};
const LIST: Boost = Boost {
    id: "list", name: "Check my wishes",
    why: "What you said early in a chat is easily forgotten. A list brings it back.",
    text: "List everything that I asked for in this chat. Check each point against the real result, and finish what is missing.",
    from: "Paper: LLMs Get Lost in Multi-Turn Conversation",
    ..PLAIN
};
const OFFLINE: Boost = Boost {
    id: "offline", name: "Use what's here",
    why: "Without the internet, the answer is often already on this computer.",
    text: "There is no internet here. Don't search the web or download anything. Use the code, its docs, the source of installed packages and --help. \
        If something is missing, tell me its exact name and version.",
    from: "Anthropic: Claude Code best practices",
    ..PLAIN
};
const THINK: Boost = Boost {
    id: "think", name: "Think harder",
    why: "More thinking helps with hard problems. For easy ones it only costs time.",
    text: "ultrathink about the hardest part of this before you go on.",
    from: "Anthropic: Claude Code best practices",
    ..PLAIN
};

/// Its text asks for what is missing first: tests that pass do not prove that the work is done, and no check that is needed may fall away.
const WRAP_UP: Boost = Boost {
    id: "wrap-up", name: "Wrap up",
    why: "Its tests passed, and it has only looked around since then.",
    text: "Your tests passed and no file has changed since. Is a part of the task or a check that it needs still missing? Then name it and do it. \
        If not, finish now: sum up what you did and how you checked it.",
    from: "Paper: Termination Lag",
    color: "#CDEBD3",
};
const NEEDED_TESTS: Boost = Boost {
    id: "needed-tests", name: "Only needed tests",
    why: "Running all tests takes long, and it does so after each change.",
    text: "While you work, run only the tests that belong to what you change, and a few more if you are not sure which those are. \
        When everything is done, run all tests once and fix what fails.",
    from: "Anthropic: Claude Code best practices, and common sense",
    color: "#E3D5F8",
};

const WAIT: Boost = Boost {
    id: "wait", name: "Don't wait",
    why: "Slow commands can run in the background while Claude goes on.",
    text: "Don't wait for slow commands. Run what takes over two minutes in the background, with a time limit. Go on with other parts meanwhile, \
        and look at the result when it is there.",
    from: "Anthropic: Claude Code docs on background commands",
    ..PLAIN
};

const ALL: [&Boost; 16] = [&WRAP_UP, &NEEDED_TESTS, &TEST, &REVIEW, &RETHINK, &CAUSE, &FRESH, &STEPS, &ASK, &NOTES, &FAN_OUT, &LOOK, &LIST, &OFFLINE,
    &THINK, &WAIT];

/// What the "?" beside the switch "Suggestions" says. The page in T3 Code has the same words (`plugin/page/index.html`). The first are above
/// the cards of `SHOWN`, and the others below them.
pub const ABOUT_SUGGESTIONS: [&str; 3] = [
    "Short messages that help a Claude work better. For example:",
    "The card of a Claude offers the one that fits best, and more behind a button. Pick as many as you like. Nothing is sent until you click.",
    "They come from Anthropic's guides to Claude Code, prompting and long tasks, and from papers: CRITIC, Self-Debugging, Reflexion, \
        DeepSeekMath-V2, Qwen3-Coder-Next, LLMs Get Lost in Multi-Turn Conversation, Ambig-SWE and Termination Lag.",
];
pub const SHOWN: [&Boost; 2] = [&TEST, &RETHINK];

/// The name of each and what it is good for, for the teacher.
pub fn boost_ways() -> impl Iterator<Item = (&'static str, &'static str)> {
    ALL.iter().map(|boost| (boost.name, boost.why))
}

/// As much of a prompt as the reporters tell about.
const TOLD: usize = 300;

/// After somebody has switched a chat to Auto, which stops Claude for a moment.
pub const GO_ON: &str = "Go on with what you were doing.";

/// The ids of those at the start of a prompt, and the rest of it.
pub(crate) fn boosts_in(prompt: &str) -> (Vec<&'static str>, &str) {
    let (mut rest, mut ids) = (prompt.trim(), Vec::new());
    while let Some((id, after)) = ALL.iter().find_map(|boost| Some((boost.id, rest.strip_prefix(boost.text)?))) {
        rest = after.trim_start();
        ids.push(id);
    }
    (ids, rest)
}

/// Words for a test, and for an agent, in the languages that are most likely here.
const TESTS: [&str; 9] = ["test", "tests", "testing", "testen", "testet", "pruebas", "בדיקות", "טסטים", "טסט"];
const AGENTS: [&str; 10] = ["agent", "agents", "subagent", "subagents", "agenten", "subagenten", "agentes", "subagentes", "agenti", "סוכנים"];

/// Whether the person said that it should do without these: "no tests", "don't write any tests". Not "don't break the tests". In doubt, no.
fn forbids(task: &str, what: &[&str]) -> bool {
    const NONE: [&str; 14] = ["no", "without", "skip", "kein", "keine", "keinen", "ohne", "sans", "sin", "senza", "sem", "בלי", "ללא", "אין"];
    const NOT: [&str; 7] = ["don't", "dont", "not", "never", "nicht", "pas", "אל"];
    const DO: [&str; 13] = ["write", "run", "add", "create", "use", "start", "spawn", "launch", "need", "do", "תכתוב", "תריץ", "תשתמש"];
    /// "There are no tests yet", "no tests may fail": that says how it is or has to be.
    const IS: [&str; 15] = ["are", "is", "has", "have", "there's", "gibt", "hat", "hay", "fail", "fails", "break", "failing", "may", "should", "exist"];
    let small = task.to_lowercase().replace('\u{2019}', "'");
    small.split(['.', '!', '?', ',', ';', ':', '\n', '(', ')']).any(|part| {
        let words: Vec<&str> = part.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()).collect();
        words.iter().enumerate().filter(|(_, word)| what.contains(word)).any(|(at, _)| {
            let Some(no) = words[..at].iter().rposition(|w| NONE.contains(w) || NOT.contains(w)).filter(|no| at - no <= 6) else { return false };
            let (before, between) = (no.checked_sub(1).map_or("", |i| words[i]), &words[no + 1..at]);
            if NOT.contains(&words[no]) {
                between.is_empty() || between.iter().any(|w| DO.contains(w))
            } else {
                between.len() <= 2 && !IS.contains(&before) && !words.get(at + 1).is_some_and(|next| IS.contains(next))
            }
        })
    })
}

/// Such a prompt, one or several together, helps with the task that is there. It is no new one.
pub(crate) fn is_boost(prompt: &str) -> bool {
    let (ids, rest) = boosts_in(prompt);
    if rest == GO_ON {
        return true;
    }
    // Several are longer than what is told, so the last one can be cut off, perhaps at a space.
    let is_cut = !rest.is_empty() && text::len(prompt) + 1 >= TOLD && ALL.iter().any(|boost| boost.text.starts_with(rest));
    !ids.is_empty() && (rest.is_empty() || is_cut)
}

/// From here on, Claude's memory counts as full.
const FULL: f64 = 0.85;

/// What helps one session right now.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Boosts {
    /// The one that fits best, if there is a reason for one.
    pub first: Option<&'static Boost>,
    /// How many fit right now, with that one: the first of `all`. The page lights them up.
    pub fits: usize,
    /// All others that make sense.
    pub more: Vec<&'static Boost>,
}

impl Boosts {
    pub fn all(&self) -> impl Iterator<Item = &'static Boost> + '_ {
        self.first.into_iter().chain(self.more.iter().copied())
    }

    /// What goes out with a click, in the order of the list. `picked`: the ids that the person has chosen, or None before the first click, when it
    /// is the one that fits best. It is that again if none of them helps any more. `chosen` in `plugin/page/room.js` does the same.
    pub fn chosen(&self, picked: Option<&[&str]>) -> Vec<&'static Boost> {
        let chosen: Vec<_> = self.all().filter(|boost| picked.is_some_and(|ids| ids.contains(&boost.id))).collect();
        if chosen.is_empty() && picked.is_none_or(|ids| !ids.is_empty()) { self.first.into_iter().collect() } else { chosen }
    }

    /// What is chosen after a click on this one. `turned` in `plugin/page/room.js` does the same.
    pub fn turned(&self, picked: Option<&[&str]>, id: &str) -> Vec<&'static str> {
        let mut chosen = self.chosen(picked);
        let before = chosen.len();
        chosen.retain(|boost| boost.id != id);
        if let Some(new) = self.all().find(|boost| boost.id == id).filter(|_| chosen.len() == before) {
            chosen.push(new);
        }
        chosen.iter().map(|boost| boost.id).collect()
    }

    /// One message with all of these.
    pub fn text(chosen: &[&Boost]) -> String {
        chosen.iter().map(|boost| boost.text).collect::<Vec<_>>().join(Boost::BETWEEN)
    }
}

impl Session {
    pub fn boosts(&self, now: Time) -> Boosts {
        // A question or an error comes first, and has buttons of its own. Whoever has finished needs no boost, and whoever is not heard of gets none.
        if self.status_at(now) != SessionStatus::Working {
            return Boosts::default();
        }
        let is_long = self.fullness().unwrap_or_default() >= 0.6;
        let fitting = self.fitting_boosts(now);
        let first = fitting.first().copied();
        // These two belong to one moment, and would be wrong at any other.
        let insight = self.insight(now);
        let is_now = |head: &str| insight.as_ref().is_some_and(|i| i.head == head);
        // It reads nothing before that step is over.
        if is_now(HANGS) {
            return Boosts::default();
        }
        // Without what a message speaks of, it is wrong: a failure that never came, or a check that has just been made.
        let (has_changed, has_failed) = (self.plan.is_tested().is_some(), |kinds: &[&str]| self.trail.has_failed(kinds));
        let all: [(&'static Boost, bool); 16] = [(&FAN_OUT, self.crew(now).next().is_none()), (&WRAP_UP, is_now(TESTS_PASSED)), (&NEEDED_TESTS, is_now(ALL_TESTS)),
            (&RETHINK, has_failed(&[])), (&STEPS, !is_now(TESTS_PASSED)), (&ASK, !has_changed), (&LOOK, true), (&OFFLINE, has_failed(&["internet", "package"])),
            (&CAUSE, has_failed(&["tests", "build"])), (&TEST, self.trail.has_made() && has_changed && !self.trail.has_passed()), (&REVIEW, has_changed),
            (&LIST, has_changed), (&NOTES, true), (&FRESH, is_long), (&THINK, true), (&WAIT, true)];
        let others = all.iter().filter(|(boost, fits)| *fits && !fitting.contains(boost) && self.may_get(boost)).map(|(boost, _)| *boost);
        let more = fitting.iter().skip(1).copied().chain(others).collect();
        Boosts { first, fits: fitting.len(), more }
    }

    pub(crate) fn best_boost(&self, now: Time) -> Option<&'static Boost> {
        self.fitting_boosts(now).first().copied()
    }

    /// Those that help right now, the best first. Only with a reason that can be seen in its steps or its words: asking for a check again without
    /// one makes answers worse, as papers show.
    fn fitting_boosts(&self, now: Time) -> Vec<&'static Boost> {
        // It has just got one, and needs some steps to follow it.
        if self.trail.is_boosted() {
            return Vec::new();
        }
        // What Claude itself asks for helps more than anything from here, and so does the message of the teacher.
        if self.wish().is_some() || self.worry(now).is_some() || self.waits || self.status_at(now) != SessionStatus::Working {
            return Vec::new();
        }
        let insight = self.insight(now);
        let head = insight.as_ref().map_or("", |i| &i.head);
        let is_stuck = insight.as_ref().is_some_and(|i| i.mood == Mood::Stuck);
        let is_full = self.fullness().unwrap_or_default() >= FULL;
        let all: &[&'static Boost] = match head {
            // It reads nothing before that step is over.
            HANGS => &[],
            FIXES_BLINDLY => &[&LOOK, &RETHINK, &CAUSE],
            FIXES_FAIL => &[&RETHINK, &CAUSE, &LOOK],
            FAILS_OFTEN => &[&RETHINK, &LOOK],
            ONE_FILE => &[&RETHINK, &STEPS],
            NOT_CLEAR => &[&ASK, &LOOK],
            HAS_NO_IDEA => &[&RETHINK, &THINK],
            GUESSES => &[&LOOK, &ASK],
            _ if is_stuck => match self.trail.worst_kind() {
                "internet" | "package" => &[&OFFLINE],
                "tests" => &[&CAUSE, &RETHINK],
                "edit" | "file" => &[&LOOK],
                "time" => &[&WAIT],
                // Only the person can help with a missing password.
                _ if self.trail.can_think_about_it() => &[&RETHINK, &LOOK],
                _ => &[],
            },
            // Whoever is nearly done needs no notes, even with a full memory.
            TESTS_PASSED => &[&WRAP_UP],
            _ if is_full => &[&NOTES, &FRESH],
            // Mostly it looks again and again whether something is ready.
            REPEATS => &[&WAIT, &RETHINK],
            LONG_STEP => &[&WAIT],
            LONG_PART => &[&STEPS, &RETHINK, &FAN_OUT],
            NO_RESULT => &[&RETHINK, &STEPS],
            ALL_TESTS => &[&NEEDED_TESTS],
            _ => &[],
        };
        all.iter().copied().filter(|boost| self.may_get(boost)).collect()
    }

    /// Not what it has just got, and not what the person does not want.
    fn may_get(&self, boost: &Boost) -> bool {
        let no = match boost.id {
            "test" => &TESTS[..],
            "fan-out" | "review" => &AGENTS[..],
            _ => &[],
        };
        !self.trail.has_got(boost.id) && !forbids(&self.task, no)
    }

    /// Whether words can be sent to it while it works. Only T3 Code takes them then.
    pub fn takes_words(&self, now: Time) -> bool {
        self.t3_link().is_some() && matches!(self.status_at(now), SessionStatus::Working | SessionStatus::Quiet | SessionStatus::Finished)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_short_and_complete() {
        let guide = include_str!("../../../docs/BOOSTS.md");
        for (i, boost) in ALL.iter().enumerate() {
            assert!(boost.name.split(' ').count() <= 3 && boost.why.len() <= 90 && boost.text.len() <= 260, "{}", boost.id);
            assert!(!boost.text.contains("  ") && boost.text.ends_with('.') && boost.why.ends_with('.') && !boost.from.is_empty(), "{}", boost.id);
            assert!(ALL[..i].iter().all(|other| other.id != boost.id && other.name != boost.name));
            let says = boost.text.to_lowercase();
            assert!(boost.id == "offline" || !["web", "internet", "online", "download", "install", "http"].iter().any(|w| says.contains(w)), "{}", boost.id);
            assert!(guide.contains(&format!("**{}**", boost.name)), "docs/BOOSTS.md says where \"{}\" comes from", boost.name);
        }
    }

    #[test]
    fn what_the_person_does_not_want_is_known_by_its_words() {
        for no in ["Add a filter. Don't write or run any tests.", "Add it, no tests yet please", "Don\u{2019}t test it", "Do not add tests", "Baue es ein, bitte keine Tests schreiben", "Ajoute le champ, sans tests",
            "Agrega un campo, sin tests", "תוסיף כפתור, בלי בדיקות", "Skip the tests"] {
            assert!(forbids(no, &TESTS), "{no}");
        }
        for yes in ["", "Don't break the existing tests", "There are no tests yet. Add some.", "Make sure that no tests fail", "Do not change the API. Write tests", "Fix the tests", "Write it without jQuery, then run the tests", "Es gibt keine Tests",
            "It is not fast. Test it"] {
            assert!(!forbids(yes, &TESTS), "{yes}");
        }
        assert!(forbids("Do it yourself, don't use any sub-agents", &AGENTS) && forbids("Aber ohne Agenten", &AGENTS) && !forbids("Use agents, no tests", &AGENTS));
    }

    #[test]
    fn several_together_are_no_new_task() {
        let together = Boosts::text(&[&FAN_OUT, &CAUSE, &THINK]);
        assert!(is_boost(&together) && is_boost(THINK.text) && is_boost(&Boosts::text(&ALL)));
        // The line breaks and the end get lost on the way.
        assert!(is_boost(&together.replace('\n', " ")) && is_boost(text::head(&together, TOLD)));
        for (i, one) in ALL.iter().enumerate() {
            for other in ALL.iter().skip(i + 1) {
                assert!(is_boost(text::head(&Boosts::text(&[one, other, &LOOK]), TOLD)), "{} {}", one.id, other.id);
            }
        }
        for task in ["", "Fix the login", "ultrathink", &format!("{} Then fix the login.", CAUSE.text), &format!("{}\n\nDo", THINK.text),
            text::head(&format!("{together}{}", "x".repeat(TOLD)), TOLD + 200)] {
            assert!(!is_boost(task), "{task}");
        }
    }
}
