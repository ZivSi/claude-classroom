//! What must survive between updates of a table: who sits where, how long it is, and what they are up to.

use crate::account_table::Furniture;
use crate::computer::Computer;
use crate::crew::Crew;
use crate::drinks;
use crate::figure::Figure;
use crate::shared_screen::DeskKit;
use crate::together::Together;
use classroom_core::{Session, SessionStatus, Time};
use classroom_gfx::Point;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

const MIN_COLUMNS: usize = 2;

/// Everything that belongs to one session at the table.
pub(crate) struct Chair {
    key: String,
    pub number: usize,
    status: Option<SessionStatus>,
    pub crew: Option<Crew>,
    pub desk: Option<Desk>,
    /// How far its label is pushed aside right now.
    pub label_shift: Cell<Option<Point>>,
    /// How far a bubble lifts it right now, from 0 to 1.
    pub label_lift: Cell<Option<f64>>,
}

/// What stands before someone. Made once, because reports arrive all the time.
pub(crate) struct Desk {
    owner: Rc<Figure>,
    pub computer: Computer,
    pub kit: DeskKit,
}

pub struct TableState {
    pub account_id: String,
    chairs: Vec<Chair>,
    /// Those who are still on the way back from the sofa.
    pub walking: HashSet<String>,
    /// Whoever is on the way to the whiteboard or back. Their label is with them.
    pub(crate) strolls: Option<String>,
    /// Current length in seats per side. A fraction while the table grows or shrinks.
    pub(crate) columns: f64,
    pub(crate) target_columns: usize,
    pub(crate) together: RefCell<Together>,
    pub(crate) furniture: Option<Furniture>,
    /// Whoever has the only can on the table.
    can: Option<String>,
    /// When the shifts of the labels were last worked out, in seconds.
    pub(crate) labels_at: Cell<f64>,
}

impl TableState {
    pub fn new(account_id: &str) -> TableState {
        TableState {
            account_id: account_id.to_owned(),
            chairs: Vec::new(),
            walking: HashSet::new(),
            strolls: None,
            columns: 0.0,
            target_columns: MIN_COLUMNS,
            together: RefCell::default(),
            furniture: None,
            can: None,
            labels_at: Cell::new(0.0),
        }
    }

    pub fn columns(&self) -> f64 {
        self.columns
    }

    pub fn target_columns(&self) -> usize {
        self.target_columns
    }

    /// Everybody keeps their seat. A newcomer takes the first free one, and the table grows if there is none.
    pub fn seat(&mut self, sessions: &[Arc<Session>], now: Time) {
        self.chairs.retain(|c| sessions.iter().any(|s| s.key() == c.key));
        for s in sessions {
            let status = s.status_at(now);
            if let Some(chair) = self.chairs.iter_mut().find(|c| c.key == s.key()) {
                if status == SessionStatus::Finished && matches!(chair.status, Some(SessionStatus::Working | SessionStatus::NeedsYou)) {
                    self.together.get_mut().celebrate(s.key());
                }
                chair.status = Some(status);
                continue;
            }
            let number = (0..).find(|n| self.chairs.iter().all(|c| c.number != *n)).unwrap_or(0);
            let (label_shift, label_lift) = (Cell::new(None), Cell::new(None));
            self.chairs.push(Chair { key: s.key().to_owned(), number, status: Some(status), crew: None, desk: None, label_shift, label_lift });
        }
        self.target_columns = self.chairs.iter().map(|c| c.number / 2 + 1).fold(MIN_COLUMNS, usize::max);
        if self.columns == 0.0 {
            self.columns = self.target_columns as f64;
        }
    }

    /// Everybody keeps their seat, but whatever happened there is old news.
    pub fn forget_changes(&mut self) {
        self.walking.clear();
        self.strolls = None;
        self.together = RefCell::default();
        for chair in &mut self.chairs {
            (chair.status, chair.crew) = (None, None);
            chair.label_shift.set(None);
            chair.label_lift.set(None);
        }
    }

    pub fn find_seat(&self, key: &str) -> Option<usize> {
        self.chairs.iter().find(|c| c.key == key).map(|c| c.number)
    }

    pub(crate) fn chair(&self, number: usize) -> Option<&Chair> {
        self.chairs.iter().find(|c| c.number == number)
    }

    pub(crate) fn chairs(&self) -> &[Chair] {
        &self.chairs
    }

    pub fn crew(&self, number: usize) -> Option<&Crew> {
        self.chair(number)?.crew.as_ref()
    }

    /// Updates who works together at one computer.
    pub fn set_crew(&mut self, session: &Session, figure: impl FnMut(&str) -> Rc<Figure>, now: Time) {
        let Some(chair) = self.chairs.iter_mut().find(|c| c.key == session.key()) else { return };
        let agents = session.crew_at(now);
        if chair.crew.is_some() || !agents.is_empty() {
            chair.crew.get_or_insert_with(Crew::default).set(&agents, figure);
        }
    }

    /// Puts a computer before someone. Returns their seat number.
    pub fn set_desk(&mut self, session: &Session, owner: &Rc<Figure>) -> Option<usize> {
        let chair = self.chairs.iter_mut().find(|c| c.key == session.key())?;
        if !chair.desk.as_ref().is_some_and(|d| Rc::ptr_eq(&d.owner, owner)) {
            chair.desk = Some(Desk { owner: owner.clone(), computer: Computer::new(owner.color(), chair.number as f64), kit: DeskKit::new(owner.color(), 1.0) });
        }
        Some(chair.number)
    }

    /// Gives the only can to whoever is here longest, of those who have earned one. They keep it for as long as they deserve it, so that
    /// it does not wander about.
    pub fn give_can<'a>(&mut self, here: impl Iterator<Item = &'a Session> + Clone) {
        let mut earned = here.filter(|s| s.fullness().is_some_and(drinks::earns_can));
        if !earned.clone().any(|s| self.has_can(s.key())) {
            self.can = earned.by_ref().min_by_key(|s| (s.first_seen, s.key())).map(|s| s.key().to_owned());
        }
    }

    pub fn has_can(&self, key: &str) -> bool {
        self.can.as_deref() == Some(key)
    }

    /// How wide a seat is, compared to that of someone alone, and how far it is kept apart from teams on the other side.
    pub fn room_of(&self, number: usize, is_final: bool) -> (f64, f64) {
        match self.crew(number) {
            Some(crew) if is_final => (crew.target_width(), crew.target_apart()),
            Some(crew) => (crew.width, crew.apart),
            None => (1.0, 0.0),
        }
    }

    /// Moves the length towards its target. Returns true if it changed.
    pub fn grow(&mut self, seconds: f64) -> bool {
        let target = self.target_columns as f64;
        if self.columns == target {
            // First the table gets long enough, then teams spread out.
            let mut moved = false;
            for chair in &mut self.chairs {
                let Some(crew) = &mut chair.crew else { continue };
                moved |= crew.grow(seconds);
                if crew.is_over() {
                    chair.crew = None;
                    moved = true;
                }
            }
            return moved;
        }
        let way = target - self.columns;
        let step = seconds * (way.abs() * 3.0).max(2.5);
        self.columns = if way.abs() <= step { target } else { self.columns + way.signum() * step };
        true
    }
}
