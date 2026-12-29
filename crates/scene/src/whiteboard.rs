//! A whiteboard at the side of the room. Now and then one of those who work goes there and writes down what it thinks of, stroke by stroke.
//! That stays until the next one wipes it. Its own coordinates: X along the board, and the side one writes on looks along +Y.

use crate::handwriting::{self, Stroke, HIGH, LETTERS, LINE, LINES, STEP};
use crate::iso::{p3, Baked, Camera, Outline, Sprite, P3};
use crate::paint;
use crate::pastime::Pastime;
use crate::place::{Place, Scene};
use classroom_core::{Session, Time, MINUTE};
use classroom_gfx::{Brush, Canvas, Color, Matrix, PathBuilder, Picture, Point, Rect};
use std::sync::Arc;

const MARGIN: f64 = 13.0;
const WIDTH: f64 = LETTERS as f64 * STEP + MARGIN * 2.0;
/// The lower and the upper edge. It is low, because those who write are small.
const LOW: f64 = 28.0;
const TOP: f64 = LOW + MARGIN * 2.0 + LINE * (LINES - 1) as f64 + HIGH + 3.0;
/// What it covers on the floor.
const FLOOR: Rect = Rect::new(0.0, -14.0, WIDTH, 26.0);
/// How far one stands in front of it, and to the right of what one writes.
const AWAY: f64 = 36.0;
const ASIDE: f64 = 42.0;
const PENS: [Color; 2] = [Color::hex("#1D1B4C"), Color::hex("#D0340F")];

/// Seconds: to wipe it, to look at what is there now, and at least and at most to write it.
const WIPE: f64 = 1.5;
const LOOK: f64 = 2.5;
const WRITE: (f64, f64) = (10.0, 17.0);

#[derive(Clone, Copy, PartialEq)]
enum Work {
    /// Nobody writes.
    Nothing,
    /// Since so many seconds.
    Wipes(f64),
    Writes,
    Looks(f64),
}

/// How somebody stands at the board: where, in which direction, how far they went along it and how fast, and what the hand reaches for.
#[derive(Clone, Copy)]
pub(crate) struct Stand {
    pub at: P3,
    pub heading: f64,
    pub walked: f64,
    pub swing: f64,
    pub reach: Option<P3>,
}

pub struct Board {
    /// See `size`.
    pub size: u8,
    pub(crate) when: Pastime,
    work: Work,
    model: Sprite,
    shadow: Sprite,
    /// What stands on it, and what comes there after the wipe.
    strokes: Vec<Stroke>,
    next: Vec<Stroke>,
    /// Those that are done, in one picture.
    done: Baked<(Camera, usize)>,
    /// How far the pen came: the number of the stroke, and how far along it. Between two strokes it moves through the air.
    pen: (usize, f64),
    /// In units per second.
    speed: f64,
    /// The one who writes: where, and as in `Stand`.
    feet: Point,
    walked: f64,
    swing: f64,
    time: f64,
}

/// How long a stroke is, with the way to it from the end of the one before.
fn length(points: &[Point]) -> f64 {
    points.windows(2).map(|p| p[0].distance(p[1])).sum()
}

/// The first part of a stroke, so long.
fn part(points: &[Point], mut long: f64) -> Vec<Point> {
    let mut out: Vec<Point> = points.first().copied().into_iter().collect();
    for p in points.windows(2) {
        let way = p[0].distance(p[1]);
        if way >= long {
            out.push(p[0] + (p[1] - p[0]) * (long / way.max(1e-9)));
            break;
        }
        out.push(p[1]);
        long -= way;
    }
    out
}

/// How large the board is, for 0 to 4. Where there is room it is larger, so that everybody can read it.
pub(crate) fn size(step: u8) -> f64 {
    0.8 + 0.15 * f64::from(step)
}

/// From the paper to the board.
fn on_board(p: Point) -> P3 {
    p3(p.x + MARGIN + 3.0, 1.0, p.y + LOW + MARGIN)
}

impl Default for Board {
    fn default() -> Board {
        Board::new()
    }
}

impl Board {
    pub fn new() -> Board {
        Board {
            size: 0,
            when: Pastime::new(4 * MINUTE),
            work: Work::Nothing,
            model: build(),
            shadow: shadow(),
            strokes: Vec::new(),
            next: Vec::new(),
            done: Baked::new(),
            pen: (0, 0.0),
            speed: 0.0,
            feet: Point::default(),
            walked: 0.0,
            swing: 0.0,
            time: 0.0,
        }
    }

