//! "Advanced monitoring": the steps of a session on its card, and "Next step", which goes to whoever needs the person most.

use super::details::{heading, part, LILAC, WHITE};
use super::{Act, MainWindow};
use crate::ui::cards::Layer;
use crate::ui::node::*;
use classroom_core::time::now;
use classroom_core::{duration, in_view, NextStep, PlanStep, Productive, Progress, Session, SessionStatus, StepState, Time, SECOND};
use classroom_gfx::{Color, Weight};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The same colours as on the page in T3 Code.
const BLUE: Look = Look { fill: Color::hex("#2457D6"), over: Color::hex("#1D48B4"), pressed: Color::hex("#183C98"), border: None };

const AMBER: Look = Look { fill: Color::hex("#F7D88C"), over: Color::hex("#F2CB6C"), pressed: Color::hex("#E9BC50"), border: None };

/// "Next step" while there is nobody to go to, or the one in view still needs something.
const GRAY: Look = Look { fill: Color::hex("#E4DEE3"), over: Color::hex("#E4DEE3"), pressed: Color::hex("#E4DEE3"), border: None };
/// "Next step", once the one in view has what it needs.
const INVITING: Look = Look { fill: Color::hex("#15803D"), over: Color::hex("#116A32"), pressed: Color::hex("#0D5427"), border: Some((2.0, Color::hex("#86EFAC"))) };

/// A step whose sentence is open: its words, and how many steps with the same words come before it.
pub(super) type Why = (String, usize);

/// Which steps of the card are opened.
#[derive(Clone, PartialEq, Default)]
pub(super) struct Opened {
    whys: Vec<Why>,
    /// The steps above and below those in view.
    earlier: bool,
    later: bool,
    /// The boosts that the person has picked, or None before the first click, and whether all are in view.
    pub(super) boosts: Option<Vec<&'static str>>,
    pub(super) all_boosts: bool,
}

impl Opened {
    pub(super) fn turn(&mut self, why: Why) {
        match self.whys.iter().position(|w| *w == why) {
            Some(at) => drop(self.whys.remove(at)),
            None => self.whys.push(why),
        }
    }

    pub(super) fn turn_fold(&mut self, is_later: bool) {
        let fold = if is_later { &mut self.later } else { &mut self.earlier };
        *fold = !*fold;
    }
}

impl MainWindow {
    /// The switch in the header, with fewer words in a small window. "Next step" comes and goes at its left:
    /// what is right of it stays in place, so the second click of a double-click hits the same switch.
    pub(super) fn monitor_buttons(monitoring: bool, suggests: bool, next: NextStep, small: bool) -> Vec<Node> {
        // As high as the buttons beside them.
        let wide = Edges::both(12.0, 7.0);
        let ink = if monitoring { Color::WHITE } else { INK };
        let mut parts = vec![Node::new(Kind::Icon(Icon::Chip, ink)).margin(Edges::both(0.0, -3.0)).upright(Side::Center)];
        if !small {
            parts.push(text("Advanced monitoring", 13.0, ink, Weight::SemiBold));
        }
        parts.push(Node::new(Kind::Switch(monitoring.then_some(BLUE.fill))).upright(Side::Center));
        let content = row(7.0, parts).margin(Edges::both(0.0, -2.0));
        let switch = button_with(content, if monitoring { BLUE } else { PLAIN }, wide, Act::Monitoring);
        let mut all = Vec::new();
        if monitoring {
            let is_time = next == NextStep::Go;
            let words = match (small, is_time) {
                (true, false) => "Next",
                (true, true) => "Next →",
                (false, false) => "Next step",
                (false, true) => "Next step →",
            };
            let (ink, look) = match next {
                NextStep::Go => (Color::WHITE, INVITING),
                // Gray means off.
                NextStep::Later | NextStep::Nobody => (Color::hex("#766C78"), GRAY),
            };
            all.push(button_with(text(words, 13.0, ink, Weight::SemiBold), look, wide, Act::NextStep).tip(if is_time { "To the next Claude who needs you" } else { "It turns green when it is time to go on" }).beating(is_time));
            // The same colour as the box of the boosts on the card.
            let mut parts = vec![Node::new(Kind::Icon(Icon::Bulb, INK)).margin(Edges::both(-2.0, -3.0)).upright(Side::Center)];
            if !small {
                parts.push(text("Suggestions", 13.0, INK, Weight::SemiBold));
            }
            parts.push(Node::new(Kind::Switch(suggests.then_some(Color::hex("#B7791F")))).upright(Side::Center));
            let content = row(7.0, parts).margin(Edges::both(0.0, -2.0));
            let switch = button_with(content, if suggests { AMBER } else { PLAIN }, wide, Act::Suggestions);
            let mut ask = button_with(centered("?", 13.0, INK, Weight::Bold), PLAIN, Edges::default(), Act::AboutSuggestions).tip("What are suggestions?");
            (ask.width, ask.height) = (Some(26.0), Some(26.0));
            all.push(row(5.0, vec![if small { switch.tip("Suggestions") } else { switch }, ask.upright(Side::Center)]));
        }
        all.push(if small { switch.tip("Advanced monitoring") } else { switch });
        all
    }

