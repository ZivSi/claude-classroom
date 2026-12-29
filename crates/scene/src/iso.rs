//! Points in the room, the camera, and small 3D models that are turned into flat shapes.

use crate::paint;
use crate::sorting::sort_by;
use classroom_gfx::{Brush, Canvas, Color, Matrix, Pen, Picture, Point, Rect};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::ops::{Add, Mul, Sub};
use std::rc::Rc;

/// A point in the room: X runs along the table, Y across it towards the viewer, Z up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct P3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Short for `P3 { x, y, z }`.
pub const fn p3(x: f64, y: f64, z: f64) -> P3 {
    P3 { x, y, z }
}

impl P3 {
    pub fn dot(self, b: P3) -> f64 {
        self.x * b.x + self.y * b.y + self.z * b.z
    }

    pub fn cross(self, b: P3) -> P3 {
        p3(self.y * b.z - self.z * b.y, self.z * b.x - self.x * b.z, self.x * b.y - self.y * b.x)
    }

    pub fn unit(self) -> P3 {
        let n = self.dot(self).sqrt();
        if n > 1e-9 { self * (1.0 / n) } else { self }
    }
}

impl Add for P3 {
    type Output = P3;
    fn add(self, b: P3) -> P3 {
        p3(self.x + b.x, self.y + b.y, self.z + b.z)
    }
}

impl Sub for P3 {
    type Output = P3;
    fn sub(self, b: P3) -> P3 {
        p3(self.x - b.x, self.y - b.y, self.z - b.z)
    }
}

impl Mul<f64> for P3 {
    type Output = P3;
    fn mul(self, k: f64) -> P3 {
        p3(self.x * k, self.y * k, self.z * k)
    }
}

/// How the room is turned. The angle is in radians around the vertical axis; 0 is the normal view, where the
/// table's long side rises gently to the right. A model that is itself turned uses `turned`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    angle: f64,
    cos: f64,
    sin: f64,
}

impl Camera {
    pub fn new(angle: f64) -> Camera {
        Camera { angle, cos: angle.cos(), sin: angle.sin() }
    }

    pub fn angle(self) -> f64 {
        self.angle
    }

    pub fn turned(self, angle: f64) -> Camera {
        Camera::new(self.angle + angle)
    }

    pub fn rotate(self, p: P3) -> P3 {
        p3(p.x * self.cos - p.y * self.sin, p.x * self.sin + p.y * self.cos, p.z)
    }

    pub fn project(self, p: P3) -> Point {
        to_screen(self.rotate(p))
    }

    /// How the picture of something changes when it bends forward (along Y) around this point. No flat change of a picture does that
    /// exactly, so this is the one that is nearest for the three directions of space.
    pub(crate) fn bent(self, around: P3, angle: f64) -> Matrix {
        let (sin, cos) = angle.sin_cos();
        let to = |p: P3| self.project(p);
        let x = to(p3(1.0, 0.0, 0.0));
        let pairs = [(x, x), (to(p3(0.0, 1.0, 0.0)), to(p3(0.0, cos, -sin))), (to(p3(0.0, 0.0, 1.0)), to(p3(0.0, sin, cos)))];
        let sum = |f: &dyn Fn(Point, Point) -> f64| pairs.iter().map(|(a, b)| f(*a, *b)).sum::<f64>();
        let (xx, xy, yy) = (sum(&|a, _| a.x * a.x), sum(&|a, _| a.x * a.y), sum(&|a, _| a.y * a.y));
        let whole = xx * yy - xy * xy;
        let row = |x: f64, y: f64| ((x * yy - y * xy) / whole, (y * xx - x * xy) / whole);
        let (m11, m21) = row(sum(&|a, b| b.x * a.x), sum(&|a, b| b.x * a.y));
        let (m12, m22) = row(sum(&|a, b| b.y * a.x), sum(&|a, b| b.y * a.y));
        let at = to(around);
        Matrix::new(m11, m12, m21, m22, at.x - at.x * m11 - at.y * m21, at.y - at.x * m12 - at.y * m22)
    }

