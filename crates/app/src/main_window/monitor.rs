//! "Advanced monitoring": the steps of a session on its card, and "Productive mode", which always goes to whoever needs the person most.

use super::{Act, MainWindow};
use crate::ui::cards::Layer;
use crate::ui::node::*;
use classroom_core::time::now;
use classroom_core::{duration, PlanStep, Productive, Progress, Session, SessionStatus, StepState, Time, SECOND};
use classroom_gfx::{Color, Weight};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// More steps than this are folded.
const MOST: usize = 12;
/// The same colours as on the page in T3 Code.
const BLUE: Look = Look { fill: Color::hex("#2457D6"), over: Color::hex("#1D48B4"), pressed: Color::hex("#183C98"), border: None };
const YELLOW: Look = Look { fill: Color::hex("#FFD766"), over: Color::hex("#FFCB3D"), pressed: Color::hex("#F5BB1C"), border: None };

/// "Next step", once the one in view has what it needs.
const INVITING: Look = Look { border: Some((2.0, Color::hex("#F5A800"))), ..YELLOW };

/// A step whose sentence is open: its words, and how many steps with the same words come before it.
pub(super) type Why = (String, usize);

/// Which steps of the card are opened.
#[derive(Clone, PartialEq, Default)]
pub(super) struct Opened {
    whys: Vec<Why>,
    earlier: bool,
}

impl Opened {
    pub(super) fn turn(&mut self, why: Why) {
        match self.whys.iter().position(|w| *w == why) {
            Some(at) => drop(self.whys.remove(at)),
            None => self.whys.push(why),
        }
    }

    pub(super) fn turn_earlier(&mut self) {
        self.earlier = !self.earlier;
    }
}

impl MainWindow {
    /// The two switches of the header. In a small window they have fewer words. "Productive mode" comes and goes at the left of the other one:
    /// what is right of it stays in place, so the second click of a double-click hits the same switch.
    pub(super) fn monitor_buttons(monitoring: bool, productive: bool, invites: bool, small: bool) -> Vec<Node> {
        // As high as the buttons beside them.
        let wide = Edges::both(12.0, 7.0);
        let ink = if monitoring { Color::WHITE } else { INK };
        let mut parts = vec![Node::new(Kind::Icon(Icon::Chip, ink)).upright(Side::Center)];
        if !small {
            parts.push(text("Advanced monitoring", 13.0, ink, Weight::SemiBold));
        }
        parts.push(Node::new(Kind::Switch(monitoring)).upright(Side::Center));
        let content = row(7.0, parts).margin(Edges::both(0.0, -2.0));
        let switch = button_with(content, if monitoring { BLUE } else { PLAIN }, wide, Act::Monitoring);
        let mut all = Vec::new();
        if productive {
            let words = text(if small { "Next" } else { "Next step" }, 13.0, INK, Weight::SemiBold);
            all.push(button_with(words, if invites { INVITING } else { PLAIN }, wide, Act::NextStep).tip("To the next Claude who needs you"));
        }
        if monitoring {
            let words = text(if small { "Productive" } else { "Productive mode" }, 13.0, INK, Weight::SemiBold);
            all.push(button_with(words, if productive { YELLOW } else { PLAIN }, wide, Act::Productive).tip("Productive mode"));
        }
        all.push(if small { switch.tip("Advanced monitoring") } else { switch });
        all
    }

