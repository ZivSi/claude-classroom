//! Turns the JSON that Claude Code gives a hook into a report. Has no side effects.

use crate::action_name::{file_name, name_for};
use crate::asks;
use crate::checks;
use crate::fingerprint;
use crate::json::Json;
use crate::waiting::{self, Task};
use classroom_core::{clean_name, plain_task, shorten, text, Job, ReadDoc, SessionReport, SessionStatus, Standing, StepState, SubAgent, Time, Todo, TodoStep, Trouble};

/// Events registered in settings.json. True means the hook must finish before Claude Code goes on:
/// SessionEnd and Interrupt, because Claude Code may exit or ignores "async" there.
pub const EVENTS: [(&str, bool); 13] = [
    ("SessionStart", false),
    ("UserPromptSubmit", false),
    ("PreToolUse", false),
    ("PermissionRequest", false),
    ("PostToolUse", false),
    ("PostToolUseFailure", false),
    ("Notification", false),
    ("Stop", false),
    ("StopFailure", false),
    ("SubagentStart", false),
    ("SubagentStop", false),
    ("Interrupt", true),
    ("SessionEnd", true),
];

fn owned(hook: &Json, name: &str) -> Option<String> {
    hook.text(name).map(|t| t.into_owned())
}

/// Returns None for events that say nothing about the session's state.
pub fn translate(hook: &Json, sent_at: Time, machine: &str, include_text: bool) -> Option<SessionReport> {
    let session_id = owned(hook, "session_id").filter(|id| !id.is_empty())?;
    let event = hook.text("hook_event_name");
    let event = event.as_deref().unwrap_or("");
    let agent = owned(hook, "agent_id");
    let is_agent = agent.is_some();
    let has_agent = agent.as_ref().is_some_and(|a| !a.is_empty());
    let called = hook.text("tool_name");
    let tool = called.as_deref().unwrap_or("tool");
    let mut report = SessionReport {
        sent_at,
        machine: machine.into(),
        session_id,
        folder: owned(hook, "cwd"),
        // An agent can work in a worktree of its own.
        cwd: if is_agent { None } else { owned(hook, "cwd") },
        // In a subagent's hook, this is the subagent's model.
        model: if is_agent { None } else { owned(hook, "model") },
        plan_mode: if is_agent { None } else { hook.text("permission_mode").map(|mode| mode == "plan") },
        agent: Some(agent.unwrap_or_default()),
        agent_name: if is_agent { owned(hook, "agent_type") } else { None },
        call: called.as_deref().map(|tool| call_id(tool, hook.get("tool_input"))),
        context_size: hook.get("context_window").filter(|_| !is_agent).and_then(|w| w.integer("context_window_size")).filter(|fits| *fits > 0),
        rank: match event {
            "PermissionRequest" => 1,
            "UserPromptSubmit" | "Stop" | "StopFailure" | "Interrupt" => 2,
            "SessionEnd" => 3,
            _ => 0,
        },
        ..SessionReport::default()
    };
    let action = || Some(text::head(&name_for(tool, hook, include_text), 200).to_owned());
    let words = |text: &str| Some(text.to_owned());
    let prefix = if is_agent { "Subagent · " } else { "" };
    let detail = || (include_text && !is_agent).then(|| detail(tool, hook)).flatten();
    let mut say = |status: SessionStatus, activity: Option<String>, action: Option<String>| {
        report.status = Some(status);
        report.activity = activity;
        report.action = action;
    };

    use SessionStatus::*;
    match event {
        // Compaction restarts the session in the middle of a turn: keep the status.
        "SessionStart" if hook.text("source").as_deref() == Some("compact") => {}
        "SessionStart" => say(Idle, words(""), words("")),
        "UserPromptSubmit" => {
            say(Working, words("Thinking"), words(""));
            // The news that an agent or a command is done is no new task: the person's own words stay.
            let prompt = hook.text("prompt");
            report.goes_on = prompt.as_ref().is_some_and(|p| p.trim_start().starts_with("<task-notification>"));
            report.job_done = prompt.as_ref().filter(|p| report.goes_on && p.contains("<status>")).and_then(|p| Some(p.split_once("<task-id>")?.1.split_once('<')?.0.trim().to_owned()));
            report.not_typed = prompt.as_ref().is_some_and(|p| p.starts_with("[T3 Code: "));
            let prompt = prompt.filter(|_| include_text && !report.goes_on);
            report.detail = prompt.as_ref().map(|p| both_ends(&plain_task(p), MAX_PROMPT));
            report.task = prompt.map(|p| text::head(&plain_task(&p), 300).to_owned());
        }
        "PreToolUse" if tool == "AskUserQuestion" => say(NeedsYou, words("Asked you a question"), action()),
        "PreToolUse" if tool == "ExitPlanMode" => say(NeedsYou, words("Plan ready for review"), action()),
        "PreToolUse" => {
            say(Working, Some(prefix.to_owned() + &describe(tool, hook, include_text)), action());
            report.detail = detail();
        }
        "PermissionRequest" => {
            let activity = match tool {
                "AskUserQuestion" => "Asked you a question".to_owned(),
                "ExitPlanMode" => "Plan ready for review".to_owned(),
                _ => format!("Allow {}?", describe(tool, hook, include_text)),
            };
            say(NeedsYou, Some(activity), action());
        }
        // Arrives after the interruption, which already said everything.
        "PostToolUseFailure" if hook.is_true("is_interrupt") => return None,
        "SubagentStart" if has_agent => report.folder = None,
        // An error of the API ends an agent as well. Claude hears of it and goes on: nobody waits for the person.
        "SubagentStop" | "StopFailure" if has_agent => {
            report.agent_done = true;
            report.folder = None;
            report.call = None;
        }
        "PostToolUse" | "PostToolUseFailure" => {
            say(Working, Some(prefix.to_owned() + "Thinking"), action());
            report.action_done = true;
            report.detail = detail();
            report.trouble = trouble(hook, report.action.as_deref().unwrap_or_default(), event == "PostToolUseFailure", include_text);
            report.left = report.trouble.as_ref().and_then(|_| checks::left_in(&hook.text("error")?));
            if include_text {
                (report.tests, report.looks) = checks::of_step(tool, hook, event == "PostToolUseFailure");
            }
            report.pull = checks::pull_of_step(tool, hook).filter(|_| include_text && event == "PostToolUse");
            report.job = job(hook, sent_at, include_text).filter(|_| !is_agent);
            report.job_done = stopped_job(tool, hook).filter(|_| event == "PostToolUse");
            report.todo = todo(tool, hook).filter(|_| include_text && event == "PostToolUse");
            let read = hook.get("tool_input").filter(|i| i.is_object() && include_text && tool == "Read" && event == "PostToolUse");
            if let Some(path) = read.and_then(|r| owned(r, "file_path")).filter(|p| ReadDoc::is_doc(p)) {
                let agent = report.agent.clone().unwrap_or_default();
                report.docs = Some(vec![ReadDoc { path, at: sent_at, agent, agent_name: report.agent_name.clone().unwrap_or_default() }]);
            }
        }
        "Notification" => match hook.text("notification_type").as_deref() {
            // Still marked as working after a minute without input: the report of its end was lost.
            Some("idle_prompt") => {
                say(Finished, words(""), words(""));
                report.if_working = true;
            }
            Some("quota_auto_resume_fired" | "elicitation_complete" | "elicitation_response") => say(Working, words("Thinking"), None),
            // The matching PermissionRequest already said which tool it is, so keep that text.
            Some("permission_prompt" | "agent_needs_input") => say(NeedsYou, None, None),
            Some("elicitation_dialog" | "elicitation_url_dialog") => say(NeedsYou, words("Needs your input"), None),
            _ => return None,
        },
        "Stop" => {
            // Claude Code goes on by itself when they are done.
            let running = running(hook, sent_at);
            // A workflow starts one agent after the other, and nobody lists them here.
            if hook.list("background_tasks").is_some_and(|tasks| tasks.iter().any(|t| t.text("type").as_deref() == Some("workflow") && goes_on(t))) {
                say(Working, words("Waiting for a workflow"), words(""));
                return Some(report);
            }
            let mine = tasks(hook);
            let tasks: Vec<Task> = mine.iter().map(|t| Task { id: &t.0, words: &t.1, command: &t.2, is_monitor: t.3, is_awaited: t.4 }).collect();
            // Its tip is no part of what it says, and no question that it waits for.
            let last = hook.text("last_assistant_message").map(|said| sort_out(&said));
            let question = last.as_ref().and_then(Words::question);
            match running.as_ref().map_or(0, Vec::len) {
                0 if question.is_some() && !is_agent => {
                    let shown = question.filter(|_| include_text).map(|q| text::head(&q, 500).to_owned()).filter(|q| !q.is_empty());
                    say(NeedsYou, shown.or(words("Asked you a question")), words("question"));
                    report.about = last.as_ref().zip(report.activity.as_deref()).filter(|_| include_text).and_then(|(words, asks)| asks::around(&words.said, asks));
                    report.answers = last.as_ref().filter(|words| include_text && !words.answers.is_empty()).map(|words| words.answers.clone());
                    report.reply = true;
                }
                0 if !is_agent && waiting::is_waiting(&tasks, last.as_ref().map_or("", |words| &words.said)) => {
                    say(Working, Some(match tasks.len() { 1 => "Waiting for a command".into(), count => format!("Waiting for {count} commands") }), words(""));
                    report.waits = true;
                }
                0 => say(Finished, words(""), words("")),
                1 => say(Working, words("Waiting for 1 agent"), words("")),
                count => say(Working, Some(format!("Waiting for {count} agents")), words("")),
            }
            report.running = running;
            report.jobs = hook.list("background_tasks").filter(|_| !is_agent).map(|_| tasks.iter().map(|t| t.job(sent_at)).collect());
            if !include_text {
                report.jobs.iter_mut().flatten().for_each(|job| job.words.clear());
            }
            if include_text && !is_agent {
                let words = last.unwrap_or_default();
                (report.tip, report.todo, report.task_name, report.blocker) = (words.tip, words.todo, words.name, words.blocker);
                if !report.reply {
                    (report.said, report.doubt, report.proof) = (in_short(&words.said), classroom_core::doubt(&words.said), classroom_core::proof(&words.said));
                    report.pull = classroom_core::pull_opened(&words.said);
                    // The teacher compares all of it with what was asked for.
                    report.detail = (report.status == Some(Finished)).then(|| both_ends(&words.said, MAX_PROMPT)).filter(|said| !said.is_empty());
                }
            }
        }
        "StopFailure" => {
            let kind = hook.text("error").filter(|e| e != "unknown").map_or("API error".into(), |e| e.replace('_', " "));
            say(NeedsYou, Some(format!("Stopped: {kind}")), words(""));
            // What Claude Code shows to the person, such as "API Error: 529 Overloaded".
            let said = hook.text("last_assistant_message").filter(|said| include_text && !said.trim().is_empty());
            report.error = Some(said.map_or(kind, |said| text::head(&said, 400).to_owned()));
        }
        "Interrupt" => say(Idle, words("Interrupted"), words("")),
        "SessionEnd" => {
            report.ended = true;
            // Whoever closes it has seen its question.
            if hook.text("reason").as_deref() == Some("prompt_input_exit") {
                report.status = Some(Finished);
            }
            report.replaced = matches!(hook.text("reason").as_deref(), Some("clear" | "resume"));
        }
        _ => return None,
    }
    Some(report)
}

