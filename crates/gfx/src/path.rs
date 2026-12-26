//! Shapes, and turning them into outlines that can be filled.

use crate::geom::{Matrix, Pen, Point, Rect};
use crate::raster::{END, P};
use std::cell::RefCell;
use std::rc::Rc;

// A shape is a list of points. A point that is not a number is a command, with the kind in its second number.
const FILLED: f32 = 1.0; // A new figure: a list of points
const UNFILLED: f32 = 2.0;
const QUAD: f32 = 3.0; // The next two points are a curve
const CUBIC: f32 = 4.0; // The next three
const CLOSE: f32 = 5.0;
const ELLIPSE: f32 = 6.0; // Position and size
const ROUNDED: f32 = 7.0; // Position, size, radii

const fn command(kind: f32) -> P {
    [f32::NAN, kind]
}
fn p(q: Point) -> P {
    [q.x as f32, q.y as f32]
}
fn point(q: P) -> Point {
    Point::new(q[0] as f64, q[1] as f64)
}

/// A shape. Clones are cheap and share it. Make it once and keep it, or draw simple things with the methods of `Canvas`.
#[derive(Clone, Debug)]
pub struct Geometry(pub(crate) Rc<[P]>);

impl Geometry {
    /// Closed and filled.
    pub fn polygon(points: &[Point]) -> Geometry {
        let mut list = Vec::with_capacity(points.len() + 2);
        push_polygon(&mut list, points);
        Geometry(list.into())
    }
    /// Without the pen.
    pub fn bounds(&self) -> Rect {
        bounds(&self.0)
    }
}

pub fn push_polygon(list: &mut Vec<P>, points: &[Point]) {
    list.push(command(FILLED));
    list.extend(points.iter().map(|q| p(*q)));
    list.push(command(CLOSE));
}
pub fn ellipse(r: Rect) -> [P; 3] {
    [command(ELLIPSE), [r.x as f32, r.y as f32], [r.w as f32, r.h as f32]]
}
pub fn rounded(r: Rect, rx: f64, ry: f64) -> [P; 4] {
    [command(ROUNDED), [r.x as f32, r.y as f32], [r.w as f32, r.h as f32], [rx as f32, ry as f32]]
}
pub fn line(a: Point, b: Point) -> [P; 3] {
    [command(UNFILLED), p(a), p(b)]
}

/// Makes a shape of lines and curves. Several figures are allowed.
#[derive(Default)]
pub struct PathBuilder(pub(crate) Vec<P>);