    pub(super) fn turn_monitoring(&mut self) {
        self.settings.monitoring = !self.settings.monitoring;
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

    // Productive mode

    pub(super) fn turn_productive(&mut self) {
        self.want_productive(self.productive.is_none());
        if self.productive.is_some() {
            // The person asked to be taken there, so nothing else stays open.
            self.close_middle();
            self.lists_finished = false;
            self.go_free();
        }
        self.refresh();
    }

    /// From whoever is on the card to the next one who needs the person.
    pub(super) fn next_step(&mut self) {
        let is_free = self.selected.is_none();
        self.leave();
        self.close_middle();
        self.lists_finished = false;
        self.go_free();
        let tables = self.store.look().tables;
        if let Some(mode) = &mut self.productive {
            mode.step(is_free, &tables, now());
        }
        self.refresh();
    }

    /// Whether the one on the card has what it needs, and somebody else waits.
    pub(super) fn invites(&self) -> bool {
        let (Some(mode), Some(key)) = (&self.productive, &self.selected) else { return false };
        let is_answered = self.sent.contains_key(key) && !matches!(self.prompts.progress(key), Some(Progress::Failed(_)));
        let tables = self.store.look().tables;
        tables.iter().find(|s| s.key() == key).is_some_and(|s| mode.invites(s, is_answered, &tables, now()))
    }

    /// Remembers whether the person wants it.
    pub(super) fn want_productive(&mut self, on: bool) {
        if on != self.settings.productive {
            self.settings.productive = on;
            self.settings.save();
        }
        self.match_productive();
    }

    /// It rests while advanced monitoring is off, and comes back with it.
    pub(super) fn match_productive(&mut self) {
        if !(self.settings.monitoring && self.settings.productive) {
            (self.productive, self.scene.coach) = (None, None);
        } else if self.productive.is_none() {
            self.productive = Some(Productive::default());
            // It goes to whoever needs the person most, whoever is on the card now. Not while the person reads or writes there.
            let has_draft = self.selected.as_ref().and_then(|key| self.drafts.get(key)).is_some_and(|draft| !draft.borrow().text().is_empty());
            if self.doc.is_none() && self.naming.is_none() && !has_draft {
                self.go_free();
            }
        }
    }

    /// Nobody is looked at any more.
    fn go_free(&mut self) {
        (self.selected, self.scene.selected_key, self.agent, self.doc, self.naming) = (None, None, None, None, None);
    }

    /// The person turned away from whoever is on the card.
    pub(super) fn leave(&mut self) {
        if let (Some(mode), Some(shown)) = (&mut self.productive, &self.shown) {
            mode.left(&shown.session);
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

    /// What the small Claude says while the mode is on.
    pub(super) fn coach(&mut self, tables: &[Arc<Session>], session: Option<&Session>, now: Time) -> Option<String> {
        let mode = self.productive.as_mut()?;
        match session {
            Some(session) => Some(session.advice(now)),
            None if self.lists_finished => None,
            None => Some(mode.nobody(tables, now).to_owned()),
        }
    }
}

/// The way of a session from top to bottom.
pub(super) fn show_steps(session: &Session, opened: &Opened, now: Time) -> Node {
    let steps = session.steps(now);
    let line = |words: &str| text(words, 12.0, MUTED, Weight::Regular);
    if steps.is_empty() {
        return line("No steps yet.");
    }
    let about = if session.has_plan() { "Claude's own list" } else { "Claude has not written a list. This is what it did." };
    let fold = foldable(&steps);
    let mut list = Vec::new();
    if fold > 0 {
        let label = format!("{fold} earlier step{}", if fold == 1 { "" } else { "s" });
        let label = if opened.earlier { format!("Hide {label}") } else { label };
        let label = text(&label, 12.0, MUTED, Weight::SemiBold);
        let content = button_with(label, PLAIN, Edges::both(9.0, 4.0), Act::Earlier).margin(Edges::new(0.0, 1.0, 0.0, 9.0));
        list.push(step_node(content, None));
    }
    for (i, step) in steps.iter().enumerate().skip(if opened.earlier { 0 } else { fold }) {
        let before = steps.iter().take(i).filter(|s| s.words == step.words).count();
        let why = (step.words.clone(), before);
        list.push(show_step(step, opened.whys.contains(&why), why));
    }
    let last = list.len() - 1;
    for (i, node) in list.iter_mut().enumerate() {
        if let Kind::Step { is_first, is_last, .. } = &mut node.kind {
            (*is_first, *is_last) = (i == 0, i == last);
        }
    }
    column(8.0, vec![line(about), column(0.0, list)])
}

/// How many steps at the beginning are hidden behind one line. Only those that are done.
fn foldable(steps: &[PlanStep]) -> usize {
    steps.iter().take_while(|s| s.state == StepState::Done).count().min(steps.len().saturating_sub(MOST))
}

fn step_node(child: Node, state: Option<StepState>) -> Node {
    Node::new(Kind::Step { child: Box::new(child), state, is_first: false, is_last: false })
}

fn show_step(step: &PlanStep, is_open: bool, why: Why) -> Node {
    let ink = if step.state == StepState::Guess { MUTED } else { INK };
    let look = if is_open { PRIMARY } else { PLAIN };
    let mut ask = button_with(centered("?", 12.0, if is_open { Color::WHITE } else { INK }, Weight::Bold), look, Edges::default(), Act::Why(why));
    (ask.width, ask.height, ask.margin) = (Some(20.0), Some(20.0), Edges::both(0.0, 4.0));
    let time = text(&step.took.map(time).unwrap_or_default(), 12.0, MUTED, Weight::Regular);
    let mut parts = vec![dock(row(8.0, vec![time, ask]), text(&step.words, 14.0, ink, Weight::Bold))];
    if is_open {
        let sentences = [step.why.clone(), how_long(step)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        parts.push(text(&sentences, 13.0, INK, Weight::Regular).margin(Edges::new(0.0, 0.0, 28.0, 0.0)));
    }
    step_node(column(1.0, parts).margin(Edges::new(0.0, 0.0, 0.0, 6.0)), Some(step.state))
}

fn time(ms: i64) -> String {
    if ms < SECOND { "under 1 s".to_owned() } else { duration(ms) }
}

fn how_long(step: &PlanStep) -> String {
    match (step.state, step.took) {
        (StepState::Done, Some(ms)) => format!("Took {}.", time(ms)),
        (StepState::Now, Some(ms)) => format!("{} so far.", time(ms)),
        (StepState::Next | StepState::Guess, _) => "Not started yet.".to_owned(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::MINUTE;

    fn step(state: StepState, took: Option<i64>) -> PlanStep {
        PlanStep { words: "Run the tests".into(), why: "To see it.".into(), state, took }
    }

    #[test]
    fn says_how_long_a_step_takes() {
        assert_eq!(how_long(&step(StepState::Done, Some(2 * MINUTE))), "Took 2 min.");
        assert_eq!(how_long(&step(StepState::Done, Some(5))), "Took under 1 s.");
        assert_eq!(how_long(&step(StepState::Now, Some(65 * MINUTE))), "1 h 5 min so far.");
        assert_eq!(how_long(&step(StepState::Next, None)), "Not started yet.");
        assert_eq!(how_long(&step(StepState::Done, None)), "", "nobody saw it");
    }

    #[test]
    fn folds_only_what_is_done() {
        let steps = |done: usize, next: usize| -> Vec<_> {
            (0..done).map(|_| step(StepState::Done, None)).chain((0..next).map(|_| step(StepState::Next, None))).collect()
        };
        assert_eq!(foldable(&steps(6, 6)), 0);
        assert_eq!(foldable(&steps(15, 2)), 5);
        assert_eq!(foldable(&steps(2, 20)), 2);
        assert_eq!(foldable(&steps(0, 20)), 0);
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