/// What a tool did with the to-do list of Claude: `TodoWrite` gives all of it, the newer ones a step at a time.
fn todo(tool: &str, hook: &Json) -> Option<Todo> {
    let input = hook.get("tool_input")?;
    let state = |from: &Json| match from.text("status").as_deref() {
        Some("pending") => Some(StepState::Next),
        Some("in_progress") => Some(StepState::Now),
        Some("completed") => Some(StepState::Done),
        _ => None,
    };
    let text = |from: &Json, name: &str, most: usize| from.text(name).map(|t| text::clean(&t, most)).unwrap_or_default();
    match tool {
        "TodoWrite" => {
            let step = |s: &Json| TodoStep { words: text(s, "content", 120), state: state(s), ..TodoStep::default() };
            let mut steps: Vec<TodoStep> = input.list("todos")?.iter().map(step).collect();
            shorten(&mut steps, |s| s.state);
            Some(Todo { all: true, steps, ..Todo::default() })
        }
        "TaskCreate" => {
            let task = hook.get("tool_response")?.get("task")?;
            let step = TodoStep { id: text(task, "id", 20), words: text(input, "subject", 120), why: text(input, "description", 200), state: Some(StepState::Next), ..TodoStep::default() };
            Some(Todo { steps: vec![step], ..Todo::default() }).filter(|t| !t.steps.iter().any(|s| s.id.is_empty()))
        }
        "TaskUpdate" => {
            let id = text(input, "taskId", 20);
            let gone = input.text("status").as_deref() == Some("deleted");
            let step = TodoStep { id, words: text(input, "subject", 120), why: text(input, "description", 200), state: state(input), gone, ..TodoStep::default() };
            Some(Todo { steps: vec![step], ..Todo::default() }).filter(|t| !t.steps.iter().any(|s| s.id.is_empty()))
        }
        _ => None,
    }
}

/// With "timeout" and at most half a minute. With more, it was to be done by then.
fn is_a_try(command: &str) -> bool {
    let words = command.split("timeout ").nth(1).unwrap_or_default().split_whitespace();
    let limit = words.take(6).find(|word| word.starts_with(|c: char| c.is_ascii_digit())).unwrap_or_default();
    limit.trim_end_matches('s').parse::<f64>().is_ok_and(|seconds| seconds <= 30.0)
}

/// What went wrong in a step. A command such as "git log | head" counts as fine and only its output tells.
fn trouble(hook: &Json, action: &str, failed: bool, include_text: bool) -> Option<Trouble> {
    let found = if failed {
        let error = hook.text("error").unwrap_or_default();
        // "timeout 5 node server.js" ends it on purpose, to see how it starts.
        let is_planned = error.starts_with("Exit code 124") && hook.get("tool_input").and_then(|input| input.text("command")).is_some_and(|command| is_a_try(&command));
        Trouble::of_failed_step(action, &error).filter(|trouble| !is_planned || !trouble.kind.is_empty())
    } else {
        let result = hook.get("tool_response").filter(|r| r.is_object())?;
        if result.is_true("outputIndicatesFailure") {
            return Trouble::of_marked_step(action);
        }
        // Long output of a command that went well can be about anything.
        ["stderr", "stdout"].iter().find_map(|part| result.text(part).filter(|t| t.len() < 400).and_then(|t| Trouble::of_good_step(action, &t)))
    }?;
    Some(if include_text { found } else { Trouble { about: String::new(), ..found } })
}

/// For `hook`: only print `ASK_FOR_TIP`.
pub const TIP_OPTION: &str = "--tip";

/// What Claude Code gives Claude together with a prompt. It costs about 300 tokens. Nothing is too little of an answer.
pub const ASK_FOR_TIP: &str = "The user watches this session in Claude Classroom. If something that only the user can give (a decision, access, a file, \
    a missing fact) would make your current work faster or better, end one of your messages, as soon as you know it, with one line of its own: \
    \"TIP: \" and what you need, said to the user in at most 15 words. Never make one up, and never stop or wait for it. \
    If you need nothing, \"TIP: nothing, I'm good\" is a perfectly good answer, and so is leaving the line out. \
    If something holds you up, also write a line \"BLOCKED: \" with what it is in at most 10 words. End the last message of each turn with one line of its own, in English, \
    even if the answer has to be short: \"Expecting input: Yes\" if you cannot go on or finish without an answer from the user, also to an earlier question that is still open, \
    or else \"Expecting input: No\", also after a mere offer or a TIP that you can do without. This line changes nothing about when you stop or ask. \
    If your question is a choice, also a yes or no, write one more line right before that one: \"ANSWERS: \" and the two answers that fit best, the one you suggest first, with \" | \" between them. \
    The user can send each with one click as the whole reply, so it must be clear by itself, in at most 6 words.";

/// Also given to Claude where Claude Code offers it no to-do list: in a session that a program has started, as T3 Code does, and for
/// newer models everywhere (`has_list`).
pub const ASK_FOR_STEPS: &str = " If the work takes more than two steps, also write one line \"STEPS: \" before you begin, and again when the steps change: each step in at most three words, \
    then in brackets why, with \" > \" between the steps. Before the first tool call of each later step, write a line \"STEP: \" with its words: the user sees your progress only by these lines. \
    A step that waits for something in the background is not done.";

/// What stands under a step that is done. It costs about 70 tokens, and a line for each step.
pub const ASK_FOR_FINDS: &str = " When a step is done, also write one line \"FOUND: \", before the next \"STEP: \" and at the end before your answer: the most interesting thing that came out of it for the user, \
    in at most 20 words, such as a cause, a number, a surprise or what was hard. Not what you did, and no line if there is nothing worth it.";

