//! Game controllers that lie around where the finished ones rest: white, with a dark middle and blue light. Only the controllers.
//! Whoever walks into one kicks it: it slides, spins, bounces off the furniture and comes to rest. Nothing is worked out while all lie still.

use crate::iso::{p3, Camera, Outline, Sprite, P3};
use crate::paint;
use classroom_gfx::{between, Canvas, Color, Matrix, Rect};
use std::f64::consts::PI;

const WHITE: Color = Color::hex("#F7F8FC");
const PAD: Color = Color::hex("#E6E9F2");
const DARK: Color = Color::hex("#23252D");
const STICK: Color = Color::hex("#3B3E49");
const BLUE: Color = Color::hex("#3D8BFF");
/// How thick the body is.
const THICK: f64 = 6.0;
const LAYERS: usize = 12;

/// The right half of the body from above, from the far edge to the near one. The hands hold it at the near end, where Y is larger.
const BODY: [(f64, f64); 9] = [(9.0, -10.5), (15.0, -10.0), (18.5, -5.0), (20.5, 4.0), (21.0, 12.0), (17.5, 15.0), (13.5, 11.0), (10.5, 6.5), (5.0, 5.5)];
/// The dark part of it, between the hands.
const MIDDLE: [(f64, f64); 6] = [(8.0, 0.0), (12.0, -1.5), (14.0, 2.5), (11.5, 6.5), (9.5, 5.6), (4.0, 4.8)];

/// How near a foot has to come, and how much space one needs around its middle.
const REACH: f64 = 28.0;
const RADIUS: f64 = 19.0;
/// The longest step in seconds, so that nothing slides through a beanbag.
const STEP: f64 = 1.0 / 60.0;

/// One that can be kicked over the floor.
pub struct Pad {
    pub at: P3,
    /// In degrees.
    turn: f64,
    /// Per second.
    speed: P3,
    spin: f64,
    model: Sprite,
}

impl Pad {
    pub fn new(at: P3, turn: f64) -> Pad {
        Pad { at, turn, speed: P3::default(), spin: 0.0, model: lying(P3::default(), 0.0) }
    }

    pub fn is_moving(&self) -> bool {
        self.speed != P3::default()
    }

    pub fn draw(&self, c: &mut Canvas, camera: Camera) {
        let at = camera.project(self.at);
        c.with_transform(Matrix::translate(at.x, at.y), |c| self.model.draw(c, camera.turned(self.turn.to_radians())));
    }

    /// A foot at `foot`, which goes so far in a second, may hit it.
    fn kick(&mut self, foot: P3, going: P3) {
        let (away, fast) = (self.at - foot, going.dot(going).sqrt().min(160.0));
        // Not whoever stands still or has passed it, and not twice while it already flies ahead.
        if fast < 5.0 || away.dot(away) > REACH * REACH || away.dot(going) < 0.0 || self.speed.dot(going.unit()) > fast {
            return;
        }
        let ahead = going.unit();
        // Off the middle, it goes aside and spins more.
        let aside = (ahead.x * away.y - ahead.y * away.x) / REACH;
        self.speed = (ahead + p3(-ahead.y, ahead.x, 0.0) * aside).unit() * (fast * 1.7 + 50.0);
        self.spin = (aside + if aside < 0.0 { -0.3 } else { 0.3 }) * 420.0;
    }

    fn slide(&mut self, seconds: f64, floor: Rect, furniture: &[Rect]) {
        self.at = self.at + self.speed * seconds;
        self.turn = (self.turn + self.spin * seconds) % 360.0;
        for thing in furniture {
            let (left, right) = (self.at.x - thing.x + RADIUS, thing.right() + RADIUS - self.at.x);
            let (top, bottom) = (self.at.y - thing.y + RADIUS, thing.bottom() + RADIUS - self.at.y);
            let least = left.min(right).min(top).min(bottom);
            if least <= 0.0 {
                continue;
            }
            // Out on the nearest side
            let out = if least == left { p3(-1.0, 0.0, 0.0) } else if least == right { p3(1.0, 0.0, 0.0) } else { p3(0.0, if least == top { -1.0 } else { 1.0 }, 0.0) };
            self.at = self.at + out * least;
            self.bounce(out);
        }
        let x = between(self.at.x, floor.x + RADIUS, floor.right() - RADIUS);
        let inside = p3(x, between(self.at.y, floor.y + RADIUS, floor.bottom() - RADIUS), 0.0);
        if inside != self.at {
            let out = (inside - self.at).unit();
            self.at = inside;
            self.bounce(out);
        }
        // Friction
        let (fast, slower) = (self.speed.dot(self.speed).sqrt(), (-1.6 * seconds).exp());
        let left = fast * slower - 45.0 * seconds;
        if left < 3.0 {
            (self.speed, self.spin) = (P3::default(), 0.0);
        } else {
            (self.speed, self.spin) = (self.speed * (left / fast), self.spin * (left / fast));
        }
    }

