//! Life at the table: now and then someone tosses something across. When a session has finished its work, a neighbour hops
//! over for a high five, and only then. Never in serious mode.
//! Only for fun. It has no words: bubbles only ever show what a session really does.

use crate::account_table::Seat;
use crate::iso::{p3, Camera, Sprite, P3};
use crate::table_shape::PITCH;
use crate::{paint, serious, spotlight};
use crate::walk::smooth;
use classroom_core::{SessionStatus, Time};
use classroom_gfx::{Canvas, Color, Matrix, Point};
use std::cell::Cell;
use std::collections::hash_map::RandomState;
use std::f64::consts::{FRAC_PI_4, PI};
use std::hash::{BuildHasher, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Toss,
    HighFive,
}

thread_local! {
    static THINGS: [Sprite; 4] = [book(), mug(), letter(), cookie()];
    static LIVELY: Cell<bool> = const { Cell::new(false) };
}

/// For the demo: hardly any pauses.
pub fn set_lively(lively: bool) {
    LIVELY.with(|l| l.set(lively));
}

/// The first one if the demo is lively, or else the second.
fn pick(lively: f64, normal: f64) -> f64 {
    if LIVELY.with(|l| l.get()) { lively } else { normal }
}

/// In seconds, between the end of the work and the high five.
const PAUSE: f64 = 1.5;

/// How long it takes, in seconds.
const HIGH_FIVE: f64 = 5.0;

/// What goes on right now.
struct Event {
    kind: Kind,
    first: String,
    second: String,
    choice: usize,
    start: f64,
}

#[derive(Default)]
pub struct Together {
    event: Option<Event>,
    /// When something is tossed again. None before the first picture.
    next: Option<f64>,
    /// Who finished and still waits for a high five, and since when, or None for just now.
    finished: Vec<(String, Option<f64>)>,
    /// The same as last drawn.
    pub current: Option<Moment>,
}

/// One of the two, and where they sit.
#[derive(Clone, Copy, Debug)]
pub struct Party {
    pub number: usize,
    pub wing: usize,
    pub second: bool,
    position: P3,
    turn: Camera,
}