    /// Larger is nearer to the viewer.
    pub fn depth(self, p: P3) -> f64 {
        // Direction to the viewer: the one direction that to_screen flattens to nothing.
        self.rotate(p).dot(p3(-0.62, 1.0, 0.7922).unit())
    }

    /// The way on the floor, as an angle, that leads straight to the viewer.
    pub fn towards_viewer(self) -> f64 {
        1f64.atan2(-0.62) - self.angle
    }

    /// Above zero if a surface with this normal can be seen.
    pub fn facing(self, normal: P3) -> f64 {
        self.depth(normal)
    }

    /// How wide something round looks on a surface that looks along Y, from 0 to 1.
    fn narrow(self) -> f64 {
        (self.facing(p3(0.0, 1.0, 0.0)).abs() / 0.7).clamp(0.0, 1.0)
    }

    /// A round spot on a surface that looks along Y. It is a plain circle in the normal view and gets narrower as the
    /// surface turns away. This is the area of that oval.
    fn spot(self, center: P3, rx: f64, ry: f64) -> Rect {
        oval(self.project(center), rx * self.narrow(), ry)
    }

    /// The same, drawn at once. For what moves, this is much cheaper than a new shape for every picture.
    pub fn draw_spot(self, c: &mut Canvas, color: Color, center: P3, rx: f64, ry: f64) {
        c.ellipse(color, None, self.project(center), rx * self.narrow(), ry);
    }

    /// For drawing on an upright surface at this Y: X runs along the table, or against it if mirrored, and Y is up.
    pub fn surface(self, y: f64, mirrored: bool) -> Matrix {
        let origin = self.project(p3(0.0, y, 0.0));
        let x = self.project(p3(if mirrored { -1.0 } else { 1.0 }, y, 0.0)) - origin;
        let up = self.project(p3(0.0, y, 1.0)) - origin;
        Matrix::new(x.x, x.y, up.x, up.y, origin.x, origin.y)
    }

    /// The spot on the floor that an unturned room shows at this place on screen.
    pub fn floor_at(p: Point) -> P3 {
        p3((0.60 * p.x - 0.62 * p.y) / 0.7922, (0.31 * p.x + p.y) / 0.7922, 0.0)
    }
}

fn to_screen(p: P3) -> Point {
    Point::new(p.x + p.y * 0.62, p.x * -0.31 + p.y * 0.60 - p.z)
}

/// What was baked for the last few angles. Those that nobody needs any more make way.
pub(crate) struct Baked<K> {
    known: RefCell<Vec<((K, bool), Rc<Picture>, Cell<u32>)>>,
}

/// Looks are shared, so one model may be seen from several sides at once: from all sides of a table that turns a corner,
/// and by those who walk or lie on the sofa.
const ANGLES: usize = 8;

thread_local! {
    /// Counts up with everything that is drawn, to find what was not used for long.
    static USES: Cell<u32> = const { Cell::new(0) };
    static COARSE: Cell<bool> = const { Cell::new(false) };
}

impl<K: PartialEq> Baked<K> {
    pub const fn new() -> Baked<K> {
        Baked { known: RefCell::new(Vec::new()) }
    }

    pub fn draw(&self, c: &mut Canvas, wanted: K, bake: impl FnOnce() -> Picture) {
        // Helpers and those on their way to the sofa are smaller than who sits at a table. Each size needs its own image.
        let m = c.transform();
        let wanted = (wanted, Point::new(m.m11, m.m12).length() < Picture::scale() * 0.95);
        let now = USES.with(|u| {
            u.set(u.get().wrapping_add(1));
            u.get()
        });
        let found = self.known.borrow().iter().find(|b| b.0 == wanted).map(|b| {
            b.2.set(now);
            b.1.clone()
        });
        let picture = match found {
            Some(p) => p,
            None => {
                let p = Rc::new(bake());
                let mut known = self.known.borrow_mut();
                // A picture of the room draws some hundred models. What several of them did without is not needed any more.
                known.retain(|b| now.wrapping_sub(b.2.get()) < 20_000);
                if known.len() >= ANGLES {
                    let oldest = (0..known.len()).max_by_key(|i| now.wrapping_sub(known[*i].2.get())).unwrap_or(0);
                    known.remove(oldest);
                }
                // Mostly there is only one, or two.
                known.reserve_exact(1);
                known.push((wanted, p.clone(), Cell::new(now)));
                p
            }
        };
        picture.draw(c);
    }

