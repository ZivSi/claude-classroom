//! Away from the tables: an L-shaped sofa and beanbags for those who finished. Whoever finished longest ago is the furthest
//! from the tables. The furthest places fill first, so a newcomer mostly finds one that is nearer than all others, and only
//! when there is none do the others move over. A second corner like the first one comes when more than nine are here. It
//! stands on the side of the tables, so that nobody has to get up for it.
//! This object lives as long as there is anybody in the room, unlike the tables.

use crate::figure::{faceless, Figure};
use crate::iso::{p3, Camera, Outline, Sprite, P3};
use crate::place::{Place, Scene};
use crate::walk::{half_turn, smooth};
use crate::gamepad::{self, Pad};
use crate::{dust, label, night, paint, spotlight, stride};
use crate::sorting::sort_by;
use classroom_core::{time, Session, Time};
use classroom_gfx::{Brush, Canvas, Color, Geometry, Matrix, PathBuilder, Point, Rect, Text, Weight};
use std::f64::consts::PI;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

/// Everybody is a little smaller here, because it is far away.
pub const SIZE: f64 = 0.72;
const EACH: f64 = 118.0;
const ARM: f64 = 20.0;
const DEEP: f64 = 84.0;
const SEAT_Z: f64 = 40.0;
const BACK_Z: f64 = 92.0;
/// How thick a back is.
const THICK: f64 = 18.0;
/// Everything of the sofa but its legs ends here.
const UNDER: f64 = 12.0;
const LONG: f64 = ARM + 3.0 * EACH + DEEP;
const SIDE: f64 = LONG - DEEP;
const END: f64 = DEEP + 2.0 * EACH + ARM;
const FLOOR: f64 = 420.0;
const CLOTH: [Color; 2] = [Color::hex("#4FA8A5"), Color::hex("#9A86CF")];
const WOOD: Color = Color::hex("#8A5A3C");

/// A place for one.
#[derive(Debug)]
pub struct Spot {
    /// Where the feet of a sleeper are, or the middle of a beanbag.
    pub at: P3,
    /// Direction from feet to head, or none for a beanbag.
    pub head: Option<P3>,
    /// Where to stand before jumping onto it.
    pub approach: P3,
    tag: P3,
    color: Color,
}

/// From the first corner to the second one.
const SECOND: P3 = p3(-548.0, -270.0, 0.0);

const fn spot(second: bool, at: P3, head: Option<P3>, approach: P3, tag: P3, color: Color) -> Spot {
    const fn moved(p: P3) -> P3 {
        p3(p.x + SECOND.x, p.y + SECOND.y, p.z)
    }
    if second {
        return Spot { at: moved(at), head, approach: moved(approach), tag: moved(tag), color };
    }
    Spot { at, head, approach, tag, color }
}
const fn long(second: bool, i: f64) -> Spot {
    let middle = ARM + (i + 0.5) * EACH;
    let at = p3(ARM + i * EACH + 2.0, 50.0, SEAT_Z + 20.0);
    spot(second, at, Some(p3(1.0, 0.0, 0.0)), p3(middle, DEEP + 32.0, 0.0), p3(middle - 14.0, DEEP + 8.0, 0.0), Color::TRANSPARENT)
}
const fn side(second: bool, i: f64) -> Spot {
    let middle = DEEP + (i + 0.5) * EACH;
    let at = p3(SIDE + 36.0, DEEP + (i + 1.0) * EACH - 2.0, SEAT_Z + 20.0);
    spot(second, at, Some(p3(0.0, -1.0, 0.0)), p3(SIDE - 32.0, middle, 0.0), p3(SIDE - 8.0, middle + 26.0, 0.0), Color::TRANSPARENT)
}
const fn bean(second: bool, x: f64, y: f64, color: &str) -> Spot {
    spot(second, p3(x, y, 0.0), None, p3(x + 58.0, y + 6.0, 0.0), p3(x, y + 6.0, 0.0), Color::hex(color))
}

pub const PLACES: usize = 20;
/// Those of the first corner.
const FIRST: usize = 9;
/// In both corners: three on the long part, two on the short part, and the beanbags. These are so far apart that hardly any
/// name is over a face in the unturned room.
pub static SPOTS: [Spot; PLACES] = [
    long(false, 0.0),
    long(false, 1.0),
    long(false, 2.0),
    side(false, 0.0),
    side(false, 1.0),
    bean(false, 41.0, 240.0, "#EC6F9F"),
    bean(false, 172.0, 252.0, "#F0B23E"),
    bean(false, 40.0, 364.0, "#8E6BD8"),
    bean(false, 151.0, 405.0, "#4F9BE0"),
    long(true, 0.0),
    long(true, 1.0),
    long(true, 2.0),
    side(true, 0.0),
    side(true, 1.0),
    bean(true, 41.0, 240.0, "#4F9BE0"),
    bean(true, 172.0, 252.0, "#EC6F9F"),
    bean(true, 40.0, 364.0, "#F0B23E"),
    bean(true, 151.0, 405.0, "#6DBE8B"),
    bean(true, 252.0, 473.0, "#8E6BD8"),
    bean(true, 162.0, 500.0, "#EE8A5F"),
];
const SEATS: usize = 5;
/// The controllers on the floor of each corner, where one walks to a beanbag: where, and turned how far.
const PADS: [&[(f64, f64, f64)]; 2] = [&[(240.0, 212.0, 24.0), (106.0, 338.0, -38.0), (236.0, 382.0, 150.0)], &[(240.0, 212.0, -20.0), (234.0, 384.0, 40.0)]];

/// The numbers of the spots, the nearest to the tables first. The tables are to the left of the sofa, or before it.
fn order(behind: bool) -> &'static [usize; PLACES] {
    static ORDERS: LazyLock<[[usize; PLACES]; 2]> = LazyLock::new(|| {
        [false, true].map(|behind| {
            let mut all: [usize; PLACES] = std::array::from_fn(|i| i);
            sort_by(&mut all, |a, b| distance(behind, *a).total_cmp(&distance(behind, *b)));
            all
        })
    });
    &ORDERS[behind as usize]
}

/// How far a spot is from the tables, compared with others. In the unturned room, as everything about where things stand.
pub fn distance(behind: bool, spot: usize) -> f64 {
    let at = Camera::new(0.0).project(P3 { z: 0.0, ..SPOTS[spot].at + SPOTS[spot].head.unwrap_or_default() * 57.0 });
    if behind { at.x * 0.6 - at.y * 0.8 } else { at.x }
}

