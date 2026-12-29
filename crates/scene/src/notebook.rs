//! Whoever makes a plan works with a paper notebook and a pencil instead of the laptop: it writes some lines, and then it scratches its head with
//! the end of the pencil.

use crate::figure::INK;
use crate::iso::{p3, Camera, Sprite, P3};
use crate::paint::{self, WHITE};
use crate::walk::smooth;
use classroom_gfx::{Canvas, Color, Matrix, Point};
use std::cell::Cell;

/// Seconds until the laptop has made way for the notebook, or the other way round.
const CHANGE: f64 = 0.7;
/// Seconds: to write some lines and to think about them, the first of that, and until the pencil is up or down.
const ROUND: f64 = 9.5;
const WRITES: f64 = 5.6;
const LIFT: f64 = 0.55;
/// So many seconds is each seat ahead of the one before, so that those side by side do not scratch together.
const AHEAD: f64 = 2.3;
/// Lines in each round. After two rounds the page is full, and a new one comes.
const LINES: usize = 3;
/// Half of the width of a line, how far apart they are, and where the first one is, seen from the middle.
const HALF: f64 = 14.0;
const APART: f64 = 4.6;
const FIRST: f64 = 10.0;
/// This part of the time of a line it writes, and then the hand goes back.
const WRITTEN: f64 = 0.74;

const YELLOW: Color = Color::hex("#FFC21F");
const PINK: Color = Color::hex("#FF7FA5");
const COVER: Color = Color::hex("#2F6BFF");

#[derive(Default)]
pub(crate) struct Notebook(Cell<Now>);

#[derive(Clone, Copy, Default)]
struct Now {
    /// 0: at the laptop, 1: at the notebook.
    level: f64,
    time: f64,
    /// Rounds since the start, and how many seconds of this one are over.
    round: usize,
    part: f64,
    /// Where the middle of it lies: aside, if its user hides it.
    bench: P3,
}

impl Notebook {
    /// Before each picture. `number`: the seat.
    pub fn follow(&self, plans: bool, camera: Camera, time: f64, number: usize) {
        let before = self.0.get();
        if !plans && before.level <= 0.0 {
            return self.0.set(Now { time, ..Now::default() });
        }
        let step = (time - before.time) / CHANGE;
        let level = (before.level + if plans { step } else { -step }).clamp(0.0, 1.0);
        let all = time + number as f64 * AHEAD;
        let aside = smooth((-camera.facing(p3(0.0, 1.0, 0.0)) / 0.6).clamp(0.0, 1.0));
        self.0.set(Now { level, time, round: (all / ROUND) as usize, part: all % ROUND, bench: p3(18.0 * aside, 72.0, 82.0) });
    }

    pub fn leave(&self) {
        self.0.set(Now::default());
    }

    pub fn level(&self) -> f64 {
        self.0.get().level
    }

    /// How far the pencil is up at the head, from 0 to 1.
    pub fn thinks(&self) -> f64 {
        let now = self.0.get();
        let since = now.part - WRITES;
        smooth((since / LIFT).clamp(0.0, 1.0)) * smooth(((ROUND - WRITES - since) / LIFT).clamp(0.0, 1.0)) * now.level
    }

    /// How far the hand goes to and fro there. It pauses in the middle, to think.
    pub fn scratch(&self) -> f64 {
        let since = self.0.get().part - WRITES - LIFT;
        let pause = smooth(((since - 1.1).abs() / 0.25 - 0.4).clamp(0.0, 1.0));
        (since * 17.0).sin() * 3.6 * self.thinks() * pause
    }

    /// How far a hand is from where it lies otherwise: one writes, and the other one holds the page.
    pub fn hand(&self, writes: bool, side: f64, rest: P3) -> P3 {
        let now = self.0.get();
        let goal = if writes { now.tip() + p3(2.0 * side, -4.0, 8.0) } else { now.bench + p3(side * 22.0, -6.0, 3.0) };
        (goal - rest) * smooth(now.level)
    }
}

impl Now {
    /// How many lines of this round are written.
    fn written(&self) -> f64 {
        (self.part / (WRITES - 0.2)).clamp(0.0, 1.0) * LINES as f64
    }

    /// Where the pencil writes. The hand glides along the line and back to the next one. It never bounces: that looked nervous.
    fn tip(&self) -> P3 {
        let first = (self.round % 2 * LINES) as f64;
        let done = self.written().min(LINES as f64 - 0.001);
        let (line, along) = (done.floor(), done.fract());
        let back = smooth(((along - WRITTEN) / (1.0 - WRITTEN)).clamp(0.0, 1.0));
        let is_last = line as usize == LINES - 1;
        let x = (along / WRITTEN).min(1.0) - if is_last { 0.0 } else { back };
        let y = first + line + if is_last { 0.0 } else { back };
        self.bench + p3(x * 2.0 * HALF - HALF, FIRST - y * APART, 4.0)
    }
}