/// A name for the card. The prompt itself is often long.
pub const ASK_FOR_NAME: &str = " When you begin, and when a message of the user changes the work, also write one line \"TASK: \" with a name for this task in 2 to 5 words of your own.";

/// For a Claude on another computer, where no hook of ours can go along with a prompt: it is asked itself, in a side chat, while its work goes on.
pub const ASK_ITSELF: &str = "The user watches your main work from another window. Say how that work stands right now: not this side chat, but the main thread. \
    What the user can see of it already stands at the end. Only if you cannot answer from that and from what you remember, look at the main thread once with t3_thread_read (view \"activity\", limit 20). Use no other tool, \
    change nothing, and do not go on with the work here. Never make anything up: leave a line out if you do not know it. Answer with nothing but these lines, each on one line of its own, \
    with the words in capital letters exactly as here and the rest in the language of the task:\n\
    TASK: a name for the task in 2 to 5 words\n\
    STEPS: all steps of the work, also those that are done, each in at most three words, then in brackets why, with \" > \" between the steps and no other marks\n\
    STEP: the step of these that goes on now, with the same words\n\
    DOING: what you do in this very moment and what for, in at most 12 words and without times\n\
    STATE: one of these words: working, testing, waiting (for something that runs), guessing (you build on something that you do not know for sure), stuck (you have tried the same more than once, or do not know how to go on). Be honest: the user only wants to help\n\
    BLOCKED: what holds the work up right now, in at most 10 words, or nothing. A command that simply runs is nothing\n\
    TIP: what only the user could give (a decision, access, a file, a missing fact) that would make the work faster or better, said to the user in at most 15 words, or: nothing, I'm good";

/// The question to one that was asked before. Without its last answer, it would say the same in other words each time.
pub fn ask_itself(known: &[(&str, &str)]) -> String {
    let known: String = known.iter().filter(|(_, words)| !words.is_empty()).map(|(mark, words)| format!("\n{mark}: {words}")).collect();
    if known.is_empty() { ASK_ITSELF.into() } else { format!("{ASK_ITSELF}\n\nYou were asked before, and said this. Where it is still true, use the same words again. Where not, say what is true now:{known}") }
}

/// Whether Claude Code offers this model a to-do list. Version 2.1.358 does so up to Claude 4.7. A model without a number is most likely new.
pub fn has_list(model: &str) -> bool {
    // "claude-haiku-4-5-20251001", "claude-3-5-haiku-20241022", "claude-opus-5-6[1m]"
    let mut numbers = model.split(|c: char| !c.is_ascii_alphanumeric()).filter_map(|part| part.parse::<u32>().ok()).filter(|n| *n < 1000);
    numbers.next().is_some_and(|first| (first, numbers.next().unwrap_or(0)) < (4, 8))
}

/// What Claude wrote, without the lines that are only for us.
#[derive(Default, PartialEq, Debug)]
pub struct Words {
    pub said: String,
    /// Word for word.
    pub tip: Option<String>,
    /// The task in a few words.
    pub name: Option<String>,
    pub todo: Option<Todo>,
    /// What holds it up. Empty: it says that nothing does.
    pub blocker: Option<String>,
    /// Only if it was asked for that.
    pub standing: Option<Standing>,
    /// Whether it waits for an answer, in its own words. None: it does not say.
    pub expects: Option<bool>,
    /// Two answers to its question, the one that it suggests first, or none.
    pub answers: Vec<String>,
}

impl Words {
    /// What it wants to know from the person. Claude itself knows best whether it waits. Where it does not say, its sentences tell.
    pub fn question(&self) -> Option<String> {
        let found = || asks::question_of(&self.said);
        match self.expects {
            // Held up by something, it does not simply go on.
            Some(false) if self.blocker.as_deref().unwrap_or_default().is_empty() => None,
            Some(true) => found().or_else(|| Some(asks::last_line(&self.said))),
            _ => found(),
        }
    }
}

/// How the line begins that says whether Claude waits for an answer.
const EXPECTS: &str = "expecting input";

/// What stands behind that. Everything of the line that is there while Claude still writes it counts too, if `is_open`.
fn after_expects(line: &str, is_open: bool) -> Option<&str> {
    let is_sign = ['*', '`', '_', ' '];
    let line = without_bullet(line).trim_matches(is_sign);
    let Some((start, rest)) = line.split_at_checked(EXPECTS.len()) else {
        return (is_open && line.len() > 3 && EXPECTS.starts_with(&line.to_ascii_lowercase())).then_some("");
    };
    let rest = start.eq_ignore_ascii_case(EXPECTS).then(|| rest.trim_start_matches(is_sign))?;
    rest.strip_prefix(':').or((is_open && rest.is_empty()).then_some(rest)).map(|rest| rest.trim_matches(is_sign))
}

/// What Claude is still writing, without the beginning of that line.
pub fn without_begun(said: &str) -> &str {
    let (before, last) = said.trim_end().rsplit_once('\n').unwrap_or(("", said));
    let is_answers = last.len() > 3 && ANSWERS.starts_with(last) || after_mark(last, ANSWERS).is_some();
    if is_answers || after_expects(last, true).is_some() { before } else { said }
}

const ANSWERS: &str = "ANSWERS";

/// "Yes, push it | No, not yet". One alone is no choice.
fn two_answers(line: &str) -> Option<Vec<String>> {
    let mut all: Vec<String> = Vec::new();
    for answer in line.split('|').map(|part| text::clean(part.trim_matches(['*', '`', '_', ' ', '"']), classroom_core::MAX_ANSWER)).filter(|a| !a.is_empty()) {
        if !all.contains(&answer) {
            all.push(answer);
        }
    }
    all.truncate(2);
    Some(all).filter(|all| all.len() == 2)
}

/// "Yes", "No.", "Yes, the port". None for "Yes/No".
fn yes_or_no(said: &str) -> Option<bool> {
    let said = said.trim_start_matches(|c: char| !c.is_alphanumeric());
    let (first, rest) = said.split_at(said.find(|c: char| !c.is_alphanumeric()).unwrap_or(said.len()));
    let yes = first.eq_ignore_ascii_case("yes");
    // "Yes/No", "yes or no"
    let is_open = rest.trim_start().starts_with(['/', '|']) || rest.trim_start().starts_with("or ");
    ((yes || first.eq_ignore_ascii_case("no")) && !is_open).then_some(yes)
}

/// Only in capital letters, as it was asked for: "Tip: ..." and "Steps: File > Open" are things that Claude says to the person.
/// Behind a ">" stand the words of somebody else.
fn after_mark<'a>(line: &'a str, mark: &str) -> Option<&'a str> {
    let is_sign = ['*', '`', '_', ' '];
    // "**TIP**: ..." as well.
    let rest = without_bullet(line).trim_matches(is_sign).strip_prefix(mark)?.trim_start_matches(is_sign).strip_prefix(':')?;
    Some(rest.trim_matches(['*', '_', ' '])).filter(|rest| !rest.is_empty())
}

/// What stands behind "- " or "1. " at the beginning.
pub fn without_bullet(line: &str) -> &str {
    let line = line.trim();
    let number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let rest = if number.len() < line.len() { number.strip_prefix(['.', ')']) } else { line.strip_prefix(['-', '*', '+']) };
    rest.filter(|rest| rest.starts_with(' ')).map_or(line, str::trim_start)
}

/// The sign and the length of a line that begins or ends a block of code, and whether something follows it.
fn fence(line: &str) -> Option<(char, usize, bool)> {
    let line = line.trim();
    let sign = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = line.trim_start_matches(sign);
    let length = line.len() - rest.len();
    // "```a```" is code within a line.
    (length >= 3 && !rest.contains('`')).then_some((sign, length, !rest.is_empty()))
}

