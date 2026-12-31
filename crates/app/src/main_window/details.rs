//! The card at the side: one session, one of its agents, a file that was read, or all finished tasks.

use super::monitor::{show_steps, Opened};
use super::{long_card, title_row, Act, MainWindow, PROBLEM};
use crate::services::{links, local_doc};
use crate::timeline_view::clock;
use crate::ui::cards::Layer;
use crate::ui::field::Editor;
use crate::ui::node::*;
use crate::ui::window::Key;
use classroom_core::markdown;
use classroom_core::text::short_number;
use classroom_core::time::{local, now, DateTime, MONTHS, WEEKDAYS};
use classroom_core::{Ask, Boost, Boosts, Insight, Progress, Prompt, ReadDoc, Session, SessionStatus, SessionStore, SubAgent, Time, TokenUse, DAY, HOUR, MINUTE};
use classroom_gfx::{Color, Weight};
use classroom_scene::failure::Offer;
use classroom_scene::label;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the details card shows: the session, its status and the minute.
#[derive(Clone, PartialEq)]
pub(super) struct Shown {
    pub(super) session: Arc<Session>,
    status: SessionStatus,
    minute: i64,
    agent: Option<String>,
    doc: Option<String>,
    asks: String,
    more: bool,
    /// With advanced monitoring: which steps are open.
    steps: Option<Opened>,
    naming: bool,
    asking: bool,
    ask_progress: Option<Progress>,
    writing: Writing,
    /// How the last message went, and whether its computer takes one now.
    progress: Option<Progress>,
    can_send: bool,
}

impl Shown {
    /// Whether the card shows the steps of its session.
    pub(super) fn has_steps(&self) -> bool {
        self.steps.is_some() && self.agent.is_none() && self.doc.is_none()
    }
}

const NOT_ALLOWED: &str = "Its computer does not take prompts from here yet. Turn this on with the check box in Connect.";

/// What the card of a finished session has for a new prompt.
#[derive(Clone, PartialEq, Debug)]
enum Writing {
    /// It works, or never began.
    No,
    /// Its terminal is still open, and only that can go on with it.
    InTerminal,
    /// Its computer takes no prompts. With what went wrong before.
    Off(Option<String>),
    Open(Option<String>),
    Sending,
    Started,
    /// Like the three before, for one that works and has asked for something.
    Answer(Option<String>),
    Answering,
    Answered,
}

impl Writing {
    /// Without how a boost went, which its own box says.
    fn after_boost(self) -> Writing {
        match self {
            Writing::Off(_) => Writing::Off(None),
            Writing::Open(_) => Writing::Open(None),
            Writing::Answer(_) => Writing::Answer(None),
            Writing::Sending | Writing::Started | Writing::Answering | Writing::Answered => Writing::No,
            other => other,
        }
    }
}

/// What was sent to a session, until it is seen there.
pub(super) enum Sent {
    /// Whether it has worked since, and whether it came from the box and not from a button.
    Prompt { worked: bool, written: bool },
    /// To this tip, while it works.
    /// Or a boost, also without a tip. `asked`: when its last prompt came, which the next one changes.
    Answer { tip: String, asked: Time, written: bool },
}

impl Sent {
    /// It came from the box, and not from a button such as that of a boost.
    fn is_written(&self) -> bool {
        matches!(self, Sent::Prompt { written: true, .. } | Sent::Answer { written: true, .. })
    }

    /// Whether what stands in the box is done with, and whether all of it is. `session`: None if it has left.
    fn settle(&mut self, session: Option<&Session>, progress: Option<&Progress>, now: Time) -> (bool, bool) {
        let has_worked = match self {
            Sent::Prompt { worked, .. } => {
                *worked |= session.is_some_and(|s| s.status_at(now) == SessionStatus::Working);
                *worked
            }
            // An answer is over with the tip, which its next prompt takes away. But Claude also changes its tip by itself while it
            // works, so one that failed stays, with what was written.
            Sent::Answer { tip, asked, .. } => session.is_none_or(|s| (s.tip != *tip || s.task_sent_at != *asked) && !matches!(progress, Some(Progress::Failed(_)))),
        };
        // Until its computer has told how it went, it can still fail.
        let is_known = progress != Some(&Progress::Sending);
        (self.is_written() && is_known && (has_worked || progress == Some(&Progress::Started)), has_worked && is_known)
    }
}

/// `done`: it is finished, at the table or on the sofa.
fn writing(session: &Session, done: bool, can_send: bool, progress: Option<Progress>, now: Time) -> Writing {
    if !done && session.takes_answer(now) {
        return match progress {
            Some(Progress::Sending) => Writing::Answering,
            Some(Progress::Started) => Writing::Answered,
            Some(Progress::Failed(problem)) => Writing::Answer(Some(problem)),
            None if can_send => Writing::Answer(None),
            None => Writing::No,
        };
    }
    let problem = match progress {
        _ if !done => return Writing::No,
        Some(Progress::Sending) => return Writing::Sending,
        Some(Progress::Started) => return Writing::Started,
        Some(Progress::Failed(problem)) => Some(problem),
        None => None,
    };
    if session.t3_link().is_none() && session.ended_at.is_none() {
        Writing::InTerminal
    } else if can_send {
        Writing::Open(problem)
    } else {
        Writing::Off(problem)
    }
}

/// What a stopped session is told when the person only presses a button.
const GO_ON: &str = "Continue";

/// The way to the chat, also when it needs the person.
const ORANGE: Look = Look { fill: Color::hex("#BF4A06"), over: Color::hex("#A23E04"), pressed: Color::hex("#863303"), border: None };
const RED: Look = Look { fill: Color::hex("#C81E1E"), over: Color::hex("#A81818"), pressed: Color::hex("#8C1313"), border: None };

/// The names of the boosts.
const SAND: Look = Look { fill: Color::hex("#FBE3A8"), over: Color::hex("#F7D78B"), pressed: Color::hex("#F0CB74"), border: None };