fn is_second(spot: usize) -> bool {
    spot >= FIRST
}

/// How the sofa and the beanbags look.
struct Model {
    shadow: Sprite,
    long: Row,
    side: Row,
    empty: Geometry,
    full: Geometry,
    lip: Geometry,
    /// For each beanbag: the bag, and the front of it.
    cloth: Vec<(Brush, Brush)>,
}

/// The long or the short part of a sofa. The seat in the corner belongs to the long one.
struct Row {
    seat: Sprite,
    back: Sprite,
    arm: Sprite,
}

struct Guest {
    /// How near its place is, a number in `order`. Whoever finished earlier has a larger one.
    rank: usize,
    session: Arc<Session>,
    figure: Rc<Figure>,
    /// When it jumped onto its place. Later than now: it is not to be seen before that.
    landed: Option<f64>,
    /// Still walks here.
    walking: bool,
    /// Moves over to other places, the next one first.
    hops: Vec<Hop>,
}

/// Moving over, from one spot to another. Times are in seconds.
#[derive(Clone, Copy)]
struct Hop {
    from: usize,
    to: usize,
    start: f64,
}

impl Hop {
    fn end(&self) -> f64 {
        self.start + HOP_TIME
    }
}

/// How long it takes to fade away, for whoever leaves the sofa for good.
const FADING: f64 = 0.6;
const HOP_TIME: f64 = 0.65;
/// Between two who move over.
const HOP_GAP: f64 = 0.35;
/// All of them have left their places after that time, or newcomers would have to wait.
const LONGEST_WAVE: f64 = 6.0;
/// How long it takes to make room for the second corner, and then for it to appear.
const OPENING: f64 = 0.7;
const APPEARING: f64 = 0.3;
const OPEN: f64 = OPENING + APPEARING;
/// Once the second corner is there, it stays until so few are left.
const FEW: usize = 7;

pub struct Lounge {
    guests: Vec<Guest>,
    /// They fade away: who, where, and until when. Their places are free after that.
    leaving: Vec<(Guest, usize, f64)>,
    total: usize,
    /// The sofa is behind the tables.
    behind: bool,
    /// In seconds.
    time: f64,
    /// For the second corner, in seconds, up to `OPEN`: first its space grows, then it appears.
    open: f64,
    wants_second: bool,
    model: Model,
    second: Option<Model>,
    /// The controllers on the floor of each corner, and when they were last looked after, in seconds.
    pads: [Vec<Pad>; 2],
    played: f64,
}

/// The floor under each sofa. Who walks between the beanbags is drawn together with them.
const AREAS: [Rect; 2] = [Rect::new(0.0, 0.0, LONG, END), Rect::new(SECOND.x, SECOND.y, LONG, END)];
/// Its middle, in its own coordinates.
pub const CENTER: P3 = p3(LONG / 2.0, FLOOR / 2.0, 0.0);
/// Everything it covers on the floor: both parts of each sofa, and the beanbags.
static FOOTPRINTS: [[Rect; 2]; 2] = [
    [Rect::new(0.0, 0.0, LONG, DEEP), Rect::new(SIDE, 0.0, DEEP, END)],
    [Rect::new(SECOND.x, SECOND.y, LONG, DEEP), Rect::new(SECOND.x + SIDE, SECOND.y, DEEP, END)],
];

fn under(bean: usize) -> Rect {
    let at = SPOTS[bean].at;
    Rect::new(at.x - 36.0, at.y - 26.0, 72.0, 52.0)
}

/// The spots of a corner, and which of them are beanbags.
fn spots(corner: usize) -> Range<usize> {
    if corner == 0 { 0..FIRST } else { FIRST..PLACES }
}
fn beans(corner: usize) -> Range<usize> {
    spots(corner).start + SEATS..spots(corner).end
}

fn footprints(corner: usize) -> impl Iterator<Item = Rect> {
    FOOTPRINTS[corner].into_iter().chain(beans(corner).map(under))
}

impl Default for Lounge {
    fn default() -> Lounge {
        Lounge::new()
    }
}

impl Lounge {
    pub fn new() -> Lounge {
        let (guests, leaving) = (Vec::new(), Vec::new());
        Lounge { guests, leaving, total: 0, behind: false, time: 0.0, open: 0.0, wants_second: false, model: build(0), second: None, pads: pads(), played: 0.0 }
    }