    /// Where one comes to.
    pub fn approach(&self) -> P3 {
        p3(MARGIN * size(self.size) + ASIDE, AWAY, 0.0)
    }

    pub fn is_used(&self) -> bool {
        self.work != Work::Nothing
    }

    /// Somebody is there and begins.
    pub fn begin(&mut self, session: &Session, seed: u64, time: f64, now: Time) {
        let (lines, sketch) = handwriting::thought(session, now);
        self.next = handwriting::write(&lines, sketch, seed);
        let air = |s: &[Stroke]| s.windows(2).map(|s| s[0].points.last().zip(s[1].points.first()).map_or(0.0, |p| p.0.distance(*p.1))).sum::<f64>();
        let total = self.next.iter().map(|s| length(&s.points)).sum::<f64>() + air(&self.next);
        self.speed = total / (total / 110.0).clamp(WRITE.0, WRITE.1);
        let start = self.approach();
        (self.feet, self.walked, self.swing, self.time) = (Point::new(start.x, start.y), 0.0, 0.0, time);
        if self.strokes.is_empty() { self.take_next() } else { self.work = Work::Wipes(0.0) }
    }

    fn take_next(&mut self) {
        (self.strokes, self.pen, self.work) = (std::mem::take(&mut self.next), (0, 0.0), Work::Writes);
        self.done.clear();
    }

    /// Whoever writes leaves. What is there stays as it is, but not half of what was there before.
    pub fn stop(&mut self) {
        if matches!(self.work, Work::Wipes(_)) {
            self.strokes.clear();
        }
        self.work = Work::Nothing;
    }

    /// Time goes on, but not while `waits`: then somebody has clicked whoever writes. Returns whether all is done.
    pub fn advance(&mut self, time: f64, waits: bool) -> bool {
        // After a long time without pictures nobody hurries.
        let seconds = (time - std::mem::replace(&mut self.time, time)).clamp(0.0, 0.25);
        if waits {
            self.swing = 0.0;
            return false;
        }
        match &mut self.work {
            Work::Nothing => return true,
            Work::Wipes(since) => {
                *since += seconds;
                if *since >= WIPE {
                    self.take_next();
                }
            }
            Work::Writes => {
                self.pen.1 += self.speed * seconds;
                while let Some(stroke) = self.strokes.get(self.pen.0) {
                    let long = length(&stroke.points) + self.air(self.pen.0);
                    if self.pen.1 < long {
                        break;
                    }
                    self.pen = (self.pen.0 + 1, self.pen.1 - long);
                }
                if self.pen.0 >= self.strokes.len() {
                    self.work = Work::Looks(0.0);
                }
            }
            Work::Looks(since) => {
                *since += seconds;
                if *since > LOOK {
                    return true;
                }
            }
        }
        let wide = WIDTH * size(self.size);
        // They follow their hand in small steps, and at the end they go out of the way.
        let goal = match self.hand() {
            Some(hand) => Point::new((hand.x + ASIDE).min(wide + 26.0), AWAY),
            None => Point::new(wide + 30.0, AWAY + 6.0),
        };
        let (way, far) = (goal - self.feet, goal.distance(self.feet));
        let step = (far * 5.0).min(190.0) * seconds;
        if far > 0.01 {
            self.feet += way * (step / far).min(1.0);
        }
        self.walked += step;
        self.swing = (step / seconds.max(0.001) / 120.0).min(1.0);
        false
    }

    /// The way of the pen through the air after a stroke.
    fn air(&self, stroke: usize) -> f64 {
        let end = self.strokes.get(stroke).and_then(|s| s.points.last());
        end.zip(self.strokes.get(stroke + 1).and_then(|s| s.points.first())).map_or(0.0, |(a, b)| a.distance(*b))
    }

