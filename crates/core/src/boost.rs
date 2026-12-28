//! Ways to make a Claude work better: a message that is ready to be sent, and when it helps. Each comes from Anthropic's own guides or from a
//! paper, and docs/BOOSTS.md says from which. None of them needs the internet: Claude can work where there is none. Which one fits is worked out from the reported steps, so it costs nothing until one is sent.

use crate::insight::Mood;
use crate::{Session, SessionStatus, Time};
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
    /// Who found out that it helps.
    pub from: &'static str,
}

const TEST: Boost = Boost {
    id: "test", name: "Prove it works",
    why: "A real test finds mistakes that Claude does not see by itself.",
    text: "Check your work by running it: the tests, the build or the program itself. Fix what fails, and show me the command and its output.",
    from: "Anthropic: Claude Code best practices. Papers: CRITIC, Self-Debugging",
};
const REVIEW: Boost = Boost {
    id: "review", name: "Fresh eyes",
    why: "Claude is too kind to its own work. A helper that has not seen the chat is not.",
    text: "Let a subagent with a fresh context review your changes against what I asked for. It should report only gaps that make the result wrong, \
        and skip style. Then fix the real ones.",
    from: "Anthropic: Harness design for long-running apps. Paper: DeepSeekMath-V2",
};
const RETHINK: Boost = Boost {
    id: "rethink", name: "Stop and rethink",
    why: "Writing down why each try failed keeps it from trying the same again.",
    text: "Stop changing things for a moment. List what you have tried and why each try failed. Then name three other possible causes, and test the \
        most likely one first.",
    from: "Paper: Reflexion",
};
const CAUSE: Boost = Boost {
    id: "cause", name: "No shortcuts",
    why: "It should fix the cause, and not bend the test until it passes.",
    text: "Fix the cause of the failure, not the test. Don't change, skip or delete tests, and don't write code that only fits the test's values. \
        If a test itself is wrong, tell me.",
    from: "Anthropic: Prompting best practices. Paper: Qwen3-Coder-Next",
};
const FRESH: Boost = Boost {
    id: "fresh", name: "Sum up, restart",
    why: "In a long chat Claude gets lost. A new chat with one clear summary works better.",
    text: "Put everything into one message that I can paste into a new chat: all that I asked for, what is done, what you have learned, what did not \
        work, and what comes next.",
    from: "Anthropic: Claude Code best practices. Paper: LLMs Get Lost in Multi-Turn Conversation",
};
const COMPACT: Boost = Boost {
    id: "compact", name: "Clear its head",
    why: "The fuller its memory, the more it forgets. This keeps only what matters.",
    text: "/compact Keep what I asked for, all decisions, the changed files, the test commands and what is still open.",
    from: "Anthropic: Effective context engineering. Papers: GLM-5, Lost in the Middle",
};
const STEPS: Boost = Boost {
    id: "steps", name: "Step by step",
    why: "Claude makes fewer mistakes when it finishes one part before the next.",
    text: "Do one part at a time. Check that it works before you begin the next one, and go on until all parts are done.",
    from: "Anthropic: Effective harnesses for long-running agents",
};
const ASK: Boost = Boost {
    id: "ask", name: "Ask me first",
    why: "Claude seldom asks by itself. It guesses, and a wrong guess costs you time.",
    text: "If something that I asked for is unclear, ask me now, at most three short questions, before you change anything. If all is clear, go on.",
    from: "Paper: Ambig-SWE",
};
const NOTES: Boost = Boost {
    id: "notes", name: "Keep notes",
    why: "Its memory is limited. Notes in a file stay.",
    text: "Write into a file progress.md what is done, what is still open, what you decided and how to test it. Keep it up to date while you work.",
    from: "Anthropic: Effective harnesses for long-running agents",
};
const PARALLEL: Boost = Boost {
    id: "parallel", name: "Work in parallel",
    why: "Several things at once are done sooner, and long searches don't fill its memory.",
    text: "Do steps that don't depend on each other at the same time. Give long searches through the files to subagents, and let them send back only a short summary.",
    from: "Anthropic: Prompting best practices, Effective context engineering",
};
const LOOK: Boost = Boost {
    id: "look", name: "Look, don't guess",
    why: "It should read the code before it says something about it.",
    text: "Don't guess. Open the files that matter before you say or change anything, and tell me which lines show that you are right.",
    from: "Anthropic: Prompting best practices",
};
const LIST: Boost = Boost {
    id: "list", name: "Check my wishes",
    why: "What you said early in a chat is easily forgotten. A list brings it back.",
    text: "List everything that I asked for in this chat. Check each point against the real result, and finish what is missing.",
    from: "Paper: LLMs Get Lost in Multi-Turn Conversation",
};
const OFFLINE: Boost = Boost {
    id: "offline", name: "Use what's here",
    why: "Without the internet, the answer is often already on this computer.",
    text: "There is no internet here. Don't search the web or download anything. Use the code, its docs, the source of installed packages and --help. \
        If something is missing, tell me its exact name and version.",
    from: "Anthropic: Claude Code best practices",
};
const THINK: Boost = Boost {
    id: "think", name: "Think harder",
    why: "More thinking helps with hard problems. For easy ones it only costs time.",
    text: "ultrathink about the hardest part of this before you go on.",
    from: "Anthropic: Claude Code best practices",
};

