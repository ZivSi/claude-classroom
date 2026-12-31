//! Whoever waits for a command in the background has nothing to do: again and again it looks at its wristwatch.

use crate::figure::INK;
use crate::paint::{self, WHITE};
use crate::walk::smooth;
use classroom_gfx::{Canvas, Color, Matrix, Point, Rect};
use std::cell::Cell;
use std::f64::consts::TAU;

/// Seconds until it has stopped working, or has begun again.
const CHANGE: f64 = 0.6;
/// Seconds: from one look to the next, how long one takes, and until the arm is up or down.
const ROUND: f64 = 7.0;
const LOOKS: f64 = 5.0;
const LIFT: f64 = 0.5;
/// So many seconds is each seat ahead of the one before.
const AHEAD: f64 = 2.6;

#[derive(Default)]
pub(crate) struct Wristwatch(Cell<Now>);

#[derive(Clone, Copy, Default)]
struct Now {
    level: f64,
    time: f64,
    part: f64,
}

impl Wristwatch {
    /// Before each picture. `number`: the seat.
    pub fn follow(&self, waits: bool, time: f64, number: usize) {
        let before = self.0.get();
        if !waits && before.level <= 0.0 {
            return self.0.set(Now { time, ..Now::default() });
        }
        let step = (time - before.time) / CHANGE;
        let level = (before.level + if waits { step } else { -step }).clamp(0.0, 1.0);
        self.0.set(Now { level, time, part: (time + number as f64 * AHEAD).rem_euclid(ROUND) });
    }

    pub fn leave(&self) {
        self.0.set(Now::default());
    }

    pub fn level(&self) -> f64 {
        self.0.get().level
    }

    /// How far the watch is up, from 0 to 1.
    pub fn looks(&self) -> f64 {
        let now = self.0.get();
        smooth((now.part / LIFT).clamp(0.0, 1.0)) * smooth(((LOOKS - now.part) / LIFT).clamp(0.0, 1.0)) * smooth(now.level)
    }
}

/// `size`: the radius of its face. `turn`: how the arm lies that wears it.
pub(crate) fn draw(c: &mut Canvas, at: Point, size: f64, turn: f64, time: f64) {
    const STRAP: Color = Color::hex("#7A4A2B");
    const GOLD: Color = Color::hex("#F2C14E");
    c.with_transform(Matrix::rotate(turn) * Matrix::translate(at.x, at.y), |c| {
        c.rect(STRAP, None, Rect::new(-size * 0.55, -size * 1.75, size * 1.1, size * 3.5), size * 0.3, size * 0.3);
    });
    c.ellipse(WHITE, Some(paint::pen(GOLD, size * 0.3)), at, size, size);
    let hand = |c: &mut Canvas, angle: f64, long: f64, wide: f64, color: Color| {
        c.line(paint::round_pen(color, wide), at, at + Point::new(angle.sin(), -angle.cos()) * (size * long));
    };
    hand(c, TAU * 0.83, 0.45, size * 0.2, INK);
    hand(c, TAU * (time / 60.0).fract(), 0.68, size * 0.16, INK);
    // It ticks.
    hand(c, TAU * (time.floor() / 12.0).fract(), 0.7, size * 0.1, Color::hex("#E5484D"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_looks_again_and_again_and_nothing_leaps() {
        let watch = Wristwatch::default();
        let all: Vec<f64> = (0..3000).map(|i| {
            watch.follow((200..2000).contains(&i), f64::from(i) / 100.0, 1);
            watch.looks()
        }).collect();
        assert!(all.windows(2).all(|p| (p[0] - p[1]).abs() < 0.07));
        assert!(all[..200].iter().chain(&all[2100..]).all(|up| *up == 0.0));
        let times = all.windows(2).filter(|p| p[0] < 0.5 && p[1] >= 0.5).count();
        assert!((2..=4).contains(&times), "{times}");
    }
}