    /// What the hand of whoever writes is at.
    fn hand(&self) -> Option<P3> {
        let hand = match self.work {
            Work::Wipes(since) => Some(p3(wiped(since), 3.0, LOW + (TOP - LOW) * (0.5 + 0.2 * (since * 9.0).sin()))),
            Work::Writes => {
                let stroke = self.strokes.get(self.pen.0)?;
                let left = self.pen.1 - length(&stroke.points);
                if left < 0.0 {
                    return part(&stroke.points, self.pen.1).last().map(|p| on_board(*p) * size(self.size));
                }
                let (from, to) = (stroke.points.last()?, self.strokes.get(self.pen.0 + 1)?.points.first()?);
                Some(on_board(*from + (*to - *from) * (left / self.air(self.pen.0).max(0.01))) + p3(0.0, 5.0, 0.0))
            }
            _ => None,
        };
        hand.map(|h| h * size(self.size))
    }

    fn scaled(&self) -> Matrix {
        Matrix::scale(size(self.size), size(self.size))
    }

    /// `corner`: where the board is in the room.
    pub(crate) fn stand(&self, corner: P3) -> Stand {
        let (at, hand) = (p3(self.feet.x, self.feet.y, 0.0), self.hand());
        let to = hand.unwrap_or(p3(WIDTH * 0.5, 0.0, 0.0)) - at;
        let heading = to.y.min(-20.0).atan2(to.x.min(-20.0));
        Stand { at: corner + at, heading, walked: self.walked, swing: self.swing, reach: hand.map(|h| corner + h) }
    }

    fn draw_writing(&self, c: &mut Canvas, camera: Camera) {
        let line = |stroke: &Stroke, points: &[Point]| {
            let mut path = PathBuilder::new();
            let mut all = points.iter().map(|p| camera.project(on_board(*p)));
            path.begin(all.next().unwrap_or_default(), false);
            for p in all {
                path.line_to(p);
            }
            (path.end(false).build(), paint::round_pen(PENS[stroke.pen], 4.4).round_join())
        };
        let count = if self.work == Work::Writes { self.pen.0 } else { self.strokes.len() }.min(self.strokes.len());
        if count > 0 {
            self.done.draw(c, (camera, count), || {
                let picture = Picture::new();
                for stroke in &self.strokes[..count] {
                    let (path, pen) = line(stroke, &stroke.points);
                    picture.add(&path, Brush::None, Some(pen));
                }
                picture
            });
        }
        match (self.work, self.strokes.get(count)) {
            (Work::Writes, Some(stroke)) => {
                let (path, pen) = line(stroke, &part(&stroke.points, self.pen.1));
                c.geometry(Brush::None, Some(pen), &path);
            }
            (Work::Wipes(since), _) => {
                let at = |x: f64, z: f64| camera.project(p3(x, 1.0, z));
                let side = |x: f64, wide: f64, low: f64, high: f64| [at(x, low), at(x, high), at(x + wide, high), at(x + wide, low)];
                c.polygon(paint::WHITE, None, &side(5.0, (wiped(since) - 5.0).max(0.0), LOW + 5.0, TOP - 5.0));
                c.polygon(Color::hex("#4A4560"), None, &side(wiped(since) - 4.0, 9.0, LOW + 12.0, TOP - 12.0));
            }
            _ => {}
        }
    }
}

/// How far it is wiped, from the left.
fn wiped(since: f64) -> f64 {
    5.0 + (WIDTH - 10.0) * (since / WIPE).min(1.0)
}

fn build() -> Sprite {
    let (metal, frame) = (Color::hex("#8D88A3"), Color::hex("#C9C5D8"));
    let mut s = Sprite::new();
    for x in [22.0, WIDTH - 22.0] {
        s.bar(p3(x, -12.0, 3.0), p3(x, 11.0, 3.0), 6.0, metal);
        s.bar(p3(x, -4.0, 3.0), p3(x, -4.0, LOW + 6.0), 6.0, metal);
    }
    s.box_(0.0, 0.0, LOW, WIDTH, 5.0, TOP - LOW, 7.0, frame).bias(8.0);
    s.panel(4.5, 0.0, LOW + 4.5, WIDTH - 9.0, TOP - LOW - 9.0, 4.0, paint::WHITE);
    s.back_panel(8.0, -5.0, LOW + 8.0, WIDTH - 16.0, TOP - LOW - 16.0, 4.0, Color::hex("#E9E6F1"));
    // The tray with two pens
    s.box_(WIDTH * 0.3, 7.0, LOW - 1.0, WIDTH * 0.4, 7.0, 4.0, 2.0, metal).bias(16.0);
    for (i, color) in PENS.into_iter().enumerate() {
        let x = WIDTH * (0.36 + 0.14 * i as f64);
        s.bar(p3(x, 5.0, LOW + 5.0), p3(x + 20.0, 5.0, LOW + 5.0), 4.5, color).bias(20.0);
    }
    s
}