    pub(super) fn turn_monitoring(&mut self) {
        self.settings.monitoring = !self.settings.monitoring;
        self.settings.save();
        self.hub.iter().for_each(|hub| hub.set_monitoring(self.settings.monitoring));
        // It takes the person to whoever needs them most, also from the timeline, the settings or the finished tasks.
        if self.settings.monitoring {
            self.close_middle();
            self.lists_finished = false;
        }
        self.match_productive();
        self.refresh();
    }

    pub(super) fn turn_suggestions(&mut self) {
        self.settings.suggestions = !self.settings.suggestions;
        self.settings.save();
        self.match_productive();
        self.refresh();
    }

    /// The time of a step goes on by itself on the card. Returns when to come back, or None if no time goes on.
    pub(super) fn follow_steps(&mut self, start: Instant) -> Option<Instant> {
        let shown = self.shown.as_ref().filter(|s| s.has_steps())?;
        let now = now();
        // While it waits for the person, the time stands still.
        let is_at_work = shown.session.status_at(now) == SessionStatus::Working;
        if !is_at_work || !shown.session.steps(now).iter().any(|s| s.state == StepState::Now && s.took.is_some()) {
            return None;
        }
        if self.steps_at.is_none_or(|at| at <= start) {
            let new = show_steps(&shown.session, &self.opened, now);
            self.cards.renew_steps(Layer::Details, &new);
            self.steps_at = Some(start + Duration::from_secs(1));
        }
        self.steps_at
    }

    // Next step

    /// From whoever is on the card to the next one who needs the person.
    pub(super) fn next_step(&mut self) {
        if self.how_next() != NextStep::Go {
            return;
        }
        let from = self.selected.clone().unwrap_or_default();
        self.go_on_from(&from);
    }

    /// Whoever goes to the sofa is done, so that does the same as "Next step". Without a next one, the card only closes.
    pub(super) fn go_on_from(&mut self, from: &str) {
        self.leave();
        self.close_middle();
        self.lists_finished = false;
        self.go_free();
        if let Some(mode) = &mut self.productive {
            mode.step(from);
        }
        self.refresh();
    }

    /// The teacher tells how much got done in the last day.
    pub(super) fn cheer(&mut self) {
        self.scene.teach(&self.timeline.cheer(now()));
        self.refresh();
    }

    /// Whether it is time for the next step.
    pub(super) fn how_next(&self) -> NextStep {
        let Some(mode) = &self.productive else { return NextStep::Nobody };
        let look = self.store.look();
        let Some(key) = &self.selected else { return mode.next_step(None, false, &look.tables, now()) };
        let shown = look.tables.iter().chain(&look.sofa).chain(&look.helpers).find(|s| s.key() == key);
        shown.map_or(NextStep::Nobody, |s| mode.next_step(Some(s), self.is_answered(key), &look.tables, now()))
    }

    /// The person has just given it something, and it has not read that yet.
    fn is_answered(&self, key: &str) -> bool {
        self.sent.contains_key(key) && !matches!(self.prompts.progress(key), Some(Progress::Failed(_)))
    }

