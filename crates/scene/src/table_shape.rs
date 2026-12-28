//! Where a table goes on the floor. It starts out straight and turns a corner every few seats, alternately towards the viewer
//! and back to its first direction. So on screen it comes down in steps, and no corner is so sharp that people hide each other.
//! Everything is measured from the corner where the table starts.

use crate::iso::{p3, Camera, Outline, P3};
use classroom_gfx::{between, Point, Rect};
use std::f64::consts::{FRAC_PI_2, PI};

pub const PITCH: f64 = 152.0;
pub const DEPTH: f64 = 150.0;
/// Seats on the second side are shifted, so that each figure and its bubble fills a gap in the other row.
const STAGGER: f64 = 72.0;
const MARGIN: f64 = 26.0;
const FIRST_Y: f64 = -34.0;
const SECOND_Y: f64 = DEPTH + 42.0;

/// One straight part. Seats have a column, and are on its first or its second side.
pub struct Wing {
    pub index: usize,
    /// From this part to the table. Its angle is 0, or a quarter turn towards the viewer.
    turn: Camera,
    origin: P3,
    pub length: f64,
    /// Its first column, and how many there are at most.
    pub first: usize,
    pub count: usize,
    /// How many columns fit on it now, at least 1. A fraction while the table grows or shrinks.
    pub columns: f64,
    /// 0 to 1: comes out of the part before.
    pub shown: f64,
    pub has_next: bool,
    /// Where each place starts and ends along this part, by seat number from its own first seat.
    places: Vec<(f64, f64)>,
}

fn side_y(second: bool) -> f64 {
    if second { SECOND_Y } else { FIRST_Y }
}

impl Wing {
    /// From this part to the table.
    pub fn at(&self, x: f64, y: f64, z: f64) -> P3 {
        self.origin + self.turn.rotate(p3(x, y, z))
    }

    /// Which way somebody looks who sits there, as an angle.
    pub fn facing(&self, second: bool) -> f64 {
        self.turn.angle() + if second { PI } else { 0.0 }
    }

    /// `column` is counted from the start of this part. Can be a fraction.
    pub fn seat(&self, column: f64, second: bool) -> P3 {
        let whole = column as usize;
        let middle = |c: usize| {
            let (start, end) = self.places[c.min(self.count - 1) * 2 + second as usize];
            (start + end) / 2.0
        };
        self.at(middle(whole) + (column - whole as f64) * (middle(whole + 1) - middle(whole)), side_y(second), 0.0)
    }

    /// The floor under the table.
    pub fn floor(&self) -> Rect {
        self.area(0.0, 0.0, self.length, DEPTH)
    }

    /// The floor under a row of chairs.
    pub fn row(&self, second: bool) -> Rect {
        let y = side_y(second);
        self.area(self.places[second as usize].0 + 29.0, y - 32.0, end(&self.places, self.columns, second) - 29.0, y + 32.0)
    }

    fn area(&self, x1: f64, y1: f64, x2: f64, y2: f64) -> Rect {
        let (a, b) = (self.at(x1, y1, 0.0), self.at(x2, y2, 0.0));
        Rect::from_points(Point::new(a.x, a.y), Point::new(b.x, b.y))
    }
}

pub struct TableShape {
    /// Never empty.
    pub wings: Vec<Wing>,
    /// Everything the table itself covers, without chairs.
    pub area: Rect,
}

impl TableShape {
    /// `columns`: how many seats there are on each side.
    /// `room_of`: how wide a seat is, compared to that of someone alone, and how far it is kept apart from teams on the other side.
    pub fn new(account_id: &str, columns: f64, room_of: impl Fn(usize) -> (f64, f64)) -> TableShape {
        let mut wings: Vec<Wing> = Vec::new();
        let mut origin = P3::default();
        let mut first = 0;
        while wings.is_empty() || (first as f64) < columns {
            let index = wings.len();
            let count = count_of(account_id, index);
            let places = places(index, first, count, &room_of);
            // The part gets longer first, then the next one comes out of it, and then the chairs appear.
            let after = columns - first as f64;
            let next = ((after - count as f64) * 4.0).clamp(0.0, 1.0);
            let here = between(after, 1.0, count as f64);
            let shown = if index == 0 { 1.0 } else { (after * 4.0 - 1.0).clamp(0.0, 1.0) };
            let turns_away = index % 2 == 1;
            let (one, two) = (end(&places, here, false), end(&places, here, true));
            let straight = one.max(two) + if index == 0 { MARGIN / 2.0 + STAGGER } else { 34.0 };
            // Those at the inside of the corner need room for their labels, too.
            let turned = if turns_away { (one + DEPTH + 6.0).max(two + 20.0) } else { (two + DEPTH + 36.0).max(one + 20.0) };
            let wing = Wing {
                index,
                turn: Camera::new(if turns_away { FRAC_PI_2 } else { 0.0 }),
                origin,
                length: (straight + (turned - straight) * next) * shown,
                first,
                count,
                columns: here,
                shown,
                has_next: next > 0.0,
                places,
            };
            origin = if turns_away { wing.at(wing.length - DEPTH, 0.0, 0.0) } else { wing.at(wing.length, DEPTH, 0.0) };
            wings.push(wing);
            first += count;
        }
        let area = wings.iter().fold(Rect::default(), |all, w| all.union(w.floor()));
        TableShape { wings, area }
    }