/// The name of this boost. Some have a colour of their own, which gets darker under the mouse like the others.
fn look_of(boost: &Boost) -> Look {
    if boost.color.is_empty() {
        return SAND;
    }
    let fill = Color::hex(boost.color);
    let darker = |part: f64| {
        let mix = |own: u8, ink: u8| (f64::from(own) + (f64::from(ink) - f64::from(own)) * part) as u8;
        Color::rgb(mix(fill.r, INK.r), mix(fill.g, INK.g), mix(fill.b, INK.b))
    };
    Look { fill, over: darker(0.06), pressed: darker(0.12), border: None }
}

/// What the button for the chosen boosts says. The page has the same words (`boostBox` in `plugin/page/room.js`).
fn words_to_send(count: usize, can_send: bool) -> String {
    match (count, can_send) {
        (0 | 1, true) => "Send to Claude".into(),
        (0 | 1, false) => "Copy for Claude".into(),
        (_, true) => format!("Send {count} to Claude"),
        (_, false) => format!("Copy {count} for Claude"),
    }
}

/// Above the button for several.
const TOGETHER: &str = "Claude gets all of them in one message.";
/// There while all are in view and none is picked, so that the buttons below stay in place.
const NOTHING: [&str; 2] = ["Pick a boost", "Claude gets what you pick as one message."];

/// Two lines for what a boost is good for, and two for where it comes from.
const BOOST_WORDS: f64 = 68.0;

/// Between two parts of a card. Inside of a part, everything is closer together.
const APART: f64 = 14.0;
/// Inside of each box, so that all words in boxes begin at the same place. The edge comes on top.
pub(super) const INSIDE: Edges = Edges::both(13.0, 11.0);

/// One part of a card. Each has its own soft colour, without lines or edges, and never one like that of its neighbours.
pub(super) fn part(back: &str, inside: Node) -> Node {
    frame(inside, Color::hex(back), None, 10.0, INSIDE)
}
const NEUTRAL: &str = "#F5F1EC";
pub(super) const LILAC: &str = "#F3ECFC";
const MINT: &str = "#E6F5EF";
pub(super) const CREAM: &str = "#FFF5D6";

/// For buttons on these colours.
pub(super) const WHITE: Look = Look { fill: Color::WHITE, over: Color::hex("#FFF9FB"), pressed: Color::hex("#FFEFF4"), border: None };

/// The small title of a part.
pub(super) fn heading(words: &str) -> Node {
    text(words, 13.0, MUTED, Weight::Bold)
}

/// All parts below each other, with the buttons as the last one.
fn join(head: Node, mut parts: Vec<Node>, buttons: Vec<Node>) -> Node {
    parts.insert(0, head);
    // A name on a button can be long.
    parts.push(Node::new(Kind::Wrap { gap: 10.0, children: buttons }));
    column(APART, parts)
}

/// Its name, and below it, closer than anything else, what belongs to the name.
fn head_of(session: &Session, name: &str, look: Look, is_opening: bool, below: Vec<Node>) -> Node {
    let mut lines = Vec::new();
    let way = session.t3_link().map(|_| way_to_chat(session, look, is_opening));
    lines.push(if way.is_some() { text(name, 20.0, INK, Weight::Bold) } else { title_row(name, Act::Select(None)) });
    lines.extend(below);
    column(APART, way.into_iter().chain([column(3.0, lines)]).collect())
}

/// What a boost is called, what it is good for and where it comes from.
pub(super) fn words_of(boost: &Boost) -> Vec<Node> {
    vec![text(boost.name, 14.0, INK, Weight::SemiBold), text(boost.why, 13.0, INK, Weight::Regular), text(boost.from, 12.0, MUTED, Weight::Regular)]
}

/// How it goes: a sign, a few words, one short line, and the latest steps. Always as high, so that nothing jumps.
/// `answer`: what belongs to the tip.
fn show_insight(insight: &Insight, tip: &str, answer: Vec<Node>) -> Node {
    let (ink, back) = label::mood(insight.mood);
    let lines = vec![
        text(&insight.head, 15.0, ink, Weight::SemiBold),
        text(&insight.hint, 13.0, INK, Weight::Regular),
        Node::new(Kind::Steps(insight.steps.iter().map(Option::is_none).collect())),
    ];
    let mut parts = vec![row(9.0, vec![Node::new(Kind::Mood(insight.mood)), column(5.0, lines)])];
    if !tip.is_empty() {
        parts.push(column(2.0, vec![text("TIP from Claude", 12.0, MUTED, Weight::SemiBold), text(tip, 13.0, INK, Weight::Regular)]));
    }
    parts.extend(answer);
    frame(column(10.0, parts), back, None, 10.0, Edges::both(14.0, 12.0))
}

impl MainWindow {
    fn writing_of(&self, session: &Session, done: bool) -> Writing {
        writing(session, done, self.prompts.can_send(session.key()), self.prompts.progress(session.key()), now())
    }

    /// What can be done from here for a session that an error stopped.
    pub(super) fn offer(&self, session: &Session) -> Offer {
        let (hint, button) = match self.writing_of(session, true) {
            Writing::Open(problem) => (problem.unwrap_or_default(), "Resume"),
            Writing::Sending => ("Starting it again…".into(), ""),
            Writing::Started => ("Started. It goes on in a moment.".into(), ""),
            Writing::InTerminal => (format!("Still open in its terminal. Write \"{}\" there.", session.word_to_go_on()), ""),
            Writing::Off(problem) if session.t3_link().is_some() => (problem.unwrap_or_default(), "Open in T3 Code"),
            Writing::Off(_) => (NOT_ALLOWED.into(), ""),
            Writing::No | Writing::Answer(_) | Writing::Answering | Writing::Answered => (String::new(), ""),
        };
        Offer { hint, button }
    }

    pub(super) fn resume(&mut self, session: &Session) {
        if self.prompts.send(session.key(), GO_ON) {
            self.sent.insert(session.key().to_owned(), Sent::Prompt { worked: false, written: false });
        } else if let (Writing::Off(_), Some(link)) = (self.writing_of(session, true), session.t3_link()) {
            links::open_link(&link);
        }
        self.refresh();
    }

    pub(super) fn set_room(&mut self, card: bool) {
        // Move the tables aside so that the card covers nothing.
        self.scene.set_insets(24.0, self.cards.top() + 4.0, if card { 408.0 } else { 24.0 }, 24.0);
    }

