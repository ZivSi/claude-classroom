//! Someone on the way between a seat and the sofa: slowly there, briskly back when there is work again. In serious mode, out of
//! the room instead.

use crate::figure::Figure;
use crate::iso::{Camera, P3};
use crate::whiteboard::Stand;
use crate::{lounge, serious, spotlight, stride};
use classroom_core::Session;
use classroom_gfx::{between, Canvas, Color, Matrix, Point};
use std::f64::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::Arc;

const RISE_TIME: f64 = 0.8;
const JUMP_TIME: f64 = 0.75;
/// How long it stands still and looks at whoever has clicked it, and how long it takes to turn.
const LOOK_TIME: f64 = 3.0;
const TURN_TIME: f64 = 0.35;
/// Whoever leaves the room fades away on the last part of the way, so long.
const FADING: f64 = 80.0;

/// Whether somebody who walks as if on the way back to work goes to the whiteboard first (`whiteboard.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Errand {
    None,
    /// Or stands there.
    ToBoard,
    FromBoard,
}

pub struct Walk {
    pub session: Arc<Session>,
    figure: Rc<Figure>,
    /// Over the floor of the room, from the seat to the sofa or the other way.
    path: Vec<P3>,
    /// Its place on the sofa, a number in `lounge::SPOTS`.
    pub spot: usize,
    /// On the way back to work.
    pub back: bool,
    /// Out of the room for good, in serious mode. Its way ends there, and not at the sofa.
    pub leaves: bool,
    /// In seconds.
    start: f64,
    /// Size at the start. They get smaller towards the sofa.
    from: f64,
    lengths: Vec<f64>,
    total: f64,
    /// How far it had come when it last had to look for another way, or none if it never had to.
    before: Option<f64>,
    /// Its place on the sofa is not free before that time.
    hold: f64,
    /// It stands still and looks at the person from the first of these times to the second.
    look: (f64, f64),
    /// Somebody looks at it, so it stands still. The time at which its walk goes on afterwards.
    held: Option<f64>,
    pub errand: Errand,
    /// It has come to the whiteboard and stands there like that.
    pub(crate) stand: Option<Stand>,
    /// In units per second.
    speed: f64,
    /// It turns at the whiteboard: which way it looked before, and since when it turns.
    turns: Option<(f64, f64)>,
}

/// The same angle, between half a turn to the left and half a turn to the right.
pub(crate) fn half_turn(angle: f64) -> f64 {
    angle - TAU * (angle / TAU).round_ties_even()
}

/// From 0 to 1, gently at both ends.
pub(crate) fn smooth(k: f64) -> f64 {
    k * k * (3.0 - 2.0 * k)
}

impl Walk {
    pub fn new(session: Arc<Session>, figure: Rc<Figure>, path: Vec<P3>, spot: usize, back: bool, start: f64, from: f64) -> Walk {
        let mut walk = Walk { session, figure, path, spot, back, leaves: false, start, from, lengths: Vec::new(), total: 0.0, before: None, hold: 0.0, look: (0.0, 0.0), held: None, errand: Errand::None, stand: None, speed: if back { 170.0 } else { 72.0 }, turns: None };
        walk.measure();
        walk
    }

    /// Somebody gets up to write on the whiteboard.
    pub fn to_board(session: Arc<Session>, figure: Rc<Figure>, path: Vec<P3>, start: f64) -> Walk {
        Walk { errand: Errand::ToBoard, speed: 105.0, ..Walk::new(session, figure, path, 0, true, start, 1.0) }
    }

    /// Somebody gets up and goes out of the room.
    pub fn out(session: Arc<Session>, figure: Rc<Figure>, path: Vec<P3>, start: f64, from: f64) -> Walk {
        Walk { leaves: true, speed: 88.0, ..Walk::new(session, figure, path, 0, false, start, from) }
    }

    /// How much of it is still to be seen, from 0 to 1.
    pub fn shown(&self, time: f64) -> f64 {
        if self.leaves { ((self.total - self.walked(time)) / FADING).clamp(0.0, 1.0) } else { 1.0 }
    }