impl Party {
    fn of(seat: &Seat) -> Party {
        Party { number: seat.number, wing: seat.wing, second: seat.second, position: seat.position, turn: seat.turn }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Moment {
    kind: Kind,
    pub first: Party,
    pub second: Party,
    progress: f64,
    choice: usize,
}

impl Moment {
    /// 0 to 1: fades in at the start and out at the end.
    pub fn presence(&self) -> f64 {
        (self.progress.min(1.0 - self.progress) / 0.07).clamp(0.0, 1.0)
    }

    /// The first one leaves the chair and goes to the second.
    pub fn visits(&self) -> bool {
        self.kind == Kind::HighFive
    }

    fn is_together(&self) -> bool {
        self.visits() && self.progress > 0.2 && self.progress < 0.8
    }

    /// 1 when the palms touch, three times in a high five.
    fn clap(&self) -> f64 {
        ((self.progress - 0.2) / 0.6 * PI * 3.0 % PI).sin().max(0.0).powf(0.6)
    }

    /// Between the two, at the height of their heads.
    fn palms(&self) -> P3 {
        (self.first.position + self.offset_of(self.first.number) + self.second.position) * 0.5 + self.first.turn.rotate(p3(0.0, 26.0, 128.0))
    }

    /// How strongly the palms spark right now, 0 to 1.
    fn spark(&self) -> f64 {
        if self.is_together() { (self.clap() - 0.85).max(0.0) / 0.15 } else { 0.0 }
    }

    /// How far someone is from their own chair, by seat number.
    pub fn offset_of(&self, seat: usize) -> P3 {
        if !self.visits() || seat != self.first.number {
            return P3::default();
        }
        // Over in small hops, and back.
        let way = (self.progress.min(1.0 - self.progress) / 0.17).clamp(0.0, 1.0);
        let towards = self.second.position - self.first.position;
        let distance = towards.dot(towards).sqrt().max(1.0);
        towards * ((distance - 98.0) / distance * way) + p3(0.0, 0.0, (way * PI * 2.0).sin().abs() * 20.0)
    }

    /// What a seat's occupant stretches a hand out to, in the room, or none.
    pub fn reach_of(&self, seat: usize) -> Option<P3> {
        let (is_first, is_second) = (seat == self.first.number, seat == self.second.number);
        match self.kind {
            Kind::Toss if (is_first && self.progress < 0.4) || (is_second && self.progress > 0.6) => Some(self.thing()),
            Kind::HighFive if self.is_together() && (is_first || is_second) => {
                let clap = self.clap();
                let away = if is_first { 1.0 } else { -1.0 } * (4.0 + (1.0 - clap) * 20.0);
                Some(self.palms() + (self.first.position - self.second.position).unit() * away + p3(0.0, 0.0, (clap - 1.0) * 14.0))
            }
            _ => None,
        }
    }

    /// Where the thing flies.
    fn thing(&self) -> P3 {
        let hand = |s: &Party| s.position + s.turn.rotate(p3(-24.0, 58.0, 88.0));
        let (a, b) = (hand(&self.first), hand(&self.second));
        // First it is lifted, then it flies, then it is taken in.
        let k = smooth(((self.progress - 0.22) / 0.56).clamp(0.0, 1.0));
        let lift = 14.0 * (self.progress.min(1.0 - self.progress) / 0.2).min(1.0);
        a + (b - a) * k + p3(0.0, 0.0, lift + (k * PI).sin() * 46.0)
    }
}

impl Together {
    #[cfg(test)]
    pub(crate) fn is_high_five(&self) -> bool {
        self.event.as_ref().is_some_and(|e| e.kind == Kind::HighFive)
    }

    /// Someone completed their work.
    pub fn celebrate(&mut self, key: &str) {
        self.finished.retain(|f| f.0 != key);
        self.finished.push((key.to_owned(), None));
    }

    /// What is going on right now, or none. Starts something new when it is time.
    /// `seats`: of those who are there.
    pub fn at<'a>(&mut self, seats: impl Iterator<Item = &'a Seat> + Clone, time: f64, now: Time) -> Option<Moment> {
        self.current = self.find(seats, time, now);
        self.current
    }

    fn find<'a>(&mut self, seats: impl Iterator<Item = &'a Seat> + Clone, time: f64, now: Time) -> Option<Moment> {
        let next = *self.next.get_or_insert_with(|| time + pick(0.5, 4.0) + random() * pick(2.0, 10.0));
        let seat_of = |key: &str| seats.clone().find(|s| s.session.key() == key);
        // Whoever has subagents is busy with them, and whoever tests has the hands full.
        let is_free = |s: &Seat| !s.has_crew
            && !s.is_testing(now)
            && !s.session.is_planning(now)
            && !s.session.waits
            && s.figure.phone.get().is_none()
            && matches!(s.session.status_at(now), SessionStatus::Working | SessionStatus::Finished);

        // Nobody starts anything with somebody who has turned around to wave: they would turn back in one jump.
        let waves = |s: &Seat| spotlight::greeting(&s.session) > 0.0;

        // Congratulations have to come soon, or nobody knows what they are for. And whoever has something new to do is not
        // celebrated any more.
        self.finished.retain_mut(|(key, at)| {
            time - *at.get_or_insert(time) <= 15.0 && seat_of(key).is_none_or(|s| s.session.status_at(now) == SessionStatus::Finished)
        });
        if serious::level() > 0.0 {
            self.finished.clear();
            // Whoever has gone over for a high five goes back at once, from where they are.
            if let Some(event) = self.event.as_mut().filter(|e| e.kind == Kind::HighFive) {
                let progress = (time - event.start) / HIGH_FIVE;
                let back = if progress < 0.17 { 1.0 - progress } else { progress.max(0.83) };
                event.start = time - back * HIGH_FIVE;
            }
        }
        if self.event.is_none() {
            for i in 0..self.finished.len() {
                let (key, at) = &self.finished[i];
                // Claude often goes on right away, for example when its last agent is done.
                if time - at.unwrap_or(time) < PAUSE {
                    continue;
                }
                let Some(winner) = seat_of(key).filter(|s| is_free(s) && !waves(s) && !s.figure.floats()) else { continue };
                // Only from the same side: nobody climbs over the table.
                let is_beside = |s: &&Seat| s.number != winner.number && s.turn == winner.turn && is_near(s, winner);
                let friends = seats.clone().filter(is_beside).filter(|s| is_free(s) && !waves(s));
                let Some(friend) = friends.clone().nth(random_below(friends.count())) else { continue };
                let first = friend.session.key().to_owned();
                let second = self.finished.remove(i).0;
                self.event = Some(Event { kind: Kind::HighFive, first, second, choice: 0, start: time });
                break;
            }
        }
        if self.event.is_none() && time >= next {
            self.next = Some(time + pick(1.0, 6.0));
            let others = seats.clone();
            let pairs = seats.clone().filter(|a| is_free(a) && !waves(a)).flat_map(move |a| {
                others.clone().filter(move |b| a.number != b.number && is_free(b) && !waves(b) && is_near(a, b)).map(move |b| (a, b))
            });
            let (from, to) = pairs.clone().nth(random_below(pairs.count()))?;
            self.event = Some(Event {
                kind: Kind::Toss,
                first: from.session.key().to_owned(),
                second: to.session.key().to_owned(),
                choice: random_below(4),
                start: time,
            });
        }
        let event = self.event.as_ref()?;
        let progress = (time - event.start) / if event.kind == Kind::Toss { 2.4 } else { HIGH_FIVE };
        // Whoever leaves or needs the person has better things to do.
        let there = |key: &str| seat_of(key).filter(|s| is_free(s));
        if let (true, Some(first), Some(second)) = (progress < 1.0, there(&event.first), there(&event.second)) {
            if event.kind == Kind::Toss || second.session.status_at(now) == SessionStatus::Finished {
                return Some(Moment { kind: event.kind, first: Party::of(first), second: Party::of(second), progress, choice: event.choice });
            }
        }
        self.event = None;
        self.next = Some(time + pick(0.6, 10.0) + random() * pick(1.5, 20.0));
        None
    }
}