    pub(super) fn show_details(&mut self, session: Option<Arc<Session>>) {
        self.set_room(session.is_some());
        let Some(session) = session else {
            if self.cards.is_open(Layer::Details) {
                self.cards.set(Layer::Details, None, false);
            }
            self.shown = None;
            return;
        };
        // Rebuilding clears selected text, so only do it when something on the card changed.
        let now = now();
        let asks = self.desk.for_session(session.key());
        let rests = self.resting.iter().any(|s| s.key() == session.key());
        let failed = session.status_at(now) == SessionStatus::Failed;
        let done = rests || failed || session.waits_for_reply() || session.status_at(now) == SessionStatus::Finished;
        let writing = self.writing_of(&session, done);
        let content = Shown {
            status: session.status_at(now), minute: now.div_euclid(MINUTE), agent: self.agent.clone(), doc: self.doc.clone(),
            asks: asks.iter().map(|a| a.id.as_str()).collect::<Vec<_>>().join(" "), session: session.clone(),
            more: self.more, steps: self.settings.monitoring.then(|| self.opened.clone()), naming: self.naming.is_some(), asking: self.asking.is_some(), ask_progress: self.prompts.ask_progress(session.key()), writing: writing.clone(),
            progress: self.prompts.progress(session.key()), can_send: self.prompts.can_send(session.key()),
        };
        let open = self.cards.is_open(Layer::Details);
        if self.cards.pressing || (open && self.late.is_none() && self.shown.as_ref() == Some(&content)) {
            return;
        }
        let same = self.shown.as_ref().filter(|_| open).is_some_and(|s| s.agent == self.agent && s.doc == self.doc && s.session.key() == session.key());
        // Reading goes on while the session works.
        if asks.is_empty() && self.doc.is_some() && same {
            return;
        }
        self.shown = Some(content);

        if let Some(doc) = &self.doc {
            let panel = show_doc(doc);
            self.fill_details(panel, same);
            return;
        }
        let helper = self.agent.as_ref().and_then(|id| session.agents.iter().find(|a| a.id == *id));
        if let Some(helper) = helper {
            let panel = self.show_helper(&session, helper);
            self.fill_details(panel, same);
            return;
        }

        let (status, color) = if rests { label::SETTLED } else { label::describe(session.status_at(now)) };
        // In red if it needs the person.
        let look = if session.status_at(now) == SessionStatus::NeedsYou { RED } else { ORANGE };
        let mut below = Vec::new();
        if let Some((_, editor)) = &self.naming {
            let mut buttons = vec![primary_button("Save name", Act::SaveName)];
            if !session.nickname.is_empty() {
                buttons.push(button("Use its own name", Act::OwnName));
            }
            let field = Node::new(Kind::Field { editor: editor.clone(), hint: "Write a name…", act: Act::SaveName });
            below.push(column(8.0, vec![field, row(10.0, buttons)]).margin(Edges::both(0.0, 6.0)));
        }
        let activity = if failed || session.activity.is_empty() { String::new() } else { format!("  ·  {}", session.activity) };
        below.push(text(&format!("{status}{activity}"), 14.0, color, Weight::SemiBold));
        let head = head_of(&session, session.name(), look, self.is_opening(&session), below);
        let mut parts: Vec<Node> = asks.iter().map(|ask| self.ask_box(&session, ask)).collect();
        // Beside the tip that it answers. Without the switch, there is no tip.
        let is_answer = matches!(writing, Writing::Answer(_) | Writing::Answering | Writing::Answered);
        let has_no_place = is_answer && !self.settings.monitoring;
        // Each says how its own message went, and nothing is said twice.
        let suggests = self.settings.monitoring && self.settings.suggestions;
        let is_boost = !failed && suggests && self.sent.get(session.key()).is_some_and(|sent| !sent.is_written());
        let writing = if is_boost { writing.after_boost() } else { writing };
        let mut writes = if has_no_place { Vec::new() } else { self.show_writing(session.key(), &writing) };
        if self.settings.monitoring {
            if let Some(insight) = session.insight(now) {
                let answer = if is_answer { std::mem::take(&mut writes) } else { Vec::new() };
                parts.push(show_insight(&insight, &session.tip, answer));
            }
        }
        if let (true, Some(boosts)) = (suggests, self.show_boosts(&session, &writing, now)) {
            parts.push(boosts);
        }
        if !session.said.is_empty() && !session.waits_for_reply() && !session.is_done() {
            let words = vec![text("Claude wrote", 15.0, Color::hex("#1B45B0"), Weight::Bold), selectable(&session.said, 15.0, false)];
            parts.push(part("#DFE8FF", column(3.0, words)));
        }
        if self.settings.monitoring {
            parts.push(show_steps(&session, &self.opened, now));
        }
        if let Some(why) = session.why_it_is_done(now) {
            let words = vec![text("Why Claude thinks he is done", 15.0, Color::hex("#11632F"), Weight::Bold), selectable(&why, 15.0, false)];
            parts.push(part("#DDF3E2", column(3.0, words)));
        }
        self.late = None;
        if failed {
            add_row(&mut parts, "Error", session.failure().unwrap_or_default());
        }
        if !session.task.is_empty() {
            // What it is all about, so it stands out.
            let words = vec![text("Task", 15.0, Color::hex("#8A4100"), Weight::Bold), selectable_parts(vec![Words::new(&session.task, 15.5, INK, Weight::SemiBold)])];
            parts.push(part("#FFE2A0", column(3.0, words)));
        }
        if failed && matches!(writing, Writing::Open(_)) {
            writes.insert(0, primary_button("Resume", Act::Resume));
        }
        if !writes.is_empty() {
            parts.push(part(LILAC, column(10.0, writes)));
        }
        if self.more {
            if !session.docs.is_empty() {
                parts.push(part(MINT, self.docs(&session, &session.docs.iter().collect::<Vec<_>>())));
            }
            let facts = facts(&session, now);
            if !facts.is_empty() {
                parts.push(part("#EDF1F6", column(6.0, facts)));
            }
            parts.extend(session.new_tokens().map(|used| tokens(&used)));
        }
        let to_sofa = !rests && session.waits_to_be_seen() && session.status_at(now) != SessionStatus::Working;
        let mut buttons = vec![button(if self.more { "Less" } else { "More" }, Act::More)];
        if to_sofa {
            buttons.push(button("Send to sofa", Act::ToSofa(session.key().to_owned())));
        } else if rests {
            buttons.push(button("Remove from sofa", Act::Remove(session.key().to_owned())));
        }
        let can_ask = session.t3_link().is_some() && self.prompts.can_send(session.key());
        if can_ask && self.asking.is_none() {
            buttons.insert(1, button("By the way", Act::ByTheWay).tip("Ask something while it goes on with its work"));
        }
        parts.extend(self.show_aside(&session));
        self.fill_details(join(head, parts, buttons), same);
    }

