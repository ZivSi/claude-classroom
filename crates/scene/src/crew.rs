//! A session with subagents: they squeeze in next to it on stools, and all share one big screen. Each has its own
//! keyboard and mouse. This knows who sits where, and moves everybody smoothly when someone comes or goes.

use crate::figure::Figure;
use crate::merge;
use crate::shared_screen::DeskKit;
use crate::table_shape::PITCH;
use classroom_core::SubAgent;
use classroom_gfx::Color;
use std::cell::Cell;
use std::rc::Rc;

pub const MAX_SHOWN: usize = 8;
/// Elbow room of a helper and of the session itself.
const HELPER: f64 = 58.0;
const MAIN: f64 = 94.0;

pub struct Member {
    pub id: String,
    pub left: bool,
    pub figure: Rc<Figure>,
    pub kit: DeskKit,
    /// Along the table, from the middle of the screen.
    pub x: f64,
    /// 0 to 1: grows when it arrives.
    pub presence: f64,
    /// It is done and goes back into the session, see `merge.rs`.
    pub leaving: bool,
    /// From 0 to 1. Below zero, it waits until the one before it has gone.
    pub merge: f64,
}

pub struct Crew {
    pub members: Vec<Member>,
    /// Where the session itself sits, from the middle of the screen.
    pub main_x: f64,
    /// How far the shared screen has replaced the session's own computer, 0 to 1.
    pub presence: f64,
    /// Width of the place at the table, compared to that of someone alone.
    pub width: f64,
    /// How far this place is kept apart from teams on the other side of the table, 0 to 1.
    pub apart: f64,
    /// From 1 to 0 after the session has swallowed an agent, and the colour of that one.
    pub pop: f64,
    pub pop_color: Color,
}

impl Default for Crew {
    fn default() -> Crew {
        Crew { members: Vec::new(), main_x: 0.0, presence: 0.0, width: 1.0, apart: 0.0, pop: 0.0, pop_color: Color::WHITE }
    }
}

impl Crew {
    pub fn target_apart(&self) -> f64 {
        if self.active() > 0 { 1.0 } else { 0.0 }
    }

    pub fn target_width(&self) -> f64 {
        1.0 + self.active() as f64 * HELPER / PITCH
    }

    fn active(&self) -> usize {
        self.members.iter().filter(|m| !m.leaving).count()
    }

    /// Everybody has left, and nothing moves any more.
    pub fn is_over(&self) -> bool {
        self.members.is_empty() && self.presence == 0.0 && self.width == 1.0 && self.apart == 0.0 && self.main_x == 0.0 && self.pop == 0.0
    }

    pub fn set(&mut self, agents: &[&SubAgent], mut figure: impl FnMut(&str) -> Rc<Figure>) {
        let new_kit = |figure: &Figure| {
            figure.has_mouse.set(true);
            DeskKit::new(figure.color(), 0.76)
        };
        let mut waiting = self.members.iter().filter(|m| m.leaving && m.merge < 0.3).count();
        for m in &mut self.members {
            let was_leaving = m.leaving;
            m.leaving = !agents.iter().any(|a| a.id == m.id);
            if m.leaving {
                if !was_leaving {
                    // One after the other.
                    m.merge = -0.22 * waiting as f64;
                    waiting += 1;
                }
                continue;
            }
            m.merge = 0.0;
            let now = figure(&m.id);
            if !Rc::ptr_eq(&m.figure, &now) {
                m.kit = new_kit(&now);
                m.figure = now;
            }
        }
        for agent in agents {
            if self.active() >= MAX_SHOWN {
                break;
            }
            if self.members.iter().any(|m| m.id == agent.id) {
                continue;
            }
            // On the emptier side. Nobody changes sides later.
            let on = |left: bool| self.members.iter().filter(|m| !m.leaving && m.left == left).count();
            let left = on(true) <= on(false);
            let figure = figure(&agent.id);
            let kit = new_kit(&figure);
            self.members.push(Member { id: agent.id.clone(), left, figure, kit, x: 0.0, presence: 0.0, leaving: false, merge: 0.0 });
            let last = self.members.len() - 1;
            let x = self.places().find(|p| p.0 == Some(last)).map_or(0.0, |p| p.1);
            self.members[last].x = x;
        }
    }

    /// Where everybody should be. None is the session itself.
    fn places(&self) -> impl Iterator<Item = (Option<usize>, f64)> + '_ {
        let here = move |left: bool| self.members.iter().enumerate().filter(move |(_, m)| !m.leaving && m.left == left).map(|(i, _)| Some(i));
        // The first ones sit closest to the session.
        let everybody = here(true).rev().chain([None]).chain(here(false));
        everybody.scan(-(MAIN + self.active() as f64 * HELPER) / 2.0, |x, who| {
            let width = if who.is_some() { HELPER } else { MAIN };
            *x += width;
            Some((who, *x - width / 2.0))
        })
    }

    fn x_of(&self, who: Option<usize>) -> f64 {
        who.map_or(self.main_x, |i| self.members[i].x)
    }

    /// Returns true if something moved.
    pub fn grow(&mut self, seconds: f64) -> bool {
        let moved = Cell::new(false);
        let walk = |from: &mut f64, to: f64, step: f64| {
            if *from == to {
                return;
            }
            moved.set(true);
            *from = if (to - *from).abs() <= step { to } else { *from + (to - *from).signum() * step };
        };
        // Quickly at first, and gently at the end.
        let hurry = |from: f64, to: f64, per_second: f64| seconds * per_second.max((to - from).abs() * 5.0);
        let step = |from: &mut f64, to: f64, per_second: f64| walk(from, to, hurry(*from, to, per_second));
        // Whoever is done goes first. Until then, nobody takes their place.
        let leaving = self.members.iter().any(|m| m.leaving);
        if !leaving {
            if self.places().any(|(who, x)| self.x_of(who) != x) {
                let places: Vec<_> = self.places().collect();
                for (who, x) in places {
                    step(who.map_or(&mut self.main_x, |i| &mut self.members[i].x), x, 40.0);
                }
            }
            let (width, apart) = (self.target_width(), self.target_apart());
            step(&mut self.width, width, 0.4);
            step(&mut self.apart, apart, 0.4);
        }
        // First the place gets wider and moves out of the way of others, then they sit down.
        let room = !leaving
            && self.places().all(|(who, x)| (self.x_of(who) - x).abs() < 6.0)
            && self.width >= self.target_width() - 0.05
            && self.apart >= self.target_apart() - 0.05;
        for m in &mut self.members {
            if m.leaving && m.presence < 0.5 {
                // It had hardly arrived.
                step(&mut m.presence, 0.0, 3.0);
            } else if m.leaving {
                walk(&mut m.merge, 1.0, seconds / merge::TIME);
            } else if room {
                step(&mut m.presence, 1.0, 3.0);
            }
        }
        let shared = if self.members.iter().any(|m| !m.leaving || m.merge < 0.6) { 1.0 } else { 0.0 };
        step(&mut self.presence, shared, 3.0);
        walk(&mut self.pop, 0.0, seconds / merge::POP_TIME);
        let before = self.members.len();
        if let Some(m) = self.members.iter().find(|m| m.leaving && m.merge >= 1.0) {
            (self.pop, self.pop_color) = (1.0, m.figure.color());
        }
        self.members.retain(|m| !(m.leaving && (m.presence == 0.0 || m.merge >= 1.0)));
        self.members.len() < before || moved.get()
    }
}