/// By chance, from 0 to below 1. Only for fun, so a simple generator will do.
fn random() -> f64 {
    thread_local! {
        static STATE: Cell<u64> = Cell::new(RandomState::new().build_hasher().finish() | 1);
    }
    STATE.with(|s| {
        let mut x = s.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.set(x);
        (x >> 11) as f64 / (1u64 << 53) as f64
    })
}

/// One of `count`, by chance. 0 if there are none.
fn random_below(count: usize) -> usize {
    ((random() * count as f64) as usize).min(count.saturating_sub(1))
}

/// How far apart along the table two can sit who toss something: from one place to the next, also at a bend, but no further.
const NEAR: f64 = PITCH * 1.3;

fn is_near(a: &Seat, b: &Seat) -> bool {
    a.wing == b.wing && Camera::new(-a.turn.angle()).rotate(a.position - b.position).x.abs() < NEAR
}

pub fn draw_thing(c: &mut Canvas, camera: Camera, moment: &Moment) {
    let spark = moment.spark();
    if spark > 0.0 {
        let center = camera.project(moment.palms());
        let pen = paint::round_pen(Color::hex("#F2B632"), 3.5);
        for i in 0..8 {
            let (sin, cos) = (i as f64 * FRAC_PI_4 + 0.4).sin_cos();
            let way = Point::new(cos, sin);
            c.line(pen, center + way * 13.0, center + way * (13.0 + 11.0 * spark));
        }
    }
    if moment.kind != Kind::Toss {
        return;
    }
    let p = camera.project(moment.thing());
    // Appears in one hand and disappears in the other.
    let size = moment.presence();
    c.with_transform(Matrix::scale(size, size) * Matrix::translate(p.x, p.y), |c| THINGS.with(|t| t[moment.choice % t.len()].draw(c, camera)));
}