    /// It comes back slower from what it hits, and spins the other way.
    fn bounce(&mut self, out: P3) {
        let into = self.speed.dot(out);
        if into < 0.0 {
            self.speed = self.speed + out * (-1.5 * into);
            self.spin *= -0.7;
        }
    }
}

/// Moves those of one corner on. `feet`: where somebody walks, and how far that goes in a second. They stay on `floor`.
pub fn play(pads: &mut [Pad], seconds: f64, feet: &[(P3, P3)], floor: Rect, furniture: &[Rect]) {
    if feet.is_empty() && !pads.iter().any(Pad::is_moving) {
        return;
    }
    let steps = (seconds.clamp(0.0, 0.25) / STEP).ceil();
    for step in 0..steps as usize {
        let each = seconds.clamp(0.0, 0.25) / steps;
        let still_to_go = (steps - 1.0 - step as f64) * each;
        for pad in pads.iter_mut() {
            feet.iter().for_each(|(foot, going)| pad.kick(*foot - *going * still_to_go, *going));
            if pad.is_moving() {
                pad.slide(each, floor, furniture);
            }
        }
        // They push each other.
        for i in 1..pads.len() {
            let (before, rest) = pads.split_at_mut(i);
            let b = &mut rest[0];
            for a in before {
                let between = b.at - a.at;
                let (near, way) = (RADIUS * 2.0 - between.dot(between).sqrt(), between.unit());
                let push = a.speed.dot(way) - b.speed.dot(way);
                if near > 0.0 && push > 0.0 {
                    (a.speed, b.speed) = (a.speed - way * (push * 0.8), b.speed + way * (push * 0.8));
                    b.spin -= a.spin * 0.5;
                }
            }
        }
    }
}

/// One controller. `at`: the middle of what it lies on. `turn`: which way it lies, in degrees.
pub fn lying(at: P3, turn: f64) -> Sprite {
    let (sin, cos) = (turn * PI / 180.0).sin_cos();
    let put = |x: f64, y: f64, z: f64| at + p3(x * cos - y * sin, x * sin + y * cos, z);
    let disc = |x: f64, y: f64, z: f64, r: f64| -> Outline {
        (0..12).map(|i| (i as f64 * PI / 6.0).sin_cos()).map(|(s, c)| put(x + c * r, y + s * r, z)).collect::<Vec<_>>().into()
    };
    let shape = |half: &[(f64, f64)], z: f64| -> Outline { smooth(half).into_iter().map(|(x, y)| put(x, y, z)).collect::<Vec<_>>().into() };
    let plate = |points: &[(f64, f64)]| -> Outline { points.iter().map(|(x, y)| put(*x, *y, THICK)).collect::<Vec<_>>().into() };
    let up = p3(0.0, 0.0, 1.0);

    let mut s = Sprite::new();
    // What it lies on is darker around it.
    let larger: Vec<_> = BODY.iter().map(|(x, y)| (x * 1.12, y * 1.15 + 1.0)).collect();
    s.mark(shape(&larger, 0.0), up, Color::hex("#38203550"));
    // In thin layers, because a solid cannot be hollow between the hands. The edges are round.
    for i in 0..=LAYERS {
        let high = i as f64 / LAYERS as f64;
        let size = 1.0 - (high * 2.0 - 1.0).abs().powi(3) * 0.05;
        let layer: Vec<_> = BODY.iter().map(|(x, y)| (x * size, y * size)).collect();
        s.mark(shape(&layer, high * THICK), up, if i == LAYERS { WHITE } else { paint::shade(WHITE, high * 0.12 - 0.2) });
    }
    s.mark(shape(&MIDDLE, THICK), up, DARK);
    // The light around the touchpad, and the touchpad
    s.mark(plate(&[(-8.6, -9.6), (8.6, -9.6), (7.0, 0.6), (-7.0, 0.6)]), up, BLUE);
    s.mark(plate(&[(-7.5, -9.8), (7.5, -9.8), (6.0, -0.2), (-6.0, -0.2)]), up, PAD);
    // The cross on the left, and four buttons on the right
    s.mark(plate(&[(-15.0, -4.9), (-10.4, -4.9), (-10.4, -3.3), (-15.0, -3.3)]), up, STICK);
    s.mark(plate(&[(-13.5, -6.4), (-11.9, -6.4), (-11.9, -1.8), (-13.5, -1.8)]), up, STICK);
    for (x, y) in [(12.7, -6.6), (12.7, -1.8), (10.3, -4.2), (15.1, -4.2)] {
        s.mark(disc(x, y, THICK, 1.1), up, STICK);
    }
    for x in [-7.8, 7.8] {
        s.mark(disc(x, 3.0, THICK, 3.4), up, Color::hex("#0E0F13"));
        for i in 1..=6 {
            s.mark(disc(x, 3.0, THICK + i as f64 * 0.5, if i < 4 { 1.9 } else { 3.0 }), up, paint::shade(STICK, i as f64 * 0.03 - 0.2));
        }
        s.mark(disc(x, 3.0, THICK + 3.0, 2.0), up, DARK);
    }
    s
}