    /// Decides who is here and where. `finished`: the latest first. `calm`: at the start everybody is where they belong, and
    /// nothing moves. `jumping`: who is just jumping onto their place. Returns those who are new, with their places.
    pub fn invite(&mut self, finished: &[Arc<Session>], time: f64, calm: bool, jumping: &[&str], figure: &mut dyn FnMut(&Session, &str) -> Rc<Figure>) -> Vec<(Arc<Session>, usize)> {
        self.advance(time);
        self.total = finished.len();
        let shown = &finished[..finished.len().min(PLACES)];
        let is_shown = |g: &Guest| shown.iter().any(|s| s.key() == g.session.key());
        let (mut before, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.guests).into_iter().partition(is_shown);
        self.leaving.retain(|l| !is_shown(&l.0));
        for guest in gone.into_iter().filter(|g| !g.walking && g.landed.is_none_or(|t| t <= time)) {
            if let Some(spot) = self.seat(&guest).filter(|spot| !is_second(*spot) || self.has_second()) {
                self.leaving.push((guest, spot, time + FADING));
            }
        }
        // The nearest place that may be used
        let nearest = if shown.len() > if self.wants_second { FEW } else { FIRST } { 0 } else { PLACES - FIRST };
        if nearest == 0 && !self.wants_second {
            self.wants_second = true;
            self.second.get_or_insert_with(|| build(1));
        }
        if calm {
            self.open = self.open_goal();
        }
        let mut ready = self.leaving.iter().fold(time + self.opens_in(), |t, l| t.max(l.2));
        // Some may still have to leave after the last time.
        ready = before.iter().filter_map(|g| g.hops.last()).fold(ready, |t, hop| t.max(hop.start));

        // From the one who finished first. Everybody stays as long as there is space for those who came later.
        let mut newcomers = Vec::new();
        let mut moving = Vec::new();
        let mut free = PLACES;
        for (newer, s) in shown.iter().enumerate().rev() {
            let look = figure(s, "");
            let old = before.iter().position(|g| g.session.key() == s.key()).map(|i| before.swap_remove(i));
            let rank = old.as_ref().map_or(PLACES, |g| g.rank).max(nearest + newer).min(free - 1);
            free = rank;
            // Who has finished something new since then would have to pass all others, so it comes in anew.
            let is_jumping = jumping.contains(&s.key());
            let old = old.filter(|g| rank >= g.rank || (g.walking && !is_jumping));
            let Some(mut guest) = old else {
                newcomers.push((s.clone(), order(self.behind)[rank]));
                self.guests.push(Guest { rank, session: s.clone(), figure: look, landed: None, walking: false, hops: Vec::new() });
                continue;
            };
            (guest.session, guest.figure) = (s.clone(), look);
            let from = std::mem::replace(&mut guest.rank, rank);
            if from != rank && (!guest.walking || is_jumping) {
                moving.push(self.guests.len());
                if is_jumping {
                    ready = ready.max(time + 1.0);
                }
                guest.hops.push(Hop { from: order(self.behind)[from], to: order(self.behind)[rank], start: 0.0 });
            }
            self.guests.push(guest);
        }
        if calm {
            self.settle();
            return newcomers;
        }
        // Whoever has the longest way to go leaves first, so that every place is free when the next one comes.
        let gap = HOP_GAP.min(LONGEST_WAVE / moving.len().max(1) as f64);
        let mut start = ready;
        for i in moving {
            let hops = &mut self.guests[i].hops;
            if let Some(earlier) = hops.iter().rev().nth(1) {
                start = start.max(earlier.end());
            }
            if let Some(hop) = hops.last_mut() {
                hop.start = start;
            }
            start += gap;
        }
        // Whoever does not walk here is there as soon as there is space.
        let space = self.free_at().max(ready);
        if space > time {
            for guest in &mut self.guests {
                if newcomers.iter().any(|n| n.0.key() == guest.session.key()) {
                    guest.landed = Some(space);
                }
            }
        }
        newcomers
    }

    /// When everybody who moves over has done so.
    pub fn free_at(&self) -> f64 {
        let left = self.leaving.iter().map(|l| l.2);
        self.guests.iter().filter_map(|g| g.hops.last()).map(Hop::end).chain(left).fold(self.time + self.opens_in(), f64::max)
    }

    fn open_goal(&self) -> f64 {
        if self.wants_second { OPEN } else { 0.0 }
    }

    /// How long until the second corner is there with all of its furniture, if it is needed.
    fn opens_in(&self) -> f64 {
        if self.wants_second { OPEN - self.open } else { 0.0 }
    }

    /// Nothing moves any more: everybody is on their place at once.
    fn settle(&mut self) {
        self.leaving.clear();
        for guest in &mut self.guests {
            guest.hops.clear();
            guest.landed = guest.landed.filter(|t| *t <= self.time);
        }
        self.open = self.open_goal();
    }

    /// The room is arranged anew. Everybody is where they belong there.
    pub fn rearrange(&mut self, behind: bool) {
        self.behind = behind;
        self.settle();
    }

    /// Time goes on for those who move over.
    pub fn advance(&mut self, time: f64) {
        self.time = time;
        self.leaving.retain(|l| l.2 > time);
        for guest in &mut self.guests {
            while let Some(hop) = guest.hops.first().filter(|h| h.end() <= time) {
                guest.landed = Some(hop.end());
                guest.hops.remove(0);
            }
        }
        if self.wants_second && self.guests.iter().all(|g| g.hops.is_empty() && !is_second(self.goal(g))) {
            self.wants_second = false;
        }
    }

    /// Whoever walks here may kick a controller. `feet`: where they are, and how far they go in a second.
    pub fn play(&mut self, time: f64, feet: &[(P3, P3)]) {
        let seconds = time - std::mem::replace(&mut self.played, time);
        for corner in self.corners() {
            let floor = Rect::new(AREAS[corner].x, AREAS[corner].y, LONG, FLOOR);
            let near: Vec<_> = feet.iter().copied().filter(|(at, _)| floor.inflate(40.0).contains(Point::new(at.x, at.y))).collect();
            if !near.is_empty() || self.pads[corner].iter().any(Pad::is_moving) {
                gamepad::play(&mut self.pads[corner], seconds, &near, floor, &footprints(corner).collect::<Vec<_>>());
            }
        }
    }

    /// A controller still slides over the floor.
    pub fn is_playing(&self) -> bool {
        self.pads.iter().flatten().any(Pad::is_moving)
    }

    /// Makes room for the second corner, or takes it away. Returns true if something changed.
    pub fn grow(&mut self, seconds: f64) -> bool {
        let goal = self.open_goal();
        if self.open == goal {
            return false;
        }
        self.open = if self.wants_second { (self.open + seconds).min(goal) } else { (self.open - seconds).max(goal) };
        if self.open == 0.0 {
            self.second = None;
        }
        true
    }

    /// The second corner stands there, at least faintly.
    fn has_second(&self) -> bool {
        self.open > OPENING
    }

    /// How clearly a corner can be seen, from 0 to 1.
    fn seen(&self, corner: usize) -> f64 {
        if corner == 0 { 1.0 } else { ((self.open - OPENING) / APPEARING).clamp(0.0, 1.0) }
    }

    fn corners(&self) -> Range<usize> {
        0..1 + self.has_second() as usize
    }

    /// Somebody moves over, or is about to.
    pub fn is_moving(&self) -> bool {
        !self.leaving.is_empty() || self.guests.iter().any(|g| !g.hops.is_empty() || (!g.walking && g.landed.is_some_and(|t| t > self.time)))
    }

    /// Goes back to a table instead of fading away.
    pub fn get_up(&mut self, key: &str) {
        self.leaving.retain(|l| l.0.session.key() != key);
    }

    fn find(&self, key: &str) -> Option<&Guest> {
        self.guests.iter().find(|g| g.session.key() == key)
    }

    pub fn guest(&self, key: &str) -> Option<&Arc<Session>> {
        self.find(key).map(|g| &g.session)
    }

    /// The place that belongs to it.
    fn goal(&self, guest: &Guest) -> usize {
        order(self.behind)[guest.rank]
    }

