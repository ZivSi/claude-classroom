//! Tiny bald people, drawn like a comic: white paper, ink lines and grey shadows. They all wear the same smirk, with one eyebrow up.
//! Their clothes tell them apart.

use crate::figure::{is_asleep, reading, wondering, Eyes, Face, Look, Picks, PALETTES, SEAT_HEIGHT};
use crate::iso::{Baked, Camera};
use crate::pips::front as turn_of;
use crate::paint::{self, WHITE};
use crate::{failure, typing};
use classroom_core::SessionStatus;
use classroom_gfx::{Brush, Canvas, Color, Matrix, PathBuilder, Picture, Point, Rect};
use std::f64::consts::PI;

/// Clothes and what is on them
pub(crate) const CHOICES: [u32; 2] = [10, 4];

const PAPER: Color = Color::hex("#F7F6FB");
const SHADOW: Color = Color::hex("#CFCDDC");
const LINE: Color = Color::hex("#2B2A3C");
const LIPS: Color = Color::hex("#BDBACB");
/// Height of the chin.
const CHIN: f64 = 82.0;
const HEIGHT: f64 = 64.0;
/// Half its width where it is widest, and at which height that is.
const RADIUS: f64 = 33.0;
const MIDDLE: f64 = 35.0;
/// How much of a flat circle can be seen from above.
const TILT: f64 = 0.18;

pub(crate) fn build(picks: Picks) -> Look {
    let (body, accent) = PALETTES[picks[0] % 10];
    let mut look = Look::new(body, accent, Face::Smirk(Box::new(Baked::new())));
    (look.sleeve, look.hand) = (paint::shade(body, -0.15), PAPER);

    let torso = &mut look.torso;
    torso.box_(-20.0, 12.0, SEAT_HEIGHT, 40.0, 25.0, 40.0, 13.0, body);
    match picks[1] {
        0 => torso.panel(-20.0, 12.0, SEAT_HEIGHT + 12.0, 40.0, 7.0, 0.0, accent), // A stripe
        1 => torso.panel(-3.5, 12.0, SEAT_HEIGHT + 4.0, 7.0, 34.0, 3.0, accent),   // A tie
        2 => torso.panel(-11.0, 12.0, SEAT_HEIGHT + 5.0, 22.0, 14.0, 5.0, accent), // A pocket
        _ => {}
    }
    torso.box_(-10.0, 9.0, SEAT_HEIGHT + 34.0, 20.0, 18.0, 10.0, 4.0, SHADOW); // Neck
    look
}

fn pt(x: f64, z: f64) -> Point {
    Point::new(x, z)
}

// The head is an egg with a strong chin. It has the same outline from every side, so it is drawn flat, and only its face and
// ears move around it when the room turns.

/// Half its width at a height above the chin.
fn radius_at(z: f64) -> f64 {
    if z >= MIDDLE {
        RADIUS * (1.0 - ((z - MIDDLE) / (HEIGHT - MIDDLE)).min(1.0).powi(2)).sqrt()
    } else {
        RADIUS * (1.0 - ((MIDDLE - z) / MIDDLE).min(1.0).powf(2.6)).powf(0.55)
    }
}

/// A place on its surface, on screen. An angle of zero looks at the viewer.
fn at(angle: f64, z: f64) -> Point {
    let r = radius_at(z);
    pt(angle.sin() * r, -CHIN - z + angle.cos() * r * TILT)
}

/// Where its nose is. It turns a little less than the body, because it likes to be seen.
pub(crate) fn front(camera: Camera) -> f64 {
    let front = turn_of(camera);
    front - 0.5 * front.sin()
}

/// From the flat drawing of the face to the head.
fn on_head(front: f64, x: f64, z: f64) -> (f64, f64) {
    ((front + x / 35.0).clamp(-PI / 2.0, PI / 2.0), z * 1.12 + 5.0)
}

/// The head without its eyes.
fn bake(camera: Camera) -> Picture {
    let front = front(camera);
    let picture = Picture::new();
    let ears = |in_front: bool| {
        for side in [-PI / 2.0, PI / 2.0] {
            let angle = front + side;
            if (angle.cos() > 0.0) == in_front {
                let ear = at(angle, 27.0) + pt(angle.sin() * 2.0, 0.0);
                let half = 3.2 + 1.6 * angle.cos().abs();
                picture.add_ellipse(Rect::new(ear.x - half, ear.y - 7.5, half * 2.0, 15.0), paint::shade(PAPER, -0.12));
                picture.add_ellipse(Rect::new(ear.x - half * 0.5, ear.y - 4.5, half, 9.0), SHADOW);
            }
        }
    };
    ears(false);
    const STEPS: i32 = 40;
    let side = |sign: f64| (0..=STEPS).map(move |i| (sign, HEIGHT * 0.5 * (1.0 - (i as f64 / STEPS as f64 * PI).cos())));
    let outline: Vec<Point> = side(1.0).chain(side(-1.0).rev()).map(|(sign, z)| pt(sign * radius_at(z), -CHIN - z)).collect();
    let stops = [(0.0, WHITE), (0.55, PAPER), (1.0, paint::shade(PAPER, -0.2))];
    picture.add_polygon(&outline, Brush::linear(&stops, pt(0.2, 0.05), pt(0.9, 0.95)));
    ears(true);
    if front.cos() > 0.1 {
        for (fill, ink, points) in FACE {
            let place = |p: (f64, f64)| {
                let (angle, z) = on_head(front, p.0, p.1);
                at(angle, z)
            };
            // What is around the corner would only make the edge rough.
            if on_head(front, points[points.len() / 2].0, 0.0).0.cos() < 0.15 {
                continue;
            }
            let mut path = PathBuilder::new();
            path.begin(place(points[0]), fill.is_some());
            for piece in points[1..].as_chunks::<2>().0 {
                path.quad_to(place(piece[0]), place(piece[1]));
            }
            path.end(fill.is_some());
            picture.add(&path.build(), fill.map_or(Brush::None, Brush::from), (*ink > 0.0).then(|| paint::round_pen(LINE, *ink)));
        }
    }
    picture
}

