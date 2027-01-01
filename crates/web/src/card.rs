//! What the card says, as data. The words are those of the desktop app (`main_window/details.rs`), and the script makes HTML of them.

use classroom_core::time::{local, MONTHS, WEEKDAYS};
use classroom_core::{in_view, without_own, Aside, Boost, DonePoint, Insight, Job, Mood, Offer, PlanStep, Proof, Question, ReadDoc, Rule, Session, SessionStatus, StepState, SubAgent, Time, TokenUse, DAY,
    HOUR, MINUTE, NO_NEWS};
use classroom_gfx::Color;
use classroom_scene::label;
use serde::Serialize;
use std::sync::Arc;

const NO_CHAT: &str = "It was not started in T3 Code, so there is no chat to open. Look for its own window.";

/// For a session that an error stopped, outside of T3 Code.
pub fn go_on(session: &Session) -> String {
    format!("Write \"{}\" in its terminal.", session.word_to_go_on())
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Card {
    Session(Box<Details>),
    Finished { all: Vec<Task> },
    Doc(Doc),
    Themes(Themes),
    /// Opened from the settings.
    Rules(Rules),
    /// The script asks the helper for what is in it.
    Timeline { hours: i64 },
}

#[derive(Clone, PartialEq, Serialize)]
pub struct Themes {
    pub chosen: &'static str,
    pub all: [&'static str; 9],
    /// The switch for the note on the screen, on a computer that has notes.
    pub notes: Option<bool>,
    /// The switch for T3 Code to begin in the classroom.
    pub start: bool,
    /// The switches for the serious mode, and for the sofa.
    pub serious: bool,
    pub sofa: bool,
    pub suggestions: bool,
    /// The switch for the button with the changed files.
    pub files: bool,
    /// The switch for the checks of the teacher, and what came of them.
    pub watch: bool,
    pub watched: String,
    /// The switch for the rules of the person: what came of it, or None while it is off.
    pub way: Option<String>,
    pub computers: Vec<classroom_core::room_state::Computer>,
}

/// A rule of the person with where it comes from, one that was noticed, or, without an id, a question that a rule makes.
#[derive(Clone, PartialEq, Serialize)]
pub struct Line {
    id: String,
    words: String,
    because: String,
}

/// The card "Your way".
#[derive(Clone, PartialEq, Serialize)]
pub struct Rules {
    pub offers: Vec<Line>,
    pub all: Vec<Line>,
    /// Forgotten or refused: nothing like it is offered again.
    pub never: Vec<Line>,
    /// What the person is after. The classroom adds to it and makes it shorter.
    pub agenda: Vec<Line>,
    /// What it does for that now, or why that did not work.
    pub says: String,
    /// The projects on this computer, each with the key of a session there.
    pub projects: Vec<(String, String)>,
}

/// `now`: also since when it is one.
pub fn rule(rule: &Rule, now: Option<Time>) -> Line {
    let folder = project(&rule.folder);
    let only = if folder.is_empty() { String::new() } else { format!("Only in {folder}") };
    let day = now.filter(|_| rule.at > 0).map(|now| {
        let day = local(rule.at);
        match local(now).day_number - day.day_number {
            0 => "Today".to_owned(),
            1 => "Yesterday".to_owned(),
            _ => format!("{} {}", day.day, month(day.month)),
        }
    });
    let because: Vec<&str> = [day.as_deref().unwrap_or_default(), &only, &rule.because].into_iter().filter(|t| !t.is_empty()).collect();
    Line { id: rule.id.clone(), words: rule.words.clone(), because: because.join("  ·  ") }
}

/// What was noticed. It can take the place of a rule, and then the person has to see which one goes.
pub fn offer(offer: &Offer, rules: &[Rule]) -> Line {
    let mut line = rule(&offer.rule, None);
    if let Some(old) = rules.iter().find(|r| r.id == offer.rule.id && !r.id.is_empty()) {
        line.because += &format!("\nReplaces your rule: {}", old.words);
    }
    line
}

/// The name of a folder.
pub fn project(folder: &str) -> &str {
    split_path(folder.trim_end_matches(['/', '\\'])).1
}

/// The text of a file that somebody has read. The script asks the helper for it.
#[derive(Clone, PartialEq, Serialize)]
pub struct Doc {
    pub key: String,
    pub path: String,
    pub name: String,
    /// Its place in the files of the session, which changes when more are read. None: it is not among them any more.
    pub n: Option<usize>,
    /// What was changed in it, and not its text. Then `n` is how often that happened so far.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub changes: bool,
    /// How its reader is meanwhile, as on the card of that one.
    pub status: String,
    pub color: String,
    pub urgent: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub heard: String,
}

/// One session, or one of its agents.
#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    key: String,
    name: String,
    status: String,
    color: String,
    /// How long ago the last news came, only if what stands here can be old.
    #[serde(skip_serializing_if = "String::is_empty")]
    heard: String,
    /// The name is being changed.
    naming: bool,
    /// It has a name from the person.
    named: bool,
    has_link: bool,
    /// Only with advanced monitoring, like its steps.
    insight: Option<How>,
    way: Option<Way>,
    /// Messages that make it work better.
    boosts: Option<Help>,
    /// It has a pull request for the person to review.
    pull: Option<Pull>,
    /// Its commands in the background.
    jobs: Vec<Running>,
    /// Once it is done: why it thinks that its work is right.
    works: String,
    /// What Claude wrote last, while it works. It stands out.
    said: String,
    /// What it does right now. It stands below the task.
    doing: String,
    /// The same in its own words, with what for, and how that goes: a word such as "Stuck".
    busy_with: String,
    state: String,
    /// What holds it up, in its own words.
    blocked: String,
    /// Right below its name.
    task: Option<TaskPart>,
    /// Titles with a text each.
    rows: Vec<(String, String)>,
    /// How many files it has changed, their names with how often, and how many more. Only if the person wants that, and the script shows the names only after a click.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed: Option<(String, Vec<(String, u32)>, String)>,
    /// What only matters now and then: names with what they are.
    facts: Vec<(String, String)>,
    /// It waits in T3 Code for an answer that can be given here. The script asks the helper what it is, and again when this text changes.
    asks: String,
    /// The same in a few words, for as long as T3 Code does not tell more.
    wants: String,
    /// It ended its turn with a question, and the person can write to it here. Whether that is done.
    reply: Option<bool>,
    /// What it has asked then.
    question: String,
    /// What it wrote around that.
    about: String,
    /// Two answers to click, or none.
    answers: Vec<String>,
    /// Whether it is really done, in a word, once it has finished. Empty: there is nothing to say.
    done: &'static str,
    /// For an agent: what must be true then.
    dod: String,
    /// The teacher does not check, so nobody knows that.
    unchecked: bool,
    /// The same, point by point.
    verdict: Option<classroom_core::Verdict>,
    /// What the person would ask it by their own rules, or a rule that was noticed in its chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    your: Option<Line>,
    /// What it was asked by the way.
    aside: Option<Aside>,
    /// All tokens until now, with the facts.
    tokens: Option<TokenUse>,
    docs: Vec<File>,
    docs_title: String,
    /// Whether everything is shown. None: there is nothing more.
    more: Option<bool>,
    /// The button that takes it away, and whether it goes to the sofa. Empty: there is none.
    leave: &'static str,
    to_sofa: bool,
    /// It rests, and can go back to its table.
    can_return: bool,
    /// It needs the person, so the way to its chat is red.
    urgent: bool,
    /// For an agent: the name of its session.
    leader: String,
}

/// A command in the background, and since when it runs.
#[derive(Clone, PartialEq, Serialize)]
pub struct Running {
    words: String,
    since: Time,
}

impl Details {
    /// `last`: see `last_news`. Not if how it goes says the same.
    pub fn heard(mut self, last: Option<String>) -> Details {
        self.heard = last.filter(|_| self.insight.as_ref().is_none_or(|how| how.head != NO_NEWS)).unwrap_or_default();
        self
    }

    /// What the person has sent to it since its latest prompt.
    pub fn sent(mut self, sent: Option<Sent>) -> Details {
        match sent {
            Some(Sent::Answer) => {
                self.insight.iter_mut().for_each(|how| how.answered = true);
                self.boosts = None;
                self.reply.iter_mut().for_each(|sent| *sent = true);
            }
            Some(Sent::Boost) => self.boosts.iter_mut().for_each(|help| help.sent = true),
            None => {}
        }
        self
    }

    /// One thing at a time: what Claude or the teacher wants goes first, then the question by a rule, then a noticed rule.
    pub fn your_way(mut self, s: &Session, rules: &[Rule], offers: &[Offer], rests: bool, now: Time) -> Details {
        let is_called = self.urgent || s.status_at(now) == SessionStatus::Failed || s.worry(now).is_some()
            || self.insight.as_ref().is_some_and(|how| !how.say.is_empty() || how.answer && !how.answered)
            || self.verdict.as_ref().is_some_and(|v| v.is_missing() || !v.say.is_empty());
        if !is_called {
            let nudge = s.nudge(now).filter(|_| !rests).map(|n| Line { id: String::new(), words: n.say.clone(), because: n.because.clone() });
            self.your = nudge.or_else(|| offers.iter().find(|o| o.key == s.key()).map(|o| offer(o, rules)));
        }
        self
    }

    /// The card of an agent is like that of a session, as far as anything is known about it. Nobody checks its work. `own`: what it does.
    pub fn of_agent(mut self, s: &Session, agent: &SubAgent, own: &Session, now: Time) -> Details {
        // Nobody told its end.
        let is_stopped = agent.done && own.status == SessionStatus::Idle && !own.session_id.is_empty();
        if is_stopped {
            "Ended".clone_into(&mut self.status);
        } else if own.status != SessionStatus::NeedsYou {
            let (status, color) = if agent.done { ("Done", "#15803D") } else { ("Working", "#2457D6") };
            (self.status, self.color) = (status.to_owned(), color.to_owned());
        }
        let leader = s.status_at(now);
        if agent.done {
            self.doing = String::new();
        } else if matches!(leader, SessionStatus::Quiet | SessionStatus::Gone) {
            // Nothing is heard of both.
            let (status, color) = label::describe(leader);
            (self.status, self.color, self.urgent) = (if s.is_offline(now) { label::OFFLINE } else { status }.to_owned(), hex(color), false);
        }
        s.key().clone_into(&mut self.key);
        if agent.name.is_empty() { "Agent" } else { &agent.name }.clone_into(&mut self.name);
        s.name().clone_into(&mut self.leader);
        self.has_link = s.t3_link().is_some();
        self.task = (!own.task.is_empty()).then(|| TaskPart { name: String::new(), words: own.task.clone() });
        if own.dod.is_empty() {
            self.done = "";
        }
        self.dod.clone_from(&own.dod);
        (self.unchecked, self.more, self.boosts, self.changed) = (false, None, None, None);
        self.way = self.way.take().filter(|way| !way.steps.is_empty());
        self.rows.retain(|row| row.0 == "Error");
        (self.leave, self.to_sofa) = ("", false);
        if own.folder != agent.name {
            self.fact("Type", &own.folder);
        }
        self.read(s, &s.docs.iter().filter(|d| d.agent == agent.id).collect::<Vec<_>>(), &agent.id);
        self
    }
}

/// A boost says nothing about what Claude has asked for, so the line for the answer stays. After an answer, no boost is needed.
#[derive(Clone, Copy, PartialEq)]
pub enum Sent {
    Answer,
    Boost,
}

/// Messages that make a Claude work better.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Help {
    /// The id of the one that fits best, or empty.
    first: &'static str,
    /// How many fit right now: the first ones of all.
    fits: usize,
    all: Vec<&'static Boost>,
    /// Stands between several that go out as one message.
    between: &'static str,
    /// They go into its chat. Otherwise the person copies them.
    can_send: bool,
    sent: bool,
}