    /// A question by the way, as with /btw: a side chat answers it, and the answer comes here.
    fn show_aside(&self, session: &Session) -> Option<Node> {
        let mut lines = vec![heading("By the way")];
        if let Some(aside) = &session.aside {
            if !aside.question.is_empty() {
                lines.push(text(&aside.question, 13.0, MUTED, Weight::Regular));
            }
            let answer = if aside.busy { "Answering…" } else if aside.answer.is_empty() { "The answer is in its side chat in T3 Code." } else { &aside.answer };
            lines.push(selectable(answer, 14.0, false));
        }
        if let Some(editor) = &self.asking {
            lines.push(Node::new(Kind::Field { editor: editor.clone(), hint: "Ask a quick question…", act: Act::AskIt }));
        }
        lines.extend(match self.prompts.ask_progress(session.key()) {
            Some(Progress::Sending) => Some(text("Asking…", 12.0, MUTED, Weight::Regular)),
            Some(Progress::Failed(problem)) => Some(text(&problem, 12.0, PROBLEM, Weight::Regular)),
            Some(Progress::Started) if session.aside.is_none() => Some(text("Asked. The answer comes here.", 12.0, MUTED, Weight::Regular)),
            _ => None,
        });
        (lines.len() > 1).then(|| part("#FDE8F1", column(6.0, lines)))
    }

    pub(super) fn start_asking(&mut self) {
        let editor = Editor::shared(Prompt::MAX_TEXT);
        self.asking = Some(editor.clone());
        self.refresh();
        self.cards.write_in(Layer::Details, &editor);
    }

    pub(super) fn ask(&mut self) {
        let (Some(editor), Some(shown)) = (&self.asking, &self.shown) else { return };
        if self.prompts.ask(shown.session.key(), editor.borrow().text()) {
            let mut editor = editor.borrow_mut();
            editor.key(Key::A, true, false);
            editor.erase();
        }
        self.refresh();
    }

    fn is_opening(&self, session: &Session) -> bool {
        self.opening.as_ref().is_some_and(|(key, at)| key == session.key() && at.elapsed() < Duration::from_secs(4))
    }

    pub(super) fn open_in_t3(&mut self, key: &str) {
        if let Some(link) = self.shown.as_ref().filter(|s| s.session.key() == key).and_then(|s| s.session.t3_link()) {
            links::open_link(&link);
            self.opening = Some((key.to_owned(), Instant::now()));
            self.refresh();
        }
    }

    /// The box for a new prompt, or why there is none.
    fn show_writing(&mut self, key: &str, writing: &Writing) -> Vec<Node> {
        let mut panel = Vec::new();
        let line = |t: &str| text(t, 13.0, MUTED, Weight::Regular);
        if let Writing::Open(Some(problem)) | Writing::Off(Some(problem)) | Writing::Answer(Some(problem)) = writing {
            panel.push(text(problem, 13.0, PROBLEM, Weight::SemiBold));
        }
        match writing {
            Writing::No => {}
            Writing::InTerminal => panel.push(line("Still open in its terminal. Write there.")),
            Writing::Sending | Writing::Answering => panel.push(line("Sending…")),
            Writing::Started => panel.push(line("Started. It goes back to its table by itself.")),
            Writing::Answered => panel.push(line("Sent to Claude.")),
            Writing::Off(_) => panel.push(line(NOT_ALLOWED)),
            Writing::Open(_) | Writing::Answer(_) => {
                let hint = if matches!(writing, Writing::Open(_)) { "Write a new prompt…" } else { "Answer Claude…" };
                let editor = self.drafts.entry(key.to_owned()).or_insert_with(|| Editor::shared(Prompt::MAX_TEXT)).clone();
                let send = Act::SendPrompt(key.to_owned());
                panel.push(column(8.0, vec![Node::new(Kind::Field { editor, hint, act: send.clone() }), primary_button("Send", send)]));
            }
        }
        panel
    }