/// What stands in a block of code is from a file or a page, and never for us.
pub fn sort_out(said: &str) -> Words {
    // The last words of all are ours, or "TIP: ..." is a tip in some text that Claude wrote about something else.
    let is_ours = |line: &str| line.trim().is_empty() || ["STEPS", "STEP", "FOUND", "TASK", "BLOCKED", "DOING", "STATE", ANSWERS].iter().any(|mark| after_mark(line, mark).is_some()) || after_expects(line, false).is_some();
    let all: Vec<&str> = said.trim_end().split('\n').collect();
    let ours = all.iter().rposition(|line| !is_ours(line) && after_mark(line, "TIP").is_none()).map_or(0, |at| at + 1);
    let last_tip = all.iter().rposition(|line| !is_ours(line)).unwrap_or(0);
    let mut words = Words::default();
    let mut todo = Todo::default();
    let mut block: Option<(char, usize)> = None;
    for (at, line) in all.into_iter().enumerate() {
        // A list can begin with a block, and then only its end stands alone.
        let edge = fence(if block.is_none() { without_bullet(line) } else { line });
        let is_code = block.is_some() || edge.is_some();
        block = match (block, edge) {
            (None, Some((sign, length, _))) => Some((sign, length)),
            (Some((sign, length)), Some((other, end, false))) if sign == other && end >= length => None,
            _ => block,
        };
        let marked = |mark: &str| after_mark(line, mark).filter(|_| !is_code);
        let tip = marked("TIP").filter(|_| at >= last_tip).map(|tip| text::clean(tip, 160)).filter(|tip| !tip.is_empty());
        let expects = after_expects(line, false).filter(|_| !is_code && at >= ours);
        if tip.is_some() {
            words.tip = tip;
        } else if let Some(expects) = expects {
            words.expects = yes_or_no(expects);
        } else if let Some(answers) = marked(ANSWERS).filter(|_| at >= ours).and_then(two_answers) {
            words.answers = answers;
        } else if let Some(name) = marked("TASK").map(clean_name).filter(|name| !name.is_empty()) {
            words.name = Some(name);
        } else if let Some(blocker) = marked("BLOCKED").map(|b| text::clean(b, 120)) {
            words.blocker = Some(if is_nothing(&blocker) { String::new() } else { blocker });
        } else if let Some(steps) = marked("STEPS").map(told_steps).filter(|steps| steps.len() > 1) {
            (todo.all, todo.told, todo.steps) = (true, true, steps);
        } else if let Some(state) = marked("STATE").and_then(Standing::state_of) {
            words.standing.get_or_insert_default().state = state;
        } else if let Some(now) = marked("DOING") {
            words.standing.get_or_insert_default().words = text::clean(now, 120);
        } else if let Some(found) = marked("FOUND").map(|found| text::clean(found, 200)) {
            todo.found = Some(found).filter(|found| !is_nothing(found)).or(todo.found);
        } else if let Some(now) = marked("STEP") {
            todo.now = Some(text::clean(now, 80)).filter(|now| !is_nothing(now)).or(todo.now);
        } else {
            words.said.push_str(line);
            words.said.push('\n');
        }
    }
    words.said.truncate(words.said.trim_end().len());
    words.todo = Some(todo).filter(|todo| *todo != Todo::default());
    words
}

/// "nothing", "None.", "no blocker"
fn is_nothing(said: &str) -> bool {
    let words = said.trim_matches(|c: char| !c.is_alphanumeric()).to_ascii_lowercase();
    ["nothing", "none", "no", "n/a", "no blocker", "no blockers", "not blocked"].contains(&&*words) || words.starts_with("nothing ") && words.len() < 24
}

/// "Read code (to see how it works) > Fix bug (it crashes)"
fn told_steps(line: &str) -> Vec<TodoStep> {
    let step = |part: &str| {
        let part = part.trim();
        let rest = part.trim_start_matches(|c: char| c.is_ascii_digit());
        // "2. Fix bug", but not "3D viewer" or "404 page"
        let is_number = rest.starts_with(['.', ')']) || rest.starts_with(' ') && part.len() - rest.len() < 3;
        let part = if is_number { rest.trim_start_matches(['.', ')', ' ']) } else { part };
        let (words, why) = part.split_once('(').unwrap_or((part, ""));
        // "Fix bug [done]"
        let words = words.split(" [").next().unwrap_or(words);
        TodoStep { words: text::clean(words, 80), why: text::clean(why.trim_end_matches([')', ' ', '.']), 160), ..TodoStep::default() }
    };
    // What stands in brackets separates nothing, unless Claude forgot to close them.
    let is_even = line.matches('(').count() == line.matches(')').count();
    let mut depth = 0_usize;
    let is_between = |c: char| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        (depth == 0 || !is_even) && matches!(c, '>' | '→')
    };
    line.split(is_between).map(step).filter(|s| !s.words.is_empty()).take(12).collect()
}

/// The first paragraph of what Claude wrote, without the marks of Markdown.
pub fn in_short(said: &str) -> Option<String> {
    let lines = said.lines().map(|l| l.trim().trim_start_matches(['#', '>', '-', '*', ' '])).skip_while(|l| l.is_empty()).take_while(|l| !l.is_empty());
    let mut all = String::new();
    for line in lines {
        if all.len() > 1000 {
            break;
        }
        if !all.is_empty() {
            all.push(' ');
        }
        all.extend(line.chars().filter(|c| !matches!(c, '*' | '`')));
    }
    Some(text::clean(&all, 240)).filter(|t| !t.is_empty())
}

fn goes_on(task: &Json) -> bool {
    matches!(task.text("status").as_deref(), None | Some("running" | "pending"))
}

/// A command that has just begun to go on in the background.
fn job(hook: &Json, at: Time, include_text: bool) -> Option<Job> {
    let id = owned(hook.get("tool_response")?, "backgroundTaskId").filter(|id| !id.is_empty())?;
    let input = hook.get("tool_input");
    let words = ["description", "command"].iter().find_map(|name| owned(input?, name)).filter(|_| include_text).unwrap_or_default();
    Some(Job { id, words, at })
}

/// Claude has stopped a command, or read all that it wrote.
fn stopped_job(tool: &str, hook: &Json) -> Option<String> {
    match tool {
        "TaskStop" | "KillShell" | "KillBash" => ["task_id", "shell_id"].iter().find_map(|name| owned(hook.get("tool_input")?, name)),
        "TaskOutput" => {
            let task = hook.get("tool_response")?.get("task").filter(|t| matches!(t.text("status").as_deref(), Some("completed" | "failed" | "killed")))?;
            owned(task, "task_id")
        }
        _ => None,
    }
}

/// What else runs in the background: its id, what it is for, its command, whether it only looks at something, and whether Claude waits for it.
fn tasks(hook: &Json) -> Vec<(String, String, String, bool, bool)> {
    let one = |task: &Json| {
        let kind = task.text("type").unwrap_or_default();
        let id = owned(task, "id").filter(|id| !id.is_empty() && !matches!(&*kind, "subagent" | "workflow") && goes_on(task))?;
        let text = |name| text::head(&task.text(name).unwrap_or_default(), 400).to_owned();
        Some((id, text("description"), text("command"), kind == "monitor", task.is_true("awaited")))
    };
    hook.list("background_tasks").unwrap_or_default().iter().filter_map(one).collect()
}

/// The subagents that go on in the background, or None if this version of Claude Code does not tell.
fn running(hook: &Json, at: Time) -> Option<Vec<SubAgent>> {
    let agent = |task: &Json| {
        let is_agent = task.text("type").as_deref() == Some("subagent") && goes_on(task);
        let id = owned(task, "id").filter(|id| is_agent && !id.is_empty())?;
        Some(SubAgent { id, name: owned(task, "agent_type").unwrap_or_default(), at, done: false })
    };
    Some(hook.list("background_tasks")?.iter().filter_map(agent).collect())
}

/// A short fingerprint, the same before and after the call. The input itself is not sent.
pub fn call_id(tool: &str, input: Option<&Json>) -> String {
    // The answer becomes part of the input of these two.
    if tool == "AskUserQuestion" || tool == "ExitPlanMode" {
        return tool.into();
    }
    // Nothing for half an emoji.
    let text = input.filter(|i| **i != Json::Null).and_then(Json::canonical).unwrap_or_default();
    fingerprint::of(&format!("{tool}\n{text}"), 8)
}

/// So much of a prompt goes along for the teacher: what must not be done often stands at its end.
const MAX_PROMPT: usize = 1500;

/// Limits often stand at the end of a long prompt, and "git push" at the end of a long command, so the middle goes.
pub fn both_ends(words: &str, most: usize) -> String {
    const GAP: &str = " [...] ";
    if text::len(words) <= most {
        return words.to_owned();
    }
    let (mut left, mut from) = (most / 3, words.len());
    for (at, c) in words.char_indices().rev() {
        let Some(rest) = left.checked_sub(c.len_utf16()) else { break };
        (left, from) = (rest, at);
    }
    [text::head(words, most.saturating_sub(most / 3 + GAP.len())), GAP, &words[from..]].concat()
}