    pub fn clear(&mut self) {
        self.known.get_mut().clear();
    }
}

/// A small 3D model made of simple parts. It is turned into flat shapes once for each camera angle and then
/// drawn many times. Parts are painted from far to near by their centre. Marks belong to the part that was
/// added just before them, and are left out when they face away.
pub struct Sprite {
    parts: Vec<Part>,
    baked: Baked<(Camera, bool)>,
    next: Vec<Sprite>,
}

pub struct Part {
    center: P3,
    bias: f64,
    front_only: bool,
    shape: Shape,
    marks: Vec<Mark>,
}

impl Part {
    /// Added to the depth, for parts that wrap around another one.
    pub fn bias(&mut self, bias: f64) -> &mut Part {
        self.bias = bias;
        self
    }

    /// Leaves the part out when the model is seen from behind.
    pub fn front_only(&mut self) -> &mut Part {
        self.front_only = true;
        self
    }
}

/// Only the numbers are kept, not the points, which are needed just for a moment.
enum Shape {
    Nothing,
    Solid { outline: Outline, depth: P3, color: Color },
    /// x, y, top, width, depth, height, radius of the upright edges, radius of the upper edges
    Cushion { sizes: [f64; 8], color: Color },
    Loft { rings: Box<[Vec<P3>]>, color: Color },
    Bar { a: P3, b: P3, thickness: f64, color: Color },
    Ball { radius: f64, color: Color },
    Cone { foot: P3, radius: f64, tip: P3, color: Color },
    Leaf { rx: f64, ry: f64, color: Color },
}

enum Mark {
    Flat { outline: Outline, normal: P3, brush: Brush },
    Spot { center: P3, rx: f64, ry: f64, color: Color },
    Groove { a: P3, b: P3, pen: Pen },
}

impl Default for Sprite {
    fn default() -> Sprite {
        Sprite::new()
    }
}

impl Sprite {
    pub const fn new() -> Sprite {
        Sprite { parts: Vec::new(), baked: Baked::new(), next: Vec::new() }
    }

    /// Set while the room is drawn so small that nobody can see how round a corner is.
    pub fn set_coarse(coarse: bool) {
        COARSE.with(|c| c.set(coarse));
    }

    pub(crate) fn is_coarse() -> bool {
        COARSE.with(|c| c.get())
    }

    pub fn draw(&self, c: &mut Canvas, camera: Camera) {
        self.baked.draw(c, (camera, Sprite::is_coarse()), || self.bake(camera));
    }

    /// Another model that is always drawn right after this one.
    pub fn then(&mut self, next: Sprite) {
        self.baked.clear();
        self.next.push(next);
    }

    fn bake(&self, camera: Camera) -> Picture {
        let picture = Picture::new();
        self.bake_into(camera, &picture);
        picture
    }

    fn bake_into(&self, camera: Camera, picture: &Picture) {
        let mut order: Vec<(f64, &Part)> = self.parts.iter().map(|p| (camera.depth(p.center) + p.bias, p)).collect();
        sort_by(&mut order, |a, b| a.0.total_cmp(&b.0));
        for (_, part) in order {
            part.bake(camera, picture);
            for mark in &part.marks {
                mark.bake(camera, picture);
            }
        }
        for next in &self.next {
            next.bake_into(camera, picture);
        }
    }

    fn add_part(&mut self, center: P3, shape: Shape) -> &mut Part {
        self.baked.clear();
        self.parts.push(Part { center, bias: 0.0, front_only: false, shape, marks: Vec::new() });
        let last = self.parts.len() - 1;
        &mut self.parts[last]
    }

    /// A solid whose outline is pushed along an axis. Each strip of the side is shaded by the direction
    /// it faces, which makes rounded outlines look round.
    pub fn solid(&mut self, outline: impl Into<Outline>, depth: P3, color: Color) -> &mut Part {
        let outline = outline.into();
        self.add_part(middle(&outline.points()) + depth * 0.5, Shape::Solid { outline, depth, color })
    }