    /// Messages that make this Claude work better: the one that fits, and the others behind a button. Nothing goes out without a click.
    fn show_boosts(&self, session: &Session, writing: &Writing, now: Time) -> Option<Node> {
        let boosts = session.boosts(now);
        let all: Vec<_> = boosts.all().collect();
        let chosen = boosts.chosen(self.opened.boosts.as_deref());
        let small = |words: &str| text(words, 12.0, MUTED, Weight::Regular);
        let mut lines = vec![heading("Boost this Claude")];
        let sent = self.sent.get(session.key());
        let progress = self.prompts.progress(session.key()).filter(|_| sent.is_some());
        let is_on_its_way = matches!(progress, Some(Progress::Sending | Progress::Started));
        let progress = progress.filter(|_| sent.is_some_and(|sent| !sent.is_written()));
        // While words of the person are on their way, nothing else can be sent.
        if all.is_empty() || is_on_its_way && progress.is_none() {
            return None;
        } else if is_on_its_way {
            lines.push(small(if progress == Some(Progress::Sending) { "Sending…" } else { "Sent to Claude" }));
        } else {
            let mut buttons = Vec::new();
            let is_open = self.opened.all_boosts;
            let about = match chosen.as_slice() {
                [] => is_open.then(|| (NOTHING[0].to_owned(), NOTHING[1], "")),
                [boost] => Some((boost.name.to_owned(), boost.why, boost.from)),
                several => Some((format!("{} together", several.len()), TOGETHER, "")),
            };
            if let Some((name, why, from)) = about {
                // As high for each of them, so that the buttons below stay in place.
                let mut about = column(6.0, vec![text(why, 13.0, INK, Weight::Regular), small(from)]).upright(Side::Left);
                about.height = Some(BOOST_WORDS);
                lines.extend([text(&name, 14.0, INK, Weight::SemiBold), about]);
            }
            if !chosen.is_empty() {
                // Only T3 Code takes words for one that works. A finished one can also go on without it.
                let can_send = matches!(writing, Writing::Open(_)) || session.takes_words(now) && self.prompts.can_send(session.key());
                let message = Boosts::text(&chosen);
                let act = if can_send { Act::SendBoosts(message) } else { Act::Copy(message) };
                let send = primary_button(&words_to_send(chosen.len(), can_send), act);
                buttons.push(if let [boost] = chosen.as_slice() { send.tip(boost.text) } else { send });
            }
            // What is picked is always in view, and so is one with a colour of its own.
            let is_picked = |b: &Boost| chosen.iter().any(|one| one.id == b.id);
            let shown: Vec<_> = all.iter().filter(|b| is_open || is_picked(b) || !b.color.is_empty()).collect();
            let words = match all.len().saturating_sub(shown.len()) {
                _ if is_open => "Fewer ways".into(),
                1 => "1 more way".into(),
                hidden => format!("{hidden} more ways"),
            };
            let name = |words: &str| text(words, 13.0, INK, Weight::SemiBold);
            // With each of them picked, all are in view anyway.
            if is_open || shown.len() < all.len() {
                // As high as the button beside it, so that nothing moves when that one comes.
                buttons.push(button_with(name(&words), SAND, Edges::both(11.0, 7.0), Act::AllBoosts));
            }
            lines.push(row(9.0, buttons).margin(Edges::both(0.0, 3.0)));
            if let Some(Progress::Failed(problem)) = progress {
                lines.push(text(&problem, 13.0, PROBLEM, Weight::SemiBold));
            }
            let entry = |b: &&&Boost| {
                // Chips: only an outline says which are picked. It grows inwards, so that no name moves.
                let look = Look { border: is_picked(b).then_some((2.0, ACCENT)), ..look_of(b) };
                let edge = look.border.map_or(0.0, |_| 1.0);
                button_with(name(b.name), look, Edges::both(12.0 - edge, 4.0 - edge), Act::Boost(b.id)).tip(b.why)
            };
            lines.push(Node::new(Kind::Wrap { gap: 7.0, children: shown.iter().map(entry).collect() }));
        }
        Some(part(CREAM, column(6.0, lines)))
    }

    /// Opens the box for a new name on the card that is open.
    pub(super) fn start_naming(&mut self) {
        let Some(session) = self.shown.as_ref().map(|s| s.session.clone()) else { return };
        let editor = Editor::shared(SessionStore::MAX_NAME);
        editor.borrow_mut().insert(session.name());
        editor.borrow_mut().key(Key::A, true, false); // The first letter replaces the old name.
        self.naming = Some((session.key().to_owned(), editor.clone()));
        self.refresh();
        self.cards.write_in(Layer::Details, &editor);
    }

    pub(super) fn save_name(&mut self) {
        let Some((key, editor)) = self.naming.take() else { return };
        self.store.rename(&key, editor.borrow().text());
        self.save(true);
        self.refresh();
    }

    pub(super) fn send_prompt(&mut self, key: &str) {
        let Some(text): Option<String> = self.drafts.get(key).map(|e| e.borrow().text().trim().to_owned()).filter(|t| !t.is_empty()) else { return };
        let now = now();
        let answered = self.shown.as_ref().map(|s| &s.session).filter(|s| s.key() == key && s.takes_answer(now) && s.status_at(now) != SessionStatus::Finished);
        let sent = answered.map_or(Sent::Prompt { worked: false, written: true }, |s| Sent::Answer { tip: s.tip.clone(), asked: s.task_sent_at, written: true });
        if self.prompts.send(key, &text) {
            self.sent.insert(key.to_owned(), sent);
        }
        self.refresh();
    }

    pub(super) fn pick_boost(&mut self, id: &str) {
        let Some(shown) = &self.shown else { return };
        self.opened.boosts = Some(shown.session.boosts(now()).turned(self.opened.boosts.as_deref(), id));
    }

    /// The person has chosen this message, so it goes to the session on the card. What they have written there stays.
    pub(super) fn send_boosts(&mut self, text: &str) {
        let Some(session) = self.shown.as_ref().map(|s| s.session.clone()) else { return };
        let is_done = session.status_at(now()) == SessionStatus::Finished;
        if self.prompts.send(session.key(), text) {
            let sent = if is_done { Sent::Prompt { worked: false, written: false } } else { Sent::Answer { tip: session.tip.clone(), asked: session.task_sent_at, written: false } };
            self.sent.insert(session.key().to_owned(), sent);
        }
        self.refresh();
    }

    /// What was written is only forgotten once its session goes on.
    pub(super) fn settle_prompts(&mut self, tables: &[Arc<Session>], now: Time) {
        let (prompts, drafts, helpers) = (&self.prompts, &mut self.drafts, &self.helpers);
        let (opened, selected) = (&mut self.opened, self.selected.as_deref());
        self.sent.retain(|key, sent| {
            let session = tables.iter().chain(helpers).find(|s| s.key() == key);
            let progress = prompts.progress(key);
            let (is_draft_done, is_over) = sent.settle(session.map(|s| &**s), progress.as_ref(), now);
            if is_draft_done {
                drafts.remove(key);
            }
            if is_over {
                // What has just arrived is not picked again.
                if !sent.is_written() && selected == Some(key) {
                    (opened.boosts, opened.all_boosts) = (None, false);
                }
                prompts.forget(key);
            }
            progress.is_some() && !is_over
        });
        let resting = &self.resting;
        drafts.retain(|key, editor| {
            let is_here = tables.iter().chain(resting).chain(helpers).any(|s| s.key() == key);
            is_here && (self.selected.as_deref() == Some(key) || !editor.borrow().text().is_empty())
        });
    }