/// Both halves of a shape as one round outline.
fn smooth(half: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let all: Vec<_> = half.iter().copied().chain(half.iter().rev().map(|(x, y)| (-x, *y))).collect();
    let (count, at) = (all.len(), |i: usize| all[i % all.len()]);
    let curve = |a: f64, b: f64, c: f64, d: f64, t: f64| {
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    };
    (0..count * 3).map(|i| {
        let (n, t) = (i / 3, (i % 3) as f64 / 3.0);
        let (a, b, c, d) = (at(n + count - 1), at(n), at(n + 1), at(n + 2));
        (curve(a.0, b.0, c.0, d.0, t), curve(a.1, b.1, c.1, d.1, t))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_gfx::Point;

    const FLOOR: Rect = Rect::new(0.0, 0.0, 400.0, 400.0);
    const BEAN: Rect = Rect::new(240.0, 170.0, 72.0, 52.0);

    #[test]
    fn whoever_walks_into_one_kicks_it_until_it_lies_still_again() {
        for i in 0..72 {
            let ahead = p3((i as f64 * 5.0).to_radians().cos(), (i as f64 * 5.0).to_radians().sin(), 0.0);
            let from = p3(200.0, 200.0, 0.0);
            let mut pads = [Pad::new(from, 10.0), Pad::new(p3(200.0, 260.0, 0.0), 0.0)];
            let off = p3(-ahead.y, ahead.x, 0.0) * ((i % 7) as f64 * 5.0 - 15.0);
            let mut farthest: f64 = 0.0;
            for frame in 0..200 {
                let foot = from + off + ahead * (frame as f64 * 1.8 - 90.0);
                play(&mut pads, 0.033, &[(foot, ahead * (1.8 / 0.033))], FLOOR, &[BEAN]);
                let gone = pads[0].at - from;
                farthest = farthest.max(gone.dot(gone).sqrt());
                for pad in &pads {
                    let at = pad.at;
                    assert!(at.x.is_finite() && FLOOR.contains(Point::new(at.x, at.y)) && !BEAN.contains(Point::new(at.x, at.y)), "{i}: {at:?}");
                }
            }
            assert!(farthest > 20.0 && pads[0].turn != 10.0, "{i}: it was only pushed to {:?}", pads[0].at);
            (0..100).for_each(|_| play(&mut pads, 0.033, &[], FLOOR, &[BEAN]));
            assert!(!pads.iter().any(Pad::is_moving), "{i}: it never stops");
        }
    }

    #[test]
    fn whoever_stands_still_kicks_nothing() {
        let mut pads = [Pad::new(p3(200.0, 100.0, 0.0), 0.0)];
        play(&mut pads, 0.1, &[(p3(195.0, 100.0, 0.0), P3::default())], FLOOR, &[]);
        play(&mut pads, 0.0, &[(p3(195.0, 100.0, 0.0), p3(50.0, 0.0, 0.0))], FLOOR, &[]);
        play(&mut pads, 0.1, &[(p3(260.0, 100.0, 0.0), p3(50.0, 0.0, 0.0))], FLOOR, &[]);
        assert!(!pads[0].is_moving() && pads[0].at == p3(200.0, 100.0, 0.0));
    }
}