    /// An upright box with rounded corners when seen from the front.
    pub fn box_(&mut self, x: f64, y_front: f64, z: f64, width: f64, depth: f64, height: f64, radius: f64, color: Color) -> &mut Part {
        self.solid(Outline::upright(x, y_front, z, width, height, radius), p3(0.0, -depth, 0.0), color)
    }

    /// A flat slab with rounded corners when seen from above.
    pub fn slab(&mut self, x: f64, y: f64, z_top: f64, width: f64, depth: f64, thickness: f64, radius: f64, color: Color) -> &mut Part {
        self.solid(Outline::flat(x, y, z_top, width, depth, radius), p3(0.0, 0.0, -thickness), color)
    }

    /// A block whose upright edges are round, and its upper edges too.
    pub fn cushion(&mut self, floor: Rect, top: f64, height: f64, upright: f64, upper: f64, color: Color) -> &mut Part {
        let center = p3(floor.x + floor.w / 2.0, floor.y + floor.h / 2.0, top - height / 2.0);
        self.add_part(center, Shape::Cushion { sizes: [floor.x, floor.y, top, floor.w, floor.h, height, upright, upper], color })
    }

    /// A skin over rings of equally many points, one after the other. The last ring is closed, and the first one stays open.
    pub fn loft(&mut self, rings: Vec<Vec<P3>>, color: Color) -> &mut Part {
        let center = middle(&rings.concat());
        self.add_part(center, Shape::Loft { rings: rings.into(), color })
    }

    /// A straight round bar.
    pub fn bar(&mut self, a: P3, b: P3, thickness: f64, color: Color) -> &mut Part {
        self.add_part((a + b) * 0.5, Shape::Bar { a, b, thickness, color })
    }

    pub fn ball(&mut self, center: P3, radius: f64, color: Color) -> &mut Part {
        self.add_part(center, Shape::Ball { radius, color })
    }

    /// A round cone that stands on its base. The tip may lean.
    pub fn cone(&mut self, foot: P3, radius: f64, tip: P3, color: Color) -> &mut Part {
        self.add_part((foot + tip) * 0.5, Shape::Cone { foot, radius, tip, color })
    }

    /// An oval that looks the same from every side, such as a leaf or a hat's brim.
    pub fn leaf(&mut self, center: P3, rx: f64, ry: f64, color: Color) -> &mut Part {
        self.add_part(center, Shape::Leaf { rx, ry, color })
    }

    /// A flat shape on the surface of the last part.
    pub fn mark(&mut self, points: impl Into<Outline>, normal: P3, brush: impl Into<Brush>) {
        self.add_mark(Mark::Flat { outline: points.into(), normal, brush: brush.into() });
    }

    /// A mark on the front of the last part, given as a rounded rectangle.
    pub fn panel(&mut self, x: f64, y: f64, z: f64, width: f64, height: f64, radius: f64, color: Color) {
        self.mark(Outline::upright(x, y, z, width, height, radius), p3(0.0, 1.0, 0.0), color);
    }

    /// The same on its back.
    pub fn back_panel(&mut self, x: f64, y: f64, z: f64, width: f64, height: f64, radius: f64, color: Color) {
        self.mark(Outline::upright(x, y, z, width, height, radius), p3(0.0, -1.0, 0.0), color);
    }

    /// A round mark on the front of the last part.
    pub fn spot(&mut self, center: P3, rx: f64, ry: f64, color: Color) {
        self.add_mark(Mark::Spot { center, rx, ry, color });
    }

    /// A line on top of the last part.
    pub fn groove(&mut self, a: P3, b: P3, pen: Pen) {
        self.add_mark(Mark::Groove { a, b, pen });
    }

    fn add_mark(&mut self, mark: Mark) {
        if self.parts.is_empty() {
            self.add_part(P3::default(), Shape::Nothing);
        }
        if let Some(last) = self.parts.last_mut() {
            last.marks.push(mark);
        }
        self.baked.clear();
    }
}