impl PathBuilder {
    pub fn new() -> Self {
        Self::default()
    }
    /// Filled or not, a pen always draws it.
    pub fn begin(&mut self, at: Point, filled: bool) -> &mut Self {
        self.0.extend([command(if filled { FILLED } else { UNFILLED }), p(at)]);
        self
    }
    pub fn line_to(&mut self, to: Point) -> &mut Self {
        self.0.push(p(to));
        self
    }
    pub fn quad_to(&mut self, control: Point, to: Point) -> &mut Self {
        self.0.extend([command(QUAD), p(control), p(to)]);
        self
    }
    pub fn cubic_to(&mut self, control1: Point, control2: Point, to: Point) -> &mut Self {
        self.0.extend([command(CUBIC), p(control1), p(control2), p(to)]);
        self
    }
    /// A part of an ellipse with these radii. The angle turns the ellipse, in degrees.
    pub fn arc_to(&mut self, to: Point, rx: f64, ry: f64, angle: f64, large: bool, clockwise: bool) -> &mut Self {
        let from = self.0.last().copied().filter(|q| !q[0].is_nan()).map_or(to, point);
        let (rx, ry) = (rx.abs(), ry.abs());
        // In a world where the ellipse is a circle of radius 1. The rules are those of SVG.
        let world = Matrix::rotate(-angle.to_radians()) * Matrix::scale(1.0 / rx, 1.0 / ry);
        let (Some(back), true) = (world.invert(), world.is_finite()) else { return self.line_to(to) };
        let (a, b) = (world.apply(from), world.apply(to));
        let (half, middle) = ((b - a) / 2.0, (a + b) / 2.0);
        let length = half.length();
        if !(length > 1e-9) {
            return self.line_to(to);
        }
        let grow = length.max(1.0); // Too small an ellipse grows until it reaches
        let away = (grow * grow - length * length).max(0.0).sqrt() / length * if large == clockwise { -1.0 } else { 1.0 };
        let center = middle + Point::new(-half.y, half.x) * away;
        let (start, end) = ((a - center).y.atan2((a - center).x), (b - center).y.atan2((b - center).x));
        let full = std::f64::consts::TAU;
        let sweep = if clockwise { (end - start).rem_euclid(full) } else { -(start - end).rem_euclid(full) };
        let parts = (sweep.abs() / std::f64::consts::FRAC_PI_2).ceil().clamp(1.0, 4.0);
        let step = sweep / parts;
        let k = 4.0 / 3.0 * (step / 4.0).tan() * grow;
        for i in 0..parts as i32 {
            let (from, to_) = (start + step * i as f64, start + step * (i + 1) as f64);
            let at = |t: f64| center + Point::new(t.cos(), t.sin()) * grow;
            let along = |t: f64| Point::new(-t.sin(), t.cos()) * k;
            let end = if i + 1 == parts as i32 { to } else { back.apply(at(to_)) };
            self.cubic_to(back.apply(at(from) + along(from)), back.apply(at(to_) - along(to_)), end);
        }
        self
    }
    pub fn end(&mut self, closed: bool) -> &mut Self {
        if closed {
            self.0.push(command(CLOSE));
        }
        self
    }
    pub fn build(&mut self) -> Geometry {
        Geometry(std::mem::take(&mut self.0).into())
    }
}

/// How many straight pieces are enough for a part of a circle, with an error that nobody sees. The radius is in pixels.
fn steps(radius: f64, angle: f64) -> usize {
    const ERROR: f64 = 0.06;
    if radius.is_nan() || radius <= ERROR {
        return 3;
    }
    ((angle.abs() / 2.0 / (1.0 - ERROR / radius).max(0.0).acos()).ceil() as usize).clamp(1, 512)
}

/// All figures of a shape as lists of points: `figure(points, filled, closed)`. The scale says how fine curves have to be.
fn figures(shape: &[P], scale: f64, points: &mut Vec<Point>, mut figure: impl FnMut(&[Point], bool, bool)) {
    points.clear();
    let mut filled = false;
    let mut i = 0;
    while let Some(&q) = shape.get(i) {
        i += 1;
        if !q[0].is_nan() {
            points.push(point(q));
            continue;
        }
        let after = i;
        let next = |n: usize| shape.get(after + n).copied().map_or(Point::default(), point);
        let last = points.last().copied().unwrap_or_default();
        let kind = q[1];
        if kind == QUAD {
            let (a, b) = (next(0), next(1));
            let bend = (last - a * 2.0 + b).length() * scale;
            let n = (bend * 1.5).sqrt().ceil().clamp(1.0, 64.0);
            points.extend((1..=n as usize).map(|k| {
                let t = k as f64 / n;
                last * ((1.0 - t) * (1.0 - t)) + a * (2.0 * t * (1.0 - t)) + b * (t * t)
            }));
            i += 2;
        } else if kind == CUBIC {
            let (a, b, c) = (next(0), next(1), next(2));
            let bend = (last - a * 2.0 + b).length().max((a - b * 2.0 + c).length()) * scale;
            let n = (bend * 4.5).sqrt().ceil().clamp(1.0, 128.0);
            points.extend((1..=n as usize).map(|k| {
                let t = k as f64 / n;
                let s = 1.0 - t;
                last * (s * s * s) + a * (3.0 * s * s * t) + b * (3.0 * s * t * t) + c * (t * t * t)
            }));
            i += 3;
        } else {
            if !points.is_empty() {
                figure(points, filled, kind == CLOSE);
                points.clear();
            }
            filled = kind == FILLED;
            if kind == ELLIPSE || kind == ROUNDED {
                let (at, size) = (next(0), next(1));
                let (mut rx, mut ry) = (size.x / 2.0, size.y / 2.0);
                i += 2;
                if kind == ROUNDED {
                    (rx, ry) = (next(2).x.max(0.0).min(rx), next(2).y.max(0.0).min(ry));
                    i += 1;
                }
                oval(at, size, rx, ry, scale, points);
                figure(points, true, true);
                points.clear();
            }
        }
    }
    if !points.is_empty() {
        figure(points, filled, false);
    }
}