fn shadow() -> Sprite {
    let mut s = Sprite::new();
    for i in 0..4 {
        let grow = 26.0 - f64::from(i) * 9.0;
        s.mark(Outline::flat(-grow, -14.0 - grow, 0.0, WIDTH + 2.0 * grow, 34.0 + 2.0 * grow, 30.0), p3(0.0, 0.0, 1.0), Color::hex("#174A92E0"));
    }
    s
}

/// With room for whoever stands there.
pub(crate) fn bounds(camera: Camera, step: u8) -> Rect {
    let k = size(step);
    let (wide, back) = (WIDTH * k, FLOOR.y * k);
    let floor = [(0.0, back), (wide + 40.0, back), (0.0, 68.0), (wide + 40.0, 68.0)].map(|(x, y)| camera.project(p3(x, y, 0.0)));
    let top = [0.0, wide].map(|x| camera.project(p3(x, 0.0, TOP * k + 4.0)));
    floor.iter().chain(&top).fold(Rect::from_points(floor[0], top[0]), |all, p| all.union(Rect::from_points(floor[0], *p)))
}

pub(crate) fn center(step: u8) -> P3 {
    p3(WIDTH / 2.0 * size(step), 0.0, 0.0)
}

fn floor(step: u8) -> Rect {
    Rect::new(0.0, FLOOR.y * size(step), WIDTH * size(step), FLOOR.h * size(step))
}

impl Place for Board {
    fn center(&self) -> P3 {
        center(self.size)
    }
    fn footprints(&self) -> Vec<Rect> {
        vec![floor(self.size)]
    }
    fn bounds(&self, camera: Camera) -> Rect {
        bounds(camera, self.size)
    }
    fn final_bounds(&self, camera: Camera) -> Rect {
        bounds(camera, self.size)
    }
    fn is_lively(&self, _: Time, _: f64) -> bool {
        self.is_used()
    }
    fn draw_shadow(&self, c: &mut Canvas, camera: Camera) {
        c.with_transform(self.scaled(), |c| self.shadow.draw(c, camera));
    }
    fn parts(&self, out: &mut Vec<Rect>) {
        out.push(floor(self.size));
    }
    fn draw_part(&self, _: usize, c: &mut Canvas, scene: &Scene) {
        c.with_transform(self.scaled(), |c| {
            self.model.draw(c, scene.camera);
            // From behind there is nothing to read.
            if scene.camera.facing(p3(0.0, 1.0, 0.0)) > 0.05 {
                self.draw_writing(c, scene.camera);
            }
        });
    }
    fn draw_labels(&self, _: &mut Canvas, _: &Scene, _: Option<&str>, _: Option<&str>, _: Option<i64>) {}
    fn draw_light(&self, _: &mut Canvas, _: &Scene) {}
    fn draw_plate(&self, _: &mut Canvas, _: Camera, _: Time) {}
    fn plate_area(&self, _: Camera) -> Rect {
        Rect::default()
    }
    fn taken(&self, camera: Camera, _: Time, out: &mut Vec<Rect>) {
        out.push(bounds(camera, self.size));
    }
    fn hit(&self, _: Camera, _: Point, _: Time, _: bool) -> Option<Arc<Session>> {
        None
    }
    fn hit_close(&self, _: Camera, _: Point, _: Time) -> Option<Arc<Session>> {
        None
    }
    fn middle_of(&self, _: Camera, _: &str) -> Option<Point> {
        None
    }
    fn mission_tip(&self, _: Camera, _: &str, _: Time) -> Option<Point> {
        None
    }
}

/// The hand of whoever writes, and the pen in it. `goal`: where its tip is, seen from the one who holds it, with the feet on the floor.
pub(crate) fn draw_pen(c: &mut Canvas, camera: Camera, shoulder: P3, goal: P3, sleeve: Color, hand: Color) {
    let way = goal - shoulder;
    let far = way.dot(way).sqrt().max(1.0);
    let held = camera.project(shoulder + way * ((far - 24.0).clamp(10.0, 66.0) / far));
    let tip = camera.project(goal);
    c.line(paint::round_pen(sleeve, 8.0), camera.project(shoulder), held);
    c.line(paint::round_pen(Color::hex("#5B5470"), 6.5), held, tip);
    c.line(paint::round_pen(PENS[0], 4.4), tip + (held - tip) * 0.12, tip);
    c.ellipse(hand, None, held, 6.5, 6.2);
}