    /// What Claude wants to do, in full, and the two answers.
    fn ask_box(&self, session: &Session, ask: &Ask) -> Node {
        let hint = if self.late.as_ref() == Some(&ask.id) {
            "Too late: nobody waits for this answer any more.".to_owned()
        } else {
            format!("Runs on {}. You can also answer in {}.", session.machine, if session.t3_link().is_some() { "T3 Code" } else { "its terminal" })
        };
        let who = session.agents.iter().find(|a| !ask.agent.is_empty() && a.id == ask.agent).map_or("", |a| a.name.as_str());
        let who = if who.is_empty() { "Claude" } else { who };
        let command = frame(scroll(selectable(&Ask::visible(&ask.text), 12.5, true)), Color::WHITE, None, 8.0, Edges::both(10.0, 8.0)).with_max_height(280.0);
        let answers = row(10.0, vec![primary_button("Allow once", Act::Answer(ask.id.clone(), true)), button("Deny", Act::Answer(ask.id.clone(), false))]);
        let content = column(10.0, vec![
            text(&format!("{who} wants to use {}", Ask::visible(&ask.tool)), 14.0, INK, Weight::SemiBold), command, answers, text(&hint, 12.0, MUTED, Weight::Regular),
        ]);
        frame(content, Color::hex("#FFF1E8"), Some((2.0, Color::hex("#EE7B30"))), 12.0, Edges::both(14.0, 12.0))
    }

    pub(super) fn answer(&mut self, id: &str, allow: bool) {
        // Nobody may hit a button that has just appeared, or that has just moved to where another one was.
        if self.cards.seen_for(id, allow).is_none_or(|time| time < Duration::from_millis(700)) {
            return;
        }
        if !self.desk.answer(id, allow) {
            self.late = Some(id.to_owned());
        }
        self.refresh();
    }

    /// Changes the content of the card at the side. The same card stays scrolled where it was.
    fn fill_details(&mut self, panel: Node, same: bool) {
        self.cards.set(Layer::Details, Some(long_card(panel, 360.0)), same);
    }

    /// One subagent, with what it has read itself.
    fn show_helper(&self, session: &Session, helper: &SubAgent) -> Node {
        let (state, color) = if helper.done { ("Done", Color::hex("#15803D")) } else { ("Working", Color::hex("#2457D6")) };
        let docs: Vec<&ReadDoc> = session.docs.iter().filter(|d| d.agent == helper.id).collect();
        let name = if helper.name.is_empty() { "Agent" } else { &helper.name };
        let below = vec![text(state, 14.0, color, Weight::SemiBold), text(&format!("Agent of {}", session.name()), 14.0, INK, Weight::Regular)];
        let show = button(&format!("Show {}", session.name()), Act::Select(Some(session.key().to_owned())));
        join(head_of(session, name, ORANGE, self.is_opening(session), below), vec![part(MINT, self.docs(session, &docs))], vec![show])
    }

    /// The Markdown files that someone has read. Those on this computer can be opened.
    fn docs(&self, session: &Session, docs: &[&ReadDoc]) -> Node {
        let title = if docs.is_empty() { "Read".to_owned() } else { format!("Read {} .md file{}", docs.len(), plural(docs.len())) };
        let mut list = vec![heading(&title).margin(Edges::new(0.0, 0.0, 0.0, 2.0))];
        if docs.is_empty() {
            list.push(text("No .md files yet", 14.0, INK, Weight::Regular));
        }
        let here = session.machine == self.machine;
        for doc in docs {
            let (folder, name) = split_path(&doc.path);
            let folder = without_own(folder, &session.folder);
            let by = match (&self.agent, doc.agent.is_empty()) {
                (None, false) => format!("by {}", if doc.agent_name.is_empty() { "an agent" } else { &doc.agent_name }),
                _ => String::new(),
            };
            let day = local(doc.at);
            let at = format!("{} {} {}", day.day, month(&day).get(..3).unwrap_or_default(), clock(doc.at));
            let about: Vec<&str> = [folder, &by, &at].into_iter().filter(|t| !t.is_empty()).collect();
            let lines = column(0.0, vec![text(name, 14.0, INK, Weight::SemiBold), text(&about.join("  ·  "), 12.0, MUTED, Weight::Regular)]);
            if !here || local_doc::find(&doc.path).is_none() {
                list.push(lines.margin(Edges::both(0.0, 3.0)));
                continue;
            }
            list.push(button_with(lines, WHITE, Edges::both(10.0, 6.0), Act::OpenDoc(doc.path.clone())).side(Side::Stretch));
        }
        if !docs.is_empty() && !here {
            list.push(text(&format!("These files are on {}, so they cannot be opened here.", session.machine), 12.0, MUTED, Weight::Regular));
        }
        column(5.0, list)
    }

    /// All finished tasks, in the details card.
    pub(super) fn show_finished(&mut self) {
        if self.resting.is_empty() {
            self.select(None, None);
            return;
        }
        self.set_room(true);
        // Rebuilding loses the scroll position, so only do it when the list changed.
        let listed: String = self.resting.iter().map(|s| format!("{} {} {:?}\n", s.key(), s.name(), s.completed_at)).collect();
        if listed == self.listed || self.cards.pressing {
            return;
        }
        let same = !self.listed.is_empty();
        self.listed = listed;
        let mut panel = vec![title_row("Settled", Act::Select(None))];
        for s in &self.resting {
            let mut lines = vec![text(s.name(), 14.0, INK, Weight::SemiBold)];
            if !s.task.is_empty() {
                lines.push(text(&s.task, 13.0, INK, Weight::Regular));
            }
            lines.push(text(&s.completed_at.map(when).unwrap_or_default(), 12.0, MUTED, Weight::Regular));
            panel.push(button_with(column(1.0, lines), PLAIN, Edges::both(12.0, 8.0), Act::Select(Some(s.key().to_owned()))).side(Side::Stretch));
        }
        panel.push(button("Clear the sofa", Act::ClearSofa));
        self.fill_details(column(8.0, panel), same);
    }
}

/// The way to its chat comes first on a card.
fn way_to_chat(session: &Session, look: Look, is_opening: bool) -> Node {
    // T3 Code can take seconds, so the button itself says that the click has counted.
    let words = text(if is_opening { "Opening…" } else { "Open in T3 Code" }, 13.0, Color::WHITE, Weight::SemiBold);
    dock(button("Close", Act::Select(None)), button_with(words, look, Edges::both(14.0, 7.0), Act::OpenInT3(session.key().to_owned())))
}

