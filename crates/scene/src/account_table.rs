//! One account: a shared table with a chair and a figure for each session.

use crate::crew::{Crew, Member};
use crate::figure::{typing_hold, Figure};
use crate::iso::{p3, Camera, Outline, Sprite, P3};
use crate::merge;
use crate::place::{Place, Scene};
use crate::table_shape::{TableShape, Wing, DEPTH, PITCH};
use crate::table_state::TableState;
use crate::together::{self, Moment};
use crate::{alert_bubble, bubble, drinks, dust, failure, ghost, label, night, paint, shared_screen, spotlight};
use crate::sorting::sort_by;
use classroom_core::{Session, SessionStatus, Time};
use classroom_gfx::{Canvas, Color, Matrix, Picture, Point, Rect, Size, Text, Weight};
use std::cell::{Cell, OnceCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

const TOP_Z: f64 = 82.0;
/// The number of sessions, and the name above it if there is one.
const LINE_HEIGHT: f64 = 30.0;
const TITLE_HEIGHT: f64 = 32.0;
const DRINKS_X: f64 = -58.0;
const WOOD: Color = Color::hex("#F0BC80");
const METAL: Color = Color::hex("#7F97B3");
const FOOT: Color = Color::hex("#22324A");
const AHEAD: P3 = p3(0.0, 1.0, 0.0);

pub struct Seat {
    pub session: Arc<Session>,
    pub figure: Rc<Figure>,
    /// Counted along the table. Even ones are on the first side, odd ones on the second.
    pub number: usize,
    /// On the second side of its part of the table.
    pub second: bool,
    /// Where the session itself sits.
    pub position: P3,
    /// The middle of its place, where a shared screen stands.
    pub middle: P3,
    /// Whether it has subagents.
    pub has_crew: bool,
    /// Which straight part of the table it is at.
    pub wing: usize,
    /// Which way it looks.
    pub turn: Camera,
}

impl Seat {
    /// From how the seat's occupant sees it to the table: X to their left, Y ahead.
    pub fn turn(&self, x: f64, y: f64, z: f64) -> P3 {
        self.turn.rotate(p3(x, y, z))
    }

    /// A little closer to the table than the session, because helpers are smaller.
    fn helper_position(&self, m: &Member) -> P3 {
        self.middle + self.turn(m.x, 12.0, 0.0)
    }

    fn status_of(&self, m: &Member) -> SessionStatus {
        if m.leaving {
            SessionStatus::Finished
        } else if self.session.questions.iter().any(|q| q.agent == m.id) {
            SessionStatus::NeedsYou
        } else {
            SessionStatus::Working
        }
    }

    /// Runs tests, in the laboratory.
    pub fn is_testing(&self, now: Time) -> bool {
        self.session.is_testing(now)
    }

    /// The sign of an error, above the head.
    fn has_sign(&self, now: Time) -> bool {
        self.session.status_at(now) == SessionStatus::Failed
    }

    fn asks(&self) -> bool {
        self.session.status == SessionStatus::NeedsYou
    }

    /// How much room its label leaves for what is above the head.
    fn label_lift(&self, now: Time) -> f64 {
        if self.has_sign(now) {
            1.0 + label::above_one_line(&self.session, now) / 2.0 / bubble::SPACE
        } else if self.session.status_at(now) == SessionStatus::Gone {
            0.6 // Its halo
        } else if self.asks() {
            0.5 // The circle around it
        } else {
            0.24 // The tail
        }
    }

    /// The area in which a click means its figure.
    fn body(&self, camera: Camera, offset: P3) -> Rect {
        let foot = camera.project(self.position + offset);
        Rect::new(foot.x - 45.0, foot.y - 165.0, 95.0, 135.0)
    }
}

/// `lengths`: the lengths of the straight parts for which it was made.
pub(crate) struct Furniture {
    lengths: Vec<f64>,
    shadow: Sprite,
    parts: Vec<Sprite>,
}

struct Chairs {
    chair: Sprite,
    /// A separate model, because it comes before or after the figure.
    back: Sprite,
    stool: Sprite,
}

thread_local! {
    static CHAIRS: Chairs = build_chairs();
}

pub struct AccountTable {
    pub name: String,
    /// What stands above it: nothing for the only table, and otherwise a short name, so that no email address is in the way.
    pub title: String,
    /// In serious mode there is none, and nothing says who rests there.
    pub has_sofa: bool,
    state: TableState,
    total: usize,
    shape: TableShape,
    final_shape: OnceCell<TableShape>,
    seats: Vec<Seat>,
    /// For which time the current moment was worked out.
    moment_at: Cell<f64>,
}

impl AccountTable {
    /// `sessions`: at least one, all of one account. `figure` supplies the figure for a session or, with an id, for one of its
    /// subagents, so that it can be reused between updates. `kept` has the keys of those who are on the sofa, but whose chair stays free.
    pub fn new(mut state: TableState, sessions: &[Arc<Session>], figure: &mut dyn FnMut(&Session, &str) -> Rc<Figure>, kept: &HashSet<String>) -> AccountTable {
        let now = classroom_core::time::now();
        state.seat(sessions, now);
        // The newest name wins if the computers disagree about the label.
        let newest = sessions.iter().rev().max_by_key(|s| s.last_seen);
        let name = newest.map(|s| s.account_name.as_str()).filter(|n| !n.is_empty()).unwrap_or("Unknown account").to_owned();
        let here = || sessions.iter().filter(|s| !kept.contains(s.key()));
        // The teams first: nobody in a team gets a colour that is taken, so the order decides who looks how.
        for s in here() {
            let mut agents = |agent: &str| figure(s, agent);
            state.set_crew(s, &mut agents, now);
        }
        // Seats alternate between the long sides, so both fill evenly.
        let mut seats = Vec::with_capacity(sessions.len());
        for s in here() {
            let who = figure(s, "");
            let Some(number) = state.set_desk(s, &who) else { continue };
            seats.push(Seat {
                session: s.clone(),
                figure: who,
                number,
                second: number % 2 == 1,
                position: P3::default(),
                middle: P3::default(),
                has_crew: false,
                wing: 0,
                turn: Camera::new(0.0),
            });
        }
        state.give_can(here().map(|s| &**s));
        let shape = TableShape::new(&state.account_id, state.columns, |seat| state.room_of(seat, false));
        let mut table = AccountTable { title: name.clone(), name, has_sofa: true, state, total: sessions.len(), shape, final_shape: OnceCell::new(), seats, moment_at: Cell::new(f64::NAN) };
        table.arrange();
        table
    }

    pub fn account_id(&self) -> &str {
        &self.state.account_id
    }

    pub fn seats(&self) -> &[Seat] {
        &self.seats
    }

    pub fn state(&self) -> &TableState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut TableState {
        &mut self.state
    }

    /// For the table that takes its place.
    pub fn into_state(self) -> TableState {
        self.state
    }

    /// Works out where everybody sits right now.
    fn arrange(&mut self) {
        self.final_shape.take();
        for s in &mut self.seats {
            let (wing, middle, angle) = self.shape.seat(s.number);
            let crew = self.state.crew(s.number);
            (s.middle, s.wing, s.turn, s.has_crew) = (middle, wing.index, Camera::new(angle), crew.is_some());
            s.position = middle + s.turn(crew.map_or(0.0, |c| c.main_x), 0.0, 0.0);
        }
        self.build_furniture();
    }

    /// Lets the table grow or shrink towards the length it needs. Returns true if it moved.
    pub fn grow(&mut self, seconds: f64) -> bool {
        if !self.state.grow(seconds) {
            return false;
        }
        let state = &self.state;
        self.shape = TableShape::new(&state.account_id, state.columns, |seat| state.room_of(seat, false));
        self.arrange();
        true
    }

    /// Somebody blinks or floats, although nobody works.
    pub fn is_anybody_awake(&self, now: Time) -> bool {
        self.seats.iter().any(|s| !matches!(s.session.status_at(now), SessionStatus::Idle | SessionStatus::Quiet) || s.session.gone_since(now).is_some())
    }

    /// Everybody sits, and nothing grows any more.
    pub fn settle(&mut self) {
        // The table, then its places, then those who sit down there.
        for _ in 0..4 {
            self.grow(1000.0);
        }
    }

    fn plate_height(&self) -> f64 {
        LINE_HEIGHT + if self.title.is_empty() { 0.0 } else { TITLE_HEIGHT }
    }

    fn crew(&self, seat: &Seat) -> Option<&Crew> {
        self.state.crew(seat.number)
    }

    fn helpers(&self, seat: &Seat) -> &[Member] {
        self.crew(seat).map_or(&[], |c| &c.members)
    }

    fn crew_width(&self, seat: &Seat) -> f64 {
        self.crew(seat).map_or(1.0, |c| c.width)
    }

    /// Not still on the way back from the sofa.
    pub(crate) fn is_here(&self, seat: &Seat) -> bool {
        !self.state.walking.contains(seat.session.key())
    }

    /// Its label is not at its chair, but with it at the whiteboard.
    fn strolls(&self, seat: &Seat) -> bool {
        self.state.strolls.as_deref() == Some(seat.session.key())
    }

    /// The numbers of the two who do something together.
    pub(crate) fn busy(&self) -> [Option<usize>; 2] {
        self.state.together.borrow().current.map_or([None; 2], |m| [Some(m.first.number), Some(m.second.number)])
    }

    /// Where someone stands who gets up from their chair: the chair itself, and a place behind it.
    pub fn way_out(&self, key: &str) -> Option<(P3, P3)> {
        let (_, chair, angle) = self.shape.seat(self.state.find_seat(key)?);
        Some((chair, chair + Camera::new(angle).rotate(p3(0.0, -62.0, 0.0))))
    }

    /// How much of a column fits on the table: chairs fade in and out while the length changes.
    fn presence(&self, column: usize) -> f64 {
        ((self.state.columns - column as f64) * 2.0 - 1.0).clamp(0.0, 1.0)
    }

    /// Whether the table is not still growing towards a seat.
    fn is_settled(&self, seat: &Seat) -> bool {
        self.presence(seat.number / 2) >= 0.9
    }

    /// What goes on between two of them in this picture.
    fn moment(&self, scene: &Scene) -> Option<Moment> {
        let mut together = self.state.together.borrow_mut();
        if self.moment_at.replace(scene.time) != scene.time {
            let moment = together.at(self.seats.iter().filter(|s| self.is_here(s)), scene.time, scene.now);
            let busy = |s: &&Seat| moment.is_some_and(|m| [m.first.number, m.second.number].contains(&s.number));
            self.seats.iter().filter(busy).for_each(|s| spotlight::wait(&s.session));
        }
        together.current
    }

    fn build_furniture(&mut self) {
        let wings = &self.shape.wings;
        // The same table as before the update, most of the time.
        if self.state.furniture.as_ref().is_some_and(|f| f.lengths.iter().copied().eq(wings.iter().map(|w| w.length))) {
            return;
        }
        // Soft shadow: several see-through layers, each a little larger. In one piece, or it would be darker at the corners.
        let mut shadow = Sprite::new();
        for i in 0..7 {
            let grow = 34.0 - i as f64 * 9.0;
            let outline: Vec<P3> = self.shape.around(grow - 30.0, 70.0 + grow, 50.0 + grow, 45.0 + grow, 60.0).iter().map(|p| p3(p.x, p.y, 0.0)).collect();
            shadow.mark(outline, p3(0.0, 0.0, 1.0), Color::hex("#174A92E0"));
        }
        self.state.furniture = Some(Furniture { lengths: wings.iter().map(|w| w.length).collect(), shadow, parts: wings.iter().map(build_part).collect() });
    }

    fn draw_top(&self, c: &mut Canvas, scene: &Scene, w: &Wing, moment: Option<&Moment>) {
        let (camera, time, now) = (scene.camera, scene.time, scene.now);
        if let Some(part) = self.state.furniture.as_ref().and_then(|f| f.parts.get(w.index)) {
            part.draw(c, camera);
        }
        if night::level() > 0.0 {
            c.with_opacity(w.shown, |c| at(c, camera, lamp_at(w), |c| night::draw_lamp(c, camera)));
        }
        let mut seats: Vec<&Seat> = self.seats.iter().filter(|s| s.wing == w.index && is_near(scene, s.middle, self.crew_width(s))).collect();
        sort_by(&mut seats, |a, b| camera.depth(a.position).total_cmp(&camera.depth(b.position)));
        for seat in seats {
            let status = seat.session.status_at(now);
            let own = camera.turned(seat.turn.angle());
            let shared = self.crew(seat).map_or(0.0, |c| c.presence);
            seat.figure.has_mouse.set(shared > 0.5);
            let drinks_in_front = camera.depth(seat.turn(DRINKS_X, 0.0, 0.0)) > 0.0;
            c.with_opacity(self.presence(seat.number / 2) * if status == SessionStatus::Gone { 0.45 } else { 1.0 }, |c| {
                if !drinks_in_front {
                    self.draw_things(c, camera, own, seat, status, now);
                }
                // Hands lie between the figure and the lid of its computer.
                if own.facing(AHEAD) > 0.0 {
                    self.draw_kits(c, camera, own, seat);
                    self.draw_hands(c, camera, own, seat, status, time, moment);
                    self.draw_computer(c, camera, own, seat, status, time);
                } else {
                    self.draw_computer(c, camera, own, seat, status, time);
                    self.draw_kits(c, camera, own, seat);
                    self.draw_hands(c, camera, own, seat, status, time, moment);
                }
                if drinks_in_front {
                    self.draw_things(c, camera, own, seat, status, now);
                }
            });
        }
    }

    /// Beside its place, on the side away from the mouse.
    fn draw_things(&self, c: &mut Canvas, camera: Camera, own: Camera, seat: &Seat, status: SessionStatus, now: Time) {
        let has_can = self.state.has_can(seat.session.key());
        if has_can || seat.session.fullness().is_some_and(|f| !drinks::earns_can(f)) {
            let edge = match self.crew(seat) {
                None => seat.position + seat.turn(DRINKS_X, 78.0, TOP_Z),
                Some(crew) => seat.middle + seat.turn(DRINKS_X - (crew.width - 1.0) * PITCH / 2.0, 78.0, TOP_Z),
            };
            at(c, camera, edge, |c| if has_can { drinks::draw_can(c, own) } else { drinks::draw_mug(c, own) });
        }
        let dust = if status == SessionStatus::Working { 0.0 } else { dust::level(now - seat.session.last_seen) };
        if dust <= 0.0 {
            return;
        }
        at(c, camera, seat.position + seat.turn(0.0, 74.0, TOP_Z), |c| dust::draw(c, dust, 58.0, 25.0));
        at(c, camera, seat.position + seat.turn(20.0, 70.0, TOP_Z + 30.0), |c| dust::draw_web(c, dust, 46.0));
    }

    fn draw_kits(&self, c: &mut Canvas, camera: Camera, own: Camera, seat: &Seat) {
        let Some(chair) = self.state.chair(seat.number) else { return };
        let (Some(crew), Some(desk)) = (&chair.crew, &chair.desk) else { return };
        c.with_opacity(crew.presence, |c| at(c, camera, seat.position + seat.turn(0.0, 53.0, TOP_Z), |c| desk.kit.draw(c, own)));
        for m in &crew.members {
            c.with_opacity(m.presence * merge::furniture(m.merge), |c| at(c, camera, seat.helper_position(m) + seat.turn(0.0, 40.0, TOP_Z), |c| m.kit.draw(c, own)));
        }
    }

    fn draw_hands(&self, c: &mut Canvas, camera: Camera, own: Camera, seat: &Seat, status: SessionStatus, time: f64, moment: Option<&Moment>) {
        if !self.is_here(seat) {
            return;
        }
        let place = seat.position + moment.map_or(P3::default(), |m| m.offset_of(seat.number));
        let goal = moment.and_then(|m| m.reach_of(seat.number));
        seat.figure.reach.set(goal.map(|goal| Camera::new(-seat.turn.angle()).rotate(goal - place)));
        at(c, camera, place, |c| c.with_transform(self.swallow(seat), |c| seat.figure.draw_hands(c, own, status, time)));
        for m in self.helpers(seat).iter().filter(|m| m.merge <= 0.0) {
            helper(c, camera, seat, m, |c| m.figure.draw_hands(c, own, seat.status_of(m), time));
        }
    }

    fn draw_computer(&self, c: &mut Canvas, camera: Camera, own: Camera, seat: &Seat, status: SessionStatus, time: f64) {
        let Some(chair) = self.state.chair(seat.number) else { return };
        let shared = chair.crew.as_ref().map_or(0.0, |c| c.presence);
        // Seen from behind, it moves aside and forward so that its user does not hide the screen.
        let aside = (-own.facing(AHEAD) / 0.6).clamp(0.0, 1.0);
        if let (true, Some(desk)) = (shared < 1.0, &chair.desk) {
            let mut place = p3(16.0 * aside, 68.0 + 22.0 * aside, TOP_Z);
            let typing = if self.is_here(seat) { seat.figure.typing(status, time) } else { None }.unwrap_or_default();
            place = typing_hold(own, place, typing.lift) + p3(0.0, 0.0, typing.jump);
            // It goes before the laboratory comes, which is drawn with the hands.
            c.with_opacity((1.0 - shared) * (1.0 - 2.0 * seat.figure.kit()), |c| {
                at(c, camera, seat.position + seat.turn(place.x, place.y, place.z), |c| {
                    if typing.lift > 0.12 { desk.computer.draw_held(c, own) } else { desk.computer.draw(c, own, status, seat.session.waits && status == SessionStatus::Working, time) }
                })
            });
        }
        if let Some(crew) = &chair.crew {
            let team: Vec<Color> = std::iter::once(seat.figure.color()).chain(crew.members.iter().map(|m| m.figure.color())).collect();
            c.with_opacity(shared, |c| at(c, camera, seat.middle + seat.turn(0.0, 100.0, TOP_Z), |c| shared_screen::draw_screen(c, own, status, time, &team)));
        }
    }

    fn draw_side(&self, c: &mut Canvas, scene: &Scene, w: &Wing, second: bool, moment: Option<&Moment>) {
        let (camera, time, now) = (scene.camera, scene.time, scene.now);
        let own = camera.turned(w.facing(second));
        // From far to near. They stand in a row, so it is one way or the other.
        let depth = |column: usize| camera.depth(w.seat(column as f64, second));
        let backwards = depth(0) > depth(w.count - 1);
        for i in 0..w.count {
            let in_wing = if backwards { w.count - 1 - i } else { i };
            let column = w.first + in_wing;
            let presence = self.presence(column);
            if presence <= 0.0 {
                continue;
            }
            let number = column * 2 + second as usize;
            let seat = self.seats.iter().find(|s| s.number == number);
            let chair = w.seat(in_wing as f64, second);
            let place = seat.map_or(chair, |s| s.position);
            if !is_near(scene, seat.map_or(chair, |s| s.middle), seat.map_or(1.0, |s| self.crew_width(s))) {
                continue;
            }
            c.with_opacity(presence, |c| {
                let mut helpers: Vec<(f64, &Seat, &Member)> = Vec::new();
                if let Some(seat) = seat {
                    helpers.extend(self.helpers(seat).iter().map(|m| (camera.depth(seat.helper_position(m)), seat, m)));
                    sort_by(&mut helpers, |a, b| a.0.total_cmp(&b.0));
                }
                let nearer = helpers.partition_point(|h| h.0 < camera.depth(place));
                for (_, seat, m) in &helpers[..nearer] {
                    draw_helper(c, camera, own, seat, m, time);
                }
                at(c, camera, place, |c| {
                    CHAIRS.with(|s| s.chair.draw(c, own));
                    let behind = own.facing(AHEAD) > 0.0;
                    if behind {
                        CHAIRS.with(|s| s.back.draw(c, own));
                    }
                    if let Some(seat) = seat.filter(|s| self.is_here(s)) {
                        let status = seat.session.status_at(now);
                        seat.figure.greet(&seat.session);
                        // Not in the middle of something that it does with another one.
                        let is_free = seat.figure.phone.get().is_none() && moment.is_none_or(|m| m.first.number != number && m.second.number != number);
                        seat.figure.dress(is_free && seat.is_testing(now), own, time, number);
                        seat.figure.plan(is_free && seat.session.is_planning(now), own, time, number);
                        seat.figure.wait(is_free && seat.session.is_waiting(now), time, number);
                        if status == SessionStatus::Gone {
                            spotlight::mark(c, &seat.session, -12.0);
                            ghost::draw(c, own, &seat.figure, time);
                        } else {
                            let shift = camera.project(moment.map_or(P3::default(), |m| m.offset_of(seat.number)));
                            c.with_transform(self.swallow(seat) * Matrix::translate(shift.x, shift.y), |c| {
                                spotlight::mark(c, &seat.session, 0.0);
                                seat.figure.draw_at_table(c, own, status, time);
                            });
                        }
                    }
                    if !behind {
                        CHAIRS.with(|s| s.back.draw(c, own));
                    }
                });
                for (_, seat, m) in &helpers[nearer..] {
                    draw_helper(c, camera, own, seat, m, time);
                }
            });
        }
    }

    fn swallow(&self, seat: &Seat) -> Matrix {
        merge::swallow(self.crew(seat).map_or(0.0, |c| c.pop))
    }

    /// Agents on their way back into their session. Above the table, so that nothing covers them.
    fn draw_merging(&self, c: &mut Canvas, scene: &Scene, w: &Wing, second: bool) {
        for seat in self.seats.iter().filter(|s| s.wing == w.index && s.second == second) {
            let Some(crew) = self.crew(seat) else { continue };
            let (camera, to) = (scene.camera, scene.camera.project(seat.position));
            for m in crew.members.iter().filter(|m| m.merge > 0.0) {
                let from = camera.project(seat.helper_position(m));
                merge::draw(c, camera.turned(seat.turn.angle()), m, from, to, HELPER_SIZE, scene.time);
            }
            if crew.pop > 0.0 {
                merge::draw_pop(c, to, crew.pop, crew.pop_color);
            }
        }
    }

    fn draw_alerts(&self, c: &mut Canvas, scene: &Scene, w: &Wing, second: bool) {
        for seat in &self.seats {
            if seat.wing == w.index && seat.second == second && seat.session.status_at(scene.now) == SessionStatus::NeedsYou && !self.strolls(seat) {
                alert_bubble::draw(c, scene.camera.project(seat.position), scene.time);
            }
        }
    }

    /// Just above the head. From behind, a shared screen stands there, so the bubble goes above that.
    fn bubble_tip(&self, camera: Camera, seat: &Seat) -> Point {
        let behind = (-camera.turned(seat.turn.angle()).facing(AHEAD) / 0.6).clamp(0.0, 1.0);
        let screen = behind * self.crew(seat).map_or(0.0, |c| c.presence);
        // A little aside, or its words would be over the eyes of whoever sits on the other side. Where the table is bent, nobody is there.
        let aside = if seat.wing.is_multiple_of(2) { 20.0 * screen } else { 0.0 };
        camera.project(seat.position) + Point::new(-6.0 + aside, -167.0 - 52.0 * screen)
    }

    /// Where a label is if no other one pushes it aside. It glides there when a bubble comes or goes.
    fn label_center(&self, camera: Camera, seat: &Seat, now: Time) -> Point {
        let lift = self.state.chair(seat.number).and_then(|c| c.label_lift.get()).unwrap_or_else(|| seat.label_lift(now));
        label_center(camera, seat.position, seat.turn.angle(), lift)
    }

    /// Where the label of someone is on screen right now.
    fn shown_label(&self, camera: Camera, seat: &Seat, now: Time) -> Point {
        self.label_center(camera, seat, now) + self.state.chair(seat.number).and_then(|c| c.label_shift.get()).unwrap_or_default()
    }

    /// What that label covers.
    fn label_area(&self, camera: Camera, seat: &Seat, now: Time) -> Rect {
        label::shown(self.shown_label(camera, seat, now), &seat.session, seat.session.status_at(now), now)
    }

    /// Labels glide to where they do not cover each other. The way out can change its side while the room turns.
    fn move_labels(&self, scene: &Scene) {
        let step = 1.0 - (-(scene.time - self.state.labels_at.replace(scene.time)).clamp(0.0, 1.0) * 10.0).exp();
        for seat in &self.seats {
            let Some(lift) = self.state.chair(seat.number).map(|c| &c.label_lift) else { continue };
            let goal = seat.label_lift(scene.now);
            let way = goal - lift.get().unwrap_or(goal);
            lift.set(Some(if way.abs() < 0.01 { goal } else { goal - way * (1.0 - step) }));
        }
        let goals = self.label_goals(scene.camera, scene.now);
        for chair in self.state.chairs() {
            let goal = goals.iter().find(|g| g.0 == chair.number).map(|g| g.1);
            chair.label_shift.set(goal.map(|goal| chair.label_shift.get().map_or(goal, |shift| shift + (goal - shift) * step)));
        }
    }

    /// How far each label should move aside, by seat number. At the inside of a corner some would cover each other or a bubble,
    /// above all in a turned room. These push each other away.
    fn label_goals(&self, camera: Camera, now: Time) -> Vec<(usize, Point)> {
        struct Tag {
            number: usize,
            natural: Point,
            center: Point,
            size: Size,
            is_above: bool,
        }
        // Not those whose part of the table is still coming.
        let seats = || self.seats.iter().filter(|s| self.is_settled(s));
        let mut tags: Vec<Tag> = seats()
            .map(|s| {
                let natural = self.label_center(camera, s, now);
                Tag { number: s.number, natural, center: natural, size: label::shown(natural, &s.session, s.session.status_at(now), now).size(), is_above: natural.y < camera.project(s.position).y }
            })
            .collect();
        if self.shape.wings.len() > 1 || camera.angle() != 0.0 || tags.iter().any(|t| t.size.w > label::WIDTH) {
            let all = self.bounds(camera);
            // Bubbles, faces, and whoever waves, with the raised arm
            let bubbles = seats().filter(|s| s.has_sign(now)).map(|s| (self.bubble_tip(camera, s) + Point::new(0.0, -27.0), Size::new(84.0, 40.0)));
            let is_seen = |s: &&Seat| camera.turned(s.turn.angle()).facing(AHEAD) > -0.2;
            let faces = seats().filter(is_seen).map(|s| (camera.project(s.position) + Point::new(-2.0, -112.0), Size::new(60.0, 54.0)));
            let waves = |s: &&Seat| {
                matches!(s.session.status_at(now), SessionStatus::NeedsYou | SessionStatus::Finished) || spotlight::is_on(&s.session)
            };
            // The circle around whoever needs the person, or the arms of the others
            let arms = seats().filter(waves).map(|s| {
                let (foot, asks) = (camera.project(s.position), s.session.status_at(now) == SessionStatus::NeedsYou);
                let area = if asks { alert_bubble::area(foot).inflate(-6.0) } else { Rect::new(foot.x - 66.0, foot.y - 155.0, 132.0, 110.0) };
                (area.center(), area.size())
            });
            let mut fixed: Vec<(Point, Size)> = bubbles.collect();
            let words = fixed.len();
            fixed.extend(faces.chain(arms));
            for round in 0..24 {
                let mut moved = false;
                // Where there is not enough room for everything, words count more than faces.
                let fixed = if round < 16 { &fixed[..] } else { &fixed[..words] };
                for i in 0..tags.len() {
                    for j in 0..i {
                        let wide = tags[i].size.w.max(tags[j].size.w) > label::WIDTH; // It shines, too
                        if let Some(push) = apart(tags[i].center - tags[j].center, (tags[i].size.w + tags[j].size.w) / 2.0 + if wide { 16.0 } else { 4.0 }, (tags[i].size.h + tags[j].size.h) / 2.0 + if wide { 16.0 } else { 5.0 }) {
                            tags[i].center += push * 0.5;
                            tags[j].center -= push * 0.5;
                            moved = true;
                        }
                    }
                    let tag = &mut tags[i];
                    for (center, room) in fixed {
                        let (between, high) = (tag.center - *center, (tag.size.h + room.h) / 2.0);
                        if let Some(push) = apart(between, (tag.size.w + room.w) / 2.0, high) {
                            // Whoever is stuck between two of them goes on past both, away from the table.
                            tag.center += if round < 16 { push } else { Point::new(0.0, if tag.is_above { -high } else { high } - between.y) };
                            moved = true;
                        }
                    }
                    // Everybody still has to see whose it is.
                    let way = tag.center - tag.natural;
                    tag.center = tag.natural + Point::new(way.x.clamp(-90.0, 90.0), way.y.clamp(-80.0, 80.0));
                    if tag.size.w > label::WIDTH {
                        // Only so much of the window is kept for the table.
                        let half = tag.size.w / 2.0 + 14.0;
                        tag.center.x = tag.center.x.min(all.right() - half).max(all.x + half);
                        // Its rays stay below the line above the table.
                        tag.center.y = tag.center.y.max(all.y + self.plate_height() + tag.size.h / 2.0 + 14.0);
                    }
                }
                if !moved {
                    break;
                }
            }
        }
        tags.iter().map(|t| (t.number, t.center - t.natural)).collect()
    }

    /// The one that is drawn on top, among those that fit.
    fn nearest(&self, camera: Camera, fits: impl Fn(&Seat) -> bool) -> Option<&Seat> {
        let depth = |s: &Seat| camera.depth(s.position);
        self.seats.iter().rev().filter(|s| fits(s)).max_by(|a, b| depth(a).total_cmp(&depth(b)))
    }

    fn helper_at(&self, camera: Camera, seat: &Seat, point: Point) -> Option<&Member> {
        let foot = |m: &Member| camera.project(seat.helper_position(m));
        let under = self.helpers(seat).iter().filter(|m| {
            let p = foot(m);
            Rect::new(p.x - 30.0, p.y - 138.0, 60.0, 105.0).contains(point)
        });
        under.min_by(|a, b| (foot(a).x - point.x).abs().total_cmp(&(foot(b).x - point.x).abs()))
    }

    /// The subagent of a session under a point. The session's own label and figure come first.
    pub fn hit_helper(&self, camera: Camera, key: &str, point: Point, now: Time) -> Option<String> {
        let seat = self.seats.iter().find(|s| s.session.key() == key)?;
        if self.label_area(camera, seat, now).contains(point) {
            return None;
        }
        let agent = self.helper_at(camera, seat, point)?;
        let far = |place: P3| (camera.project(place).x - point.x).abs();
        let is_session = seat.body(camera, P3::default()).contains(point) && far(seat.position) < far(seat.helper_position(agent));
        (!is_session).then(|| agent.id.clone())
    }
}

/// Each wing has three parts: its two rows of chairs, and the table itself.
const PARTS: usize = 3;

impl Place for AccountTable {
    fn center(&self) -> P3 {
        let middle = self.shape.area.center();
        p3(middle.x, middle.y, 0.0)
    }

    /// The floor under each part of the table and under each row of chairs, measured from the table's corner.
    fn footprints(&self) -> Vec<Rect> {
        let mut floor = Vec::with_capacity(self.shape.wings.len() * PARTS);
        for w in self.shape.wings.iter().filter(|w| w.shown > 0.0) {
            floor.push(w.floor());
            if self.presence(w.first) > 0.0 {
                floor.extend([w.row(false), w.row(true)]);
            }
        }
        floor
    }

    /// Space the table and its labels need on screen, before scaling. The soft shadow is left out, so shadows of
    /// neighbouring tables may overlap.
    fn bounds(&self, camera: Camera) -> Rect {
        bounds(camera, &self.shape, self.plate_height())
    }

    fn final_bounds(&self, camera: Camera) -> Rect {
        let state = &self.state;
        bounds(camera, self.final_shape.get_or_init(|| TableShape::new(&state.account_id, state.target_columns as f64, |seat| state.room_of(seat, true))), self.plate_height())
    }

    fn is_lively(&self, now: Time, time: f64) -> bool {
        self.state.together.borrow().current.is_some()
            || self.seats.iter().any(|s| matches!(s.session.status_at(now), SessionStatus::Working | SessionStatus::NeedsYou | SessionStatus::Failed))
            || self.seats.iter().any(|s| self.is_here(s) && s.figure.wave(s.session.status_at(now), time) > 0.0)
    }

    fn draw_shadow(&self, c: &mut Canvas, camera: Camera) {
        if let Some(furniture) = &self.state.furniture {
            furniture.shadow.draw(c, camera);
        }
    }

    fn parts(&self, out: &mut Vec<Rect>) {
        for w in self.shape.wings.iter().filter(|w| w.shown > 0.0) {
            out.extend([w.row(false), w.row(true), w.floor()]);
        }
    }

    fn draw_part(&self, index: usize, c: &mut Canvas, scene: &Scene) {
        let Some(w) = self.shape.wings.iter().filter(|w| w.shown > 0.0).nth(index / PARTS) else { return };
        let moment = self.moment(scene);
        // Whoever looks towards the viewer sits behind the table.
        let second_is_behind = scene.camera.turned(w.facing(true)).facing(AHEAD) > 0.0;
        let here = moment.as_ref().filter(|m| m.first.wing == w.index);
        if index % PARTS == 2 {
            self.draw_top(c, scene, w, moment.as_ref());
            if let Some(m) = here.filter(|m| !m.visits() || m.first.second == second_is_behind) {
                together::draw_thing(c, scene.camera, m);
            }
            self.draw_alerts(c, scene, w, second_is_behind); // Before the front row, which covers it.
            self.draw_merging(c, scene, w, second_is_behind);
            return;
        }
        let second = index % PARTS == 1;
        self.draw_side(c, scene, w, second, moment.as_ref());
        if second == second_is_behind {
            return;
        }
        if let Some(m) = here.filter(|m| m.visits() && m.first.second == second) {
            together::draw_thing(c, scene.camera, m);
        }
        self.draw_alerts(c, scene, w, second);
        self.draw_merging(c, scene, w, second);
    }

    /// Everything with text. Drawn after all tables, so that nothing covers it.
    fn draw_labels(&self, c: &mut Canvas, scene: &Scene, selected: Option<&str>, hovered: Option<&str>, ghosts_stay_for: Option<i64>) {
        let (camera, time, now) = (scene.camera, scene.time, scene.now);
        self.move_labels(scene);
        // The table may still be growing towards some.
        let mut seats: Vec<&Seat> = self.seats.iter().filter(|s| self.is_settled(s) && is_near(scene, s.position, 1.0) && !self.strolls(s)).collect();
        sort_by(&mut seats, |a, b| camera.depth(a.position).total_cmp(&camera.depth(b.position)));
        let visit = self.moment(scene).filter(|m| m.visits());
        for seat in &seats {
            // Whoever comes for a high five may stand right under it.
            let opacity = visit.filter(|v| v.second.number == seat.number).map_or(1.0, |v| 1.0 - 0.85 * v.presence());
            let key = Some(seat.session.key());
            let at = self.shown_label(camera, seat, now);
            let opacity = opacity * scene.shows(self.label_area(camera, seat, now).y);
            let head = camera.project(seat.position) + Point::new(-4.0, -88.0);
            c.with_opacity(opacity, |c| label::draw(c, at, head, &seat.session, now, time, key == selected, key == hovered, ghosts_stay_for));
        }
        // Over the labels, which can pass in front while the room is turned.
        for seat in &seats {
            if seat.has_sign(now) {
                let tip = self.bubble_tip(camera, seat);
                c.with_opacity(scene.shows(tip.y - 56.0), |c| failure::draw_sign(c, tip, time));
            }
        }
    }

    fn draw_light(&self, c: &mut Canvas, scene: &Scene) {
        for w in self.shape.wings.iter().filter(|w| w.shown > 0.5) {
            night::draw_light(c, scene.camera.project(lamp_at(w)));
        }
        // Whoever needs the person must not disappear in the dark.
        for seat in self.seats.iter().filter(|s| s.session.status_at(scene.now) == SessionStatus::NeedsYou && !self.strolls(s)) {
            alert_bubble::draw(c, scene.camera.project(seat.position), scene.time);
        }
    }

    fn draw_plate(&self, c: &mut Canvas, camera: Camera, now: Time) {
        let bounds = self.bounds(camera);
        // Long names get smaller letters before they get cut off.
        let natural = Text::new(&self.title, 25.0, night::title(), Weight::Bold, f64::INFINITY).width();
        let size = (25.0 * (bounds.w - 4.0) / natural.max(1.0)).clamp(15.0, 25.0);
        let waiting = self.seats.iter().filter(|s| s.session.status_at(now) == SessionStatus::NeedsYou).count();
        let total = if self.has_sofa { self.total } else { self.seats.len() };
        let mut summary = format!("{total} session{}", if total == 1 { "" } else { "s" });
        if total > self.seats.len() {
            summary += &format!("  ·  {} on the sofa", total - self.seats.len());
        }
        if waiting > 0 {
            summary += &format!("  ·  {waiting} need{} you", if waiting == 1 { "s" } else { "" });
        }
        let stopped = self.seats.iter().filter(|s| s.has_sign(now)).count();
        if stopped > 0 {
            summary += &format!("  ·  {stopped} stopped");
        }
        let title = Text::new(&self.title, size, night::title(), Weight::Bold, bounds.w);
        let line = Text::new(&summary, 16.0, night::subtitle(), Weight::Medium, bounds.w);
        // In a turned room, the name can end up in front of another table.
        if camera.angle() != 0.0 {
            c.rect(night::floor().with_alpha(0xD8), None, Rect::new(bounds.x - 10.0, bounds.y - 6.0, title.width().max(line.width()) + 20.0, self.plate_height() + 2.0), 14.0, 14.0);
        }
        c.text(&title, bounds.top_left());
        c.text(&line, bounds.top_left() + Point::new(0.0, self.plate_height() - LINE_HEIGHT));
    }

    fn plate_area(&self, camera: Camera) -> Rect {
        let bounds = self.bounds(camera);
        Rect::new(bounds.x, bounds.y, (self.title.chars().count() as f64 * 14.0).max(240.0).min(bounds.w), self.plate_height() - 8.0)
    }

    fn taken(&self, camera: Camera, now: Time, out: &mut Vec<Rect>) {
        for seat in &self.seats {
            let own = camera.turned(seat.turn.angle());
            let foot = camera.project(seat.position);
            // With the halo and with raised arms
            let head = 170.0;
            out.push(Rect::new(foot.x - 60.0, foot.y - head, 120.0, head + 4.0));
            out.push(label::area(self.shown_label(camera, seat, now)).union(self.label_area(camera, seat, now)));
            let tip = self.bubble_tip(camera, seat);
            if seat.has_sign(now) {
                out.push(Rect::new(tip.x - 30.0, tip.y - 56.0, 60.0, 56.0));
            }
            if seat.session.status_at(now) == SessionStatus::NeedsYou {
                out.push(alert_bubble::area(foot));
            }
            let aside = (-own.facing(AHEAD) / 0.6).clamp(0.0, 1.0);
            let laptop = camera.project(seat.position + seat.turn(16.0 * aside, 68.0 + 22.0 * aside, TOP_Z));
            out.push(Rect::new(laptop.x - 40.0, laptop.y - 46.0, 80.0, 66.0));
            if self.crew(seat).is_some() {
                let screen = camera.project(seat.middle + seat.turn(0.0, 100.0, TOP_Z));
                out.push(Rect::new(screen.x - 72.0, screen.y - 85.0, 144.0, 110.0));
            }
            for m in self.helpers(seat) {
                let foot = camera.project(seat.helper_position(m));
                let hands = camera.project(seat.helper_position(m) + seat.turn(0.0, 40.0, TOP_Z));
                out.push(Rect::new(foot.x - 36.0, foot.y - 138.0, 72.0, 142.0));
                out.push(Rect::new(hands.x - 30.0, hands.y - 22.0, 60.0, 40.0));
            }
        }
    }

    fn hit(&self, camera: Camera, point: Point, now: Time, labels: bool) -> Option<Arc<Session>> {
        // The nearest first, because it is drawn on top.
        let seat = if labels {
            let sign = |s: &Seat| s.has_sign(now) && Rect::new(-30.0, -56.0, 60.0, 56.0).translate(self.bubble_tip(camera, s)).contains(point);
            let bubble = |s: &Seat| !self.strolls(s) && sign(s);
            self.nearest(camera, bubble).or_else(|| self.nearest(camera, |s| !self.strolls(s) && self.label_area(camera, s, now).contains(point)))
        } else {
            let moment = self.state.together.borrow().current;
            self.nearest(camera, |s| {
                s.body(camera, moment.map_or(P3::default(), |m| m.offset_of(s.number))).contains(point) || self.helper_at(camera, s, point).is_some()
            })
        };
        seat.map(|s| s.session.clone())
    }

    fn hit_close(&self, camera: Camera, point: Point, now: Time) -> Option<Arc<Session>> {
        let on = |s: &&Seat| !self.strolls(s) && label::has_close(&s.session, s.session.status_at(now)) && label::close_area(self.shown_label(camera, s, now), &s.session, s.session.status_at(now), now).contains(point);
        self.seats.iter().find(on).map(|s| s.session.clone())
    }

    fn middle_of(&self, camera: Camera, key: &str) -> Option<Point> {
        let leads = |s: &Session| s.agents.iter().any(|a| a.id == key);
        let seat = self.seats.iter().find(|s| s.session.key() == key).or_else(|| self.seats.iter().find(|s| leads(&s.session)))?;
        // The label can be high above the head, over a bubble or a sign.
        Some(camera.project(seat.position) + Point::new(0.0, -88.0))
    }

    fn mission_tip(&self, camera: Camera, key: &str, now: Time) -> Option<Point> {
        let seat = self.seats.iter().find(|s| s.session.key() == key)?;
        let label = self.label_area(camera, seat, now);
        let above = if seat.has_sign(now) { bubble::SPACE - 6.0 } else { 0.0 };
        let head = camera.project(seat.position) + Point::new(-6.0, -167.0 - above);
        // Above its label if that is over the head, too.
        Some(if label.y < head.y { Point::new(label.center().x, label.y - 3.0) } else { head })
    }
}

fn bounds(camera: Camera, shape: &TableShape, plate: f64) -> Rect {
    let mut all = [f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
    for w in &shape.wings {
        let full = if w.shown > 0.0 { w.length / w.shown } else { 0.0 }; // Once it is out. What is there already is taken into account below.
        let [mut l, mut t, mut r, mut b, mut corners] = all;
        for corner in [w.at(0.0, 0.0, 0.0), w.at(full, 0.0, 0.0), w.at(0.0, DEPTH, 0.0), w.at(full, DEPTH, 0.0)] {
            let p = camera.project(corner);
            (l, t, r, corners) = (l.min(p.x), t.min(p.y), r.max(p.x), corners.max(p.y));
        }
        for second in [false, true] {
            // A team can make the row of chairs much wider than its labels.
            let row = w.row(second);
            for corner in [row.top_left(), row.top_right(), row.bottom_left(), row.bottom_right()] {
                let p = camera.project(p3(corner.x, corner.y, 0.0));
                (l, t, r, b) = (l.min(p.x), t.min(p.y), r.max(p.x), b.max(p.y));
            }
            // Empty seats and missing bubbles count too, so nothing moves when someone comes or goes.
            for column in [0.0, w.columns - 1.0] {
                let seat = w.seat(column, second);
                let foot = camera.project(seat);
                for area in [label::area(label_center(camera, seat, w.facing(second), 1.0)), Rect::new(foot.x - 45.0, foot.y - 170.0, 90.0, 170.0)] {
                    (l, t, r, b) = (l.min(area.x), t.min(area.y), r.max(area.right()), b.max(area.bottom()));
                }
            }
        }
        let goal = [l, t, r, b, corners];
        if w.index == 0 {
            all = goal;
            continue;
        }
        // Makes room at the speed at which the part comes out of the one before.
        for (from, to) in all.iter_mut().zip(goal) {
            *from += (to - *from) * w.shown;
        }
    }
    let [left, top, right, bottom, corners] = all;
    // The name goes on top, where even a long one covers nothing.
    Rect::new(left - 22.0, top - plate, right - left + 50.0, bottom.max(corners) - top + plate + 5.0)
}

fn build_part(w: &Wing) -> Sprite {
    let (mut frame, mut top, mut grain) = (Sprite::new(), Sprite::new(), Sprite::new());
    if w.length < 40.0 {
        return frame;
    }
    let first = w.index == 0;
    let ends = [10.0, w.length - 10.0];
    let legs = if first { &ends[..] } else { &ends[1..] };
    for y in [10.0, DEPTH - 10.0] {
        for &x in legs {
            frame.bar(w.at(x, y, 0.0), w.at(x, y, TOP_Z - 8.0), 5.0, METAL);
            frame.bar(w.at(x, y, 0.0), w.at(x, y, 5.0), 7.0, FOOT).bias(40.0);
        }
        frame.bar(w.at(if first { 10.0 } else { 0.0 }, y, 20.0), w.at(w.length - 10.0, y, 20.0), 3.5, METAL);
    }
    for &x in legs {
        frame.bar(w.at(x, 10.0, 20.0), w.at(x, DEPTH - 10.0, 20.0), 3.5, METAL);
    }
    let mut slab = |inset: f64, z: f64, thickness: f64, radius: f64, color: Color| {
        // Where two parts meet, there is no edge and no round corner.
        let from = if first { inset } else { 0.0 };
        let joint = w.has_next.then_some(if w.index.is_multiple_of(2) { 0 } else { 3 });
        let corners = [(w.length - inset, DEPTH - inset), (from, DEPTH - inset), (from, inset), (w.length - inset, inset)].map(Point::from);
        let outline = Outline::round(&corners, |i| if Some(i) == joint || (!first && (i == 1 || i == 2)) { 0.0 } else { radius });
        top.solid(outline.iter().map(|p| w.at(p.x, p.y, z)).collect::<Vec<_>>(), p3(0.0, 0.0, -thickness), color);
    };
    slab(6.0, TOP_Z - 5.0, 14.0, 12.0, Color::hex("#8FBBE4"));
    slab(0.0, TOP_Z, 6.0, 18.0, WOOD);
    let pen = paint::pen(Color::hex("#30B8743A"), 1.2);
    for i in 1..9 {
        let y = DEPTH * i as f64 / 9.0 + ((i % 3) as f64 - 1.0) * 3.0;
        let start = w.length * (0.06 + (i * 37 % 23) as f64 / 100.0);
        let end = w.length * (0.94 - (i * 53 % 29) as f64 / 100.0);
        grain.groove(w.at(start, y, TOP_Z), w.at(end, y, TOP_Z), pen);
    }
    frame.then(top);
    frame.then(grain);
    frame
}

fn build_chairs() -> Chairs {
    let (mut chair, mut back, mut stool) = (Sprite::new(), Sprite::new(), Sprite::new());
    for (x, y) in [(-24.0, -20.0), (24.0, -20.0), (-24.0, 20.0), (24.0, 20.0)] {
        chair.bar(p3(x, y, 0.0), p3(x, y, 40.0), 4.5, METAL);
        chair.bar(p3(x, y, 0.0), p3(x, y, 4.0), 6.5, FOOT).bias(22.0);
    }
    chair.slab(-29.0, -25.0, 45.0, 58.0, 52.0, 6.0, 10.0, WOOD);
    for (x, y) in [(-13.0, -11.0), (13.0, -11.0), (-13.0, 11.0), (13.0, 11.0)] {
        let foot = p3(x * 1.3, y * 1.3, 0.0);
        stool.bar(foot, p3(x, y, 53.0), 4.0, METAL);
        stool.bar(foot, foot + p3(0.0, 0.0, 4.0), 6.0, FOOT).bias(22.0);
    }
    stool.slab(-19.0, -17.0, 58.0, 38.0, 34.0, 6.0, 12.0, WOOD);
    for x in [-24.0, 24.0] {
        back.bar(p3(x, -28.0, 40.0), p3(x, -28.0, 84.0), 4.5, METAL).bias(-25.0);
    }
    back.box_(-29.0, -25.0, 62.0, 58.0, 5.0, 26.0, 8.0, WOOD);
    Chairs { chair, back, stool }
}

/// In the middle of a part of the table.
fn lamp_at(w: &Wing) -> P3 {
    w.at(w.length / 2.0, DEPTH / 2.0, TOP_Z)
}

/// Whether someone at a place, with everything around them, can be in the window.
fn is_near(scene: &Scene, position: P3, width: f64) -> bool {
    let p = scene.camera.project(position);
    scene.visible.intersects(Rect::new(p.x - 190.0 - 90.0 * width, p.y - 330.0 - 45.0 * width, 380.0 + 180.0 * width, 460.0 + 90.0 * width))
}

/// Labels float above the back row and sit below the front row, off the table. When the table is seen from its
/// end, everybody has a neighbour above and below, so labels move to the outside. In between they glide.
fn label_center(camera: Camera, position: P3, angle: f64, bubble: f64) -> Point {
    let own = camera.turned(angle);
    let facing = own.facing(AHEAD);
    // It grows away from the table.
    let half = label::HEIGHT / 2.0;
    let row = if facing < 0.0 { Point::new(12.0, 23.0 + half) } else { Point::new(4.0, -168.0 - half - bubble::SPACE * bubble) };
    let outward = if own.project(p3(0.0, -1.0, 0.0)).x < 0.0 { -1.0 } else { 1.0 };
    let end = Point::new(outward * 122.0, -100.0);
    let k = (facing.abs() / 0.45).clamp(0.0, 1.0);
    // Around the bubble instead of through it.
    let detour = if facing < 0.0 { 0.0 } else { outward * 70.0 * bubble * 4.0 * k * (1.0 - k) };
    camera.project(position) + end * (1.0 - k) + row * k + Point::new(detour, 0.0)
}

/// The shortest way out, or none if they are far enough apart already.
fn apart(between: Point, width: f64, height: f64) -> Option<Point> {
    let (x, y) = (width - between.x.abs(), height - between.y.abs());
    if x <= 0.01 || y <= 0.01 {
        return None;
    }
    Some(if x < y { Point::new(if between.x < 0.0 { -x } else { x }, 0.0) } else { Point::new(0.0, if between.y < 0.0 { -y } else { y }) })
}

fn at(c: &mut Canvas, camera: Camera, position: P3, draw: impl FnOnce(&mut Canvas)) {
    let mut p = camera.project(position);
    // On whole pixels, where images stay sharp.
    let scale = Picture::scale();
    if Picture::is_still() && scale > 0.0 {
        p = Point::new((p.x * scale).round_ties_even() / scale, (p.y * scale).round_ties_even() / scale);
    }
    c.with_transform(Matrix::translate(p.x, p.y), draw);
}

const HELPER_SIZE: f64 = 0.72;

/// Someone small on a high stool.
fn helper(c: &mut Canvas, camera: Camera, seat: &Seat, m: &Member, draw: impl FnOnce(&mut Canvas)) {
    let p = camera.project(seat.helper_position(m));
    let size = HELPER_SIZE * (0.4 + 0.6 * m.presence);
    c.with_transform(Matrix::scale(size, size) * Matrix::translate(p.x, p.y - 25.0), draw);
}

fn draw_helper(c: &mut Canvas, camera: Camera, own: Camera, seat: &Seat, m: &Member, time: f64) {
    c.with_opacity(m.presence, |c| {
        c.with_opacity(merge::furniture(m.merge), |c| at(c, camera, seat.helper_position(m), |c| CHAIRS.with(|s| s.stool.draw(c, own))));
        if m.merge > 0.0 {
            return;
        }
        helper(c, camera, seat, m, |c| m.figure.draw_at_table(c, own, seat.status_of(m), time));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure::FigureTheme;
    use classroom_core::{Question, SubAgent, MINUTE};

    const NOW: Time = 1_800_000_000_000;

    /// People with long names, in all situations. `team`: how many agents some of them have.
    fn table(account: &str, count: usize, team: usize) -> AccountTable {
        make(account, count, team, 0)
    }

    fn table_with_pulls(account: &str, count: usize, all: bool) -> AccountTable {
        make(account, count, 0, if all { 2 } else { 1 })
    }

    /// `pulls`: 0 for none, 1 for some and 2 for all who have finished.
    fn make(account: &str, count: usize, team: usize, pulls: u8) -> AccountTable {
        use SessionStatus::{Finished, Idle, NeedsYou, Working};
        let names = ["Fix the login page on mobile", "Make the parser accept empty lines", "Internationalizationconfigurationmanager", "תקן את דף הכניסה לנייד", "Docs"];
        let one = |i: usize| {
            let status = [Working, Finished, NeedsYou, Working, Finished, NeedsYou, Finished, Working, Finished, NeedsYou, Working, Finished, Working, Idle][i % 14];
            let error = (i % 14 == 5).then(|| Question { agent: String::new(), call: String::new(), at: NOW, activity: None, action: None, error: Some("API Error".into()), reply: false });
            let agent = |a: usize| SubAgent { id: format!("{i}-{a}"), name: String::new(), at: NOW, done: false };
            Arc::new(Session {
                session_id: format!("{account}-{i}"),
                account_id: account.into(),
                status,
                nickname: names[i % 5].into(),
                pull: (status == Finished && (pulls == 2 || pulls == 1 && i % 3 == 1)).then(|| classroom_core::PullRequest { link: String::new(), waits: true }),
                action: ["read main.rs", "", "cargo test", ""][i % 4].into(),
                first_seen: NOW + i as i64,
                last_seen: NOW,
                ended_at: (i == 7).then_some(NOW - MINUTE),
                completed_at: (status == Finished).then_some(NOW - MINUTE),
                questions: error.into_iter().collect(),
                agents: (0..if i % 7 == 3 { team } else { 0 }).map(agent).collect(),
                ..Session::default()
            })
        };
        let all: Vec<_> = (0..count).map(one).collect();
        let mut table = AccountTable::new(TableState::new(account), &all, &mut |s, agent| Rc::new(Figure::create(FigureTheme::Robots, &format!("{}{agent}", s.key()))), &HashSet::new());
        table.settle();
        table
    }

    /// How often labels cover each other, a bubble or a face, and how many labels there are.
    fn covered(t: &AccountTable, camera: Camera) -> (usize, usize) {
        let goals = t.label_goals(camera, NOW);
        let at = |s: &Seat| t.label_center(camera, s, NOW) + goals.iter().find(|g| g.0 == s.number).map_or(Point::default(), |g| g.1);
        let labels: Vec<Rect> = t.seats.iter().map(|s| label::shown(at(s), &s.session, s.session.status_at(NOW), NOW).inflate(-1.0)).collect();
        let seen = t.seats.iter().filter(|s| camera.turned(s.turn.angle()).facing(AHEAD) > -0.2).map(|s| camera.project(s.position));
        let others: Vec<Rect> = seen.map(|foot| Rect::new(foot.x - 31.0, foot.y - 137.0, 58.0, 48.0)).collect();
        let hits = |i: usize, a: &Rect| labels[..i].iter().chain(&others).filter(|b| a.intersects(**b)).count();
        if camera.angle() == 0.0 {
            // Below the line above the table, and in the part of the window that is kept for it.
            let (all, line) = (t.bounds(camera), t.plate_area(camera));
            assert!(labels.iter().all(|a| a.y > line.bottom() && a.x > all.x && a.right() < all.right() && a.bottom() < all.bottom()), "{all:?} {labels:?}");
        }
        (labels.iter().enumerate().map(|(i, a)| hits(i, a)).sum(), labels.len())
    }

    #[test]
    fn wide_labels_leave_each_other_and_the_faces_alone() {
        let (mut hidden, mut all) = (0, 0);
        for (account, count, team) in [("a", 8, 0), ("b", 12, 0), ("c", 14, 4), ("d", 14, 0), ("e", 10, 3), ("f", 11, 0), ("g", 4, 0), ("h", 13, 2)] {
            let mut t = table(account, count, team);
            assert_eq!(0, covered(&t, Camera::new(0.0)).0, "{account}");
            t.title.clear();
            assert_eq!(0, covered(&t, Camera::new(0.0)).0, "{account} without a name");
            for step in 0..24 {
                let (h, n) = covered(&t, Camera::new(0.13 + step as f64 * 0.26));
                (hidden, all) = (hidden + h, all + n);
            }
        }
        // Seen from the end of a full table, there is not enough room for all of them.
        assert!(hidden * 12 < all, "{hidden} of {all}");
    }

    #[test]
    fn a_table_without_a_name_has_no_hole_above_its_line() {
        let mut t = table("a", 6, 0);
        let camera = Camera::new(0.0);
        let (named, line) = (t.bounds(camera), t.plate_area(camera));
        t.title.clear();
        let bare = t.bounds(camera);
        assert_eq!((named.bottom(), named.y + TITLE_HEIGHT), (bare.bottom(), bare.y));
        assert_eq!((bare.y, line.h - TITLE_HEIGHT), (t.plate_area(camera).y, t.plate_area(camera).h));
        assert_eq!(bare, t.final_bounds(camera));
    }

    /// The person found the labels of neighbours too close. With long names, in the whole room as one sees it first, no label is closer than that to
    /// another one, also not across a table or between two of them.
    #[test]
    fn labels_have_air_around_them() {
        const AIR: f64 = 14.0;
        let camera = Camera::new(0.0);
        for (count, tables) in [(1, 1), (4, 1), (8, 1), (16, 1), (30, 1), (8, 3), (16, 3), (30, 3), (30, 6)] {
            for round in 0..10 {
                let share = |t: usize| count / tables + usize::from(t < count % tables);
                let all: Vec<AccountTable> = (0..tables).map(|t| table(&format!("{round}-{t}"), share(t), round % 2 * 3)).collect();
                // Of the last ones, some have opened a pull request. Their labels are much wider.
                let all = if round < 8 { all } else { (0..tables).map(|t| table_with_pulls(&format!("{round}-{t}"), share(t), round == 9)).collect() };
                let layout = crate::floor_plan::choose(&all, None, Size::new(1232.0, 680.0), 1.25);
                let mut labels = Vec::new();
                for (which, floor) in crate::floor_plan::make(&all, None, layout) {
                    let crate::floor_plan::Which::Table(i) = which else { continue };
                    let (t, shift) = (&all[i], camera.project(floor) - camera.project(all[i].center()));
                    let goals = t.label_goals(camera, NOW);
                    for s in &t.seats {
                        let at = t.label_center(camera, s, NOW) + goals.iter().find(|g| g.0 == s.number).map_or(Point::default(), |g| g.1);
                        labels.push(((i, s.number), label::shown(at + shift, &s.session, s.session.status_at(NOW), NOW)));
                    }
                }
                assert_eq!(count, labels.len());
                let gap = |a: &Rect, b: &Rect| (a.x.max(b.x) - a.right().min(b.right())).max(a.y.max(b.y) - a.bottom().min(b.bottom()));
                for (who, a) in &labels {
                    for (other, b) in labels.iter().filter(|b| b.0 != *who) {
                        assert!(gap(a, b) >= AIR, "{count} at {tables}, round {round}: {who:?} and {other:?} are {} apart", gap(a, b));
                    }
                }
            }
        }
    }
}