    /// The way back to the chair, from where it is now.
    pub fn back_from_board(self, path: Vec<P3>, start: f64, speed: f64) -> Walk {
        let turns = Some((self.position(start).2, start));
        Walk { errand: Errand::FromBoard, speed, before: Some(0.0), turns, ..Walk::new(self.session, self.figure, path, 0, true, start, 1.0) }
    }

    /// It is on its feet already.
    pub fn without_rising(self) -> Walk {
        Walk { before: Some(0.0), ..self }
    }

    /// Where it is and its size, or none while it still gets up from its chair.
    pub fn is_on_its_way(&self, time: f64) -> Option<(P3, f64)> {
        let (at, size, _) = self.position(time);
        (self.errand != Errand::ToBoard || self.before.is_some() || self.stand.is_some() || self.walked(time) > 0.0).then_some((at, size))
    }

    /// It is at the whiteboard. It turns to it, and to wherever it looks next there, but never in one jump.
    pub(crate) fn stand_there(&mut self, stand: Stand, time: f64) {
        let before = self.position(time).2;
        if !self.is_turning(time) && half_turn(stand.heading - before).abs() > 0.3 {
            self.turns = Some((before, time));
        }
        self.stand = Some(stand);
    }

    fn is_turning(&self, time: f64) -> bool {
        self.turns.is_some_and(|t| time < t.1 + TURN_TIME)
    }

    /// It is at the whiteboard.
    pub fn has_arrived(&self, time: f64) -> bool {
        self.clock(time) - self.start > self.wait() + self.walk_time()
    }

    /// It looks at whoever has clicked it.
    pub fn looks(&self, time: f64) -> bool {
        self.turned(time) > 0.0
    }

    fn measure(&mut self) {
        self.lengths = self.path.windows(2).map(|w| (w[1] - w[0]).dot(w[1] - w[0]).sqrt()).collect();
        self.total = self.lengths.iter().sum();
    }

    fn walk_time(&self) -> f64 {
        self.total / self.speed
    }

    /// Does not jump onto the sofa before that time. It waits where it is now, or on its chair.
    pub fn wait_until(&mut self, time: f64) {
        self.hold = time;
        self.start += (time - self.start - self.wait() - self.walk_time()).max(0.0);
    }

    /// Somebody has clicked it: it stops and looks at them for a moment. Not while it gets up or jumps.
    pub fn look_up(&mut self, time: f64) {
        if self.stand.is_some() {
            self.look = (if time < self.look.1 { self.look.0 } else { time }, time + LOOK_TIME);
            return;
        }
        let walked = self.walked(time);
        if walked <= 0.0 || walked >= self.total {
            return;
        }
        if self.held.is_some() {
            return;
        }
        let goes_on = time + LOOK_TIME;
        self.start += goes_on - self.clock(time);
        self.look = (if time < self.look.1 { self.look.0 } else { time }, goes_on);
    }

