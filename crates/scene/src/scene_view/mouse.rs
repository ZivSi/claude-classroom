//! What the mouse does in the room.

use super::{Click, SceneCursor, SceneEvent, SceneView};
use crate::floor_plan::Which;
use crate::iso::Camera;
use crate::place::Place;
use crate::walk::{half_turn, Errand, Walk};
use classroom_core::Session;
use classroom_gfx::{Point, Rect};
use std::sync::Arc;

impl SceneView {
    pub(super) fn hit(&self, point: Point) -> Option<Arc<Session>> {
        let now = self.now();
        self.hit_walker(point)
            .map(|i| self.walks[i].session.clone())
            .or_else(|| self.find_in(point, |place, p| place.hit(self.camera, p, now, true)))
            .or_else(|| self.find_in(point, |place, p| place.hit(self.camera, p, now, false)))
    }

    /// The subagent under a point, if it is one of this session.
    fn hit_helper(&self, point: Point, session: &Session) -> Option<String> {
        let now = self.now();
        self.arrange().iter().find_map(|(which, matrix)| {
            let Which::Table(i) = which else { return None };
            self.tables.get(*i)?.hit_helper(self.camera, session.key(), matrix.invert()?.apply(point), now)
        })
    }

    fn hit_close(&self, point: Point) -> Option<Arc<Session>> {
        let now = self.now();
        // The label of whoever comes back from the whiteboard is with them.
        if let Some(walker) = self.hit_walker(point).map(|i| &self.walks[i]) {
            if self.is_on_close(walker, point) {
                return Some(walker.session.clone());
            }
            // The × of somebody behind that label cannot be seen.
            let at = walker.position(self.seconds()).0;
            if self.view().invert().is_some_and(|m| self.is_on_label(walker, at, m.apply(point))) {
                return None;
            }
        }
        self.find_in(point, |place, p| place.hit_close(self.camera, p, now))
    }

    /// The teacher is in front of everything, and a click on it does nothing.
    fn is_on_teacher(&self, point: Point) -> bool {
        self.teacher.is_some() && self.adviser.contains(point)
    }

    /// Under the header and behind the words of the teacher, nobody can be seen.
    fn is_under_header(&self, point: Point) -> bool {
        point.y < self.strip_end().unwrap_or(74.0)
    }

    fn is_on_sofa(&self, point: Point) -> bool {
        let Some(sofa) = &self.sofa else { return false };
        !self.is_under_header(point)
            && self.arrange().iter().any(|(which, matrix)| *which == Which::Sofa && matrix.invert().is_some_and(|m| sofa.contains(self.camera, m.apply(point))))
    }

    /// Whoever walks under a point, a number in `walks`. In a crowd, those on the way to the sofa come first.
    fn hit_walker(&self, point: Point) -> Option<usize> {
        if self.walks.is_empty() || self.is_under_header(point) {
            return None;
        }
        let point = self.view().invert()?.apply(point);
        let time = self.seconds();
        let is_hit = |walk: &Walk| {
            let at = walk.position(time).0;
            let foot = self.camera.project(at);
            (!walk.back && self.walker_tag(at).contains(point))
                || self.is_on_label(walk, at, point)
                || Rect::new(foot.x - 32.0, foot.y - 130.0, 64.0, 130.0).contains(point)
        };
        let find = |back| self.walks.iter().position(|w| w.back == back && is_hit(w));
        find(false).or_else(|| find(true))
    }

    fn find_in(&self, point: Point, look: impl Fn(&dyn Place, Point) -> Option<Arc<Session>>) -> Option<Arc<Session>> {
        if self.is_under_header(point) {
            return None;
        }
        // The nearest table is last.
        self.arrange().iter().rev().find_map(|(which, matrix)| look(self.place(*which)?, matrix.invert()?.apply(point)))
    }

    pub fn pointer_pressed(&mut self, at: Point, right: bool, ctrl: bool) {
        // The other button may already be down.
        if self.pressed_at.is_some() {
            return;
        }
        // The first click is only for the lesson.
        if self.end_lesson() {
            return;
        }
        self.right_button = right;
        self.pressed_at = Some(at);
        self.last_pointer = at;
        self.dragging = false;
        // Decided once, so that letting go of Ctrl halfway does not suddenly move the room.
        self.turning = right || ctrl;
    }

    pub fn pointer_moved(&mut self, at: Point) {
        self.is_pointer_over = true;
        if self.lesson().is_some() {
            self.is_stale |= self.hovered.take().is_some();
            self.cursor = SceneCursor::Hand;
            return;
        }
        if let Some(start) = self.pressed_at {
            // A few pixels of movement still count as a click.
            if !self.dragging && start.distance(at) > 5.0 {
                (self.dragging, self.last_pointer) = (true, start);
            }
            let moved = at - self.last_pointer;
            if self.dragging && self.turning {
                // The front of the room follows the mouse; the width of a small window is about half a turn.
                self.camera = Camera::new(half_turn(self.camera.angle() - moved.x * 0.006));
            } else if self.dragging {
                self.let_view_go();
                self.set_pan(self.pan + moved);
                self.zoom_at += moved;
            }
            self.is_stale |= self.dragging;
        }
        self.last_pointer = at;
        if !self.dragging && self.is_on_teacher(at) {
            self.is_stale |= self.hovered.take().is_some();
            self.cursor = if self.teacher_leads { SceneCursor::Hand } else { SceneCursor::Default };
            return;
        }
        // The card belongs to the one below it, so that the mouse can get to its button.
        if !self.dragging {
            if let Some((_, card)) = self.failure_card(&self.arrange()).filter(|(_, card)| card.holds(at) || card.is_on_the_way(self.hovered_at, at)) {
                self.is_stale |= card.button.is_some();
                if !card.holds(at) && self.hit(at).is_some_and(|s| Some(s.key()) == self.hovered.as_deref()) {
                    self.hovered_at = at;
                }
                self.cursor = SceneCursor::Hand;
                return;
            }
        }
        let hovered = if self.dragging { None } else { self.hit(at) };
        let hovered = hovered.as_ref().map(|s| s.key());
        self.hovered_at = at;
        if hovered != self.hovered.as_deref() {
            self.hovered = hovered.map(str::to_owned);
            self.is_stale = true;
        }
        self.cursor = if self.dragging {
            if self.turning { SceneCursor::Turn } else { SceneCursor::Move }
        } else if self.hovered.is_none() && !self.is_on_sofa(at) {
            SceneCursor::Default
        } else {
            SceneCursor::Hand
        };
    }

