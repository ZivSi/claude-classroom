//! What some do now and then besides their work: a phone call, and a way to the whiteboard and back.

use super::SceneView;
use crate::account_table::Seat;
use crate::floor_plan::Which;
use crate::iso::P3;
use crate::pastime::{has_other_work, is_in_plain_work, lot, Pastime};
use crate::phone::Phone;
use crate::walk::{Errand, Walk};
use crate::{alert_bubble, bubble, label, path_finder, place};
use classroom_core::{SessionStatus, Time, MINUTE};
use classroom_gfx::{Canvas, Matrix, Point, Rect};

impl SceneView {
    /// For tests and pictures: the next picture begins a call, or sends somebody to the whiteboard, if there is anybody for it.
    #[doc(hidden)]
    pub fn call_now(&mut self) {
        self.phone.when.is_wanted = true;
    }
    /// For tests and pictures that have to be the same at any time of day: nobody calls or goes to the board unless they are told to.
    #[doc(hidden)]
    pub fn set_pastimes(&mut self, on: bool) {
        let (calls, visits) = if on { (3 * MINUTE, 4 * MINUTE) } else { (Time::MAX, Time::MAX) };
        (self.phone.when, self.board.when) = (Pastime::new(calls), Pastime::new(visits));
    }
    #[doc(hidden)]
    pub fn write_now(&mut self) {
        self.board.when.is_wanted = true;
    }
    /// Who is on the way to the board, writes there or comes back, and whether they write.
    #[doc(hidden)]
    pub fn writer(&self) -> Option<(&str, bool)> {
        self.walks.iter().find(|w| w.errand != Errand::None).map(|w| (w.session.key(), w.stand.is_some()))
    }
    /// Where on the floor of the room somebody is who walks, or stands at the board.
    #[doc(hidden)]
    pub fn walker_at(&self, key: &str) -> Option<Point> {
        self.walks.iter().find(|w| w.session.key() == key).map(|w| w.position(self.seconds()).0).map(|at| Point::new(at.x, at.y))
    }
    /// Who is on the phone.
    #[doc(hidden)]
    pub fn callers(&self) -> Vec<&str> {
        self.tables.iter().flat_map(|t| t.seats()).filter(|s| s.figure.phone.get().is_some()).map(|s| s.session.key()).collect()
    }
    /// Who has the white coat on.
    #[doc(hidden)]
    pub fn testers(&self) -> Vec<&str> {
        self.tables.iter().flat_map(|t| t.seats()).filter(|s| s.figure.is_testing()).map(|s| s.session.key()).collect()
    }

    /// Before each picture.
    pub(super) fn live(&mut self, time: f64, now: Time) {
        if self.phone.is_busy(now) {
            let mut phone = std::mem::replace(&mut self.phone, Phone::new());
            let all = self.tables.iter().flat_map(|t| t.seats().iter().filter(|s| t.is_here(s)));
            phone.update(&self.idlers(time, now), all, time, now);
            self.phone = phone;
        }
        let Some(i) = self.walks.iter().position(|w| w.errand == Errand::ToBoard) else {
            self.board.stop(); // Whoever was there has left the room.
            if let (Some(seed), true) = (self.board.when.is_due(now), self.writer().is_none()) {
                self.go_to_board(seed, time, now);
            }
            return;
        };
        let corner = self.in_room(Which::Board, P3::default());
        let (walk, board) = (&mut self.walks[i], &mut self.board);
        let is_calm = walk.session.status_at(now) == SessionStatus::Working;
        // Whoever begins to test goes back to the table, and puts the coat on there.
        let is_at_work = is_calm && !has_other_work(&walk.session, now);
        if is_at_work && !walk.has_arrived(time) {
            return;
        }
        if is_at_work && !board.is_used() {
            board.begin(&walk.session, now as u64, time, now);
        }
        if is_at_work && !board.advance(time, walk.looks(time)) {
            walk.stand_there(board.stand(corner), time);
            return;
        }
        board.stop();
        let walk = self.walks.remove(i);
        // Nobody walks who is a ghost now.
        if let (true, Some((table, (chair, behind)))) = (walk.session.status_at(now) != SessionStatus::Gone, self.way_out(walk.session.key())) {
            let mut path = path_finder::find(walk.position(time).0, self.in_room(table, behind), &self.furniture());
            path.push(self.in_room(table, chair));
            // Whoever needs the person hurries.
            let speed = match (is_calm, self.is_serious) {
                (true, false) => 170.0,
                (false, false) => 360.0,
                (true, true) => 105.0,
                (false, true) => 170.0,
            };
            self.walks.push(walk.back_from_board(path, time, speed));
        }
        self.mark_walkers();
    }

