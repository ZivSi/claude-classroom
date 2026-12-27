//! An agent that is done goes back into the session that started it: it floats up, the session pulls it in like a
//! magnet, and swallows it with a little jump.

use crate::crew::Member;
use crate::figure::Figure;
use crate::iso::Camera;
use crate::paint;
use classroom_core::SessionStatus;
use classroom_gfx::{Canvas, Color, Matrix, Point};
use std::f64::consts::{PI, TAU};

/// In seconds.
pub const TIME: f64 = 1.5;
pub const POP_TIME: f64 = 0.55;
/// The part of the time in which it floats up, before it flies.
const RISES: f64 = 0.38;
/// How high its middle is above its feet, and where the session swallows it.
const MIDDLE: f64 = 46.0;
const MOUTH: f64 = 92.0;

/// The size of the session while it swallows. `pop` goes from 1 to 0.
pub fn swallow(pop: f64) -> Matrix {
    let wave = (pop * TAU * 1.25).sin() * pop * 0.13;
    Matrix::scale(1.0 + wave, 1.0 - wave)
}

/// How much is left of the agent's stool and keyboard.
pub fn furniture(merge: f64) -> f64 {
    (1.0 - merge / RISES).clamp(0.0, 1.0)
}

/// `from`: the feet of the agent. `to`: those of the session. `size`: the agent's own.
pub fn draw(c: &mut Canvas, own: Camera, m: &Member, from: Point, to: Point, size: f64, time: f64) {
    let k = m.merge.clamp(0.0, 1.0);
    let rise = (k / RISES).min(1.0);
    let fly = ((k - RISES) / (1.0 - RISES)).max(0.0);
    let start = from - Point::new(0.0, 25.0 + MIDDLE * size);
    let mouth = to - Point::new(0.0, MOUTH);
    let up = start - Point::new(0.0, 46.0 * rise * (2.0 - rise));
    // Slowly at first, then faster and faster.
    let place = |fly: f64| up + (mouth - up) * fly.powi(3) - Point::new(0.0, (fly * PI).sin() * 30.0);
    let at = place(fly);

    draw_field(c, mouth, at, rise * (1.0 - fly * fly), m.figure.color(), time);
    for (behind, strength) in [(0.16, 0.16), (0.08, 0.3)] {
        if fly > behind {
            c.with_opacity(strength, |c| draw_figure(c, own, &m.figure, place(fly - behind), mouth, fly - behind, size, time));
        }
    }
    // It trembles before it is pulled away.
    let shake = rise * (1.0 - fly) * 1.6;
    draw_figure(c, own, &m.figure, at + Point::new((time * 47.0).sin() * shake, (time * 39.0).cos() * shake * 0.6), mouth, fly, size, time);
}

fn draw_figure(c: &mut Canvas, own: Camera, figure: &Figure, at: Point, mouth: Point, fly: f64, size: f64, time: f64) {
    let way = mouth - at;
    let angle = way.y.atan2(way.x);
    // The magnet draws it long, and it gets smaller until it fits.
    let pull = fly * fly;
    let size = size * (1.0 - 0.78 * fly.powi(4));
    let stretch = Matrix::rotate(-angle) * Matrix::scale(1.0 + 0.42 * pull, 1.0 - 0.3 * pull) * Matrix::rotate(angle);
    let whole = Matrix::translate(0.0, MIDDLE) * Matrix::scale(size, size) * stretch * Matrix::translate(at.x, at.y);
    c.with_transform(whole, |c| {
        figure.draw_at_table(c, own, SessionStatus::Finished, time);
        figure.draw_hands(c, own, SessionStatus::Finished, time);
    });
}

/// The lines of the magnet, with sparks that run to the session.
fn draw_field(c: &mut Canvas, mouth: Point, at: Point, strength: f64, color: Color, time: f64) {
    if strength <= 0.01 {
        return;
    }
    const STEPS: usize = 14;
    let way = mouth - at;
    let across = Point::new(-way.y, way.x) / way.length().max(1.0);
    c.with_opacity(strength.min(1.0), |c| {
        for (i, bend) in [-34.0, 0.0, 34.0].into_iter().enumerate() {
            let on = |t: f64| at + way * t + across * ((t * PI).sin() * bend);
            for step in 0..STEPS {
                let (a, b) = (step as f64 / STEPS as f64, (step + 1) as f64 / STEPS as f64);
                // Waves of light that run along the line
                let light = 0.5 + 0.5 * ((a * 2.0 - time * 2.6 + i as f64 * 0.3) * TAU).sin();
                c.with_opacity(0.18 + 0.72 * light, |c| {
                    c.line(paint::round_pen(Color::WHITE, 5.0), on(a), on(b));
                    c.line(paint::round_pen(color, 2.6), on(a), on(b));
                });
            }
            let spark = (time * 1.5 + i as f64 * 0.37).rem_euclid(1.0);
            c.ellipse(Color::WHITE, None, on(spark), 4.2, 4.2);
            c.ellipse(color, None, on(spark), 2.6, 2.6);
        }
    });
}

/// The ring of light when it is swallowed, in the colour of the agent.
pub fn draw_pop(c: &mut Canvas, to: Point, pop: f64, color: Color) {
    let k = 1.0 - pop;
    let mouth = to - Point::new(0.0, MOUTH - 14.0);
    c.with_opacity(pop, |c| {
        let r = 30.0 + 62.0 * k.sqrt();
        c.ellipse(Color::TRANSPARENT, Some(paint::round_pen(Color::WHITE, 8.0 * pop + 1.0)), mouth, r, r);
        c.ellipse(Color::TRANSPARENT, Some(paint::round_pen(color, 5.0 * pop + 0.5)), mouth, r, r);
        for i in 0..8 {
            let (sin, cos) = (i as f64 / 8.0 * TAU + 0.3).sin_cos();
            let far = 44.0 + 66.0 * k.sqrt();
            c.ellipse(color, None, mouth + Point::new(cos * far, sin * far), 5.0 * pop, 5.0 * pop);
        }
    });
}