/// A rectangle whose corners are quarters of an ellipse, which can be the whole of it.
fn oval(at: Point, size: Point, rx: f64, ry: f64, scale: f64, points: &mut Vec<Point>) {
    let (l, t, r, b) = (at.x, at.y, at.x + size.x, at.y + size.y);
    if !(rx > 0.0 && ry > 0.0) {
        return points.extend([Point::new(l, t), Point::new(r, t), Point::new(r, b), Point::new(l, b)]);
    }
    let n = steps(rx.max(ry) * scale, std::f64::consts::FRAC_PI_2);
    let (sin, cos) = (std::f64::consts::FRAC_PI_2 / n as f64).sin_cos();
    for (x, y, dx, dy) in [(r - rx, b - ry, 1.0, 0.0), (l + rx, b - ry, 0.0, 1.0), (l + rx, t + ry, -1.0, 0.0), (r - rx, t + ry, 0.0, -1.0)] {
        let mut d = Point::new(dx, dy);
        // Where two corners meet, one point is enough.
        for _ in 0..n + (size.x > rx * 2.0 || size.y > ry * 2.0) as usize {
            points.push(Point::new(x + d.x * rx, y + d.y * ry));
            d = Point::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
        }
    }
}

// Lists that are kept for the next time.
thread_local! {
    static POINTS: RefCell<Vec<Point>> = const { RefCell::new(Vec::new()) };
    static LINE: RefCell<Vec<Point>> = const { RefCell::new(Vec::new()) };
}

fn each_figure(shape: &[P], scale: f64, figure: impl FnMut(&[Point], bool, bool)) {
    let mut points = POINTS.take();
    figures(shape, scale, &mut points, figure);
    if points.capacity() < 4096 {
        POINTS.set(points);
    }
}

/// Far outside of any window, but such that nothing gets infinite.
fn pixel(q: Point) -> P {
    [q.x.clamp(-1e6, 1e6) as f32, q.y.clamp(-1e6, 1e6) as f32]
}

/// Adds the outline of what a brush fills, in pixels.
pub fn fill(shape: &[P], m: &Matrix, scale: f64, out: &mut Vec<P>) {
    // Most shapes are plain polygons.
    if let [first, points @ .., last] = shape {
        if first[1] == FILLED && last[0].is_nan() && points.iter().all(|q| !q[0].is_nan()) {
            out.extend(points.iter().map(|q| pixel(m.apply(point(*q)))));
            out.push(END);
            return;
        }
    }
    each_figure(shape, scale, |points, filled, _| {
        if filled && points.len() > 2 {
            out.extend(points.iter().map(|q| pixel(m.apply(*q))));
            out.push(END);
        }
    });
}

struct Outline<'a> {
    m: &'a Matrix,
    out: &'a mut Vec<P>,
}
impl Outline<'_> {
    fn add(&mut self, q: Point) {
        self.out.push(pixel(self.m.apply(q)));
    }
}

