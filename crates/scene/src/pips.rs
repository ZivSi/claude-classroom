//! Pips: soft drop-shaped seedlings with a sprout on the head and a scarf, and a tiny one that helps on the table.
//! Our own characters, on purpose not like any from a film.

use crate::{failure, laboratory};
use crate::figure::{wondering, is_asleep, reading, Face, Look, Picks, INK, PALETTES, SEAT_HEIGHT};
use crate::iso::{p3, Baked, Camera};
use crate::paint::{self, WHITE};
use crate::typing;
use crate::walk::half_turn;
use classroom_core::SessionStatus;
use classroom_gfx::{Brush, Canvas, Color, Geometry, Matrix, PathBuilder, Pen, Picture, Point, Rect};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::f64::consts::PI;

/// Its own colours, those of the small one, and the sprout
pub(crate) const CHOICES: [u32; 3] = [10, 9, 3];

pub(crate) fn build(picks: Picks) -> Look {
    let first = picks[0];
    let (body, accent) = PALETTES[first % 10];
    let little = PALETTES[(first + 1 + picks[1]) % 10];
    let sprout = picks[2];
    let big = Drop::new(body, accent, 34.0, SEAT_HEIGHT, 138.0, sprout);
    let small = Drop::new(little.0, little.1, 17.0, 3.0, 46.0, (sprout + 1) % 3);
    let mut look = Look::new(body, accent, Face::Pip(Box::new([big, small])));
    (look.sleeve, look.hand) = (paint::shade(body, -0.14), paint::shade(body, 0.3));
    look
}

/// The tiny one on the table.
pub(crate) fn draw_helper(c: &mut Canvas, small: &Drop, camera: Camera, status: SessionStatus, t: f64) {
    // Runs to and fro while there is work, on the side of the computer that the viewer sees best.
    let step = if status == SessionStatus::Working { (t * 1.6).sin() * 7.0 } else { 0.0 };
    let left = if camera.project(p3(1.0, 0.0, 0.0)).x >= 0.0 { -1.0 } else { 1.0 };
    // Seen from behind, the chair hides more of the table.
    let at = camera.project(if camera.facing(p3(0.0, 1.0, 0.0)) > 0.0 { p3(left * 58.0 + step, 66.0, 82.0) } else { p3(left * 66.0 + step, 82.0, 82.0) });
    let hop = match status {
        SessionStatus::NeedsYou => -(t * 5.0).sin().abs() * 9.0,
        SessionStatus::Working => -(t * 6.0).sin().abs() * 2.5,
        _ => 0.0,
    };
    // This one always turns to the viewer.
    c.with_transform(Matrix::scale(0.85, 0.85) * Matrix::translate(at.x, at.y + hop), |c| small.draw(c, Camera::new(0.0), status, t, false));
}

/// How much of a flat circle can be seen from above.
const TILT: f64 = 0.28;
const LEAF: Color = Color::hex("#4FAE62");
const LIGHT_LEAF: Color = Color::hex("#83CF78");
const MOUTH: Color = Color::hex("#6E2433");

/// A round upright body. Unlike a Sprite it has the same outline from every side, so it is drawn flat, and only what is
/// on its surface moves around it when the room turns.
pub(crate) struct Drop {
    body: Color,
    scarf: Color,
    /// Half its width, near the lower end.
    radius: f64,
    /// Height of its lower end.
    foot: f64,
    /// Height of its upper end.
    top: f64,
    look: usize,
    /// From each side, and with the white coat or without it.
    shapes: Baked<(Camera, bool)>,
    blades: [OnceCell<Geometry>; 2],
}

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// Where the front is, as an angle around the body. Zero looks at the viewer.
pub(crate) fn front(camera: Camera) -> f64 {
    let ahead = camera.rotate(p3(0.0, 1.0, 0.0));
    (ahead.x + ahead.y * 0.62).atan2(ahead.y - ahead.x * 0.62)
}

impl Drop {
    fn new(body: Color, scarf: Color, radius: f64, foot: f64, top: f64, look: usize) -> Drop {
        Drop { body, scarf, radius, foot, top, look, shapes: Baked::new(), blades: [OnceCell::new(), OnceCell::new()] }
    }

    fn height(&self) -> f64 {
        self.top - self.foot
    }

    fn eye_z(&self) -> f64 {
        self.foot + self.height() * 0.68
    }

    fn scarf_z(&self) -> f64 {
        self.foot + self.height() * 0.4
    }

    /// `coat`: the white one of whoever tests.
    pub fn draw(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, t: f64, coat: bool) {
        self.draw_sprout(c, status, t);
        self.shapes.draw(c, (camera, coat), || self.bake(camera, coat));
        let front = front(camera);
        if front.cos() > 0.1 {
            self.draw_face(c, front, status, t);
        }
    }