fn middle(points: &[P3]) -> P3 {
    points.iter().fold(P3::default(), |a, b| a + *b) * (1.0 / points.len().max(1) as f64)
}

impl Part {
    fn bake(&self, camera: Camera, to: &Picture) {
        match &self.shape {
            Shape::Nothing => {}
            Shape::Solid { outline, depth, color } => {
                if self.front_only && camera.facing(p3(0.0, 1.0, 0.0)) < -0.4 {
                    return;
                }
                bake_solid(camera, &outline.points(), *depth, *color, to);
            }
            Shape::Cushion { sizes, color } => bake_loft(camera, &cushion(*sizes), *color, to),
            Shape::Loft { rings, color } => bake_loft(camera, rings, *color, to),
            Shape::Bar { a, b, thickness, color } => {
                to.add_line(camera.project(*a), camera.project(*b), paint::round_pen(*color, *thickness))
            }
            Shape::Ball { radius, color } => {
                let (p, radius) = (camera.project(self.center), *radius);
                to.add_ellipse(oval(p, radius, radius), *color);
                to.add_ellipse(oval(p + Point::new(-radius * 0.3, -radius * 0.35), radius * 0.35, radius * 0.28), paint::shade(*color, 0.35));
            }
            Shape::Cone { foot, radius, tip, color } => {
                let (p, t) = (camera.project(*foot), camera.project(*tip));
                let (r, k) = (*radius, radius * 0.3);
                let at = |x: f64, y: f64| p + Point::new(x, y);
                to.add_polygon(&[at(-r, 0.0), t, at(r, 0.0), at(r * 0.5, k), at(-r * 0.5, k)], *color);
                to.add_polygon(&[at(r * 0.2, k), t, at(r, 0.0), at(r * 0.5, k)], paint::shade(*color, -0.14));
            }
            Shape::Leaf { rx, ry, color } => to.add_ellipse(oval(camera.project(self.center), *rx, *ry), *color),
        }
    }
}

impl Mark {
    fn bake(&self, camera: Camera, to: &Picture) {
        match self {
            Mark::Flat { outline, normal, brush } => {
                if camera.facing(*normal) > 0.02 {
                    to.add_polygon(&flatten(camera, &outline.points(), P3::default()), brush);
                }
            }
            Mark::Spot { center, rx, ry, color } => {
                if camera.facing(p3(0.0, 1.0, 0.0)) > 0.02 {
                    to.add_ellipse(camera.spot(*center, *rx, *ry), *color);
                }
            }
            Mark::Groove { a, b, pen } => to.add_line(camera.project(*a), camera.project(*b), *pen),
        }
    }
}

fn flatten(camera: Camera, points: &[P3], shift: P3) -> Vec<Point> {
    points.iter().map(|p| camera.project(*p + shift)).collect()
}

fn bake_solid(camera: Camera, outline: &[P3], depth: P3, color: Color, to: &Picture) {
    let count = outline.len();
    if count == 0 {
        return;
    }
    let center = middle(outline);
    let coarse = Sprite::is_coarse();
    // The direction in which the strip between two points looks: away from the middle.
    let outwards = |a: P3, b: P3| {
        let normal = (b - a).cross(depth).unit();
        if normal.dot((a + b) * 0.5 - center) < 0.0 { normal * -1.0 } else { normal }
    };
    let mut i = 0;
    while i < count {
        let (a, mut b) = (outline[i], outline[(i + 1) % count]);
        let mut normal = outwards(a, b);
        if camera.facing(normal) <= 0.001 {
            i += 1;
            continue;
        }
        if coarse {
            // One strip instead of several, as far as they face about the same way.
            while i + 1 < count {
                let next = outline[(i + 2) % count];
                if outwards(outline[i + 1], next).dot(normal) < 0.75 {
                    break;
                }
                b = next;
                i += 1;
            }
            normal = outwards(a, b);
        }
        // A little larger, which hides hairline gaps between neighbouring strips. An outline would do the same at twice the cost.
        let shape = strip(camera.project(a), camera.project(b), camera.project(b + depth), 0.4);
        to.add_polygon(&shape, paint::shade(color, light(camera, normal)));
        i += 1;
    }
    // Of the two ends, exactly one can be seen.
    let mut end = depth.unit() * -1.0;
    let shift = if camera.facing(end) >= 0.0 { P3::default() } else { depth };
    if camera.facing(end) < 0.0 {
        end = end * -1.0;
    }
    to.add_polygon(&flatten(camera, outline, shift), paint::shade(color, light(camera, end)));
}