/// Adds the outline of what a pen draws, in pixels.
pub fn stroke(shape: &[P], pen: &Pen, m: &Matrix, scale: f64, out: &mut Vec<P>) {
    let half = pen.width / 2.0;
    if !(half > 0.0) {
        return;
    }
    let mut line = LINE.take();
    each_figure(shape, scale, |points, _, closed| {
        line.clear();
        for q in points {
            if line.last().is_none_or(|l| l.distance(*q) > 1e-6) {
                line.push(*q);
            }
        }
        if closed && line.len() > 2 && line[0].distance(line[line.len() - 1]) <= 1e-6 {
            line.pop();
        }
        let mut to = Outline { m, out };
        let turn = |d: Point| Point::new(d.y, -d.x) * half;
        let around = steps(half * scale, std::f64::consts::PI);
        if line.len() < 2 {
            if pen.round_cap && !line.is_empty() {
                for i in 0..around * 2 {
                    let (sin, cos) = (i as f64 * std::f64::consts::PI / around as f64).sin_cos();
                    to.add(line[0] + Point::new(cos, sin) * half);
                }
                to.out.push(END);
            }
            return;
        }
        let closed = closed && line.len() > 2;
        // Along the left side, and then back along the other one.
        for _ in 0..2 {
            let n = line.len();
            let direction = |i: usize| {
                let d = line[(i + 1) % n] - line[i % n];
                d / d.length()
            };
            let mut before = direction(if closed { n - 1 } else { 0 });
            for i in 0..if closed { n } else { n - 1 } {
                let next = direction(i);
                join(line[i], before, next, half, pen.round_join, around, &mut to);
                before = next;
            }
            if closed {
                to.out.push(END);
            } else {
                let (end, side) = (line[n - 1], turn(before));
                to.add(end + side);
                if pen.round_cap {
                    arc(end, side, std::f64::consts::PI, around, &mut to);
                }
            }
            line.reverse();
        }
        if !closed {
            to.out.push(END);
        }
    });
    if line.capacity() < 4096 {
        LINE.set(line);
    }
}

/// The points between the ends of a part of a circle around `center`, which starts at `center + from`.
fn arc(center: Point, from: Point, angle: f64, around: usize, to: &mut Outline) {
    let n = (around as f64 * angle / std::f64::consts::PI).ceil().max(1.0) as usize;
    let (sin, cos) = (angle / n as f64).sin_cos();
    let mut d = from;
    for _ in 1..n {
        d = Point::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
        to.add(center + d);
    }
}

/// The left side of the corner at `at`.
fn join(at: Point, before: Point, next: Point, half: f64, round: bool, around: usize, to: &mut Outline) {
    let (n0, n1) = (Point::new(before.y, -before.x) * half, Point::new(next.y, -next.x) * half);
    let (cross, dot) = (before.x * next.y - before.y * next.x, before.x * next.x + before.y * next.y);
    let miter = (n0 + n1) / (1.0 + dot);
    if dot > 0.95 {
        to.add(at + miter); // Nearly straight on
    } else if cross < 0.0 {
        // The inner side of the corner
        to.add(at + n0);
        to.add(at);
        to.add(at + n1);
    } else {
        to.add(at + n0);
        if round {
            arc(at, n0, dot.clamp(-1.0, 1.0).acos(), around, to);
        } else if dot > -0.98 {
            to.add(at + miter); // At most ten times the width
        }
        to.add(at + n1);
    }
}

/// If the shape is one rectangle: the larger radius of its corners.
pub fn radius(shape: &[P]) -> Option<f64> {
    match shape {
        [kind, _, size, radii] if kind[0].is_nan() && kind[1] == ROUNDED => {
            // Without one of the two, the corners are sharp.
            let sharp = radii[0].min(radii[1]) <= 0.0 || size[0].min(size[1]) <= 0.0;
            Some(if sharp { 0.0 } else { radii[0].max(radii[1]) as f64 })
        }
        _ => None,
    }
}

/// The smallest rectangle around a shape.
pub fn bounds(shape: &[P]) -> Rect {
    let mut area: Option<[f64; 4]> = None;
    each_figure(shape, 20.0, |points, _, _| {
        for q in points {
            let a = area.get_or_insert([q.x, q.y, q.x, q.y]);
            *a = [a[0].min(q.x), a[1].min(q.y), a[2].max(q.x), a[3].max(q.y)];
        }
    });
    area.map_or(Rect::default(), |a| Rect::new(a[0], a[1], a[2] - a[0], a[3] - a[1]))
}