fn help(s: &Session, now: Time) -> Option<Help> {
    let boosts = s.boosts(now);
    let all: Vec<_> = boosts.all().collect();
    (!all.is_empty()).then(|| Help { first: boosts.first.map_or("", |b| b.id), fits: boosts.fits, all, between: Boost::BETWEEN, can_send: s.takes_words(now), sent: false })
}

/// How it goes: a sign for the mood, a few words, one short line, and what went wrong in the latest steps.
#[derive(Clone, PartialEq, Serialize)]
pub struct How {
    sign: &'static str,
    head: String,
    hint: String,
    /// What went wrong in each of the latest ones, or nothing.
    steps: Vec<Option<&'static str>>,
    /// What each of those was, or empty.
    did: Vec<String>,
    /// The message that the teacher would send, and whether a command has to be stopped for it.
    say: String,
    stop: bool,
    /// What is open, if that message is only a tip and nothing is wrong. Or empty.
    idea: String,
    /// What Claude itself asked for, or that it needs nothing.
    tip: String,
    /// The tip can be answered here.
    answer: bool,
    /// It was answered here.
    answered: bool,
}

/// Its steps, from the first to the last.
#[derive(Clone, PartialEq, Serialize)]
pub struct Way {
    /// Claude has written this list itself.
    own: bool,
    /// It has not stopped, so the time of the present step goes on.
    runs: bool,
    /// The first step in view, and the first one below them.
    view: [usize; 2],
    steps: Vec<Step>,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct Step {
    words: String,
    why: String,
    state: StepState,
    /// When the present step began: the script counts from there, so that not every second is news.
    since: Option<Time>,
    /// How long it took, in milliseconds.
    took: Option<i64>,
    /// What came out of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    found: Option<String>,
}

/// The last of its steps: the pull request that it has opened. A click shows it in the browser.
#[derive(Clone, PartialEq, Serialize)]
pub struct Pull {
    /// Such as "blog #12". Both can be empty.
    name: String,
    link: String,
}

/// Its task: the name that Claude gave to it, and the words of the person, which take more room and stand there without a name or with "More".
#[derive(Clone, PartialEq, Serialize)]
pub struct TaskPart {
    name: String,
    words: String,
}

/// A file that was read.
#[derive(Clone, Default, PartialEq, Serialize)]
pub struct File {
    path: String,
    name: String,
    about: String,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct Task {
    key: String,
    name: String,
    task: String,
    /// What came of it. Empty: it did not say.
    result: String,
    when: String,
    /// The day, above the first one that finished then. Or empty.
    day: String,
}

fn hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

fn how(s: &Session, suggests: bool, now: Time) -> Option<How> {
    // There can be nothing to tell about how it goes: it has made no step yet, or waits for a command. But a tip from Claude always needs its box, or
    // the teacher says "Give it what it asks for" and nobody sees what that is.
    let has_tip = matches!(s.status_at(now), SessionStatus::NeedsYou | SessionStatus::Working | SessionStatus::Finished);
    let only_tip = || (has_tip && (!s.tip_now(Mood::Calm, now).is_empty() || s.idea(now).is_some())).then(|| Insight { mood: Mood::Calm, head: String::new(), hint: String::new(), steps: Vec::new(), did: Vec::new() });
    s.insight(now).or_else(only_tip).map(|i| {
        let tip = s.tip_now(i.mood, now).to_owned();
        let sign = match i.mood { Mood::Good => "good", Mood::Calm => "calm", Mood::Stuck => "stuck" };
        // Whoever is held up does not go well, however its steps look.
        let is_held_up = !s.blocker.is_empty() && i.mood == Mood::Good && s.status_at(now) == SessionStatus::Working;
        let (sign, head, hint) = if is_held_up { ("calm", i.hint, String::new()) } else { (sign, i.head, i.hint) };
        let idea = s.idea(now).filter(|_| suggests);
        let say = s.worry(now).map(|w| &w.say).or(idea.map(|i| &i.say)).cloned().unwrap_or_default();
        How { sign, head, hint, steps: i.steps, did: i.did, say, idea: idea.map(|i| i.head.clone()).unwrap_or_default(), stop: s.has_to_stop(now), tip,
            answer: s.takes_answer(now) || s.tip_answered, answered: s.tip_answered }
    })
}

/// What it does right now. Between two actions it only thinks, which says nothing: then it is the step that it is at, or nothing.
fn doing(s: &Session, now: Time) -> String {
    if let Some(words) = s.waits_for_agents(now) {
        return words;
    }
    // "Subagent · Thinking" as well.
    if s.activity.rsplit(" · ").next() != Some("Thinking") {
        return s.activity.clone();
    }
    let runs = s.status_at(now) == SessionStatus::Working;
    s.steps(now).into_iter().find(|p| runs && p.state == StepState::Now).map(|p| p.words).unwrap_or_default()
}

/// Which questions wait in T3 Code.
fn asks(s: &Session) -> String {
    let can_answer = |q: &&Question| match &*q.call {
        _ if q.error.is_some() => false,
        "AskUserQuestion" | "ExitPlanMode" => true,
        // Without a call it is a dialog, or the question of another session that works as its agent.
        call => !q.reply && (q.agent.is_empty() || !call.is_empty()),
    };
    s.questions.iter().filter(can_answer).map(|q| format!("{} {} {}\n", q.at, q.agent, q.call)).collect()
}

fn way(s: &Session, now: Time) -> Way {
    // The time of its present step goes on only while it works.
    let runs = s.status_at(now) == SessionStatus::Working;
    let step = |p: PlanStep| {
        let goes_on = p.state == StepState::Now && runs || p.state == StepState::Background;
        let since = p.took.filter(|_| goes_on).map(|took| now.saturating_sub(took));
        let took = p.took.filter(|_| since.is_none());
        Step { words: p.words, why: p.why, state: p.state, since, took, found: p.found.filter(|_| p.state == StepState::Done) }
    };
    let steps = s.steps(now);
    let view = in_view(&steps);
    Way { own: s.has_plan(), runs, view: [view.start, view.end], steps: steps.into_iter().map(step).collect() }
}

/// The switches that matter for a card.
#[derive(Clone, Copy)]
pub struct Switches {
    /// Also how it goes, and its steps.
    pub monitoring: bool,
    /// And the boosts.
    pub suggests: bool,
    /// The teacher checks whether the work is done.
    pub watches: bool,
    /// There is no sofa.
    pub is_bare: bool,
    /// Also the changed files.
    pub files: bool,
}

/// Whether the definition of done was met, as far as the teacher knows. Nothing after the person has answered that.
fn done(s: &Session) -> &'static str {
    let all = |proof: Proof, points: &[DonePoint]| points.iter().all(|p| p.proof == proof);
    match s.verdict.as_ref().filter(|v| s.completed_at == Some(v.completed_at) && !v.points.is_empty()) {
        Some(v) if v.is_over => "",
        Some(v) if v.is_missing() => "No",
        Some(v) if all(Proof::Met, &v.points) => "Yes",
        Some(_) => "Not proven",
        None => "Not checked",
    }
}

pub fn session(s: &Session, rests: bool, naming: bool, more: bool, on: Switches, now: Time) -> Details {
    let status = s.status_at(now);
    let failed = status == SessionStatus::Failed;
    let (words, color) = if rests { label::SETTLED } else { label::describe(status) };
    // As on its label.
    let (words, color) = if !rests && s.pull_for_you(now).is_some() { label::PULL } else if !rests && status == SessionStatus::Finished && s.verdict().is_some_and(classroom_core::Verdict::is_missing) { (label::NOT_DONE, label::describe(SessionStatus::Failed).1) } else { (words, color) };
    let (words, color) = if s.is_waiting(now) { label::WAITING } else { (words, color) };
    let words = if s.waits_for_reply() && status == SessionStatus::NeedsYou && !rests { label::ASKS } else if status == SessionStatus::Quiet && !rests && s.is_offline(now) { label::OFFLINE } else { words };
    // Also if only its agents do.
    let goes_on = matches!(status, SessionStatus::Working | SessionStatus::Quiet);
    let is_quiet = failed || s.is_waiting(now);
    let mut card = Details {
        key: s.key().to_owned(), name: s.name().to_owned(), status: words.to_owned(), doing: if is_quiet { String::new() } else { doing(s, now) }, color: hex(color), naming, named: !s.nickname.is_empty(),
        has_link: s.t3_link().is_some(), urgent: status == SessionStatus::NeedsYou, more: Some(more), aside: s.aside.clone(), ..Details::default()
    };
    if on.monitoring {
        (card.insight, card.way, card.boosts) = (how(s, on.suggests, now), Some(way(s, now)), help(s, now).filter(|_| on.suggests && !s.is_waiting(now)));
    }
    // What held it up counts also when it stops because of that.
    if on.monitoring && matches!(status, SessionStatus::Working | SessionStatus::NeedsYou | SessionStatus::Finished) {
        card.blocked.clone_from(&s.blocker);
    }
    if on.monitoring && status == SessionStatus::Working {
        if let Some(standing) = s.standing(now) {
            card.busy_with.clone_from(&standing.words);
            card.state = s.state_word(now).to_owned();
        }
    }
    // That is a switch of its own.
    if !on.monitoring && s.worry(now).is_some() {
        card.insight = how(s, false, now);
    }
    if status == SessionStatus::NeedsYou && card.has_link {
        card.asks = asks(s);
        if !card.asks.is_empty() {
            // The box below shows all of it.
            card.wants = std::mem::take(&mut card.doing);
        }
        card.reply = (card.asks.is_empty() && s.waits_for_reply()).then_some(false);
        if card.reply.is_some() {
            // It stands right above the line for the answer, and nowhere else.
            card.doing = String::new();
            card.about.clone_from(&s.about);
            card.answers.clone_from(&s.answers);
            card.question = s.questions.last().and_then(|q| q.activity.clone()).unwrap_or_default();
        }
    }
    if !s.waits_for_reply() && (!s.is_done() || goes_on) {
        card.said.clone_from(&s.said);
    }
    if !rests && matches!(status, SessionStatus::Working | SessionStatus::NeedsYou | SessionStatus::Finished) {
        let words = |job: &Job| if job.words.is_empty() { "A command".to_owned() } else { job.words.clone() };
        card.jobs = s.jobs.iter().map(|job| Running { words: words(job), since: job.at }).collect();
    }
    card.pull = s.pull.as_ref().filter(|p| p.waits).map(|p| Pull { name: p.name(), link: p.link.clone() });
    card.verdict = s.verdict().cloned();
    if status == SessionStatus::Finished && s.is_done() {
        card.done = done(s);
        card.unchecked = card.done == "Not checked" && !on.watches;
    }
    card.works = s.why_it_is_done(now).unwrap_or_default().into_owned();
    if failed {
        card.row("Error", s.failure().unwrap_or_default());
        if !card.has_link {
            card.row("To go on", &go_on(s));
        }
    }
    if !card.has_link {
        card.row("Chat", NO_CHAT);
    }
    let name = s.task_title().to_owned();
    card.task = (!s.task.is_empty() || !name.is_empty()).then(|| TaskPart { words: if name.is_empty() || more { s.task.clone() } else { String::new() }, name });
    if more {
        card.read(s, &s.docs.iter().collect::<Vec<_>>(), "");
        card.add_more(s, now);
    }
    card.changed = s.trail.changed().filter(|_| on.files && more);
    card.to_sofa = !rests && s.waits_to_be_seen() && status != SessionStatus::Working;
    card.leave = if card.to_sofa { if on.is_bare { "Remove Claude" } else { "Send to sofa" } } else if rests { "Delete from Classroom" } else { "" };
    card.can_return = rests;
    card
}

/// How long ago the last news came from somebody whose card can be out of date: it is silent or lost, or its computer does not answer. Whoever has finished
/// has nothing more to tell.
pub fn last_news(s: &Session, now: Time) -> Option<String> {
    let is_old = match s.status_at(now) {
        SessionStatus::Quiet | SessionStatus::Gone => true,
        SessionStatus::Working | SessionStatus::NeedsYou | SessionStatus::Failed => s.cut_off.is_some(),
        _ => false,
    };
    let ago = now.saturating_sub(s.cut_off.unwrap_or_else(|| s.last_heard()));
    (is_old && ago >= MINUTE).then(|| format!("Last news {} ago", duration(ago)))
}

/// `of`: the card from which the file was opened.
pub fn doc(s: &Session, path: &str, changes: bool, of: Details) -> Card {
    Card::Doc(Doc { key: s.key().to_owned(), path: path.to_owned(), name: split_path(path).1.to_owned(), n: if changes { s.trail.edits_of(path).map(|n| n as usize) } else { s.docs.iter().position(|d| d.path == path) },
        changes, status: of.status, color: of.color, urgent: of.urgent, heard: of.heard })
}

/// All finished tasks, the latest first, with the day above the first one of each: those on the sofa, which are in that order, and `sitting`, who
/// finished today and are still at their table.
pub fn finished<'a>(sofa: &'a [Arc<Session>], sitting: impl Iterator<Item = &'a Arc<Session>>, now: Time) -> Card {
    let mut all: Vec<_> = sofa.iter().collect();
    for s in sitting {
        all.insert(all.iter().position(|other| other.completed_at < s.completed_at).unwrap_or(all.len()), s);
    }
    let today = local(now).day_number;
    let mut above = None;
    let mut heading = |at: Time| {
        let day = local(at).day_number;
        if above.replace(day) == Some(day) {
            return String::new();
        }
        match today - day {
            0 => "Today".to_owned(),
            1 => "Yesterday".to_owned(),
            _ => date(at),
        }
    };
    let task = |s: &Arc<Session>| Task {
        key: s.key().to_owned(), name: s.name().to_owned(), task: s.task_in_short().to_owned(), result: result(s, now),
        when: s.completed_at.map(clock).unwrap_or_default(), day: s.completed_at.map(&mut heading).unwrap_or_default(),
    };
    Card::Finished { all: all.into_iter().map(task).collect() }
}