    /// Where it is or was last, or none while it is in the air.
    fn seat(&self, guest: &Guest) -> Option<usize> {
        match guest.hops.first() {
            Some(hop) if hop.start <= self.time => None,
            Some(hop) => Some(hop.from),
            None => Some(self.goal(guest)),
        }
    }

    /// Its place, a number in `SPOTS`.
    pub fn spot_of(&self, key: &str) -> Option<usize> {
        self.find(key).map(|g| self.goal(g))
    }

    /// Who lies or sits where right now.
    pub fn sleepers(&self) -> impl Iterator<Item = (&str, usize)> {
        self.here().map(|(g, spot)| (g.session.key(), spot))
    }

    /// It is still on the way.
    pub fn expect(&mut self, key: &str) {
        if let Some(guest) = self.guests.iter_mut().find(|g| g.session.key() == key) {
            (guest.walking, guest.landed) = (true, None);
        }
    }

    /// Has jumped onto its place. The blanket follows.
    pub fn land(&mut self, key: &str, time: f64) {
        if let Some(guest) = self.guests.iter_mut().find(|g| g.session.key() == key) {
            (guest.walking, guest.landed) = (false, Some(time));
        }
    }

    /// Those who are on their places, and where.
    fn here(&self) -> impl Iterator<Item = (&Guest, usize)> {
        let all = self.guests.iter().filter(|g| !g.walking && g.landed.is_none_or(|t| t <= self.time));
        all.filter_map(|g| Some((g, self.seat(g)?))).filter(|(_, spot)| !is_second(*spot) || self.has_second())
    }

    /// Which corner has a point on the floor so close that its sofa and its beanbags can hide it.
    pub fn corner_at(&self, at: P3) -> Option<usize> {
        self.corners().find(|corner| {
            footprints(*corner).fold(AREAS[*corner], |a, b| a.union(b)).contains(Point::new(at.x, at.y))
        })
    }

    /// One corner. `visitors` walk between its beanbags right now: where they are, and a number for `draw_visitor`.
    pub fn draw(&self, corner: usize, c: &mut Canvas, scene: &Scene, visitors: &[(P3, usize)], draw_visitor: &dyn Fn(&mut Canvas, usize)) {
        let (Some(m), true) = (if corner == 0 { Some(&self.model) } else { self.second.as_ref() }, self.corners().contains(&corner)) else { return };
        c.with_opacity(self.seen(corner), |c| self.draw_corner(corner, m, c, scene, visitors, draw_visitor));
    }

    fn draw_corner(&self, corner: usize, m: &Model, c: &mut Canvas, scene: &Scene, visitors: &[(P3, usize)], draw_visitor: &dyn Fn(&mut Canvas, usize)) {
        let &Scene { camera, time, now, .. } = scene;
        let first = spots(corner).start;
        // The long part, the short part and the floor before them never overlap, so their order follows from the angle.
        let long_front = camera.facing(p3(0.0, 1.0, 0.0)) > 0.0;
        let side_front = camera.facing(p3(-1.0, 0.0, 0.0)) > 0.0;
        let place = corner_shift(camera, corner == 1);
        let put = |c: &mut Canvas, now: bool, sprites: &[&Sprite]| {
            if now {
                c.with_transform(place, |c| sprites.iter().for_each(|s| s.draw(c, camera)));
            }
        };
        // An armrest is behind those who lie there, or before them. So is a back. Both backs meet in the corner, where the
        // seat of the long part is. So with both on the same side of it, they are drawn together.
        let together = long_front == side_front;
        let long = |c: &mut Canvas| {
            let backs: &[&Sprite] = if together { &[&m.long.back, &m.side.back] } else { &[&m.long.back] };
            put(c, !side_front, &[&m.long.arm]);
            put(c, long_front, backs);
            put(c, true, &[&m.long.seat]);
            self.draw_sleepers(c, camera, first..first + 3, time, now);
            put(c, !long_front, backs);
            put(c, side_front, &[&m.long.arm]);
        };
        let side = |c: &mut Canvas| {
            let back: &[&Sprite] = if together { &[] } else { &[&m.side.back] };
            put(c, !long_front, &[&m.side.arm]);
            put(c, side_front, back);
            put(c, true, &[&m.side.seat]);
            self.draw_sleepers(c, camera, first + 3..first + SEATS, time, now);
            put(c, !side_front, back);
            put(c, long_front, &[&m.side.arm]);
        };
        if long_front {
            long(c);
        }
        if side_front {
            side(c);
        }
        let mut items: Vec<(f64, Result<usize, usize>)> = beans(corner).map(|i| (camera.depth(SPOTS[i].at), Ok(i))).collect();
        items.extend(visitors.iter().map(|(at, number)| (camera.depth(*at), Err(*number))));
        sort_by(&mut items, |a, b| a.0.total_cmp(&b.0));
        for (_, item) in items {
            match item {
                Ok(bean) => self.draw_bean(c, camera, m, bean, time, now),
                Err(visitor) => draw_visitor(c, visitor),
            }
        }
        if !side_front {
            side(c);
        }
        if !long_front {
            long(c);
        }
        // They hop over everything else.
        for guest in self.guests.iter().filter(|g| !g.walking) {
            if let Some(hop) = guest.hops.first().filter(|h| h.start <= self.time && is_second(h.to) == (corner == 1)) {
                hop.draw(c, camera, guest, time);
            }
        }
    }

    fn draw_sleepers(&self, c: &mut Canvas, camera: Camera, spots: Range<usize>, time: f64, now: Time) {
        // They lie in one row, so the farthest is at one of its ends.
        let is_first_far = camera.depth(SPOTS[spots.start].at) <= camera.depth(SPOTS[spots.end - 1].at);
        for i in spots.clone() {
            let place = if is_first_far { i } else { spots.start + spots.end - 1 - i };
            c.with_opacity(self.clear(place), |c| self.draw_sleeper(c, camera, place, time, now));
        }
    }

    /// Who is to be seen on a spot.
    fn guest_at(&self, spot: usize) -> Option<&Guest> {
        self.leaving.iter().find(|l| l.1 == spot).map(|l| &l.0).or_else(|| self.here().find(|g| g.1 == spot).map(|g| g.0))
    }