/// The same pen without anybody who holds it.
pub(crate) fn draw_floating_pen(c: &mut Canvas, camera: Camera, goal: P3) {
    let (tip, end) = (camera.project(goal), camera.project(goal) + Point::new(13.0, -26.0));
    c.line(paint::round_pen(Color::hex("#5B5470"), 6.5), end, tip);
    c.line(paint::round_pen(PENS[0], 4.4), tip + (end - tip) * 0.12, tip);
}

/// Where the board itself stands, a number in `floor_plan::Layout`.
pub(crate) type Side = u8;
pub(crate) const NOWHERE: Side = 3;

/// Its top left corner on screen in the unturned room, if it is at that side. `tables` and `sofa`: what these cover there. None: it cannot be there.
pub(crate) fn beside(side: Side, tables: Rect, sofa: Option<(Rect, bool)>, size: classroom_gfx::Size) -> Option<Point> {
    const GAP: f64 = 16.0;
    match (side, sofa) {
        // To the left of the sofa, behind the tables
        (0, Some((sofa, true))) => {
            let free = sofa.x - tables.x;
            Some(Point::new(tables.x + ((free - size.w) / 2.0).min(free - GAP - size.w), sofa.bottom() - size.h))
        }
        // Below the sofa or above it, beside the tables
        (0, Some((sofa, false))) => Some(Point::new(sofa.x + (sofa.w - size.w) / 2.0, sofa.bottom() + GAP)),
        (1, Some((sofa, false))) => Some(Point::new(sofa.x + (sofa.w - size.w) / 2.0, sofa.y - GAP - size.h)),
        // In serious mode there is no sofa: to the right of the tables, or above them.
        (0, None) => Some(Point::new(tables.right() + GAP, tables.center().y - size.h / 2.0)),
        (1, None) => Some(Point::new(tables.right() - size.w, tables.y - GAP - size.h)),
        (2, _) => Some(Point::new(sofa.map_or(tables.x, |s| s.0.x.min(tables.x)) - GAP - size.w, tables.center().y - size.h / 2.0)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_wiped_written_stroke_by_stroke_and_stays() {
        let mut board = Board::new();
        let session = Session { goal: "Speed up move generation".into(), ..Session::default() };
        let mut time = 0.0;
        for round in 0..2 {
            board.begin(&session, round, time, 0);
            assert_eq!(round == 1, matches!(board.work, Work::Wipes(_)));
            let (mut wrote, mut before, mut hand) = (0.0, (0, 0.0), None);
            while !board.advance(time, false) {
                time += 0.05;
                if board.work == Work::Writes {
                    wrote += 0.05;
                    assert!(board.pen >= before || wrote < 0.1);
                    before = board.pen;
                    let now = board.hand().expect("it writes");
                    assert!(hand.is_none_or(|h: P3| (h - now).dot(h - now) < 400.0), "the pen never leaps");
                    // What is there can be seen: whoever writes stands to the right of it.
                    assert!(wrote < 1.0 || board.feet.x - now.x > 12.0);
                    hand = Some(now);
                } else {
                    hand = None;
                }
                assert!(time < 100.0);
            }
            assert!((9.0..18.0).contains(&wrote), "{wrote}");
            board.stop();
            assert!(!board.is_used() && !board.strokes.is_empty() && board.feet.x > WIDTH * size(board.size), "it is out of the way");
        }
    }

    #[test]
    fn it_waits_while_somebody_is_looked_at_and_can_be_left() {
        let mut board = Board::new();
        board.begin(&Session { goal: "Fix the menu".into(), ..Session::default() }, 1, 0.0, 0);
        let wait = |board: &mut Board, from: i32, waits| (from..from + 50).all(|i| !board.advance(f64::from(i) * 0.05, waits));
        assert!(wait(&mut board, 0, false));
        let pen = board.pen;
        assert!(wait(&mut board, 50, true));
        assert_eq!(pen, board.pen);
        board.stop();
        assert!(board.advance(9.0, false) && !board.strokes.is_empty());
    }
}