    fn bake(&self, camera: Camera, coat: bool) -> Picture {
        let front = front(camera);
        let (radius, height) = (self.radius, self.height());
        let shapes = Picture::new();
        shapes.add_polygon(&self.outline(), round(self.body));
        // Freckles on the back, so that it is not empty
        for (angle, z) in [(2.7, 0.62), (3.3, 0.7), (3.7, 0.58)] {
            let narrow = f64::cos(angle + front);
            if narrow > 0.15 {
                let c = self.at(angle + front, self.foot + height * z, 1.0);
                shapes.add_ellipse(Rect::new(c.x - radius * 0.09 * narrow, c.y - radius * 0.09, radius * 0.18 * narrow, radius * 0.18), paint::shade(self.body, -0.16));
            }
        }
        // Scarf, with an end that hangs down beside the front
        let (cloth, stripe) = (self.scarf, paint::shade(self.scarf, 0.35));
        let band = |from: f64, to: f64, low: f64, high: f64, color: Color| {
            let (from, to) = (half_turn(from), half_turn(to));
            if from > to || to < -PI / 2.0 || from > PI / 2.0 {
                return;
            }
            let (from, to) = (from.max(-PI / 2.0), to.min(PI / 2.0));
            if to - from < 0.01 {
                return;
            }
            const STEPS: i32 = 12;
            let along = |i: i32, z: f64| self.at(from + (to - from) * i as f64 / STEPS as f64, self.scarf_z() + z, 1.03);
            let edge: Vec<Point> = (0..=STEPS).map(|i| along(i, low + high)).chain((0..=STEPS).rev().map(|i| along(i, low))).collect();
            shapes.add_polygon(&edge, color);
        };
        if coat {
            band(-PI / 2.0, PI / 2.0, -height * 0.4, height * 0.41, laboratory::COAT);
        }
        band(-PI / 2.0, PI / 2.0, 0.0, height * 0.1, cloth);
        for i in 0..12 {
            let at = front + i as f64 * PI / 6.0;
            band(at, at + 0.13, 0.0, height * 0.1, stripe);
        }
        band(front + 0.55, front + 0.95, -height * 0.17, height * 0.2, cloth);
        band(front + 0.55, front + 0.95, -height * 0.13, height * 0.035, stripe);
        shapes
    }

    // One side of the outline: a curve from the widest place to the tip.
    fn side(&self, t: f64) -> Point {
        let (radius, height, foot, top) = (self.radius, self.height(), self.foot, self.top);
        let (low, u) = (foot + height * 0.2, 1.0 - t);
        let x = u * u * u * radius + 3.0 * u * u * t * radius + 3.0 * u * t * t * radius * 0.62;
        let z = u * u * u * low + 3.0 * u * u * t * (foot + height * 0.62) + 3.0 * u * t * t * top + t * t * t * top;
        pt(x, z)
    }

    fn radius_at(&self, z: f64) -> f64 {
        let (mut a, mut b) = (0.0, 1.0);
        for _ in 0..20 {
            let m = (a + b) / 2.0;
            if self.side(m).y < z { a = m } else { b = m }
        }
        self.side(a).x
    }

    /// A place on the surface. An angle of zero looks at the viewer, a quarter turn is the right edge.
    fn at(&self, angle: f64, z: f64, stretch: f64) -> Point {
        let r = self.radius_at(z);
        pt(angle.sin() * r * stretch, -z + angle.cos() * r * TILT)
    }

    fn outline(&self) -> Vec<Point> {
        let mut right = Vec::with_capacity(58);
        for i in 0..=8 {
            // Round lower edge
            let a = i as f64 * PI / 16.0;
            right.push(pt(self.radius * (0.45 + 0.55 * a.sin()), -self.foot - self.height() * 0.2 * (1.0 - a.cos())));
        }
        for i in 1..=20 {
            let p = self.side(i as f64 / 20.0);
            right.push(pt(p.x, -p.y));
        }
        for i in (0..right.len() - 1).rev() {
            right.push(pt(-right[i].x, right[i].y));
        }
        right
    }

    /// It hangs when nothing happens, and sways while there is work.
    fn draw_sprout(&self, c: &mut Canvas, status: SessionStatus, t: f64) {
        let radius = self.radius;
        let sway = if is_asleep(status) { 0.5 } else { (t * if status == SessionStatus::Working { 4.0 } else { 2.0 }).sin() * 0.1 };
        c.with_transform(Matrix::rotate(sway) * Matrix::translate(0.0, -self.top + radius * 0.1), |c| {
            let stem = radius * 0.32;
            c.line(paint::round_pen(LEAF, radius * 0.1), pt(0.0, 0.0), pt(0.0, -stem));
            if self.look == 2 {
                // A bud
                c.ellipse(self.scarf, None, pt(0.0, -stem), radius * 0.17, radius * 0.17);
                return;
            }
            c.geometry(LEAF, None, self.blades[1].get_or_init(|| blade(1.0, radius * 0.52, stem)));
            if self.look == 0 {
                c.geometry(LIGHT_LEAF, None, self.blades[0].get_or_init(|| blade(-1.0, radius * 0.42, stem)));
            }
        });
    }