    /// How clearly the guest on a spot can be seen, from 0 to 1.
    fn clear(&self, spot: usize) -> f64 {
        self.leaving.iter().find(|l| l.1 == spot).map_or(1.0, |l| ((l.2 - self.time) / FADING).clamp(0.0, 1.0))
    }

    /// Everyone is modelled sitting upright. To lie down, that picture is tipped over along the sofa.
    fn draw_sleeper(&self, c: &mut Canvas, camera: Camera, place: usize, time: f64, now: Time) {
        let Some(guest) = self.guest_at(place) else { return };
        let spot = &SPOTS[place];
        let along = camera.project(spot.head.unwrap_or_default());
        // Seen from the end, they look shorter.
        let stretch = along.length().clamp(0.7, 1.1);
        let feet = camera.project(spot.at);
        if guest.figure.floats() {
            let at = feet + landing(camera, spot, true).1;
            c.with_transform(Matrix::scale(SIZE, SIZE) * Matrix::translate(at.x, at.y), |c| {
                spotlight::mark(c, &guest.session, 0.0);
                guest.figure.greet(&guest.session);
                guest.figure.draw_resting(c, camera, time);
                let dust = dust_on(&guest.session, now);
                c.with_transform(Matrix::translate(0.0, -132.0), |c| dust::draw(c, dust, 34.0, 12.0));
            });
            return;
        }
        let since = guest.since_landing(time);
        let breath = 1.0 + (time * 1.3 + spot.at.x).sin() * 0.018;
        let bounce = 1.0 + (-since * 5.0).exp() * (since * 22.0).sin() * 0.12;
        let lying = Matrix::scale(SIZE * breath * bounce, SIZE * stretch) * Matrix::rotate(landing(camera, spot, false).0) * Matrix::translate(feet.x, feet.y);
        c.with_transform(lying, |c| {
            spotlight::mark(c, &guest.session, 0.0);
            c.rect(Color::hex("#FFF6FA"), None, Rect::new(-42.0, -160.0, 84.0, 58.0), 20.0, 20.0); // Pillow
            guest.figure.greet(&guest.session);
            guest.figure.draw_resting(c, Camera::new(0.0), time);
            c.with_opacity(((since - 0.5) * 1.6).clamp(0.0, 1.0), |c| {
                let (color, high) = (guest.figure.accent(), guest.figure.chin());
                c.rect(paint::shade(color, 0.1), None, Rect::new(-37.0, -high, 74.0, high), 20.0, 20.0); // Blanket
                for x in 0..2 {
                    c.fill_rect(paint::shade(color, 0.32), Rect::new(-37.0, high * (x as f64 * 19.0 - 43.0) / 64.0, 74.0, high / 8.0));
                }
                c.rect(paint::shade(color, 0.6), None, Rect::new(-40.0, -high - 2.0, 80.0, 12.0), 6.0, 6.0);
                let dust = dust_on(&guest.session, now);
                if dust > 0.0 {
                    c.with_transform(Matrix::translate(0.0, 3.0 - high / 2.0), |c| dust::draw(c, dust, 34.0, high * 0.4));
                    c.with_transform(Matrix::translate(-42.0, -160.0), |c| dust::draw_web(c, dust, 62.0));
                }
            });
        });
    }

    fn draw_bean(&self, c: &mut Canvas, camera: Camera, model: &Model, place: usize, time: f64, now: Time) {
        let spot = &SPOTS[place];
        let (guest, clear) = (self.guest_at(place), self.clear(place));
        let since = guest.map_or(60.0, |g| g.since_landing(time));
        let press = (-since * 5.0).exp() * (since * 20.0).cos() * 0.16;
        let foot = camera.project(spot.at);
        let is_full = guest.is_some() && clear == 1.0;
        let (bag, front) = &model.cloth[place - beans(is_second(place) as usize).start];
        c.with_transform(Matrix::translate(foot.x, foot.y), |c| {
            c.ellipse(Color::hex("#40D8307F"), None, Point::new(3.0, 2.0), 52.0, 21.0);
            c.with_transform(Matrix::scale(1.0 + press, 1.0 - press), |c| {
                c.geometry(bag, None, if is_full { &model.full } else { &model.empty })
            });
            if !is_full {
                // A dent, and the seams
                c.ellipse(paint::shade(spot.color, -0.1), None, Point::new(-2.0, -39.0), 21.0, 7.0);
                let seam = paint::round_pen(paint::shade(spot.color, -0.2), 1.4);
                c.line(seam, Point::new(-19.0, -34.0), Point::new(-28.0, 1.0));
                c.line(seam, Point::new(16.0, -34.0), Point::new(26.0, 0.0));
            }
            let Some(guest) = guest else { return };
            let (tilt, shift) = landing(camera, spot, guest.figure.floats());
            let breath = 1.0 + (time * 1.3 + spot.at.x).sin() * 0.015;
            let sitting = Matrix::scale(SIZE, SIZE * breath) * Matrix::rotate(tilt) * Matrix::translate(shift.x, shift.y);
            c.with_opacity(clear, |c| {
                c.with_transform(sitting, |c| {
                    spotlight::mark(c, &guest.session, 0.0);
                    guest.figure.greet(&guest.session);
                    guest.figure.draw_resting(c, camera, time);
                });
                let dust = dust_on(&guest.session, now);
                c.with_transform(Matrix::translate(-46.0, -52.0), |c| dust::draw_web(c, dust, 46.0));
                // The front of the bag, into which they have sunk, and their feet on it
                c.geometry(front, None, &model.lip);
                c.with_transform(Matrix::translate(-4.0, -10.0), |c| dust::draw(c, dust, 36.0, 11.0));
                for side in [-1.0, 1.0].into_iter().filter(|_| !guest.figure.floats()) {
                    c.ellipse(guest.figure.sole(), None, Point::new(3.0 + side * 10.0, -7.0 + side * -1.5), 7.0, 8.0);
                }
            });
        });
    }

    fn plate(&self, camera: Camera) -> Rect {
        let bounds = self.bounds(camera);
        Rect::new(bounds.x + 14.0, bounds.y, 200.0, 54.0)
    }