thread_local! {
    static BOOK: Sprite = {
        let mut all = Sprite::new();
        all.box_(-22.0, 19.0, 0.0, 44.0, 38.0, 1.6, 2.0, COVER);
        all.box_(-20.0, 17.5, 1.6, 40.0, 35.0, 1.8, 1.0, WHITE);
        all
    };
}

/// What lies on the table. The origin is that of the seat.
pub(crate) fn draw(c: &mut Canvas, camera: Camera, book: &Notebook) {
    let now = book.0.get();
    // First the laptop goes, then this comes.
    let shown = now.level * 2.0 - 1.0;
    if shown <= 0.0 {
        return;
    }
    c.with_opacity(shown, |c| {
        let at = camera.project(now.bench);
        c.with_transform(Matrix::translate(at.x, at.y), |c| BOOK.with(|b| b.draw(c, camera)));
        let on = |x: f64, y: f64| camera.project(now.bench + p3(x, y, 3.4));
        for i in 0..6 {
            // The rings
            let x = f64::from(i) * 6.4 - 16.0;
            c.line(paint::round_pen(INK, 2.0), on(x, 15.5), on(x, 19.5));
        }
        let (full, written) = (now.round % 2 * LINES, now.written());
        // At its end, a full page goes and an empty one comes.
        let stays = if full > 0 { ((ROUND - now.part) / 0.4).min(1.0) } else { 1.0 };
        c.with_opacity(stays, |c| {
            for i in 0..2 * LINES {
                let long = if i < full { 1.0 } else { ((written - (i - full) as f64) / WRITTEN).clamp(0.0, 1.0) };
                // Words of different length, the same ones on the same line.
                let end = [1.0, 0.84, 0.95, 0.72, 1.0, 0.8][i] * long;
                if long > 0.0 {
                    let y = FIRST - i as f64 * APART;
                    c.line(paint::round_pen(if i % 3 == 0 { COVER } else { INK }, 2.0), on(-HALF, y), on(-HALF + 2.0 * HALF * end, y));
                }
            }
        });
    });
}

/// The pencil in a hand. `up`: 0 while it writes, 1 at the head, which is on the left of the hand then.
pub(crate) fn draw_pencil(c: &mut Canvas, hand: Point, up: f64, level: f64) {
    let way = Point::new(11.0, -30.0) * (1.0 - up) + Point::new(-29.0, -13.0) * up;
    let at = |k: f64| hand + way * (k - 0.35);
    c.with_opacity(level, |c| {
        c.line(paint::pen(INK, 3.0), at(-0.1), at(0.1));
        c.line(paint::pen(YELLOW, 7.0), at(0.08), at(0.86));
        c.line(paint::round_pen(PINK, 7.0), at(0.9), at(1.0));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(number: usize, time: f64) -> Notebook {
        let book = Notebook::default();
        book.follow(true, Camera::new(0.0), 1.0, number);
        book.follow(true, Camera::new(0.0), time, number);
        book
    }

    #[test]
    fn writes_and_scratches_and_nothing_leaps() {
        for i in 0..(ROUND * 400.0) as usize {
            let (a, b) = (at(3, 100.0 + i as f64 / 200.0), at(3, 100.0 + (i + 1) as f64 / 200.0));
            // Where a new page begins, the pencil is at the head, and nobody sees where it would write.
            if a.0.get().round == b.0.get().round {
                let way = a.0.get().tip() - b.0.get().tip();
                assert!(way.dot(way).sqrt() < 1.8, "{i}: {way:?}");
            }
            assert!((a.thinks() - b.thinks()).abs() < 0.03 && (a.scratch() - b.scratch()).abs() < 0.6, "{i}");
        }
        let all: Vec<Notebook> = (0..200).map(|i| at(0, 100.0 + i as f64 / 10.0)).collect();
        assert!(all.iter().any(|b| b.thinks() == 1.0 && b.scratch() > 2.0) && all.iter().any(|b| b.thinks() == 0.0));
    }

    #[test]
    fn neighbours_do_not_scratch_together() {
        for i in 0..2000 {
            let of = |number| at(number, 100.0 + i as f64 / 50.0).thinks();
            assert!((0..10).all(|n| of(n) + of(n + 2) < 1.9), "{i}");
        }
    }

    #[test]
    fn comes_and_goes_softly() {
        let book = Notebook::default();
        let follow = |plans, time| book.follow(plans, Camera::new(0.0), time, 0);
        follow(false, 50.0);
        follow(true, 50.1);
        assert!(book.level() > 0.0 && book.level() < 0.5);
        follow(true, 51.0);
        assert_eq!(1.0, book.level());
        follow(false, 52.0);
        assert_eq!(0.0, book.level());
    }
}