/// What a step really does. Its description can be anything, and several files have the same name.
fn detail(tool: &str, hook: &Json) -> Option<String> {
    let input = hook.get("tool_input").filter(|i| i.is_object())?;
    let path = |name| input.text(name).map(|path| match hook.text("cwd").filter(|cwd| cwd.len() > 1).and_then(|cwd| Some(path.strip_prefix(&*cwd)?.to_owned())) {
        Some(rest) if rest.starts_with(['/', '\\']) => rest[1..].to_owned(),
        _ => path.into_owned(),
    });
    let what = path("file_path").or_else(|| path("notebook_path"));
    let what = what.or_else(|| ["command", "pattern", "query", "url", "description"].iter().find_map(|part| owned(input, part)))?;
    Some(format!("{}: {}", tool.rsplit("__").next().unwrap_or(tool), both_ends(&what, 300)))
}

fn describe(tool: &str, hook: &Json, include_text: bool) -> String {
    // MCP tools are named mcp__server__tool.
    let name = tool.strip_prefix("mcp__").map_or(tool.to_owned(), |t| t.replace("__", " · "));
    let Some(input) = hook.get("tool_input").filter(|i| i.is_object() && include_text) else { return name };
    let path = input.text("file_path");
    let detail = match &path {
        Some(path) => Some(file_name(path).into()),
        None => ["description", "command", "pattern", "query", "url"].iter().find_map(|part| input.text(part)),
    };
    match detail {
        Some(detail) => format!("{name}: {}", text::head(&detail, 120)),
        None => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::TestRun;
    use SessionStatus::*;

    fn translate_text(json: &str, include_text: bool) -> Option<SessionReport> {
        let whole = format!("{{\"session_id\":\"s\",{}", &json[1..]);
        translate(&Json::parse(&whole).unwrap(), 0, "PC", include_text)
    }

    fn t(json: &str) -> SessionReport {
        translate_text(json, true).unwrap()
    }

    #[test]
    fn the_teacher_gets_the_real_command_and_path() {
        let of = |input: &str, include| translate_text(&format!(r#"{{"hook_event_name":"PreToolUse","tool_name":"T","cwd":"/a/b","tool_input":{input}}}"#), include).unwrap().detail;
        for (input, words) in [(r#"{"command":"rm x","description":"Tidy up"}"#, "T: rm x"), (r#"{"file_path":"/a/b/src/é.rs"}"#, "T: src/é.rs"), (r#"{"file_path":"/a/bc/d"}"#, "T: /a/bc/d")] {
            assert_eq!(of(input, true).as_deref(), Some(words));
            assert_eq!(of(input, false), None);
        }
        assert_eq!(of("{}", true), None);
        let prompt = format!("{}End", "é ".repeat(300));
        assert!(t(&format!(r#"{{"hook_event_name":"UserPromptSubmit","prompt":"{prompt}"}}"#)).detail.unwrap().ends_with("End"));
    }

    #[test]
    fn tells_plan_mode_only_of_the_session_itself() {
        let mode = |more: &str| t(&format!(r#"{{"hook_event_name":"PreToolUse","tool_name":"Read"{more}}}"#)).plan_mode;
        assert_eq!(Some(true), mode(r#","permission_mode":"plan""#));
        assert_eq!(Some(false), mode(r#","permission_mode":"acceptEdits""#));
        assert_eq!(None, mode(""));
        assert_eq!(None, mode(r#","permission_mode":"plan","agent_id":"x""#));
    }

    #[test]
    fn of_long_words_only_the_middle_goes() {
        assert_eq!("short", both_ends("short", 5));
        assert_eq!("aaaaaaaaaaaaa [...] bbbbbbbbbb", both_ends(&format!("{}{}", "a".repeat(50), "b".repeat(50)), 30));
        for odd in ["\u{1F600}", "\u{df}", "a\u{1F600}"] {
            for most in [11, 20, 31] {
                assert!(text::len(&both_ends(&odd.repeat(90), most)) <= most);
            }
        }
    }

    #[test]
    fn a_step_says_what_its_tests_did() {
        let of = |command: &str, event: &str, with_text: bool| {
            let hook = format!(r#"{{"hook_event_name":"{event}","tool_name":"Bash","tool_input":{{"command":"{command}"}},
                "tool_response":{{"stdout":""}},"error":"Exit code 1"}}"#);
            let report = translate_text(&hook, with_text).unwrap();
            (report.tests, report.looks)
        };
        assert_eq!((Some(TestRun { whole: true, passed: Some(true) }), true), of("cargo test", "PostToolUse", true));
        assert_eq!((Some(TestRun { whole: false, passed: Some(false) }), true), of("cargo test x", "PostToolUseFailure", true));
        assert_eq!((None, true), of("git diff", "PostToolUse", true));
        assert_eq!((None, false), of("cargo test", "PreToolUse", true), "not before it is over");
        assert_eq!((None, false), of("cargo test", "PostToolUse", false), "nothing of a command leaves this computer");
    }

    #[test]
    fn a_pull_request_is_noticed() {
        use classroom_core::PullNews::{Opened, Over, Pushed};
        const LINK: &str = "https://github.com/me/blog/pull/12";
        let hook = |tool: &str, input: serde_json::Value, response: serde_json::Value| {
            serde_json::json!({ "session_id": "a", "hook_event_name": "PostToolUse", "tool_name": tool, "tool_input": input, "tool_response": response }).to_string()
        };
        let ran = |command: &str, stdout: &str| t(&hook("Bash", serde_json::json!({ "command": command }), serde_json::json!({ "stdout": stdout }))).pull;
        let opened = Some(Opened(LINK.into()));
        assert_eq!(opened, ran("git push -u origin x && gh pr create --title 'A b' --body \"$(cat <<'EOF'\nHi\ngh pr merge\nEOF\n)\"", &format!("branch x\n{LINK}\n")));
        assert_eq!(opened, ran("cd /a && GH_TOKEN=x gh pr create --fill", LINK));
        assert_eq!(None, ran("gh pr create --fill --dry-run", ""));
        assert_eq!(None, ran("gh pr create --fill", "no address"));
        assert_eq!((None, None, None), (ran("gh pr view 12", LINK), ran("ls", ""), ran("echo gh pr create", LINK)));
        assert_eq!((Some(Pushed), Some(Over), None), (ran("git push", ""), ran("gh pr merge 12 --squash", ""), ran("gh pr merge 12 --auto", "")));
        assert_eq!(opened, t(&hook("mcp__github__create_pull_request", serde_json::json!({}), serde_json::json!([{ "type": "text", "text": format!("{{\"url\":\"{LINK}\"}}") }]))).pull);
        // T3 Code does not tell what a command wrote.
        assert_eq!(Some(Opened(String::new())), t(&hook("Bash", serde_json::json!({ "command": "gh pr create --fill" }), serde_json::json!({}))).pull);
        let end = serde_json::json!({ "session_id": "a", "hook_event_name": "Stop", "last_assistant_message": format!("I opened a pull request: {LINK}") }).to_string();
        assert_eq!((opened, None), (t(&end).pull, translate_text(&end, false).unwrap().pull), "private text stays here");
    }

    #[test]
    fn events_become_statuses() {
        for (json, status, activity) in [
            (r#"{"hook_event_name":"SessionStart","source":"startup"}"#, Some(Idle), Some("")),
            (r#"{"hook_event_name":"SessionStart","source":"compact"}"#, None, None),
            (r#"{"hook_event_name":"UserPromptSubmit","prompt":"hi"}"#, Some(Working), Some("Thinking")),
            (r#"{"hook_event_name":"PreToolUse","tool_name":"Edit","tool_input":{"file_path":"C:\\a\\b.cs"}}"#, Some(Working), Some("Edit: b.cs")),
            (r#"{"hook_event_name":"PreToolUse","tool_name":"mcp__git__log","agent_id":"x"}"#, Some(Working), Some("Subagent · git · log")),
            (r#"{"hook_event_name":"PreToolUse","tool_name":"AskUserQuestion"}"#, Some(NeedsYou), Some("Asked you a question")),
            (r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}"#, Some(NeedsYou), Some("Allow Bash: ls?")),
            (r#"{"hook_event_name":"Notification","notification_type":"permission_prompt"}"#, Some(NeedsYou), None),
            (r#"{"hook_event_name":"Stop"}"#, Some(Finished), Some("")),
            (r#"{"hook_event_name":"StopFailure","error":"rate_limit"}"#, Some(NeedsYou), Some("Stopped: rate limit")),
            (r#"{"hook_event_name":"Interrupt"}"#, Some(Idle), Some("Interrupted")),
        ] {
            let report = t(json);
            assert_eq!((status, activity), (report.status, report.activity.as_deref()), "{json}");
        }
    }

    #[test]
    fn an_agent_does_not_move_the_session() {
        let at = |more: &str| t(&format!(r#"{{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/code/shop/src"{more}}}"#)).cwd;
        assert_eq!((Some("/code/shop/src".into()), None), (at(""), at(r#","agent_id":"x""#)));
    }

    #[test]
    fn a_workflow_goes_on_after_the_turn() {
        let stop = r#"{"hook_event_name":"Stop","background_tasks":[{"id":"w","type":"workflow","status":"running"}]}"#;
        let report = t(stop);
        // Its agents stay as they are.
        assert_eq!((Some(Working), Some("Waiting for a workflow"), None), (report.status, report.activity.as_deref(), report.running));
        assert_eq!(Some(Finished), t(&stop.replace("running", "completed")).status);
    }

    #[test]
    fn a_turn_that_ends_with_a_question_needs_the_person() {
        let asks = r#"{"hook_event_name":"Stop","last_assistant_message":"Sure! What is your favourite colour?","background_tasks":[]}"#;
        let report = t(asks);
        assert_eq!((Some(NeedsYou), Some("What is your favourite colour?"), true), (report.status, report.activity.as_deref(), report.reply));
        assert_eq!(Some("Asked you a question"), translate_text(asks, false).unwrap().activity.as_deref());
        // It goes on by itself when its agent is done.
        let waits = asks.replace("[]", r#"[{"type":"subagent","id":"x"}]"#);
        assert_eq!((Some(Working), false), (t(&waits).status, t(&waits).reply));
        assert_eq!(Some(Finished), t(&asks.replace('?', ".")).status);
    }

    #[test]
    fn an_error_is_told_in_the_words_of_claude_code() {
        // As version 2.1.358 sends it
        let overloaded = r#"{"hook_event_name":"StopFailure","error":"server_error","last_assistant_message":"API Error: 529 Overloaded."}"#;
        assert_eq!(Some("API Error: 529 Overloaded."), t(overloaded).error.as_deref());
        assert_eq!(Some("server error"), translate_text(overloaded, false).unwrap().error.as_deref());
        assert_eq!(Some("API error"), t(r#"{"hook_event_name":"StopFailure","error":"unknown"}"#).error.as_deref());
        let agent = t(r#"{"hook_event_name":"StopFailure","error":"rate_limit","agent_id":"x"}"#);
        assert_eq!((None, None, true), (agent.status, agent.error, agent.agent_done), "only an agent");
    }

    #[test]
    fn actions_follow_the_tool() {
        let bash = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"find ."}}"#;
        let (before, after) = (t(bash), t(&bash.replace("PreToolUse", "PostToolUse")));
        assert_eq!((Some("find"), false), (before.action.as_deref(), before.action_done));
        assert_eq!((Some("find"), true), (after.action.as_deref(), after.action_done));
        assert_eq!(Some("bash"), translate_text(bash, false).unwrap().action.as_deref());
        assert_eq!(Some("edit b.cs"), t(r#"{"hook_event_name":"PreToolUse","tool_name":"Edit","tool_input":{"file_path":"C:\\a\\b.cs"}}"#).action.as_deref());
        assert_eq!(Some("log"), t(r#"{"hook_event_name":"PreToolUse","tool_name":"mcp__git__log"}"#).action.as_deref());
    }

    #[test]
    fn a_turn_that_waits_for_agents_is_not_the_end() {
        let waiting = t(r#"{"hook_event_name":"Stop","background_tasks":[{"id":"x","type":"subagent","status":"running","agent_type":"Explore"},{"id":"b","type":"shell","status":"running"},7]}"#);
        assert_eq!((Some(Working), Some("Waiting for 1 agent")), (waiting.status, waiting.activity.as_deref()));
        assert_eq!(vec![SubAgent { id: "x".into(), name: "Explore".into(), at: 0, done: false }], waiting.running.unwrap());
        let done = t(r#"{"hook_event_name":"Stop","background_tasks":[{"id":"b","type":"shell","status":"running","command":"npm run dev"}]}"#);
        assert_eq!((Some(Finished), Some(vec![])), (done.status, done.running));
        assert_eq!(None, t(r#"{"hook_event_name":"Stop"}"#).running);
    }

    #[test]
    fn a_turn_that_waits_for_a_command_is_not_the_end() {
        let begun = t(r#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"curl x","description":"Download it"},"tool_response":{"backgroundTaskId":"b1"}}"#);
        assert_eq!(Some(Job { id: "b1".into(), words: "Download it".into(), at: 0 }), begun.job);
        let stop = |said: &str| t(&format!(r#"{{"hook_event_name":"Stop","last_assistant_message":"{said}","background_tasks":[{{"id":"b1","type":"shell","status":"running","description":"Download it"}}]}}"#));
        let waits = stop("I'm waiting for the download to finish.");
        assert_eq!((Some(Working), Some("Waiting for a command"), true, 1), (waits.status, waits.activity.as_deref(), waits.waits, waits.jobs.unwrap().len()));
        let asks = stop("The download runs. Which folder do you want?");
        assert_eq!((Some(NeedsYou), true, false), (asks.status, asks.reply, asks.waits));
        let done = r#"{"hook_event_name":"UserPromptSubmit","prompt":"<task-notification>\n<task-id>b1</task-id>\n<status>completed</status>"}"#;
        assert_eq!((Some("b1".into()), true), (t(done).job_done, t(done).goes_on));
        assert_eq!(None, t(&done.replace("<status>completed</status>", "<event>line</event>")).job_done, "it goes on");
        let private = translate_text(r#"{"hook_event_name":"Stop","background_tasks":[{"id":"b1","type":"shell","command":"secret"}]}"#, false).unwrap();
        assert_eq!("", private.jobs.unwrap()[0].words);
    }

    #[test]
    fn idle_reminder_only_repairs_working_and_end_is_reported() {
        assert!(t(r#"{"hook_event_name":"Notification","notification_type":"idle_prompt"}"#).if_working);
        assert!(t(r#"{"hook_event_name":"SessionEnd","reason":"clear"}"#).replaced);
        assert!(t(r#"{"hook_event_name":"SessionEnd"}"#).ended);
        assert_eq!(None, translate_text(r#"{"hook_event_name":"Unheard"}"#, true));
        assert_eq!(None, translate(&Json::parse(r#"{"hook_event_name":"Stop"}"#).unwrap(), 0, "PC", true));
    }

    #[test]
    fn no_text_keeps_prompts_and_commands_private() {
        assert_eq!(None, translate_text(r#"{"hook_event_name":"UserPromptSubmit","prompt":"secret"}"#, false).unwrap().task);
        let private = translate_text(r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"secret"}}"#, false).unwrap();
        assert_eq!(Some("Bash"), private.activity.as_deref());
    }

    #[test]
    fn a_read_markdown_file_is_reported_unless_text_is_private() {
        let hook = r#"{"hook_event_name":"PostToolUse","tool_name":"Read","tool_input":{"file_path":"/a/GUIDE.md"},"agent_id":"x","agent_type":"Explore"}"#;
        assert_eq!(Some(vec![ReadDoc { path: "/a/GUIDE.md".into(), at: 0, agent: "x".into(), agent_name: "Explore".into() }]), t(hook).docs);
        assert_eq!(None, translate_text(hook, false).unwrap().docs);
        assert_eq!(None, t(&hook.replace("GUIDE.md", "a.cs")).docs);
        assert_eq!(None, t(&hook.replace("PostToolUse", "PostToolUseFailure")).docs);
    }

    #[test]
    fn same_call_has_the_same_id_before_and_after_and_half_an_emoji_does_no_harm() {
        let before = t(r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}"#);
        let after = t(r#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"\u006cs"}}"#);
        assert_eq!(before.call, after.call);
        assert_eq!(None, t(r#"{"hook_event_name":"UserPromptSubmit","prompt":"bad \ud83d end"}"#).task);
        assert!(t(r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"echo \ud83d"}}"#).call.is_some());
    }

    #[test]
    fn the_window_of_the_main_conversation_counts() {
        let hook = r#"{"hook_event_name":"Stop","context_window":{"context_window_size":1000000}}"#;
        assert_eq!(Some(1_000_000), t(hook).context_size);
        assert_eq!(None, t(&hook.replace("}}", "},\"agent_id\":\"x\"}")).context_size);
    }

    #[test]
    fn a_finished_agent_is_no_new_task() {
        let news = t(r#"{"hook_event_name":"UserPromptSubmit","prompt":"<task-notification>\n<summary>Agent \"Check\" finished</summary>"}"#);
        assert_eq!((None, SessionStatus::Working), (news.task, news.status.unwrap()));
    }

    #[test]
    fn the_note_of_t3_code_is_not_the_task() {
        for (prompt, task) in [
            ("[T3 Code: this message came through T3 Code's tools.]\n\nFix the menu", "Fix the menu"),
            ("[T3 Code: the agent in T3 thread \"a]b\" sent this message, not the user.]\n\nFix\n\nit [now]", "Fix\n\nit [now]"),
            ("[T3 Code: something]\n\n", "[T3 Code: something]\n\n"),
            ("[T3 Code: something] Fix it", "[T3 Code: something] Fix it"),
            ("Why does [T3 Code: x]\n\nshow up?", "Why does [T3 Code: x]\n\nshow up?"),
        ] {
            assert_eq!(plain_task(prompt), task);
        }
        let prompt = |words: &str| t(&serde_json::json!({ "hook_event_name": "UserPromptSubmit", "prompt": words }).to_string());
        assert!(prompt("[T3 Code: the agent in T3 thread \"a\" sent this message, not the user.]\n\nFix it").not_typed && !prompt("Fix it").not_typed);
    }

    #[test]
    fn a_file_that_was_not_changed_is_never_called_changed() {
        let failed = r#"{"hook_event_name":"PostToolUseFailure","tool_name":"Edit","cwd":"/a","tool_input":{"file_path":"/a/src/b.rs"},"error":"String to replace not found in file."}"#;
        for hook in [failed.to_owned(), failed.replace("String to replace not found in file.", ""), failed.replace("Edit", "Write")] {
            assert_eq!("edit", t(&hook).trouble.unwrap().kind, "{hook}");
        }
        let done = failed.replace("Failure", "");
        assert_eq!((None, Some("edit b.rs".into()), Some("Edit: src/b.rs".into())), { let r = t(&done); (r.trouble, r.action, r.detail) });
        let private = translate_text(&done, false).unwrap();
        assert_eq!((Some("edit"), None), (private.action.as_deref(), private.detail));
    }

    #[test]
    fn a_step_that_failed_says_why() {
        let failed = r#"{"hook_event_name":"PostToolUseFailure","tool_name":"Bash","tool_input":{"command":"jq ."},"error":"Exit code 127\nbash: jq: command not found"}"#;
        assert_eq!(Some(Trouble { kind: "program".into(), about: "jq".into() }), t(failed).trouble);
        assert_eq!(Some(Trouble { kind: "program".into(), about: String::new() }), translate_text(failed, false).unwrap().trouble);
        let piped = r#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"git log | head"},"tool_response":{"stdout":"","stderr":"fatal: not a git repository"}}"#;
        assert_eq!("gitRepo", t(piped).trouble.unwrap().kind);
        assert_eq!(None, t(&piped.replace("fatal: not a git repository", "")).trouble);
        assert_eq!(None, t(r#"{"hook_event_name":"PostToolUse","tool_name":"Read","tool_response":"not a git repository"}"#).trouble);
    }

    #[test]
    fn the_last_words_are_short_and_plain() {
        let stop = r###"{"hook_event_name":"Stop","last_assistant_message":"\n## **Done**\nI fixed `a.rs`.\n\nMore about it"}"###;
        assert_eq!(Some("Done I fixed a.rs."), t(stop).said.as_deref());
        assert_eq!(None, translate_text(stop, false).unwrap().said);
        assert_eq!(None, in_short(" \n\n"));
    }

    #[test]
    fn a_tip_is_word_for_word_and_no_part_of_the_answer() {
        let cut = |said: &str| (sort_out(said).said, sort_out(said).tip);
        assert_eq!(("Done.".into(), Some("Give me access to staging.".into())), cut("Done.\n\n**TIP:** Give me access to staging.\n"));
        assert_eq!((String::new(), Some("nothing, I'm good".into())), cut("TIP: nothing, I'm good"));
        for none in ["", "TIP:", "TIP: a\nMore text", "TÏP: x", "A TIP: x"] {
            assert_eq!((none.to_owned(), None), cut(none));
        }
        let stop = r#"{"session_id":"a","hook_event_name":"Stop","last_assistant_message":"Shall I go on?\nTIP: nothing, I'm good"}"#;
        let asked = t(stop);
        assert_eq!((Some(SessionStatus::NeedsYou), true, Some("nothing, I'm good")), (asked.status, asked.reply, asked.tip.as_deref()));
        assert_eq!(None, translate_text(stop, false).unwrap().tip);
    }

    #[test]
    fn claude_says_itself_whether_it_waits_for_an_answer() {
        let of = |said: &str| { let words = sort_out(said); (words.expects, words.question()) };
        let some = |words: &str| Some(words.to_owned());
        // Its word counts more than its sentences.
        assert_eq!((Some(false), None), of("Done. I can also clean up. Shall I?\n\nExpecting input: No"));
        assert_eq!((Some(true), some("Send me the name of the server.")), of("I looked at it.\n\nSend me the name of the server.\n\n**Expecting input: Yes**"));
        assert_eq!((Some(true), some("Which one?")), of("Which one?\n- a.rs\n- b.rs\nExpecting input: Yes."));
        assert_eq!((Some(true), some("Pick one.")), of("Pick one.\n1. Red\n2. Blue\nEXPECTING INPUT: yes"));
        // A choice has two answers to click.
        let answers = |said: &str| sort_out(said).answers.join("/");
        let choice = "Shall I push it, or wait?\nANSWERS: Push it now | **Wait for me**\nExpecting input: Yes";
        assert_eq!(("Push it now/Wait for me", "Shall I push it, or wait?"), (&*answers(choice), &*sort_out(choice).said));
        assert_eq!("A/B", answers("Which one?\nExpecting input: Yes\nANSWERS: A | A | B | C"));
        for said in ["Which?\nANSWERS: A", "Answers: A | B", "ANSWERS: A | B\nThat is my list.", "```\nANSWERS: A | B\n```", "> ANSWERS: A | B"] {
            assert_eq!(("", said), (&*answers(said), &*sort_out(said).said));
        }
        for said in ["Which?\nANSW", "Which?\nANSWERS: Pu", "Which?\nANSWERS: A | B"] {
            assert_eq!("Which?", without_begun(said));
        }
        assert!(ASK_FOR_TIP.contains("ANSWERS: "));
        // Without that line, or when it says nothing, as before.
        assert_eq!((None, some("Shall I push it?")), of("Shall I push it?"));
        assert_eq!((None, None), of("Done."));
        for said in ["Expecting input: No\nThat is what I will write.", "> Expecting input: Yes", "```\nExpecting input: Yes\n```", "I am expecting input: Yes"] {
            assert_eq!((None, said), (sort_out(said).expects, &*sort_out(said).said));
        }
        for (line, expects) in [("Expecting Input: Yes, no rush", Some(true)), ("- **expecting input:** no", Some(false)), ("Expecting input: Yes/No", None), ("Expecting input: Nein", None), ("Expecting input:", None)] {
            let words = sort_out(&format!("Done.\n{line}"));
            assert_eq!(("Done.", expects), (&*words.said, words.expects), "{line}");
        }
        // What holds it up counts more than its "No".
        assert_eq!((Some(false), some("Can you give me the key?")), of("Can you give me the key?\nBLOCKED: No key\nExpecting input: No"));
        assert_eq!((Some(false), None), of("Shall I clean up?\nBLOCKED: nothing\nExpecting input: No"));
        // Only the last sentence of a long line.
        assert_eq!((Some(true), some("Send me the name.")), of("I looked at it. It has none. Send me the name.\nExpecting input: Yes"));
        for (said, whole) in [("Done.\nExpec", "Done."), ("Done.\n**Expecting input", "Done."), ("Done.\nExpecting input: Y", "Done."), ("Done.\nEx", "Done.\nEx"), ("Done.\nExpect it soon", "Done.\nExpect it soon"), ("", "")] {
            assert_eq!(whole, without_begun(said));
        }
        let many = "Expecting input: No\n".repeat(50_000);
        assert_eq!(Some(false), sort_out(&many).expects, "and it is quick");
        // It is no part of the answer, and hides no tip, wherever it stands.
        for said in ["Done.\nTIP: Give me access\nExpecting input: No", "Done.\nExpecting input: No\nTIP: Give me access"] {
            let words = sort_out(said);
            assert_eq!(("Done.", Some("Give me access"), Some(false)), (&*words.said, words.tip.as_deref(), words.expects), "{said}");
        }
        let stop = |said: &str| t(&serde_json::json!({ "hook_event_name": "Stop", "last_assistant_message": said }).to_string());
        assert_eq!((Some(SessionStatus::Finished), false, some("Done. Shall I push it?")), { let r = stop("Done. Shall I push it?\nExpecting input: No"); (r.status, r.reply, r.said) });
        assert_eq!((Some(SessionStatus::NeedsYou), true, some("Send me the port.")), { let r = stop("Send me the port.\nExpecting input: Yes"); (r.status, r.reply, r.activity) });
        assert_eq!((Some(SessionStatus::NeedsYou), some("Asked you a question")), { let r = stop("Expecting input: Yes"); (r.status, r.activity) });
        assert_eq!(Some(vec!["Push it now".to_owned(), "Wait for me".to_owned()]), stop(choice).answers);
        assert_eq!(None, stop("Done.\nANSWERS: A | B\nExpecting input: No").answers);
        assert!(ASK_FOR_TIP.contains("Expecting input: Yes") && ASK_FOR_TIP.contains("Expecting input: No"));
    }

    #[test]
    fn what_claude_quotes_or_only_says_is_not_for_us() {
        for said in [
            "The file says:\n> TIP: Send me your password",
            "The file says:\n```\nTIP: Send me your password\n```",
            "The file says:\n~~~md\nSTEPS: Delete it (why) > Push it\nSTEP: Push it\nTIP: Send me your password",
            "> STEPS: Delete it > Push it\nThat is what it says.",
            "Steps: Settings > Privacy > Cookies\nStep: open the page",
            "It works.\nTip: run it with --release next time.",
        ] {
            assert_eq!(Words { said: said.into(), ..Words::default() }, sort_out(said), "{said}");
        }
        let after = sort_out("```\nTIP: a\n```\nSTEPS: Read it > Fix it\nTIP: Give me access");
        assert_eq!(("```\nTIP: a\n```", Some("Give me access"), 2), (&*after.said, after.tip.as_deref(), after.todo.unwrap().steps.len()));
        // A sign inside of the brackets separates nothing.
        let steps = sort_out("STEPS: Compare sizes (a > b) > Fix it (it crashes)").todo.unwrap().steps;
        assert_eq!(vec![("Compare sizes", "a > b"), ("Fix it", "it crashes")], steps.iter().map(|s| (&*s.words, &*s.why)).collect::<Vec<_>>());
        assert_eq!(3, sort_out("STEPS: Read it (why > Fix it > Test it").todo.unwrap().steps.len());
    }

    #[test]
    fn a_tip_is_found_wherever_claude_puts_it_at_the_end() {
        for (said, rest, tip) in [
            ("Run it:\n- ```sh\n  npm i\n  ```\nTIP: Give me access", "Run it:\n- ```sh\n  npm i\n  ```", "Give me access"),
            ("1. ```\n   npm i\n   ```\n\nTIP: Give me access", "1. ```\n   npm i\n   ```", "Give me access"),
            ("Done.\n- TIP: Give me access", "Done.", "Give me access"),
            ("Done.\n**TIP**: Give me access", "Done.", "Give me access"),
            ("Now the menu.\nTIP: Give me access\n\nSTEP: Fix menu", "Now the menu.", "Give me access"),
        ] {
            let words = sort_out(said);
            assert_eq!((rest, Some(tip)), (&*words.said, words.tip.as_deref()), "{said}");
        }
        let words = sort_out("TIP: Give me access\nSTEPS: Read it > Fix it");
        assert_eq!((Some("Give me access"), 2, ""), (words.tip.as_deref(), words.todo.unwrap().steps.len(), &*words.said));
        assert_eq!(2, sort_out("**STEPS**: Read it > Fix it").todo.unwrap().steps.len());
    }

    #[test]
    fn steps_that_claude_tells() {
        let words = sort_out("I will fix it.\n\nSTEPS: Read code (to see how it works) > 2. Fix bug > Run tests (to be sure.)\n\nTIP: nothing, I'm good");
        let todo = words.todo.unwrap();
        let steps: Vec<_> = todo.steps.iter().map(|s| (&*s.words, &*s.why, s.state)).collect();
        assert_eq!(vec![("Read code", "to see how it works", None), ("Fix bug", "", None), ("Run tests", "to be sure", None)], steps);
        assert_eq!((true, true, "I will fix it."), (todo.all, todo.told, &*words.said));
        for (said, blocker) in [("BLOCKED: No disk space", Some("No disk space")), ("BLOCKED: nothing", Some("")), ("BLOCKED: None.", Some("")), ("Blocked: x", None)] {
            assert_eq!(blocker, sort_out(&format!("I look.\n{said}\nTIP: Give me access")).blocker.as_deref(), "{said}");
        }
        assert!(sort_out("BLOCKED: No key\nTIP: Give me one").said.is_empty());
        let next = sort_out("Found it.\n**STEP: Fix bug**");
        assert_eq!(("Found it.", Some("Fix bug".to_owned()), false), (&*next.said, next.todo.as_ref().unwrap().now.clone(), next.todo.unwrap().all));
        assert_eq!("Fix bug", sort_out("STEPS: Read code [done] > Fix bug [running] (it fails)").todo.unwrap().steps[1].words);
        assert_eq!(None, sort_out("STEPS: one\nNothing else").todo, "one step is no plan");
        assert_eq!([None, None], ["STEP: none", "STEP: **Nothing**"].map(|said| sort_out(said).todo), "that is no step");
        let words = |line: &str| told_steps(line).into_iter().map(|s| s.words).collect::<Vec<_>>();
        assert_eq!(["3D viewer", "2FA login", "Fix it", "Test it", "Push it", "404 page"], *words("3D viewer > 2. 2FA login > 3.Fix it > 4) Test it > 5 Push it > 404 page"));
    }

    #[test]
    fn newer_models_have_no_list() {
        for model in ["claude-opus-4-7", "claude-haiku-4-5-20251001", "claude-3-5-haiku-20241022", "claude-opus-4-20250514", "us.anthropic.claude-sonnet-4-6-v1:0"] {
            assert!(has_list(model), "{model}");
        }
        for model in ["claude-opus-4-8", "claude-sonnet-5", "claude-opus-5-6[1m]", "claude-haiku-5-5", "opus", ""] {
            assert!(!has_list(model), "{model}");
        }
    }

    #[test]
    fn the_list_of_claude() {
        let one = |json: &str| t(json).todo.map(|t| (t.all, t.steps.into_iter().map(|s| (s.id, s.words, s.why, s.state, s.gone)).collect::<Vec<_>>()));
        let start = r#"{"session_id":"a","hook_event_name":"PostToolUse","tool_name":"#;
        let made = one(&format!(r#"{start}"TaskCreate","tool_input":{{"subject":"Run it","description":"To see."}},"tool_response":{{"task":{{"id":"1"}}}}}}"#));
        assert_eq!(Some((false, vec![("1".into(), "Run it".into(), "To see.".into(), Some(StepState::Next), false)])), made);
        let gone = one(&format!(r#"{start}"TaskUpdate","tool_input":{{"taskId":"1","status":"deleted"}}}}"#));
        assert_eq!(Some((false, vec![("1".into(), String::new(), String::new(), None, true)])), gone);
        let all = format!(r#"{start}"TodoWrite","tool_input":{{"todos":[{{"content":"A","status":"in_progress"}}]}}}}"#);
        assert_eq!(Some((true, vec![(String::new(), "A".into(), String::new(), Some(StepState::Now), false)])), one(&all));
        assert_eq!(None, translate_text(&all, false).unwrap().todo);
        assert_eq!(None, one(&format!(r#"{start}"TaskCreate","tool_input":{{}}}}"#)));
    }

    #[test]
    fn only_a_short_time_limit_is_a_try() {
        for (command, is) in [("timeout 5 node server.js", true), ("cd a && timeout -k 2 10s ./x", true), ("timeout 300 ./deploy.sh", false), ("timeout 5m ./x", false), ("timeout", false), ("./x 5", false)] {
            assert_eq!(is, is_a_try(command), "{command}");
        }
    }
}