    fn wing_of(&self, column: usize) -> &Wing {
        self.wings.iter().find(|w| column < w.first + w.count).unwrap_or(&self.wings[self.wings.len() - 1])
    }

    /// Where a seat number is, and which way one looks there.
    pub fn seat(&self, number: usize) -> (&Wing, P3, f64) {
        let (column, second) = (number / 2, number % 2 == 1);
        let wing = self.wing_of(column);
        (wing, wing.seat(column.saturating_sub(wing.first) as f64, second), wing.facing(second))
    }

    /// The outline around the whole table in one piece, with margins on all sides.
    pub fn around(&self, start: f64, end: f64, first: f64, second: f64, radius: f64) -> Vec<Point> {
        // Along the first side to the end, and back along the second side.
        let (mut there, mut back): (Vec<Point>, Vec<Point>) = (Vec::new(), Vec::new());
        let (mut a, mut b, mut last, mut is_away) = (Point::default(), Point::default(), 0.0f64, false);
        for w in &self.wings {
            let away = w.index % 2 == 1;
            let floor = w.floor();
            // Lines along this part. Their corners are where they meet the lines of the next one.
            let one = if away { floor.right() + first } else { floor.top() - first };
            let two = if away { floor.left() - second } else { floor.bottom() + second };
            if w.index == 0 {
                a = Point::new(floor.left() - start, one);
                b = Point::new(floor.left() - start, two);
            } else if away {
                a = Point::new(one, a.y);
                b = Point::new(two, b.y);
            } else {
                a = Point::new(a.x, one);
                b = Point::new(b.x, two);
            }
            there.push(a);
            back.push(b);
            last = if away { floor.bottom() } else { floor.right() } + end;
            // While it only just comes out, it is still inside the margin of the part before.
            if w.index > 0 {
                last = last.max(if away { a.y.max(b.y) } else { a.x.max(b.x) } + 1.0);
            }
            is_away = away;
        }
        let end_of = |p: Point| if is_away { Point::new(p.x, last) } else { Point::new(last, p.y) };
        there.push(end_of(a));
        there.push(end_of(b));
        there.extend(back.into_iter().rev());
        Outline::round(&there, |_| radius)
    }
}

/// Two or three columns up to each corner. It depends on the account only, so tables differ, but none ever changes its shape
/// while people come and go.
fn count_of(account_id: &str, index: usize) -> usize {
    let hash = account_id.encode_utf16().chain([index as u16]).fold(2166136261u32, |h, c| (h ^ c as u32).wrapping_mul(16777619));
    2 + (hash >> 13 & 1) as usize
}

/// Gives everybody their part of the table, by seat number. Teams never face each other, because their big screens would
/// cover the others: a team moves along until it is past all teams on the other side.
fn places(index: usize, first: usize, count: usize, room_of: &impl Fn(usize) -> (f64, f64)) -> Vec<(f64, f64)> {
    let mut places: Vec<(f64, f64)> = Vec::with_capacity(2 * count);
    // Side, end, and how far it is kept apart
    let mut teams: Vec<(usize, f64, f64)> = Vec::new();
    for seat in 0..2 * count {
        let side = seat % 2;
        let start = if seat >= 2 {
            places[seat - 2].1
        } else if index == 0 {
            MARGIN / 2.0 + side as f64 * STAGGER
        } else if side == index % 2 {
            // After a corner, those on the inside sit further away from it.
            PITCH / 2.0
        } else {
            0.0
        };
        let (width, apart) = room_of(first * 2 + seat);
        let push = teams.iter().filter(|t| t.0 != side).map(|t| (t.1 - start) * t.2 * apart).fold(0.0, f64::max);
        // Around the corner they sit one below the other on screen, so their labels need a little more room.
        let end = start + push + (width + if index % 2 == 1 { 0.16 } else { 0.0 }) * PITCH;
        places.push((start + push, end));
        if apart > 0.0 {
            teams.push((side, end, apart));
        }
    }
    places
}

/// Where a number of columns ends on one side. Also for parts of a column.
fn end(places: &[(f64, f64)], columns: f64, second: bool) -> f64 {
    let side = second as usize;
    let whole_end = |count: usize| if count == 0 { places[side].0 } else { places[(count - 1) * 2 + side].1 };
    let whole = (columns as usize).min(places.len() / 2);
    let here = whole_end(whole);
    if whole as f64 == columns || whole == places.len() / 2 { here } else { here + (columns - whole as f64) * (whole_end(whole + 1) - here) }
}
