//! Without a sofa: whoever has finished and is removed walks out of the room, and is gone. In serious mode, there are also no waves and no high fives.

use super::{Focus, SceneView, Sessions};
use crate::floor_plan::Which;
use crate::iso::{p3, P3};
use crate::walk::{Errand, Walk};
use crate::{path_finder, serious};
use classroom_core::{Session, SessionStatus};
use classroom_gfx::{Point, Rect};
use std::sync::Arc;

/// Somebody who leaves the room, and where and how large they are if they are on their feet already.
type Leaver = (Arc<Session>, Option<(P3, f64)>);

impl SceneView {
    /// Before each picture: the switch was pressed, or somebody has left the room for good, so that their chair can go.
    pub(super) fn catch_up(&mut self) {
        if self.dragging && self.turning {
            return; // Nothing may move now.
        }
        let time = self.seconds();
        let count = self.walks.len();
        self.walks.retain(|w| !w.leaves || !w.is_over(time));
        if count != self.walks.len() || self.has_switched() {
            let (sessions, resting, kept): (Sessions, Sessions, Sessions) = std::mem::take(&mut self.given);
            let has_opened = self.has_opened;
            self.set_sessions(&sessions, &resting, &kept);
            self.has_opened = has_opened; // Before the first ones come, or after a long time without pictures, nobody walks.
        }
    }

    /// Whether a switch was pressed that the room does not know yet.
    pub(super) fn has_switched(&self) -> bool {
        (self.serious, self.has_no_sofa()) != (self.is_serious, self.is_bare)
    }

    fn has_no_sofa(&self) -> bool {
        self.serious || self.no_sofa
    }

    /// Returns whether the sofa has just come or gone. The room fades in anew then.
    pub(super) fn change_mode(&mut self) -> bool {
        self.is_serious = self.serious;
        if self.is_bare == self.has_no_sofa() {
            return false;
        }
        self.is_bare = self.has_no_sofa();
        let time = self.seconds();
        if self.is_bare {
            self.sofa = None;
            // Whoever is just jumping onto the sofa goes with it, and whoever only walks there goes out.
            self.walks.retain(|w| w.back || !w.is_jumping(time));
            // Whoever looked at the sofa sees the whole room.
            if self.anchor.take_if(|a| a.account.is_none()).is_some() {
                (self.focus, self.zoom_goal) = (Focus { goes_back: true, ..Focus::default() }, 1.0);
                if self.zoom == 1.0 {
                    self.pan = Point::default();
                }
            }
        } else {
            self.walks.retain(|w| !w.leaves);
        }
        true
    }

    /// Those who are on their way out, and those who sat at a table, had finished, and are not there any more. Others are just gone.
    pub(super) fn leavers(&self, sessions: &[Arc<Session>], resting: &[Arc<Session>]) -> Vec<Leaver> {
        let (now, time) = (self.now(), self.seconds());
        if !self.has_opened || self.size.w <= 0.0 {
            return Vec::new();
        }
        let is_missing = |s: &Session| sessions.iter().all(|other| other.key() != s.key());
        let going = self.walks.iter().filter(|w| !w.back && is_missing(&w.session)).map(|w| (w.session.clone(), w.is_on_its_way(time)));
        let has_done = |s: &Session| match s.status_at(now) {
            SessionStatus::Finished => true,
            SessionStatus::Gone => false,
            _ => s.waits_to_be_seen() || resting.iter().any(|r| r.key() == s.key()),
        };
        let seats = self.tables.iter().flat_map(|t| t.seats()).map(|s| &s.session).filter(|s| is_missing(s) && has_done(s));
        // Some are at the whiteboard or on the way to their chair.
        let on_feet = |s: &Session| self.walks.iter().find(|w| w.session.key() == s.key())?.is_on_its_way(time);
        going.chain(seats.map(|s| (s.clone(), on_feet(s)))).filter(|l| self.way_out(l.0.key()).is_some()).collect()
    }

    pub(super) fn send_out(&mut self, leavers: Vec<Leaver>, time: f64) {
        for (session, on_feet) in leavers {
            let walk = self.walks.iter().position(|w| w.session.key() == session.key());
            if walk.is_some_and(|i| self.walks[i].leaves) {
                continue;
            }
            walk.map(|i| self.walks.remove(i));
            let figure = self.cast.figure(&session, "");
            let path = self.way_outside(session.key(), on_feet.map(|f| f.0), &self.furniture());
            let walk = Walk::out(session, figure, path, time, on_feet.map_or(1.0, |f| f.1));
            self.walks.push(if on_feet.is_some() { walk.without_rising() } else { walk });
            self.reroute = true;
        }
    }

    /// To the nearest side of the room and a bit further. `here`: where somebody is now. None: they still sit.
    pub(super) fn way_outside(&self, key: &str, here: Option<P3>, furniture: &[Rect]) -> Vec<P3> {
        const FURTHER: f64 = 130.0;
        let chair = self.way_out(key).map(|(table, (chair, behind))| (self.in_room(table, chair), self.in_room(table, behind)));
        let from = here.or(chair.map(|c| c.1)).unwrap_or_default();
        let mut way: Vec<P3> = chair.filter(|_| here.is_none()).map(|c| c.0).into_iter().collect();
        let all = furniture.iter().fold(Rect::new(from.x, from.y, 0.0, 0.0), |all, f| all.union(*f)).inflate(FURTHER);
        let sides = [(all.x, from.y), (all.right(), from.y), (from.x, all.y), (from.x, all.bottom())].map(|(x, y)| p3(x, y, 0.0));
        let far = |to: &P3| (to.x - from.x).abs() + (to.y - from.y).abs();
        let goal = sides.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(from);
        let found = path_finder::find(from, goal, furniture);
        // Without a way between the furniture, they fade away behind their chair.
        way.extend(if found.len() > 2 { found } else { vec![from, from] });
        way
    }

    /// In a small window there is no whiteboard. Whoever was on the way there sits again.
    pub(super) fn leave_missing_board(&mut self) {
        if self.plan.iter().all(|p| p.0 != Which::Board) {
            self.walks.retain(|w| w.errand == Errand::None);
            self.mark_walkers();
        }
    }

    /// Whoever is selected, if they are in the room.
    pub(super) fn shown_key(&self) -> Option<&str> {
        let leads = |s: &Session, key: &str| s.agents.iter().any(|a| a.id == key);
        let is_here = |key: &str| self.find_session(key).is_some() || self.tables.iter().flat_map(|t| t.seats()).any(|s| leads(&s.session, key));
        self.selected_key.as_deref().filter(|key| !self.is_bare || is_here(key))
    }

    /// Arms go down and the walk changes softly, not in one jump.
    pub(super) fn calm_down(&mut self) {
        let (goal, step) = (f64::from(u8::from(self.is_serious)), self.passed / serious::CHANGE);
        self.calm = if self.frame.is_none() { goal } else { self.calm + (goal - self.calm).clamp(-step, step) };
        serious::set_level(self.calm);
    }

    pub(super) fn is_calming(&self) -> bool {
        self.calm != f64::from(u8::from(self.is_serious))
    }
}