/// What only matters now and then: names at the left, and what they are at the right.
fn facts(session: &Session, now: Time) -> Vec<Node> {
    let mut all = Vec::new();
    let mut add = |name: &str, value: &str| {
        if !value.is_empty() {
            all.push(dock(selectable(value, 13.0, false).with_width(186.0), text(name, 13.0, MUTED, Weight::Regular).upright(Side::Left)));
        }
    };
    let crew = session.crew_at(now);
    if !crew.is_empty() {
        let mut names: Vec<(&str, usize)> = Vec::new();
        for agent in &crew {
            match names.iter_mut().find(|n| n.0 == agent.name) {
                Some(name) => name.1 += 1,
                None => names.push((&agent.name, 1)),
            }
        }
        let lines: Vec<String> = names
            .into_iter()
            .map(|(name, count)| (if name.is_empty() { "agent" } else { name }, count))
            .map(|(name, count)| if count > 1 { format!("{name} × {count}") } else { name.to_owned() })
            .collect();
        add(&format!("{} agent{}", crew.len(), plural(crew.len())), &lines.join("\n"));
    }
    add("Computer", &session.machine);
    add("Working dir", session.working_dir());
    add("Model", &session.model);
    if let Some(done) = session.completed_at {
        add("Finished", &when(done));
    }
    if session.ended_at.is_none() {
        add("Open for", &duration(now - session.started_at));
        let silent = now - session.last_heard();
        add("Last signal", &if silent < MINUTE { "just now".to_owned() } else { duration(silent) + " ago" });
    }
    if let (Some(full), Some(context)) = (session.fullness(), session.context) {
        let size = session.context_size.map_or(String::new(), |size| format!(" of {}", short_number(size)));
        add("Conversation", &format!("{}% full  ·  {}{size} tokens", (full * 100.0).round(), short_number(context)));
    }
    all
}

/// The new tokens until now: the sum, a bar with its parts, and what each part is.
fn tokens(used: &TokenUse) -> Node {
    const COLORS: [Color; 2] = [ACCENT, Color::hex("#2457D6")];
    let colors = || used.parts.iter().zip(COLORS);
    let bar = Node::new(Kind::Shares(colors().map(|(part, color)| (part.share, color)).collect())).margin(Edges::new(0.0, 2.0, 0.0, 4.0));
    let mut all = vec![dock(text(&used.new, 18.0, INK, Weight::Bold), heading("New tokens").upright(Side::Center)), bar];
    all.extend(colors().map(|(part, color)| {
        let name = row(8.0, vec![Node::new(Kind::Dot(color)).upright(Side::Center), text(part.name, 13.0, MUTED, Weight::Regular)]);
        dock(text(&part.count, 13.0, INK, Weight::SemiBold), name)
    }));
    if !used.again.is_empty() {
        all.push(text(&format!("Not counted: {} of old chat.", used.again), 13.0, MUTED, Weight::Regular));
    }
    part("#FBF2D8", column(5.0, all))
}

/// One text under a small title, if there is one.
fn add_row(parts: &mut Vec<Node>, name: &str, value: &str) {
    if !value.is_empty() {
        let back = if name == "Error" { "#FFE0DC" } else { NEUTRAL };
        parts.push(part(back, column(3.0, vec![heading(name), selectable(value, 14.0, false)])));
    }
}

/// The text of a file as it is now.
fn show_doc(path: &str) -> Node {
    let content = local_doc::read(path);
    let parts = markdown::parts(&content).iter().enumerate().map(|(i, part)| Words::block(part, i == 0)).collect();
    column(12.0, vec![title_row(split_path(path).1, Act::Select(None)), button("Back", Act::CloseDoc), selectable_parts(parts)])
}

/// Folder and name. The path can come from any system.
fn split_path(path: &str) -> (&str, &str) {
    path.rfind(['/', '\\']).and_then(|at| Some((path.get(..at)?, path.get(at + 1..)?))).unwrap_or(("", path))
}

/// A folder without the part that is the folder of the session.
fn without_own<'a>(folder: &'a str, own: &str) -> &'a str {
    const SLASHES: [char; 2] = ['/', '\\'];
    match folder.split_at_checked(own.len()) {
        Some((start, rest)) if !own.is_empty() && start.eq_ignore_ascii_case(own) && (rest.is_empty() || rest.starts_with(SLASHES) || own.ends_with(SLASHES)) => {
            rest.trim_start_matches(SLASHES)
        }
        _ => folder,
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

fn month(at: &DateTime) -> &'static str {
    MONTHS.get((at.month as usize).wrapping_sub(1)).copied().unwrap_or_default()
}