    /// Advanced monitoring takes the person to whoever needs them most.
    pub(super) fn match_productive(&mut self) {
        if !self.settings.monitoring {
            (self.productive, self.scene.teacher) = (None, None);
        } else if self.productive.is_none() {
            let mut mode = Productive::new(!self.settings.suggestions);
            let tables = self.store.look().tables;
            for session in tables.iter().filter(|s| self.is_answered(s.key())) {
                mode.left(session, true);
            }
            let is_wanted = mode.next(&tables, now()).is_some();
            self.productive = Some(mode);
            // It goes to whoever needs the person most, whoever is on the card now. Not while the person reads or writes there.
            let has_draft = self.selected.as_ref().and_then(|key| self.drafts.get(key)).is_some_and(|draft| !draft.borrow().text().is_empty());
            if is_wanted && self.doc.is_none() && self.naming.is_none() && self.asking.is_none() && !has_draft {
                self.go_free();
            } else if let (Some(mode), Some(_)) = (&mut self.productive, &self.selected) {
                mode.stay(); // It does not jump later, when that one leaves.
            }
        }
        if let Some(mode) = &mut self.productive {
            mode.no_boosts = !self.settings.suggestions;
        }
    }

    /// An answer can fail after the person has gone on, and then its session still waits.
    pub(super) fn match_answers(&mut self) {
        let prompts = &self.prompts;
        if let Some(mode) = &mut self.productive {
            mode.answers(|key, was| was && !matches!(prompts.progress(key), Some(Progress::Failed(_))));
        }
    }

    /// Nobody is looked at any more.
    fn go_free(&mut self) {
        (self.selected, self.scene.selected_key, self.agent, self.doc, self.naming) = (None, None, None, None, None);
        self.asking = None;
    }

    /// The person turned away from whoever is on the card.
    pub(super) fn leave(&mut self) {
        let is_answered = self.shown.as_ref().is_some_and(|shown| self.is_answered(shown.session.key()));
        if let (Some(mode), Some(shown)) = (&mut self.productive, &self.shown) {
            mode.left(&shown.session, is_answered);
        }
    }

    /// Goes to whoever needs the person most, at the start and with each "Next step". Not while the mouse is held down.
    pub(super) fn find_next(&mut self, tables: &[Arc<Session>], now: Time) {
        let is_free = self.selected.is_none() && !self.lists_finished && !self.is_middle_open() && !self.holds_room && !self.cards.pressing;
        let Some(mode) = self.productive.as_mut().filter(|_| is_free) else { return };
        if let Some(key) = mode.go(tables, now) {
            (self.agent, self.doc, self.more, self.naming, self.opened) = (None, None, false, None, Opened::default());
            self.scene.selected_key = Some(key.clone());
            self.selected = Some(key);
        }
    }

    /// What the teacher says while advanced monitoring is on.
    pub(super) fn teacher(&mut self, tables: &[Arc<Session>], session: Option<&Session>, now: Time) -> Option<String> {
        let invites = self.how_next() == NextStep::Go;
        let mode = self.productive.as_mut()?;
        // In an empty room, there is something else to read.
        self.offers = !(tables.is_empty() && self.resting.is_empty()) && mode.offers(session, tables, now);
        self.scene.teacher_leads = invites || self.offers;
        match session {
            _ if self.offers => Some(Productive::OFFER.to_owned()),
            Some(_) if invites => Some(Productive::GO_ON.to_owned()),
            Some(session) => Some(mode.advice(session, now)),
            None => Some(mode.nobody(tables, now).to_owned()),
        }
    }
}

/// The way of a session from top to bottom, in a box of its own.
pub(super) fn show_steps(session: &Session, opened: &Opened, now: Time) -> Node {
    let steps = session.steps(now);
    if steps.is_empty() {
        return part(LILAC, text("No steps yet.", 13.0, MUTED, Weight::Regular));
    }
    let mut parts = vec![heading(if session.has_plan() { "Claude's plan" } else { "What Claude did" })];
    if !session.has_plan() {
        parts.push(text("It has not written a list.", 12.0, MUTED, Weight::Regular).margin(Edges::new(0.0, 2.0, 0.0, 0.0)));
    }
    let view = in_view(&steps);
    let runs = session.status_at(now) == SessionStatus::Working;
    let mut list = Vec::new();
    let mut add = |range: std::ops::Range<usize>, fold: Option<(bool, bool)>| {
        if let Some((is_open, is_later)) = fold.filter(|_| !range.is_empty()) {
            let words = format!("{}{} {} steps", if is_open { "Hide " } else { "" }, range.len(), if is_later { "later" } else { "earlier" });
            let words = text(&words, 12.0, MUTED, Weight::SemiBold);
            let content = button_with(words, WHITE, Edges::both(9.0, 4.0), Act::Fold { is_later }).margin(Edges::new(0.0, 1.0, 0.0, 9.0));
            list.push(step_node(content, None));
            if !is_open {
                return;
            }
        }
        for (i, step) in steps.iter().enumerate().take(range.end).skip(range.start) {
            let before = steps.iter().take(i).filter(|s| s.words == step.words).count();
            let why = (step.words.clone(), before);
            list.push(show_step(step, runs, opened.whys.contains(&why), why));
        }
    };
    add(0..view.start, Some((opened.earlier, false)));
    add(view.clone(), None);
    add(view.end..steps.len(), Some((opened.later, true)));
    let last = list.len() - 1;
    for (i, node) in list.iter_mut().enumerate() {
        if let Kind::Step { is_first, is_last, .. } = &mut node.kind {
            (*is_first, *is_last) = (i == 0, i == last);
        }
    }
    // The space below the last step is its own.
    parts.push(column(0.0, list).margin(Edges::new(0.0, 6.0, 0.0, -4.0)));
    part(LILAC, column(0.0, parts))
}