    /// The same, but it stays until `let_go`.
    pub fn hold_still(&mut self, time: f64) {
        self.look_up(time);
        if time < self.look.1 && self.held.is_none() {
            self.held = Some(self.look.1);
        }
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub fn let_go(&mut self, time: f64) {
        let Some(held) = self.held.take() else { return };
        // It turns back first.
        let goes_on = held.max(time + TURN_TIME);
        self.start += goes_on - held;
        self.look.1 = goes_on;
    }

    /// The time for its walk. While it looks at somebody, its way goes on only afterwards.
    fn clock(&self, time: f64) -> f64 {
        self.held.unwrap_or(time.max(self.look.1))
    }

    /// From 0 to 1: how far it has turned to the person.
    fn turned(&self, time: f64) -> f64 {
        let ends = if self.held.is_some() { f64::INFINITY } else { self.look.1 };
        smooth((time - self.look.0).min(ends - time).clamp(0.0, TURN_TIME) / TURN_TIME)
    }

    /// Whether it is just jumping onto the sofa.
    pub fn is_jumping(&self, time: f64) -> bool {
        let time = self.clock(time);
        !self.back && !self.leaves && time - self.start - self.wait() >= self.walk_time()
    }

    /// On the way back it jumps down first, unless it was still walking.
    fn jumps_first(&self) -> bool {
        self.back && self.before.is_none() && self.from <= lounge::SIZE
    }

    /// Until it walks.
    fn wait(&self) -> f64 {
        if self.before.is_some() {
            0.0
        } else if !self.back || self.errand == Errand::ToBoard {
            RISE_TIME
        } else if self.jumps_first() {
            JUMP_TIME
        } else {
            0.0
        }
    }

    pub fn is_over(&self, time: f64) -> bool {
        let time = self.clock(time);
        self.errand != Errand::ToBoard && time - self.start > self.wait() + self.walk_time() + if self.back || self.leaves { 0.0 } else { JUMP_TIME }
    }

    fn walked(&self, time: f64) -> f64 {
        between((self.clock(time) - self.start - self.wait()) * self.speed, 0.0, self.total)
    }

    fn size_at(&self, walked: f64) -> f64 {
        let goal = if self.back || self.leaves { 1.0 } else { lounge::SIZE };
        self.from + (goal - self.from) * if self.total == 0.0 { 1.0 } else { walked / self.total }
    }

    /// The furniture moved, so it takes another way from where it is now.
    /// `find` finds the way from a place in the room, or from the very start if there is none.
    pub fn take_another_way(&mut self, time: f64, find: &dyn Fn(Option<P3>) -> Vec<P3>) {
        let walked = self.walked(time);
        if walked <= 0.0 && self.before.is_none() {
            self.path = find(None);
        } else if walked >= self.total {
            // It is there already, so it only stays beside the sofa or the chair.
            let end = self.path.last().copied().unwrap_or_default();
            let shift = find(Some(end)).last().map_or(P3::default(), |goal| *goal - end);
            for p in &mut self.path {
                *p = *p + shift;
            }
        } else {
            let (at, size, _) = self.position(time);
            self.path = find(Some(at));
            (self.before, self.start, self.from) = (Some(self.before.unwrap_or(0.0) + walked), self.clock(time), size);
            self.measure();
            self.wait_until(self.hold);
            return;
        }
        self.measure();
    }

    /// The whole way is another one now. It goes on from where the same share of the way is behind it.
    pub fn restart_on(&mut self, time: f64, path: Vec<P3>) {
        let time = self.clock(time);
        let since = time - self.start - self.wait(); // Negative while it still gets up
        let jumped = since - self.walk_time();
        let done = self.before.unwrap_or(0.0);
        let share = (done + self.walked(time)) / (done + self.total).max(1.0);
        (self.path, self.before, self.hold) = (path, None, 0.0);
        self.from = if self.back { lounge::SIZE } else { 1.0 };
        self.measure();
        if jumped >= 0.0 {
            self.start = time - self.wait() - self.walk_time() - jumped;
        } else if since >= 0.0 {
            self.start = time - self.wait() - self.walk_time() * share;
        }
    }

    /// Where it is on the floor of the room, its size, and which way it goes.
    pub fn position(&self, time: f64) -> (P3, f64, f64) {
        let (at, size, heading) = self.place(time);
        let heading = match self.turns {
            Some((before, since)) if time < since + TURN_TIME => {
                before + half_turn(heading - before) * smooth(((time - since) / TURN_TIME).clamp(0.0, 1.0))
            }
            _ => heading,
        };
        (at, size, heading)
    }

    fn place(&self, time: f64) -> (P3, f64, f64) {
        if let Some(stand) = self.stand {
            return (stand.at, 1.0, stand.heading);
        }
        let walked = self.walked(time);
        let mut left = walked;
        let last = self.lengths.len().saturating_sub(1);
        for (i, length) in self.lengths.iter().copied().enumerate() {
            if left > length && i < last {
                left -= length;
                continue;
            }
            let way = self.path[i + 1] - self.path[i];
            let mut heading = way.y.atan2(way.x);
            // Turns in the last part before a corner.
            if i < last && length - left < 26.0 {
                let next = self.path[i + 2] - self.path[i + 1];
                heading += half_turn(next.y.atan2(next.x) - heading) * (1.0 - (length - left) / 26.0);
            }
            return (self.path[i] + way * if length == 0.0 { 1.0 } else { (left / length).min(1.0) }, self.size_at(walked), heading);
        }
        (self.path.last().copied().unwrap_or_default(), self.size_at(self.total), 0.0)
    }

    /// 0 while it walks, then up to 1 while it jumps onto the sofa. The other way round when it gets up.
    fn jump(&self, time: f64) -> f64 {
        let time = self.clock(time);
        if self.leaves {
            0.0
        } else if !self.back {
            ((time - self.start - self.wait() - self.walk_time()) / JUMP_TIME).clamp(0.0, 1.0)
        } else if self.jumps_first() {
            (1.0 - (time - self.start) / JUMP_TIME).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// `goal`: where its place on the lounge is in the room.
    pub fn draw(&self, c: &mut Canvas, camera: Camera, time: f64, goal: P3) {
        c.with_opacity(self.shown(time), |c| self.draw_whole(c, camera, time, goal));
    }

    fn draw_whole(&self, c: &mut Canvas, camera: Camera, time: f64, goal: P3) {
        let (at, size, heading) = self.position(time);
        let (left, walked) = (self.total - self.walked(time), self.walked(time) + self.before.unwrap_or(0.0));
        let turned = self.turned(time);
        let heading = heading + half_turn(camera.towards_viewer() - heading) * turned;
        // A few steps to turn around, in fixed steps so that its picture is not made anew every time.
        let own = camera.turned(((heading - PI / 2.0) / 0.1).round_ties_even() * 0.1);
        let swing = (walked.min(left) / 20.0).clamp(0.0, 1.0) * (1.0 - turned);
        // At the whiteboard it goes along what it writes, and its hand is there.
        let (walked, swing) = self.stand.map_or((walked, swing), |s| (s.walked, s.swing * (1.0 - turned)));
        let reach = self.stand.and_then(|s| s.reach).filter(|_| turned == 0.0 && !self.is_turning(time));
        self.figure.reach.set(reach.map(|goal| Camera::new(camera.angle() - own.angle()).rotate(goal - at)));
        let foot = camera.project(at);
        let jump = self.jump(time);
        if jump > 0.0 {
            let (tilt, shift) = lounge::landing(camera, &lounge::SPOTS[self.spot], self.figure.floats());
            let goal = camera.project(goal) + shift;
            let k = smooth(jump);
            let over = foot + (goal - foot) * k;
            let place = over - Point::new(0.0, if self.figure.floats() { 12.0 } else { 70.0 } * 4.0 * jump * (1.0 - jump));
            shadow(c, over, size, 0.6);
            c.with_transform(Matrix::scale(size, size) * Matrix::rotate(tilt * k) * Matrix::translate(place.x, place.y), |c| {
                spotlight::mark(c, &self.session, stride::DROP * (1.0 - k));
                self.figure.draw_walking(c, if jump > 0.55 { camera } else { own }, walked, 0.4 * (1.0 - jump), time, 1.0 - k, false);
            });
            return;
        }
        shadow(c, foot, size, 1.0);
        // Stands up from the chair
        let sat = !self.back || self.errand == Errand::ToBoard;
        let rise = if !sat || self.before.is_some() { 1.0 } else { ((time - self.start) / RISE_TIME).clamp(0.0, 1.0) };
        c.with_transform(Matrix::scale(size, size) * Matrix::translate(foot.x, foot.y - (rise * PI).sin() * 9.0 * (1.0 - serious::level())), |c| {
            spotlight::mark(c, &self.session, stride::drop() * rise);
            self.figure.greet(&self.session);
            self.figure.draw_walking(c, own, walked, swing, time, rise, turned > 0.5);
        });
    }
}

fn shadow(c: &mut Canvas, at: Point, size: f64, strength: f64) {
    c.with_opacity(strength, |c| {
        c.ellipse(Color::hex("#302F78D0"), None, at, 34.0 * size, 15.0 * size);
        c.ellipse(Color::hex("#301B5AA8"), None, at, 25.0 * size, 11.0 * size);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure::FigureTheme;
    use crate::iso::p3;

    #[test]
    fn stops_when_clicked_looks_up_and_goes_on() {
        let path = vec![P3::default(), p3(720.0, 0.0, 0.0)];
        let new = |back| Walk::new(Arc::default(), Rc::new(Figure::create(FigureTheme::Robots, "a")), path.clone(), 0, back, 100.0, 1.0);
        for back in [false, true] {
            let (undisturbed, mut walk) = (new(back), new(back));
            walk.look_up(100.0); // Too early: it only gets up now.
            assert_eq!(0.0, walk.turned(100.4));
            walk.look_up(102.0);
            let there = walk.position(102.0).0;
            assert_eq!(undisturbed.position(102.0).0, there);
            assert_eq!((there, 1.0), (walk.position(103.5).0, walk.turned(103.5)));
            // Another click, and it stays a little longer.
            walk.look_up(104.0);
            assert_eq!((there, 1.0), (walk.position(106.0).0, walk.turned(106.0)));
            assert_eq!(0.0, walk.turned(107.0));
            for t in [0.5, 1.0, 5.0, 20.0] {
                assert!((undisturbed.position(102.0 + t).0 - walk.position(107.0 + t).0).x.abs() < 1e-6);
                assert_eq!(undisturbed.is_over(102.0 + t), walk.is_over(107.0 + t));
            }
        }
    }

    #[test]
    fn stands_still_as_long_as_somebody_looks_at_it() {
        let figure = Rc::new(Figure::create(FigureTheme::Robots, "a"));
        let mut walk = Walk::new(Arc::default(), figure, vec![P3::default(), p3(720.0, 0.0, 0.0)], 0, false, 0.0, 1.0);
        walk.hold_still(0.2);
        assert!(!walk.is_held(), "it only gets up now");
        walk.hold_still(4.0);
        let there = walk.position(4.0).0;
        for t in [5.0, 60.0, 9000.0] {
            assert_eq!((there, 1.0, false), (walk.position(t).0, walk.turned(t), walk.is_over(t)));
        }
        walk.let_go(9000.0);
        assert_eq!((there, 0.0), (walk.position(9000.35).0, walk.turned(9000.35)));
        assert!((walk.position(9001.35).0.x - there.x - 72.0).abs() < 1e-6);
        // Let go at once: it still looks for a moment.
        walk.hold_still(9002.0);
        walk.let_go(9002.1);
        assert_eq!(1.0, walk.turned(9004.0));
    }

    #[test]
    fn nobody_turns_around_in_one_jump_at_the_whiteboard() {
        let figure = Rc::new(Figure::create(FigureTheme::Robots, "a"));
        let mut walk = Walk::to_board(Arc::default(), figure, vec![P3::default(), p3(300.0, 0.0, 0.0)], 0.0);
        let stand = |heading| Stand { at: p3(300.0, 0.0, 0.0), heading, walked: 0.0, swing: 0.0, reach: None };
        let mut before = walk.position(4.0).2;
        for i in 0..400 {
            let time = 4.0 + i as f64 * 0.02;
            match i {
                0..100 => walk.stand_there(stand(-2.9), time),
                100..200 => walk.stand_there(stand(-1.8), time),
                200 => walk = walk.back_from_board(vec![p3(300.0, 0.0, 0.0), P3::default(), p3(0.0, 90.0, 0.0)], time, 170.0),
                _ => {}
            }
            let now = walk.position(time).2;
            assert!(half_turn(now - before).abs() < 0.35, "{i}: from {before} to {now}");
            before = now;
        }
    }

    #[test]
    fn looks_up_also_when_the_furniture_moves() {
        let figure = Rc::new(Figure::create(FigureTheme::Robots, "a"));
        let mut walk = Walk::new(Arc::default(), figure, vec![P3::default(), p3(720.0, 0.0, 0.0)], 0, false, 0.0, 1.0);
        walk.look_up(5.0);
        let there = walk.position(5.0).0;
        walk.take_another_way(6.0, &|from| vec![from.unwrap_or_default(), p3(720.0, 300.0, 0.0)]);
        assert!((walk.position(7.9).0 - there).x.abs() < 1e-6 && walk.position(9.0).0.x > there.x);
        walk.look_up(10.0);
        let there = walk.position(10.0).0;
        walk.restart_on(11.0, vec![P3::default(), p3(0.0, 720.0, 0.0)]);
        assert_eq!(walk.position(11.0).0, walk.position(12.9).0);
        assert!(there.y > 0.0 && walk.position(14.0).0.y > walk.position(12.9).0.y);
    }
}