/// Fill, thickness of the line, and the points of a curve: the first one, then a bend and an end for each piece.
type Stroke = (Option<Color>, f64, &'static [(f64, f64)]);

// X runs to the right of a viewer in front, the height starts at the chin.
const FACE: &[Stroke] = &[
    // Shadows: beside the nose, under the lips and along the cheek
    (Some(SHADOW), 0.0, &[(-3.5, 33.0), (-7.5, 27.0), (-6.0, 20.0), (-2.5, 25.0), (-3.5, 33.0)]),
    (Some(SHADOW), 0.0, &[(-7.0, 5.4), (0.0, 1.0), (8.0, 5.8), (0.0, 4.0), (-7.0, 5.4)]),
    (Some(SHADOW), 0.0, &[(24.5, 26.0), (17.0, 20.0), (17.5, 9.0), (22.5, 15.0), (24.5, 26.0)]),
    (Some(SHADOW), 0.0, &[(-25.5, 22.0), (-19.0, 16.0), (-18.5, 8.0), (-23.5, 14.0), (-25.5, 22.0)]),
    // Nose
    (None, 1.3, &[(-3.0, 33.0), (-5.5, 26.0), (-6.0, 21.5), (-6.5, 18.0), (-3.0, 18.6), (0.5, 16.8), (3.5, 18.8), (6.5, 18.8), (5.6, 22.5)]),
    // Frown between the brows
    (None, 1.1, &[(-3.2, 40.5), (-2.2, 38.0), (-3.0, 35.5)]),
    (None, 1.1, &[(1.0, 41.5), (0.4, 39.0), (1.0, 36.5)]),
    // The cheek that the smirk pushes up
    (None, 1.4, &[(16.0, 17.5), (18.6, 14.0), (16.6, 9.5)]),
    // Lips: up on one side
    (Some(LIPS), 1.2, &[(-9.5, 10.6), (-5.0, 14.4), (-1.0, 13.2), (1.0, 14.6), (4.0, 13.6), (9.0, 13.4), (14.5, 15.4), (9.0, 6.2), (1.0, 6.4), (-6.0, 6.6), (-9.5, 10.6)]),
    (None, 1.3, &[(-10.0, 10.8), (-2.0, 9.8), (3.0, 10.6), (9.0, 11.0), (15.2, 16.0)]),
    // Brows: one low and straight, one high in an arch with a fold above it
    (Some(LINE), 0.8, &[(-21.5, 36.8), (-13.0, 37.6), (-4.0, 33.6), (-4.0, 32.4), (-4.8, 31.4), (-13.0, 34.8), (-21.5, 36.8)]),
    (Some(LINE), 0.8, &[(3.2, 34.6), (10.0, 45.2), (17.0, 44.8), (21.5, 44.0), (24.0, 38.6), (20.0, 41.8), (16.0, 41.6), (10.0, 41.4), (4.4, 32.8), (3.0, 33.0), (3.2, 34.6)]),
    (None, 1.0, &[(9.5, 47.6), (15.5, 50.6), (21.0, 47.2)]),
];

pub(crate) fn draw_head(c: &mut Canvas, head: &Baked<Camera>, now: &Eyes) {
    let (status, t) = (now.status, now.t);
    head.draw(c, now.camera, || bake(now.camera));
    let front = front(now.camera);
    let closed = is_asleep(status) || t % 4.3 < 0.14;
    for (x, z, size) in [(-12.5, 28.0, 1.0), (13.0, 30.0, 1.08)] {
        let (angle, z) = on_head(front, x, z);
        if front.cos() < 0.1 || angle.cos() < 0.15 {
            continue;
        }
        // Flat on the surface there
        let place = at(angle, z);
        c.with_transform(Matrix::scale(1.12, 1.12) * Matrix::new(angle.cos(), -angle.sin() * TILT, 0.0, -1.0, place.x, place.y), |c| {
            if status == SessionStatus::Failed {
                failure::draw_bolt(c, pt(0.0, 0.0), 9.0, 1.0, 1.0, t);
                return;
            }
            let line = paint::round_pen(LINE, 1.5);
            let (left, right) = (pt(-7.2 * size, -0.6), pt(7.2 * size, 0.6));
            if closed || x > 0.0 && status == SessionStatus::Working && typing::at(t).winks {
                c.line(line, left, pt(0.0, -1.8));
                c.line(line, pt(0.0, -1.8), right);
                return;
            }
            // Half open, with a heavy lid. Wide open when it calls.
            let open = if status == SessionStatus::NeedsYou { 1.5 } else { 1.0 };
            let look = match status {
                SessionStatus::Working => pt(reading(t) * 2.4, -0.8),
                SessionStatus::Finished => pt(wondering(t).x * 3.0, wondering(t).y * 1.1),
                _ => pt(0.6, 0.0),
            };
            c.ellipse(WHITE, Some(paint::round_pen(LINE, 0.9)), pt(0.0, 0.0), 6.6 * size, 3.6 * open);
            c.ellipse(LINE, None, look, 2.7, 2.7 * open.min(1.2));
            c.ellipse(WHITE, None, pt(-0.9, 1.0) + look, 0.8, 0.8);
            let lid = paint::round_pen(LINE, 1.9);
            let (from, to) = (pt(-2.0, 3.3 * open), pt(3.0, 3.3 * open));
            c.line(lid, left, from);
            c.line(lid, from, to);
            c.line(lid, to, right);
        });
    }
}