/// The rings of a cushion, from below.
fn cushion([x, y, top, w, d, height, upright, upper]: [f64; 8]) -> Vec<Vec<P3>> {
    let steps = if Sprite::is_coarse() { 2 } else if upper <= 5.0 { 3 } else { 6 };
    let ring = |z: f64, inset: f64| {
        let r = (upright - inset).max(0.0);
        let (left, right, back, front) = (x + inset + r, x + w - inset - r, y + inset + r, y + d - inset - r);
        let centers = [(right, front), (left, front), (left, back), (right, back)];
        let around = (0..4).flat_map(|corner| (0..=steps).map(move |i| (corner, (corner as f64 + i as f64 / steps as f64) * PI / 2.0)));
        around.map(|(corner, angle)| p3(centers[corner].0 + angle.cos() * r, centers[corner].1 + angle.sin() * r, z)).collect()
    };
    let bend = (0..=steps).map(|i| (i as f64 / steps as f64 * PI / 2.0).sin_cos());
    std::iter::once(ring(top - height, 0.0)).chain(bend.map(|(sin, cos)| ring(top - upper * (1.0 - sin), upper * (1.0 - cos)))).collect()
}

fn bake_loft(camera: Camera, rings: &[Vec<P3>], color: Color, to: &Picture) {
    for pair in rings.windows(2) {
        let (one, two) = (&pair[0], &pair[1]);
        let center = (middle(one) + middle(two)) * 0.5;
        let next = |ring: &[P3], i: usize| ring[(i + 1) % ring.len()];
        for i in 0..one.len().min(two.len()) {
            let corners = [one[i], next(one, i), next(two, i), two[i]];
            let mut normal = (corners[2] - corners[0]).cross(corners[3] - corners[1]).unit();
            if normal.dot(middle(&corners) - center) < 0.0 {
                normal = normal * -1.0;
            }
            if camera.facing(normal) > 0.001 {
                to.add_polygon(&grown(&corners.map(|p| camera.project(p)), 0.4), paint::shade(color, light(camera, normal)));
            }
        }
    }
    let [.., before, last] = rings else { return };
    let ahead = middle(last) - middle(before);
    // Three points of a ring that are far apart tell where it looks.
    let third = last.len() / 3;
    let Some(((a, b), c)) = last.first().zip(last.get(third)).zip(last.get(third * 2)) else { return };
    let normal = (*b - *a).cross(*c - *a).unit();
    let normal = if normal.dot(ahead) < 0.0 { normal * -1.0 } else { normal };
    if camera.facing(normal) > 0.001 {
        to.add_polygon(&flatten(camera, last, P3::default()), paint::shade(color, light(camera, normal)));
    }
}

/// A shape without dents, with a margin all around. Corners may lie on each other.
fn grown(corners: &[Point; 4], margin: f64) -> Vec<Point> {
    let apart = |a: Point, b: Point| (a.x - b.x).abs() + (a.y - b.y).abs() > 1e-3;
    let points: Vec<Point> = (0..4).filter(|i| apart(corners[*i], corners[(i + 1) % 4])).map(|i| corners[i]).collect();
    let count = points.len();
    let along = |a: Point, b: Point| (b - a) * (1.0 / (b - a).length());
    (0..count)
        .map(|i| {
            let here = points[i];
            let (from, to) = (along(points[(i + count - 1) % count], here), along(here, points[(i + 1) % count]));
            here + (from - to) * (margin / (from.x * to.y - from.y * to.x).abs().max(0.7))
        })
        .collect()
}

fn oval(center: Point, rx: f64, ry: f64) -> Rect {
    Rect::new(center.x - rx, center.y - ry, rx * 2.0, ry * 2.0)
}