    /// Everybody who could do something else for a moment, where they are in the room, and whether they have a hand free right now.
    fn idlers(&self, time: f64, now: Time) -> Vec<(P3, &Seat, bool)> {
        let mut all = Vec::new();
        for (i, table) in self.tables.iter().enumerate() {
            let (corner, busy) = (self.in_room(Which::Table(i), P3::default()), table.busy());
            for seat in table.seats().iter().filter(|s| table.is_here(s) && is_in_plain_work(s, now)) {
                // The coat has to be off again, and the notebook gone.
                let is_free = seat.figure.kit() <= 0.0 && !busy.contains(&Some(seat.number)) && seat.figure.phone.get().is_none() && !seat.figure.slams(time);
                all.push((corner + seat.position, seat, is_free));
            }
        }
        all
    }

    fn go_to_board(&mut self, seed: u64, time: f64, now: Time) {
        // The same one in every window. If they have no hand free, the board waits a moment.
        let chosen = self.idlers(time, now).into_iter().min_by_key(|(_, s, _)| lot(seed, s.session.key())).filter(|s| s.2);
        let chosen = chosen.map(|(_, s, _)| (s.session.clone(), s.figure.clone()));
        let Some((session, figure)) = chosen.filter(|_| self.places().any(|p| p.0 == Which::Board)) else { return };
        self.board.when.begin(now);
        let path = self.way_to_board(session.key(), None, &self.furniture());
        self.walks.push(Walk::to_board(session, figure, path, time));
        self.mark_walkers();
    }

    /// `here`: where someone is now. None: they still sit.
    pub(super) fn way_to_board(&self, key: &str, here: Option<P3>, furniture: &[Rect]) -> Vec<P3> {
        let goal = self.in_room(Which::Board, self.board.approach());
        match (here, self.way_out(key)) {
            (None, Some((table, (chair, behind)))) => {
                let mut way = vec![self.in_room(table, chair)];
                way.extend(path_finder::find(self.in_room(table, behind), goal, furniture));
                way
            }
            (here, _) => path_finder::find(here.unwrap_or(goal), goal, furniture),
        }
    }

    /// The tables have to know whose chair is empty, and whose label is with them and not at the chair.
    pub(super) fn mark_walkers(&mut self) {
        for table in &mut self.tables {
            let state = table.state_mut();
            state.walking.clear();
            state.walking.extend(self.walks.iter().filter(|w| w.back).map(|w| w.session.key().to_owned()));
            state.strolls = self.walks.iter().find(|w| w.errand != Errand::None).map(|w| w.session.key().to_owned());
        }
    }

    /// The middle of the label below somebody on the way to the board or back.
    fn label_of(&self, walk: &Walk, at: P3, now: Time) -> Point {
        let high = label::shown(Point::default(), &walk.session, walk.session.status_at(now), now).h;
        self.camera.project(at) + Point::new(0.0, 14.0 + high / 2.0)
    }

    pub(super) fn is_on_label(&self, walk: &Walk, at: P3, point: Point) -> bool {
        let (now, session) = (self.now(), &walk.session);
        walk.errand != Errand::None && label::shown(self.label_of(walk, at, now), session, session.status_at(now), now).contains(point)
    }

    /// Whether a point of the window is on the × of that label.
    pub(super) fn is_on_close(&self, walk: &Walk, point: Point) -> bool {
        let (now, session) = (self.now(), &walk.session);
        let (status, at) = (session.status_at(now), walk.position(self.seconds()).0);
        let Some(point) = self.view().invert().map(|m| m.apply(point)) else { return false };
        walk.errand != Errand::None && label::has_close(session, status) && label::close_area(self.label_of(walk, at, now), session, status, now).contains(point)
    }

    /// The label and the bubble go with them. At the board there is no bubble: it would be over what they write.
    pub(super) fn draw_stroller(&self, c: &mut Canvas, view: Matrix, walk: &Walk, at: P3, time: f64, now: Time) {
        let is_it = |key: &Option<String>| key.as_deref() == Some(walk.session.key());
        // As with the others, there are no words behind the strip of the teacher.
        let shows = |top: f64| self.strip_end().map_or(1.0, |end| 1.0 - self.adviser.presence() * (1.0 - place::below(view.apply(Point::new(0.0, top)).y, end)));
        c.with_transform(view, |c| {
            let foot = self.camera.project(at);
            let status = walk.session.status_at(now);
            if status == SessionStatus::NeedsYou {
                alert_bubble::draw(c, foot + Point::new(0.0, 30.0), time);
            }
            let middle = self.label_of(walk, at, now);
            c.with_opacity(shows(label::shown(middle, &walk.session, status, now).y), |c| {
                label::draw(c, middle, &walk.session, now, time, is_it(&self.selected_key), is_it(&self.hovered), None)
            });
            if walk.stand.is_none() && status == SessionStatus::Working {
                let (tip, action) = (foot + Point::new(-4.0, -132.0), bubble::words(&walk.session, now));
                c.with_opacity(shows(bubble::area(tip, action, false).y), |c| bubble::draw(c, tip, action, false, time));
            }
        });
    }
}