fn step_node(child: Node, state: Option<StepState>) -> Node {
    Node::new(Kind::Step { child: Box::new(child), state, is_first: false, is_last: false })
}

fn show_step(step: &PlanStep, runs: bool, is_open: bool, why: Why) -> Node {
    let ink = if matches!(step.state, StepState::Next | StepState::Guess) { MUTED } else { INK };
    let look = if is_open { PRIMARY } else { WHITE };
    let mut ask = button_with(centered("?", 12.0, if is_open { Color::WHITE } else { INK }, Weight::Bold), look, Edges::default(), Act::Why(why));
    (ask.width, ask.height, ask.margin) = (Some(20.0), Some(20.0), Edges::both(0.0, 4.0));
    let time = text(&step.took.map(time).unwrap_or_default(), 12.0, MUTED, Weight::Regular);
    let mut parts = vec![dock(row(8.0, vec![time, ask]), text(&step.words, 14.0, ink, Weight::Bold))];
    if is_open {
        let sentences = [step.why.clone(), how_long(step, runs)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        parts.push(text(&sentences, 13.0, INK, Weight::Regular).margin(Edges::new(0.0, 0.0, 28.0, 0.0)));
    }
    step_node(column(1.0, parts).margin(Edges::new(0.0, 0.0, 0.0, 6.0)), Some(step.state))
}

fn time(ms: i64) -> String {
    if ms < SECOND { "under 1 s".to_owned() } else { duration(ms) }
}

/// The same words as on the page in T3 Code. `runs`: it has not stopped.
fn how_long(step: &PlanStep, runs: bool) -> String {
    match (step.state, step.took) {
        (StepState::Done, Some(ms)) => format!("Took {}.", time(ms)),
        (StepState::Done, None) => "Nobody saw how long it took.".to_owned(),
        (StepState::Now, Some(ms)) => format!("{} {}.", time(ms), if runs { "so far" } else { "until it stopped" }),
        (StepState::Background, _) => "It still runs in the background.".to_owned(),
        (StepState::Next | StepState::Guess, _) => "Not started yet.".to_owned(),
        (StepState::Now, None) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::MINUTE;

    fn step(state: StepState, took: Option<i64>) -> PlanStep {
        PlanStep { words: "Run the tests".into(), why: "To see it.".into(), state, took, found: None }
    }

    #[test]
    fn says_how_long_a_step_takes() {
        let how = |state, took| how_long(&step(state, took), true);
        assert_eq!(how(StepState::Done, Some(2 * MINUTE)), "Took 2 min.");
        assert_eq!(how(StepState::Done, Some(5)), "Took under 1 s.");
        assert_eq!(how(StepState::Now, Some(65 * MINUTE)), "1 h 5 min so far.");
        assert_eq!(how_long(&step(StepState::Now, Some(2 * MINUTE)), false), "2 min until it stopped.");
        assert_eq!(how(StepState::Next, None), "Not started yet.");
        assert_eq!(how(StepState::Done, None), "Nobody saw how long it took.");
    }

    #[test]
    fn another_click_closes_the_sentence() {
        let mut opened = Opened::default();
        for why in [("a", 0), ("a", 1), ("a", 0)] {
            opened.turn((why.0.to_owned(), why.1));
        }
        assert_eq!(opened.whys, [("a".to_owned(), 1)]);
    }
}