    fn draw_face(&self, c: &mut Canvas, front: f64, status: SessionStatus, t: f64) {
        let radius = self.radius;
        let asleep = is_asleep(status);
        let closed = asleep || t % 4.3 < 0.14;
        let line = paint::round_pen(INK, (radius * 0.08).max(1.5));
        let size = radius * if status == SessionStatus::NeedsYou { 0.3 } else { 0.26 };
        for side in [-1.0, 1.0] {
            let cheek = front + side * 0.8;
            if cheek.cos() > 0.15 {
                c.ellipse(Color::hex("#66F0603A"), None, self.at(cheek, self.eye_z() - radius * 0.33, 1.0), radius * 0.15 * cheek.cos(), radius * 0.1);
            }
            let angle = front + side * 0.48;
            if angle.cos() < 0.05 {
                continue;
            }
            let eye = self.at(angle, self.eye_z(), 1.0);
            let narrow = 0.35 + 0.65 * angle.cos();
            if status == SessionStatus::Failed {
                failure::draw_bolt(c, eye, size * 1.35, narrow, -1.0, t);
                continue;
            }
            if closed || side > 0.0 && status == SessionStatus::Working && typing::at(t).winks {
                // A hanging line for sleepy eyes
                let rise = if asleep { size * 0.3 } else { 0.0 };
                curve(c, Brush::None, Some(line), eye + pt(-size * 0.8 * narrow, -rise * 0.4), eye + pt(0.0, rise * 1.6), eye + pt(size * 0.8 * narrow, -rise * 0.4));
                continue;
            }
            c.ellipse(WHITE, None, eye, size * narrow, size * 1.15);
            let look = match status {
                // Down at their screen and from side to side
                SessionStatus::Working => pt(-reading(t) * size * 0.3 * narrow, size * 0.35),
                SessionStatus::Finished => pt(-wondering(t).x * size * 0.34 * narrow, -wondering(t).y * size * 0.38),
                _ => pt(0.0, 0.0),
            };
            c.ellipse(INK, None, eye + look, size * 0.62 * narrow, size * 0.7);
            c.ellipse(WHITE, None, eye + look + pt(-size * 0.2, -size * 0.25), size * 0.18, size * 0.18);
        }
        let mouth = self.at(front, self.eye_z() - radius * 0.36, 1.0);
        let w = radius * 0.16 * front.cos().max(0.4);
        match status {
            SessionStatus::NeedsYou => c.ellipse(MOUTH, None, mouth, w * 0.8, radius * 0.13),
            SessionStatus::Finished => curve(c, MOUTH.into(), None, mouth + pt(-w * 1.4, -1.0), mouth + pt(0.0, radius * 0.4), mouth + pt(w * 1.4, -1.0)),
            SessionStatus::Failed => curve(c, Brush::None, Some(line), mouth + pt(-w, 2.0), mouth + pt(0.0, -radius * 0.17), mouth + pt(w, 2.0)),
            _ => curve(c, Brush::None, Some(line), mouth + pt(-w, 0.0), mouth + pt(0.0, if asleep { 0.0 } else { radius * 0.17 }), mouth + pt(w, 0.0)),
        }
    }
}

fn blade(side: f64, length: f64, stem: f64) -> Geometry {
    let (from, to) = (pt(0.0, -stem * 0.8), pt(side * length, -stem * 0.8 - length * 0.32));
    let mut draw = PathBuilder::new();
    draw.begin(from, true);
    draw.quad_to(pt(side * length * 0.3, from.y - length * 0.65), to);
    draw.quad_to(pt(side * length * 0.7, from.y + length * 0.2), from);
    draw.end(true);
    draw.build()
}

/// Makes a flat shape look round.
fn round(color: Color) -> Brush {
    let stops = [(0.0, paint::shade(color, 0.05)), (0.3, paint::shade(color, 0.18)), (0.62, color), (1.0, paint::shade(color, -0.2))];
    Brush::linear(&stops, pt(0.0, 0.0), pt(1.0, 0.0))
}

thread_local! {
    /// Where the curve bends and ends, in hundredths, and whether it is filled.
    static CURVES: RefCell<HashMap<([i32; 4], bool), Geometry>> = RefCell::new(HashMap::new());
}

fn curve(c: &mut Canvas, fill: Brush, pen: Option<Pen>, from: Point, bend: Point, to: Point) {
    // Faces rarely change, so the same few curves return in every picture.
    let near = |v: f64| (v * 100.0).round_ties_even() as i32;
    let filled = !matches!(fill, Brush::None);
    let key = ([near(bend.x - from.x), near(bend.y - from.y), near(to.x - from.x), near(to.y - from.y)], filled);
    let shape = CURVES.with(|curves| {
        let mut curves = curves.borrow_mut();
        if curves.len() >= 100 && !curves.contains_key(&key) {
            curves.clear();
        }
        let make = || {
            let [bx, by, tx, ty] = key.0.map(|v| v as f64 / 100.0);
            let mut draw = PathBuilder::new();
            draw.begin(pt(0.0, 0.0), filled);
            draw.quad_to(pt(bx, by), pt(tx, ty));
            draw.end(filled);
            draw.build()
        };
        curves.entry(key).or_insert_with(make).clone()
    });
    c.with_transform(Matrix::translate(from.x, from.y), |c| c.geometry(fill, pen, &shape));
}