    /// Somebody may have left from under the mouse, or come there, while it rested.
    pub(super) fn look_under_pointer(&mut self) {
        if self.is_pointer_over && self.pressed_at.is_none() {
            self.pointer_moved(self.last_pointer);
        }
    }

    pub fn pointer_released(&mut self, at: Point, right: bool) -> Option<SceneEvent> {
        if right != self.right_button {
            return None;
        }
        let event = match self.pressed_at {
            Some(_) if self.dragging => None,
            Some(start) if self.is_on_teacher(at) => {
                let ticks = self.ticks();
                // The second click of a double-click is not for the one after the next.
                let is_second = self.click.take().is_some_and(|c| ticks - c.time < 450 && c.at.distance(at) < 8.0);
                self.click = Some(Click { time: ticks, at, on_floor: false });
                (self.teacher_leads && !right && !is_second && self.is_on_teacher(start)).then_some(SceneEvent::TeacherClicked)
            }
            Some(_) if right => self.hit(at).map(|session| {
                self.look_at_walker(at);
                let agent = self.hit_helper(at, &session);
                SceneEvent::RenameClicked(session, agent)
            }),
            Some(_) => self.clicked(at),
            None => None,
        };
        self.pressed_at = None;
        self.dragging = false;
        self.cursor = SceneCursor::Default;
        self.stop_waiting();
        event
    }

    fn clicked(&mut self, at: Point) -> Option<SceneEvent> {
        let ticks = self.ticks();
        // The second click of a double-click counts for what the first one was on, because the room may have moved since.
        if let Some(first) = self.click.take().filter(|c| ticks - c.time < 450 && c.at.distance(at) < 8.0) {
            if first.on_floor {
                self.show_all();
            }
            return None;
        }
        if let Some((session, card)) = self.failure_card(&self.arrange()).filter(|(_, card)| card.area.contains(at)) {
            self.click = Some(Click { time: ticks, at, on_floor: false });
            let on_button = card.button.is_some_and(|b| b.contains(at));
            return Some(if on_button { SceneEvent::OfferClicked(session) } else { SceneEvent::SessionClicked(Some(session), None) });
        }
        let ghost = self.hit_close(at);
        if let (Some(i), None) = (self.hit_walker(at), &ghost) {
            self.look_at_walker(at);
            // Whoever hurries back to work only looks up. Its place at the table opens the session.
            if self.walks[i].back && self.walks[i].errand == Errand::None {
                self.click = Some(Click { time: ticks, at, on_floor: false });
                return None;
            }
        }
        let (session, on_sofa) = (self.hit(at), self.is_on_sofa(at));
        self.click = Some(Click { time: ticks, at, on_floor: session.is_none() && !on_sofa });
        Some(if let Some(ghost) = ghost {
            SceneEvent::RemoveClicked(ghost)
        } else if let Some(session) = session {
            let agent = self.hit_helper(at, &session);
            // Whoever is on the card already comes close again after "Whole room" or a drag.
            if self.focus.is_free && self.focus.key.as_deref() == Some(session.key()) {
                (self.focus.is_free, self.focus.glides) = (false, true);
            }
            SceneEvent::SessionClicked(Some(session), agent)
        } else if on_sofa {
            SceneEvent::SofaClicked
        } else {
            SceneEvent::SessionClicked(None, None)
        })
    }

    /// Whoever walks to the sofa or has to do with the whiteboard stops and looks up for as long as its card is open. Someone on the way back
    /// from the sofa only stops for a moment.
    fn look_at_walker(&mut self, at: Point) {
        let (Some(i), time) = (self.hit_walker(at), self.seconds()) else { return };
        // Whoever leaves the room has no card any more.
        let only_looks = self.walks[i].leaves || self.walks[i].back && self.walks[i].errand == Errand::None;
        if only_looks { self.walks[i].look_up(time) } else { self.walks[i].hold_still(time) }
        self.is_stale = true;
    }

    fn stop_waiting(&mut self) {
        if let Some((sessions, resting, kept)) = self.waiting.take() {
            self.set_sessions(&sessions, &resting, &kept);
        }
    }

    pub fn pointer_left(&mut self) {
        self.is_pointer_over = false;
        self.hovered = None;
        self.is_stale = true;
    }

    /// Something else took the mouse while a button was down.
    pub fn capture_lost(&mut self) {
        (self.pressed_at, self.dragging) = (None, false);
        self.stop_waiting();
    }

    /// `by`: how many steps of the wheel, above zero to come closer.
    pub fn wheel(&mut self, at: Point, by: f64) {
        self.zoom_by(1.15f64.powf(by), at);
    }

    pub fn cursor(&self) -> SceneCursor {
        self.cursor
    }
}