    /// Whether a point is on the furniture or its name, where a click shows all finished tasks.
    pub fn contains(&self, camera: Camera, point: Point) -> bool {
        if self.total == 0 {
            return false;
        }
        self.plate(camera).contains(point)
            || self.corners().flat_map(footprints).any(|r| {
                let floor = [r.top_left(), r.top_right(), r.bottom_right(), r.bottom_left()].map(|p| camera.project(p3(p.x, p.y, 0.0)));
                is_inside(&floor, point) || is_inside(&floor, point + Point::new(0.0, 40.0))
            })
    }
}

impl Place for Lounge {
    fn center(&self) -> P3 {
        CENTER
    }

    fn footprints(&self) -> Vec<Rect> {
        self.corners().flat_map(footprints).collect()
    }

    fn bounds(&self, camera: Camera) -> Rect {
        bounds(camera, smooth((self.open / OPENING).clamp(0.0, 1.0)))
    }

    fn final_bounds(&self, camera: Camera) -> Rect {
        bounds(camera, if self.wants_second { 1.0 } else { 0.0 })
    }

    fn is_lively(&self, _: Time, _: f64) -> bool {
        false
    }

    fn draw_shadow(&self, c: &mut Canvas, camera: Camera) {
        self.model.shadow.draw(c, camera);
        self.pads[0].iter().for_each(|pad| pad.draw(c, camera));
        if let (Some(second), true) = (&self.second, self.has_second()) {
            c.with_opacity(self.seen(1), |c| {
                c.with_transform(corner_shift(camera, true), |c| second.shadow.draw(c, camera));
                self.pads[1].iter().for_each(|pad| pad.draw(c, camera));
            });
        }
    }

    fn parts(&self, out: &mut Vec<Rect>) {
        out.extend_from_slice(&AREAS[self.corners()]);
    }

    fn draw_part(&self, index: usize, c: &mut Canvas, scene: &Scene) {
        self.draw(index, c, scene, &[], &|_, _| {});
    }

    fn draw_labels(&self, c: &mut Canvas, scene: &Scene, selected: Option<&str>, hovered: Option<&str>, _: Option<i64>) {
        for (g, spot) in self.here() {
            let key = Some(g.session.key());
            let area = tag_area(scene.camera, &SPOTS[spot]);
            c.with_opacity(scene.shows(area.y), |c| draw_tag(c, area, &g.session, scene.now, key == selected, key == hovered));
        }
    }

    fn draw_plate(&self, c: &mut Canvas, camera: Camera, _: Time) {
        let at = self.plate(camera);
        if camera.angle() != 0.0 {
            c.rect(night::floor().with_alpha(0xD8), None, at.inflate_xy(8.0, 4.0), 14.0, 14.0);
        }
        c.text(&Text::new("Settled", 25.0, night::title(), Weight::Bold, 260.0), at.top_left());
        let text = match self.total {
            0 => "nobody yet".into(),
            n => format!("{n} task{}  ·  click to see all", if n == 1 { "" } else { "s" }),
        };
        c.text(&Text::new(&text, 16.0, night::subtitle(), Weight::Medium, 260.0), at.top_left() + Point::new(0.0, 32.0));
    }

    /// They sleep in the dark.
    fn draw_light(&self, _: &mut Canvas, _: &Scene) {}

    fn plate_area(&self, camera: Camera) -> Rect {
        self.plate(camera)
    }

    fn taken(&self, camera: Camera, _: Time, out: &mut Vec<Rect>) {
        for (_, spot) in self.here() {
            let spot = &SPOTS[spot];
            out.push(tag_area(camera, spot));
            let (from, reach) = (camera.project(spot.at), 160.0 * SIZE);
            out.push(match spot.head {
                Some(head) => {
                    let along = camera.project(head);
                    let to = from + along * (reach * along.length().clamp(0.7, 1.1) / along.length().max(0.01));
                    Rect::from_points(Point::new(from.x.min(to.x), from.y.min(to.y)), Point::new(from.x.max(to.x), from.y.max(to.y))).inflate(22.0)
                }
                None => Rect::new(from.x - 52.0, from.y - 118.0, 104.0, 128.0),
            });
        }
    }

    fn hit(&self, camera: Camera, point: Point, _: Time, labels: bool) -> Option<Arc<Session>> {
        if labels {
            return self.here().find(|g| tag_area(camera, &SPOTS[g.1]).contains(point)).map(|g| g.0.session.clone());
        }
        let front = |head: P3| camera.facing(if head.x != 0.0 { p3(0.0, 1.0, 0.0) } else { p3(-1.0, 0.0, 0.0) }) > 0.0;
        self.here()
            .filter(|g| SPOTS[g.1].head.is_none_or(front))
            .map(|(g, spot)| (g, middle(camera, &SPOTS[spot]).distance(point)))
            .filter(|g| g.1 < 42.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|g| g.0.session.clone())
    }

    fn middle_of(&self, camera: Camera, key: &str) -> Option<Point> {
        Some(middle(camera, &SPOTS[self.here().find(|g| g.0.session.key() == key)?.1]))
    }

    fn mission_tip(&self, camera: Camera, key: &str, _: Time) -> Option<Point> {
        let spot = &SPOTS[self.here().find(|g| g.0.session.key() == key)?.1];
        Some(middle(camera, spot) + Point::new(0.0, if spot.head.is_none() { -52.0 } else { -34.0 }))
    }

    fn hit_close(&self, _: Camera, _: Point, _: Time) -> Option<Arc<Session>> {
        None
    }
}

impl Guest {
    fn since_landing(&self, time: f64) -> f64 {
        self.landed.map_or(60.0, |at| time - at)
    }
}

impl Hop {
    /// Gets up, flies over to the other place and lies or sits down there.
    fn draw(&self, c: &mut Canvas, camera: Camera, guest: &Guest, time: f64) {
        let k = ((time - self.start) / HOP_TIME).clamp(0.0, 1.0);
        let pose = |spot: usize| {
            let (tilt, shift) = landing(camera, &SPOTS[spot], guest.figure.floats());
            (tilt, camera.project(SPOTS[spot].at) + shift)
        };
        let ((up, from), (down, to)) = (pose(self.from), pose(self.to));
        let tilt = if k < 0.5 { up * (1.0 - smooth(k * 2.0)) } else { down * smooth(k * 2.0 - 1.0) };
        let at = from + (to - from) * smooth(k) - Point::new(0.0, if guest.figure.floats() { 12.0 } else { 60.0 } * 4.0 * k * (1.0 - k));
        c.with_transform(Matrix::scale(SIZE, SIZE) * Matrix::rotate(tilt) * Matrix::translate(at.x, at.y), |c| {
            let legs = if guest.figure.floats() { 0.0 } else { (k * PI).sin() };
            spotlight::mark(c, &guest.session, stride::DROP * legs);
            guest.figure.draw_walking(c, camera, 0.0, 0.0, time, legs, false)
        });
    }
}