fn when(time: Time) -> String {
    let at = local(time);
    format!("{} {} {}, {}", WEEKDAYS.get(at.weekday as usize).copied().unwrap_or_default(), at.day, month(&at), clock(time))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_numbers_and_times() {
        assert_eq!(short_number(999), "999");
        assert_eq!(short_number(74_000), "74K");
        assert_eq!(short_number(11_150), "11.2K");
        assert_eq!(short_number(1_234_000), "1.23M");
        assert_eq!(duration(59_000), "less than a minute");
        assert_eq!(duration(18 * MINUTE), "18 min");
        assert_eq!(duration(HOUR + MINUTE), "1 h 1 min");
        assert_eq!(duration(2 * DAY + 3 * HOUR), "2 d 3 h");
    }

    #[test]
    fn splits_paths_of_any_system() {
        assert_eq!(split_path(r"C:\code\a.md"), (r"C:\code", "a.md"));
        assert_eq!(split_path("/code/a.md"), ("/code", "a.md"));
        assert_eq!(split_path("a.md"), ("", "a.md"));
    }

    #[test]
    fn leaves_out_the_folder_of_the_session() {
        assert_eq!(without_own(r"c:\Codelog\docs", r"C:\codelog"), "docs");
        assert_eq!(without_own("/code/blog", "/code/blog"), "");
        assert_eq!(without_own("/code/blog-old/docs", "/code/blog"), "/code/blog-old/docs", "another folder");
        assert_eq!(without_own("/docs", "/"), "docs");
        assert_eq!(without_own("/docs", ""), "/docs");
    }

    #[test]
    fn what_was_written_stays_until_it_has_arrived() {
        let failed = Progress::Failed("No".into());
        let at_work = Session { status: SessionStatus::Working, last_seen: 5, tip: "Something new".into(), ..Default::default() };
        let mut answer = Sent::Answer { tip: "Give me access".into(), asked: at_work.task_sent_at, written: true };
        // Claude goes on and says something else before the answer is there.
        assert_eq!(answer.settle(Some(&at_work), Some(&Progress::Sending), 5), (false, false));
        assert_eq!(answer.settle(Some(&at_work), Some(&failed), 5), (false, false), "the person has to see that");
        assert_eq!(answer.settle(Some(&at_work), Some(&Progress::Started), 5), (true, true));
        assert_eq!(answer.settle(None, Some(&failed), 5), (true, true), "it has left");
        // A boost for one that has asked for nothing: over with the prompt that it is.
        let mut boost = Sent::Answer { tip: String::new(), asked: 1, written: false };
        let quiet = |asked| Session { tip: String::new(), task_sent_at: asked, ..at_work.clone() };
        assert_eq!(boost.settle(Some(&quiet(1)), Some(&Progress::Started), 5), (false, false));
        assert_eq!(boost.settle(Some(&quiet(2)), Some(&Progress::Started), 5), (false, true));
        let mut prompt = Sent::Prompt { worked: false, written: true };
        assert_eq!(prompt.settle(Some(&Session::default()), Some(&Progress::Started), 5), (true, false));
        assert_eq!(prompt.settle(Some(&at_work), Some(&Progress::Sending), 5), (false, false));
        assert_eq!(prompt.settle(Some(&at_work), Some(&Progress::Started), 5), (true, true));
        // "Resume" sends its own word, not what stands in the box.
        let mut button = Sent::Prompt { worked: false, written: false };
        assert_eq!(button.settle(Some(&at_work), Some(&Progress::Started), 5), (false, true));
    }

    #[test]
    fn a_boost_says_only_in_its_own_box_how_it_went() {
        let problem = || Some("No".to_owned());
        for quiet in [Writing::Sending, Writing::Started, Writing::Answering, Writing::Answered] {
            assert_eq!(quiet.after_boost(), Writing::No);
        }
        // What can be written stays, with the draft in it.
        assert_eq!(Writing::Open(problem()).after_boost(), Writing::Open(None));
        assert_eq!(Writing::Answer(problem()).after_boost(), Writing::Answer(None));
        assert_eq!(Writing::Off(problem()).after_boost(), Writing::Off(None));
        assert_eq!(Writing::InTerminal.after_boost(), Writing::InTerminal);
    }

    #[test]
    fn a_long_name_stays_on_its_button() {
        let name = "Donaudampfschifffahrtsgesellschaft".repeat(3);
        let card = |name: &str| join(text("Agent", 20.0, INK, Weight::Bold), Vec::new(), vec![button(name, Act::More), button("Less", Act::More)]);
        assert!(card(&name).measure(classroom_gfx::Size::new(316.0, 900.0), 1.0).w <= 316.0);
        let height = |name: &str| card(name).measure(classroom_gfx::Size::new(316.0, 900.0), 1.0).h;
        assert!(height(&name) > height("Show") + 20.0, "in several lines");
    }

    #[test]
    fn each_boost_is_as_high_as_the_others() {
        // As wide as the box in the card.
        let height = |words: &str, size| text(words, size, INK, Weight::Regular).measure(classroom_gfx::Size::new(288.0, 900.0), 1.0).h;
        let both = |why: &str, from: &str| height(why, 13.0) + 6.0 + height(from, 12.0);
        let session = Session { status: SessionStatus::Working, last_seen: 5, last_sent_at: 5, context: Some(190_000), context_size: Some(200_000), ..Default::default() };
        let Boosts { first, more, .. } = session.boosts(5);
        assert!(more.len() > 4);
        for boost in first.into_iter().chain(more) {
            assert!(both(boost.why, boost.from) <= BOOST_WORDS, "{}", boost.id);
            assert_eq!(boost.color.is_empty(), look_of(boost).fill == SAND.fill, "{}", boost.id);
        }
    }

    // How the page shows more of them is its own: a quiet link, and no button.
    #[test]
    fn the_page_says_the_same_about_several_boosts() {
        let page = include_str!("../../../../plugin/page/room.js");
        for words in [TOGETHER, NOTHING[0], NOTHING[1], "Boost this Claude", " together"] {
            assert!(page.contains(words), "{words}");
        }
        // `${some}` is "", or the number with a space.
        for (can_send, words) in [(true, "`Send ${some}to Claude`"), (false, "`Copy ${some}for Claude`")] {
            assert!(page.contains(words), "{words}");
            for (count, some) in [(1, ""), (3, "3 ")] {
                assert_eq!(words.replace("${some}", some).trim_matches('`'), words_to_send(count, can_send));
            }
        }
    }

    #[test]
    fn knows_who_can_get_a_prompt() {
        let ended = Session { ended_at: Some(5), ..Default::default() };
        let open = Session::default();
        let t3 = Session { t3_environment: Some("e".into()), t3_thread: Some("t".into()), ..Default::default() };
        assert!(t3.t3_link().is_some());
        assert_eq!(writing(&ended, false, true, None, 5), Writing::No);
        assert_eq!(writing(&ended, true, true, None, 5), Writing::Open(None));
        assert_eq!(writing(&ended, true, false, None, 5), Writing::Off(None));
        assert_eq!(writing(&open, true, true, None, 5), Writing::InTerminal);
        assert_eq!(writing(&t3, true, true, None, 5), Writing::Open(None));
        assert_eq!(writing(&ended, true, true, Some(Progress::Sending), 5), Writing::Sending);
        assert_eq!(writing(&ended, true, false, Some(Progress::Started), 5), Writing::Started);
        assert_eq!(writing(&ended, true, true, Some(Progress::Failed("No".into())), 5), Writing::Open(Some("No".into())));
        let mut asks = Session { status: SessionStatus::Working, last_seen: 5, tip: "Give me access".into(), ..t3 };
        assert_eq!(writing(&asks, false, true, None, 5), Writing::Answer(None));
        assert_eq!(writing(&asks, false, true, Some(Progress::Started), 5), Writing::Answered);
        assert_eq!(writing(&asks, false, false, None, 5), Writing::No);
        asks.tip = "nothing, I'm good".into();
        assert_eq!(writing(&asks, false, true, None, 5), Writing::No);
    }
}