/// What came of its task: what is missing, as far as the teacher knows, or else Claude's own words about the end or about its last step. Never what it
/// wrote on the way, which can be a plan.
fn result(s: &Session, now: Time) -> String {
    if let Some(verdict) = s.verdict().filter(|v| v.is_missing()) {
        let missing: Vec<&str> = verdict.points.iter().filter(|p| p.proof == Proof::Missing).map(|p| &*p.words).collect();
        return format!("{}: {}", label::NOT_DONE, missing.join(", "));
    }
    if !s.proof.is_empty() {
        return s.proof.clone();
    }
    // A list from before the latest prompt is about another task.
    let steps = if s.has_old_plan() { Vec::new() } else { s.steps(now) };
    steps.into_iter().last().filter(|p| p.state == StepState::Done).and_then(|p| p.found).unwrap_or_default()
}

impl Details {
    /// One text under a small title, if there is one.
    fn row(&mut self, title: &str, value: &str) {
        if !value.is_empty() {
            self.rows.push((title.to_owned(), value.to_owned()));
        }
    }

    fn fact(&mut self, name: &str, value: &str) {
        if !value.is_empty() {
            self.facts.push((name.to_owned(), value.to_owned()));
        }
    }

    /// The Markdown files that someone has read. `agent`: whose card it is, or empty for the session itself.
    fn read(&mut self, s: &Session, docs: &[&ReadDoc], agent: &str) {
        if docs.is_empty() {
            return;
        }
        self.docs_title = format!("Read {} .md file{}", docs.len(), if docs.len() == 1 { "" } else { "s" });
        for doc in docs {
            let (folder, name) = split_path(&doc.path);
            let by = match agent.is_empty() && !doc.agent.is_empty() {
                true => format!("by {}", if doc.agent_name.is_empty() { "an agent" } else { &doc.agent_name }),
                false => String::new(),
            };
            let day = local(doc.at);
            let at = format!("{} {} {}", day.day, month(day.month).get(..3).unwrap_or_default(), clock(doc.at));
            let about: Vec<&str> = [without_own(folder, &s.folder), &by, &at].into_iter().filter(|t| !t.is_empty()).collect();
            self.docs.push(File { path: doc.path.clone(), name: name.to_owned(), about: about.join("  ·  ") });
        }
    }