/// On screen, from the first corner to one of the two.
fn corner_shift(camera: Camera, second: bool) -> Matrix {
    let to = if second { camera.project(SECOND) } else { Point::default() };
    Matrix::translate(to.x, to.y)
}

/// The space on screen. `grown`: how much of the space for the second corner is there, from 0 to 1.
fn bounds(camera: Camera, grown: f64) -> Rect {
    let around = |corner: usize| {
        let (mut left, mut top, mut right, mut bottom) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        let mut add = |p: Point| (left, top, right, bottom) = (left.min(p.x), top.min(p.y), right.max(p.x), bottom.max(p.y));
        let from = if corner == 0 { P3::default() } else { SECOND };
        for x in [0.0, LONG] {
            for y in [0.0, END] {
                for z in [0.0, BACK_Z] {
                    add(camera.project(from + p3(x, y, z)));
                }
            }
        }
        for bean in &SPOTS[beans(corner)] {
            let at = camera.project(bean.at);
            add(at + Point::new(-50.0, -112.0));
            add(at + Point::new(50.0, 10.0));
        }
        for spot in &SPOTS[spots(corner)] {
            let tag = tag_area(camera, spot);
            add(tag.top_left());
            add(tag.bottom_right());
        }
        Rect::new(left - 14.0, top - 40.0, right - left + 28.0, bottom - top + 48.0)
    };
    let one = around(0);
    if grown <= 0.0 {
        return one;
    }
    let both = one.union(around(1));
    let part = |a: f64, b: f64| a + (b - a) * grown;
    let (left, top) = (part(one.x, both.x), part(one.y, both.y));
    Rect::new(left, top, part(one.right(), both.right()) - left, part(one.bottom(), both.bottom()) - top)
}

/// Whether a point is in a shape without dents.
fn is_inside(corners: &[Point; 4], p: Point) -> bool {
    let turn = |i: usize| {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
    };
    (0..4).all(|i| turn(i) >= 0.0) || (0..4).all(|i| turn(i) <= 0.0)
}

fn dust_on(s: &Session, now: Time) -> f64 {
    s.completed_at.map_or(0.0, |done| dust::level(now.saturating_sub(done)))
}

/// How someone upright has to be tipped to lie on the sofa or to lean back in a beanbag, and moved.
/// `floats`: it settles down upright.
pub fn landing(camera: Camera, spot: &Spot, floats: bool) -> (f64, Point) {
    if floats {
        let (to, low) = spot.head.map_or((Point::new(4.0, 17.0), 46.0), |head| (camera.project(head * 42.0), 0.0));
        return (0.0, to + Point::new(0.0, (faceless::BASE - low) * SIZE));
    }
    let Some(head) = spot.head else { return (-0.14, Point::new(4.0, 17.0)) };
    let along = camera.project(head);
    (half_turn(along.y.atan2(along.x) + PI / 2.0), Point::default())
}

fn middle(camera: Camera, spot: &Spot) -> Point {
    match spot.head {
        Some(head) => camera.project(spot.at + head * 60.0),
        None => camera.project(spot.at) + Point::new(2.0, -48.0),
    }
}

/// In front of each place.
fn tag_area(camera: Camera, spot: &Spot) -> Rect {
    let p = camera.project(spot.tag);
    Rect::new(p.x - 48.0, p.y + 4.0, 96.0, 36.0)
}

pub fn draw_tag(c: &mut Canvas, area: Rect, s: &Session, now: Time, selected: bool, hovered: bool) {
    c.rect(Color::hex("#22A0205F"), None, area.translate(Point::new(0.0, 2.0)), 11.0, 11.0);
    c.rect(Color::WHITE, label::edge(selected, hovered), area, 11.0, 11.0);
    c.text(&Text::new(s.name(), 12.5, Color::hex("#3A0F2B"), Weight::SemiBold, area.w - 14.0), area.top_left() + Point::new(8.0, 3.0));
    c.text(&Text::new(&day(s, now), 11.0, Color::hex("#15803D"), Weight::SemiBold, area.w - 14.0), area.top_left() + Point::new(8.0, 18.5));
}

/// When it was finished: "14:05", "Yesterday" or "Monday", with a tick.
fn day(s: &Session, now: Time) -> String {
    let (at, now) = (time::local(s.completed_at.unwrap_or(now)), time::local(now));
    match now.day_number - at.day_number {
        ..=0 => format!("✓ {:02}:{:02}", at.hour, at.minute),
        1 => "✓ Yesterday".into(),
        _ => format!("✓ {}", time::WEEKDAYS.get(at.weekday as usize).copied().unwrap_or_default()),
    }
}

fn pads() -> [Vec<Pad>; 2] {
    [0, 1].map(|corner| PADS[corner].iter().map(|(x, y, turn)| Pad::new(p3(AREAS[corner].x + x, AREAS[corner].y + y, 0.0), *turn)).collect())
}