const ALL: [&Boost; 14] = [&TEST, &REVIEW, &RETHINK, &CAUSE, &FRESH, &COMPACT, &STEPS, &ASK, &NOTES, &PARALLEL, &LOOK, &LIST, &OFFLINE, &THINK];

/// What the "?" beside the switch "Suggestions" says. The page in T3 Code has the same words (`plugin/page/index.html`).
pub const ABOUT_SUGGESTIONS: [&str; 4] = [
    "Short messages that help a Claude work better. For example: prove that it works, or stop and rethink.",
    "The card of a Claude offers the one that fits best, and more behind a button. Nothing is sent until you click.",
    "They come from Anthropic's guides and from research papers, also those on GLM, Qwen and DeepSeek. Each one says where it is from.",
    "Fixed rules pick them, no AI and no internet. Only a message that you send costs tokens.",
];

/// Such a prompt helps with the task that is there. It is no new one.
pub(crate) fn is_boost(prompt: &str) -> bool {
    ALL.iter().any(|boost| boost.text == prompt.trim())
}

/// From here on, Claude's memory counts as full.
const FULL: f64 = 0.85;

/// What helps one session right now.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Boosts {
    /// The one that fits best, if there is a reason for one.
    pub first: Option<&'static Boost>,
    /// All others that make sense.
    pub more: Vec<&'static Boost>,
}

impl Session {
    pub fn boosts(&self, now: Time) -> Boosts {
        let is_at_work = match self.status_at(now) {
            SessionStatus::Working | SessionStatus::Quiet => true,
            SessionStatus::Finished => false,
            // A question or an error comes first, and has buttons of its own.
            _ => return Boosts::default(),
        };
        let has_changed = self.plan.is_tested().is_some();
        let full = self.fullness().unwrap_or_default();
        let first = self.best_boost(now);
        let all: &[(&'static Boost, bool)] = if is_at_work {
            &[(&RETHINK, true), (&STEPS, true), (&ASK, true), (&PARALLEL, true), (&LOOK, true), (&OFFLINE, true), (&CAUSE, true), (&NOTES, true), (&THINK, true)]
        } else {
            &[(&TEST, has_changed), (&REVIEW, has_changed), (&LIST, true), (&RETHINK, true), (&CAUSE, has_changed), (&LOOK, true), (&COMPACT, full >= 0.4),
                (&FRESH, true), (&THINK, true)]
        };
        let more = all.iter().filter(|(boost, fits)| *fits && first != Some(*boost)).map(|(boost, _)| *boost).collect();
        Boosts { first, more }
    }

    /// Only with a reason that can be seen in its steps. Asking for a check again without one makes answers worse, as papers show.
    pub(crate) fn best_boost(&self, now: Time) -> Option<&'static Boost> {
        // What Claude itself asks for helps more than anything from here.
        if self.wish().is_some() {
            return None;
        }
        let insight = self.insight(now);
        let head = insight.as_ref().map_or("", |i| &i.head);
        let is_stuck = insight.as_ref().is_some_and(|i| i.mood == Mood::Stuck);
        let full = self.fullness().unwrap_or_default();
        match self.status_at(now) {
            // It reads nothing before that step is over.
            SessionStatus::Working if head == "One step takes very long" => None,
            SessionStatus::Working if is_stuck && matches!(self.trail.worst_kind(), "network" | "package") => Some(&OFFLINE),
            // Only the person can help with a missing password.
            SessionStatus::Working if is_stuck => self.trail.can_think_about_it().then_some(match self.trail.worst_kind() {
                "tests" => &CAUSE,
                _ => &RETHINK,
            }),
            SessionStatus::Working if full >= FULL => Some(&NOTES),
            SessionStatus::Working if head == "Reading up first" => Some(&ASK),
            SessionStatus::Finished => {
                let (done, all) = self.plan.progress();
                match self.plan.is_tested() {
                    _ if is_stuck && !self.trail.can_think_about_it() => None,
                    _ if is_stuck && full >= 0.6 => Some(&FRESH),
                    _ if is_stuck => Some(&RETHINK),
                    _ if all > done => Some(&STEPS),
                    Some(false) => Some(&TEST),
                    _ if full >= FULL => Some(&COMPACT),
                    Some(true) if self.trail.changed_files() >= 4 => Some(&REVIEW),
                    _ => None,
                }
            }
            _ => None,
        }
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
}