    /// What only matters now and then.
    fn add_more(&mut self, s: &Session, now: Time) {
        let crew = s.crew_at(now);
        if !crew.is_empty() {
            let names: Vec<&str> = crew.iter().map(|a| if a.name.is_empty() { "agent" } else { &a.name }).collect();
            self.fact(&format!("{} agent{}", crew.len(), if crew.len() == 1 { "" } else { "s" }), &names.join("\n"));
        }
        self.fact("Computer", &s.machine);
        self.fact("Working dir", s.working_dir());
        self.fact("Model", &s.model);
        if let Some(done) = s.completed_at.filter(|_| !matches!(s.status_at(now), SessionStatus::Working | SessionStatus::Quiet)) {
            self.fact("Finished", &when(done));
        }
        if s.ended_at.is_none() && s.started_at > 0 {
            self.fact("Open for", &duration(now.saturating_sub(s.started_at)));
        }
        if let Some(full) = s.fullness() {
            self.fact("Conversation", &format!("{}% full", (full * 100.0).round()));
        }
        self.tokens = s.new_tokens();
    }
}

fn split_path(path: &str) -> (&str, &str) {
    path.rfind(['/', '\\']).and_then(|at| Some((path.get(..at)?, path.get(at + 1..)?))).unwrap_or(("", path))
}

fn month(month: u32) -> &'static str {
    MONTHS.get((month as usize).wrapping_sub(1)).copied().unwrap_or_default()
}

fn clock(at: Time) -> String {
    let at = local(at);
    format!("{:02}:{:02}", at.hour, at.minute)
}

fn date(at: Time) -> String {
    let at = local(at);
    format!("{} {} {}", WEEKDAYS.get(at.weekday as usize).copied().unwrap_or_default(), at.day, month(at.month))
}

fn when(time: Time) -> String {
    format!("{}, {}", date(time), clock(time))
}

fn duration(ms: i64) -> String {
    if ms < MINUTE {
        "less than a minute".to_owned()
    } else if ms < HOUR {
        format!("{} min", ms / MINUTE)
    } else if ms < DAY {
        format!("{} h {} min", ms / HOUR, ms % HOUR / MINUTE)
    } else {
        format!("{} d {} h", ms / DAY, ms % DAY / HOUR)
    }
}