/// A parallelogram given by three corners, with a margin all around.
fn strip(a: Point, b: Point, c: Point, margin: f64) -> [Point; 4] {
    let (mut u, mut v) = (b - a, c - b);
    let (length_u, length_v) = ((u.x * u.x + u.y * u.y).sqrt(), (v.x * v.x + v.y * v.y).sqrt());
    if length_u < 1e-6 || length_v < 1e-6 {
        return [a, b, c, a + v];
    }
    // The sharper the corners, the farther they move out. There is a limit, or a sliver would get long spikes.
    let reach = margin / ((u.x * v.y - u.y * v.x).abs() / (length_u * length_v)).max(0.2);
    u = u * (reach / length_u);
    v = v * (reach / length_v);
    [a - u - v, b + u - v, c + u + v, a + (c - b) - u + v]
}

// The light stays with the viewer, so the room is well lit from every side.
fn light(camera: Camera, normal: P3) -> f64 {
    -0.20 + 0.42 * camera.rotate(normal).dot(p3(-0.35, 0.25, 0.9).unit()).max(0.0)
}

/// The edge of a flat shape in the room.
#[derive(Clone, Debug)]
pub enum Outline {
    /// x, y, z, width, height, radius
    Upright([f64; 6]),
    /// x, y, z, width, depth, radius
    Flat([f64; 6]),
    Points(Box<[P3]>),
}

impl From<Vec<P3>> for Outline {
    fn from(points: Vec<P3>) -> Outline {
        Outline::Points(points.into())
    }
}

impl Outline {
    pub fn upright(x: f64, y: f64, z: f64, w: f64, h: f64, r: f64) -> Outline {
        Outline::Upright([x, y, z, w, h, r])
    }

    pub fn flat(x: f64, y: f64, z: f64, w: f64, d: f64, r: f64) -> Outline {
        Outline::Flat([x, y, z, w, d, r])
    }

    pub fn points(&self) -> Vec<P3> {
        match self {
            Outline::Upright([x, y, z, w, h, r]) => rounded(*w, *h, *r).map(|p| p3(x + p.x, *y, z + p.y)).collect(),
            Outline::Flat([x, y, z, w, d, r]) => rounded(*w, *d, *r).map(|p| p3(x + p.x, y + p.y, *z)).collect(),
            Outline::Points(points) => points.to_vec(),
        }
    }

    /// Rounds the corners of an outline that has only right angles.
    pub fn round(corners: &[Point], radius: impl Fn(usize) -> f64) -> Vec<Point> {
        let count = corners.len();
        let mut result = Vec::new();
        for (i, here) in corners.iter().copied().enumerate() {
            let (from, to) = (here - corners[(i + count - 1) % count], corners[(i + 1) % count] - here);
            let (before, after) = (from.x.abs() + from.y.abs(), to.x.abs() + to.y.abs());
            let r = radius(i).min(before.min(after) / 2.0);
            if r <= 0.0 {
                result.push(here);
                continue;
            }
            let (from, to) = (from * (1.0 / before) * r, to * (1.0 / after) * r);
            for step in 0..=7 {
                let angle = step as f64 * PI / 14.0;
                result.push(here - from + to + from * angle.sin() - to * angle.cos());
            }
        }
        result
    }
}

/// A rectangle from (0,0) to (w,h) with rounded corners.
fn rounded(w: f64, h: f64, r: f64) -> impl Iterator<Item = Point> {
    let r = r.min(w.min(h) / 2.0);
    let centers = [Point::new(w - r, h - r), Point::new(r, h - r), Point::new(r, r), Point::new(w - r, r)];
    // Nobody sees more on small parts, and every step has to be painted.
    let steps = if r <= 0.0 { 0 } else if r <= 4.0 { 3 } else if r <= 10.0 { 5 } else { 7 };
    (0..4).flat_map(move |corner| {
        (0..=steps).map(move |i| {
            let part = if steps > 0 { i as f64 / steps as f64 } else { 0.0 };
            let angle = (corner as f64 + part) * PI / 2.0;
            centers[corner] + Point::new(angle.cos() * r, angle.sin() * r)
        })
    })
}
