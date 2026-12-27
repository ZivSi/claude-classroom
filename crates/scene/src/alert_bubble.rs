//! The big see-through bubble around a robot that needs the person. It beats like a heart.

use crate::paint;
use classroom_gfx::{Brush, Canvas, Color, PathBuilder, Point, Rect};

const RADIUS: f64 = 90.0;
const BEAT_SECONDS: f64 = 1.2;
const ORANGE: Color = Color::hex("#E8590C");

/// `foot`: where the robot's seat stands on the floor.
pub fn draw(c: &mut Canvas, foot: Point, time: f64) {
    let center = foot + Point::new(-6.0, -100.0);
    let beat = time / BEAT_SECONDS % 1.0;
    // Two bumps close together, then a rest: "lub-dub".
    let swell = bump(beat, 0.12) + 0.6 * bump(beat, 0.34);
    let r = RADIUS * (1.0 + 0.09 * swell);

    // A ring that leaves with every beat and fades.
    let ring = RADIUS * (1.0 + 0.38 * beat);
    c.ellipse(Brush::None, Some(paint::pen(tint(0.55 * (1.0 - beat)), 4.0)), center, ring, ring);

    c.ellipse(tint(0.13 + 0.10 * swell), Some(paint::pen(tint(0.95), 4.0 + 2.5 * swell)), center, r, r);

    // Shine at the top left, as on a soap bubble.
    let on_circle = |degrees: f64| center + Point::new(degrees.to_radians().cos() * r * 0.86, degrees.to_radians().sin() * r * 0.86);
    let mut shine = PathBuilder::new();
    shine.begin(on_circle(188.0), false);
    shine.arc_to(on_circle(232.0), r * 0.86, r * 0.86, 0.0, false, true);
    shine.end(false);
    c.geometry(Brush::None, Some(paint::round_pen(Color::hex("#D0FFFFFF"), 6.0)), &shine.build());
}

/// The bubble itself, without the ring that leaves it.
pub fn area(foot: Point) -> Rect {
    Rect::new(foot.x - 6.0 - RADIUS, foot.y - 100.0 - RADIUS, RADIUS * 2.0, RADIUS * 2.0).inflate(8.0)
}

fn bump(x: f64, at: f64) -> f64 {
    (-((x - at) / 0.07).powi(2)).exp()
}

/// Rounded to a few steps.
fn tint(opacity: f64) -> Color {
    ORANGE.with_alpha(((opacity * 32.0).round_ties_even() * 255.0 / 32.0) as u8)
}