fn build(corner: usize) -> Model {
    let main = CLOTH[corner];
    let mut shadow = Sprite::new();
    // Not the #E8408F of the tables, which would come out one step different on the screen here.
    for i in 0..7 {
        let grow = 26.0 - i as f64 * 7.0;
        shadow.mark(Outline::flat(4.0 - grow, 4.0 - grow, 0.0, LONG + 6.0 + grow * 2.0, END + 6.0 + grow * 2.0, 50.0), p3(0.0, 0.0, 1.0), Color::hex("#12F0388A"));
    }
    let (dark, light) = (paint::shade(main, -0.18), paint::shade(main, 0.12));

    let leg = |sprite: &mut Sprite, x: f64, y: f64| {
        sprite.bar(p3(x, y, 0.0), p3(x, y, UNDER + 2.0), 7.0, WOOD).bias(-400.0);
    };
    // The base first: it is so long that its middle can be nearer than some of the cushions on it.
    let base = |sprite: &mut Sprite, x: f64, y: f64, width: f64, depth: f64| {
        sprite.slab(x, y, 28.0, width, depth, 28.0 - UNDER, 0.0, dark).bias(-300.0);
    };
    let seat = |sprite: &mut Sprite, x: f64, y: f64, width: f64, depth: f64| {
        sprite.cushion(Rect::new(x, y, width, depth), SEAT_Z, 14.0, 6.0, 5.0, light);
    };
    // Both armrests are the same, only turned.
    let arm = |x: f64, y: f64, width: f64, depth: f64, legs: [(f64, f64); 2]| {
        let mut arm = Sprite::new();
        legs.into_iter().for_each(|(x, y)| leg(&mut arm, x, y));
        arm.cushion(Rect::new(x, y, width, depth), 58.0, 58.0 - UNDER, 9.5, 9.5, main);
        arm
    };
    let sofa_back = |length: f64, at: &dyn Fn(f64, f64, f64) -> P3| {
        let mut sprite = Sprite::new();
        sprite.loft(back(length, at), main);
        sprite
    };
    // The corner of the seat, where both backs meet.
    let (x, y) = (LONG - THICK, THICK);

    let mut long = Row {
        seat: Sprite::new(),
        back: sofa_back(x - ARM, &|along, out, z| p3(x - along, y - out, z)),
        arm: arm(0.0, 0.0, ARM, DEEP, [(10.0, 11.0), (10.0, DEEP - 11.0)]),
    };
    leg(&mut long.back, LONG - 11.0, 11.0);
    leg(&mut long.seat, SIDE + 14.0, DEEP - 14.0);
    base(&mut long.seat, ARM - 4.0, y, x - ARM + 4.0, DEEP - y - 4.0);
    for i in 0..3 {
        seat(&mut long.seat, ARM + i as f64 * EACH, y, EACH, DEEP - y);
    }
    seat(&mut long.seat, SIDE, y, x - SIDE, DEEP - y);

    let mut side = Row {
        seat: Sprite::new(),
        back: sofa_back(END - ARM - y, &|along, out, z| p3(x + out, y + along, z)),
        arm: arm(SIDE, END - ARM, DEEP, ARM, [(SIDE + 11.0, END - 10.0), (LONG - 11.0, END - 10.0)]),
    };
    // One lies on the armrest.
    side.arm.then(gamepad::lying(p3(SIDE + DEEP / 2.0, END - ARM / 2.0 - 1.0, 58.0), 8.0));
    base(&mut side.seat, SIDE + 4.0, DEEP - 4.0, x - SIDE - 4.0, END - ARM - DEEP + 8.0);
    for i in 0..2 {
        seat(&mut side.seat, SIDE, DEEP + i as f64 * EACH, x - SIDE, EACH);
    }

    let cloth = SPOTS[beans(corner)].iter().map(|s| (soft(s.color), soft(paint::shade(s.color, 0.08)))).collect();
    let (empty, full, lip) = (blob(-46.0, -50.0, 46.0, 8.0), blob(-52.0, -60.0, 52.0, 9.0), blob(-45.0, -25.0, 46.0, 8.0));
    Model { shadow, long, side, empty, full, lip, cloth }
}

/// A back from the corner of the sofa to its end, as rings around it. `at`: a point so far along the seat, so far out from
/// it, and so high. It bends halfway around the corner, where the other back goes on. The end is round, and a bit of it is
/// in the armrest, or there would be a gap.
fn back(length: f64, at: &dyn Fn(f64, f64, f64) -> P3) -> Vec<Vec<P3>> {
    const EDGE: f64 = 7.0;
    const END_ROUND: f64 = 24.0;
    let ring = |along: f64, bend: f64, inset: f64, top: f64| -> Vec<P3> {
        let arc = |from: f64, middle: f64| {
            (0..=5).map(move |i| {
                let (sin, cos) = (from - i as f64 * PI / 10.0).sin_cos();
                (middle + cos * EDGE, top - EDGE + sin * EDGE)
            })
        };
        let over = arc(PI, EDGE).chain(arc(PI / 2.0, THICK - EDGE));
        let all = [(0.0, UNDER)].into_iter().chain(over).chain([(THICK, UNDER)]);
        all.map(|(out, z)| (out + (THICK / 2.0 - out) * inset, z)).map(|(out, z)| at(along - out * bend.sin(), out * bend.cos(), z)).collect()
    };
    let end = length + 6.0;
    let corner = (0..=4).map(|i| ring(0.0, (4 - i) as f64 * PI / 16.0, 0.0, BACK_Z));
    let round = (0..=8).map(|i| {
        let (sin, cos) = (i as f64 * PI / 16.0).sin_cos();
        ring(end - END_ROUND * (1.0 - sin), 0.0, sin.powi(8) * 0.4, BACK_Z - END_ROUND * (1.0 - cos))
    });
    corner.chain(round).collect()
}

fn blob(left: f64, top: f64, right: f64, bottom: f64) -> Geometry {
    let (width, height, middle) = (right - left, bottom - top, (left + right) / 2.0);
    let p = Point::new;
    PathBuilder::new()
        .begin(p(middle, top), true)
        .cubic_to(p(middle + width * 0.3, top), p(right - width * 0.04, top + height * 0.35), p(right, top + height * 0.68))
        .cubic_to(p(right + width * 0.02, bottom - height * 0.08), p(right - width * 0.16, bottom), p(middle, bottom))
        .cubic_to(p(left + width * 0.16, bottom), p(left - width * 0.02, bottom - height * 0.08), p(left, top + height * 0.68))
        .cubic_to(p(left + width * 0.04, top + height * 0.35), p(middle - width * 0.3, top), p(middle, top))
        .end(true)
        .build()
}

fn soft(c: Color) -> Brush {
    Brush::linear(&[(0.0, paint::shade(c, 0.2)), (0.5, c), (1.0, paint::shade(c, -0.22))], Point::new(0.2, 0.0), Point::new(0.8, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_label_of_those_who_rest_covers_another_one() {
        let camera = Camera::new(0.0);
        for (i, a) in SPOTS.iter().enumerate() {
            for (j, b) in SPOTS.iter().enumerate().take(i) {
                let (one, two) = (tag_area(camera, a), tag_area(camera, b));
                assert!(!one.inflate(2.0).intersects(two.inflate(2.0)), "{i} and {j}: {one:?} {two:?}");
            }
        }
    }
}