fn book() -> Sprite {
    let mut s = Sprite::new();
    s.box_(-11.0, 3.0, 0.0, 22.0, 7.0, 28.0, 2.0, Color::hex("#2F63E8"));
    s.panel(-6.0, 3.0, 15.0, 12.0, 7.0, 1.5, Color::hex("#FFE9A8"));
    s
}

fn mug() -> Sprite {
    let mut s = Sprite::new();
    s.bar(p3(8.0, 0.0, 6.0), p3(15.0, 0.0, 10.0), 4.0, Color::hex("#2B87B4"));
    s.bar(p3(15.0, 0.0, 10.0), p3(8.0, 0.0, 16.0), 4.0, Color::hex("#2B87B4"));
    s.box_(-9.0, 8.0, 0.0, 18.0, 16.0, 21.0, 5.0, Color::hex("#4FB2DE"));
    s
}

fn letter() -> Sprite {
    let mut s = Sprite::new();
    s.box_(-15.0, 1.5, 0.0, 30.0, 3.0, 20.0, 1.5, Color::hex("#FFFFFF"));
    s.panel(-3.5, 1.5, 7.0, 7.0, 7.0, 3.5, Color::hex("#E8590C"));
    s
}

fn cookie() -> Sprite {
    let mut s = Sprite::new();
    s.box_(-11.0, 2.5, 0.0, 22.0, 5.0, 22.0, 11.0, Color::hex("#D99A55"));
    for (x, z) in [(-6.0, 6.0), (2.0, 13.0), (3.0, 4.0), (-4.0, 14.0)] {
        s.panel(x, 2.5, z, 4.0, 4.0, 2.0, Color::hex("#6B3E1E"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account_table::AccountTable;
    use crate::figure::{Figure, FigureTheme};
    use crate::table_state::TableState;
    use classroom_core::{time, Session};
    use std::collections::HashSet;
    use std::rc::Rc;
    use std::sync::Arc;

    fn table(state: TableState, statuses: &[SessionStatus]) -> AccountTable {
        let now = time::now();
        let sessions: Vec<Arc<Session>> = (0..statuses.len())
            .map(|i| Arc::new(Session { session_id: i.to_string(), status: statuses[i], last_seen: now, last_sent_at: now, ..Session::default() }))
            .collect();
        AccountTable::new(state, &sessions, &mut |s, a| Rc::new(Figure::create(FigureTheme::Robots, &format!("{}{a}", s.key()))), &HashSet::new())
    }

    /// Everything that happens in some seconds, one entry for each.
    fn watch(table: &AccountTable, together: &mut Together, seconds: usize) -> Vec<Moment> {
        let mut seen: Vec<Moment> = Vec::new();
        for i in 0..seconds * 20 {
            if let Some(m) = together.at(table.seats().iter(), i as f64 / 20.0, time::now()) {
                match seen.last_mut().filter(|last| last.kind == m.kind && last.progress <= m.progress) {
                    Some(last) => *last = m,
                    None => seen.push(m),
                }
            }
        }
        seen
    }

    #[test]
    fn a_high_five_only_right_after_the_work_is_done() {
        use SessionStatus::*;
        let state = table(TableState::new("a"), &[Working, Working, Working]).into_state();
        let table = table(state, &[Finished, Working, Working]);
        let mut together = table.state().together.take();
        let seen = watch(&table, &mut together, 60);
        // From the neighbour on the same side.
        assert_eq!((Kind::HighFive, 2, 0), (seen[0].kind, seen[0].first.number, seen[0].second.number));
        assert_eq!(1, seen.iter().filter(|m| m.kind == Kind::HighFive).count());
        assert!(seen.iter().any(|m| m.kind == Kind::Toss));
    }

    #[test]
    fn whoever_needs_the_person_is_left_alone() {
        use SessionStatus::*;
        let table = table(TableState::new("a"), &[Working, NeedsYou, Idle]);
        assert!(watch(&table, &mut Together::default(), 60).is_empty());
    }
}
