//! Points, rectangles, transforms, colours, brushes and pens.

use std::ops::{Add, AddAssign, Div, Mul, Sub, SubAssign};
use std::rc::Rc;
use std::sync::Arc;

/// Like `clamp`, but it never panics. For limits that are not constants: the message of that panic writes numbers with a fraction, and
/// the code for this makes the page 10 KB larger.
#[inline(always)]
pub fn between<T: PartialOrd>(value: T, low: T, high: T) -> T {
    if value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
    pub fn distance(self, other: Point) -> f64 {
        (self - other).length()
    }
    pub fn length(self) -> f64 {
        // `hypot` is for numbers far larger than any here: more code, and slower.
        (self.x * self.x + self.y * self.y).sqrt()
    }
}
impl Add for Point {
    type Output = Point;
    fn add(self, o: Point) -> Point {
        Point::new(self.x + o.x, self.y + o.y)
    }
}
impl Sub for Point {
    type Output = Point;
    fn sub(self, o: Point) -> Point {
        Point::new(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f64> for Point {
    type Output = Point;
    fn mul(self, k: f64) -> Point {
        Point::new(self.x * k, self.y * k)
    }
}
impl Div<f64> for Point {
    type Output = Point;
    fn div(self, k: f64) -> Point {
        Point::new(self.x / k, self.y / k)
    }
}
impl AddAssign for Point {
    fn add_assign(&mut self, o: Point) {
        *self = *self + o;
    }
}
impl SubAssign for Point {
    fn sub_assign(&mut self, o: Point) {
        *self = *self - o;
    }
}
impl From<(f64, f64)> for Point {
    fn from((x, y): (f64, f64)) -> Point {
        Point::new(x, y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}
impl Size {
    pub const fn new(w: f64, h: f64) -> Self {
        Size { w, h }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Rect { x, y, w, h }
    }
    pub fn from_points(a: Point, b: Point) -> Self {
        Rect::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
    }
    pub const fn from_size(size: Size) -> Self {
        Rect::new(0.0, 0.0, size.w, size.h)
    }
    pub const fn left(&self) -> f64 {
        self.x
    }
    pub const fn top(&self) -> f64 {
        self.y
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub const fn size(&self) -> Size {
        Size::new(self.w, self.h)
    }
    pub fn center(&self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub const fn top_left(&self) -> Point {
        Point::new(self.x, self.y)
    }
    pub fn top_right(&self) -> Point {
        Point::new(self.right(), self.y)
    }
    pub fn bottom_left(&self) -> Point {
        Point::new(self.x, self.bottom())
    }
    pub fn bottom_right(&self) -> Point {
        Point::new(self.right(), self.bottom())
    }
    /// With all edges.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }
    pub fn translate(&self, by: Point) -> Rect {
        Rect::new(self.x + by.x, self.y + by.y, self.w, self.h)
    }
    pub fn inflate(&self, by: f64) -> Rect {
        self.inflate_xy(by, by)
    }
    pub fn inflate_xy(&self, x: f64, y: f64) -> Rect {
        Rect::new(self.x - x, self.y - y, self.w + x * 2.0, self.h + y * 2.0)
    }
    /// Never smaller than nothing.
    pub fn deflate(&self, by: f64) -> Rect {
        self.deflate_sides(by, by, by, by)
    }
    pub fn deflate_sides(&self, left: f64, top: f64, right: f64, bottom: f64) -> Rect {
        Rect::new(self.x + left, self.y + top, (self.w - left - right).max(0.0), (self.h - top - bottom).max(0.0))
    }
    /// An empty one does not count.
    pub fn union(&self, o: Rect) -> Rect {
        if self.w == 0.0 && self.h == 0.0 {
            return o;
        }
        if o.w == 0.0 && o.h == 0.0 {
            return *self;
        }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn intersects(&self, o: Rect) -> bool {
        o.x < self.right() && self.x < o.right() && o.y < self.bottom() && self.y < o.bottom()
    }
    /// The upright rectangle around the transformed one.
    pub fn transform(&self, m: Matrix) -> Rect {
        let [a, b, c, d] = [self.top_left(), self.top_right(), self.bottom_right(), self.bottom_left()].map(|p| m.apply(p));
        let (x, y) = (a.x.min(b.x).min(c.x.min(d.x)), a.y.min(b.y).min(c.y.min(d.y)));
        Rect::new(x, y, a.x.max(b.x).max(c.x.max(d.x)) - x, a.y.max(b.y).max(c.y.max(d.y)) - y)
    }
}

/// In whole pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// `a * b` applies `a` first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub m11: f64,
    pub m12: f64,
    pub m21: f64,
    pub m22: f64,
    pub dx: f64,
    pub dy: f64,
}

impl Matrix {
    pub const IDENTITY: Matrix = Matrix::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    pub const fn new(m11: f64, m12: f64, m21: f64, m22: f64, dx: f64, dy: f64) -> Self {
        Matrix { m11, m12, m21, m22, dx, dy }
    }
    pub const fn scale(x: f64, y: f64) -> Self {
        Matrix::new(x, 0.0, 0.0, y, 0.0, 0.0)
    }
    pub const fn translate(x: f64, y: f64) -> Self {
        Matrix::new(1.0, 0.0, 0.0, 1.0, x, y)
    }
    /// In radians, clockwise on the screen.
    pub fn rotate(angle: f64) -> Self {
        let (sin, cos) = angle.sin_cos();
        Matrix::new(cos, sin, -sin, cos, 0.0, 0.0)
    }
    pub fn apply(&self, p: Point) -> Point {
        Point::new(p.x * self.m11 + p.y * self.m21 + self.dx, p.x * self.m12 + p.y * self.m22 + self.dy)
    }
    fn determinant(&self) -> f64 {
        self.m11 * self.m22 - self.m12 * self.m21
    }
    pub fn invert(&self) -> Option<Matrix> {
        let d = self.determinant();
        if !d.is_normal() {
            return None;
        }
        let m = Matrix::new(
            self.m22 / d,
            -self.m12 / d,
            -self.m21 / d,
            self.m11 / d,
            (self.m21 * self.dy - self.m22 * self.dx) / d,
            (self.m12 * self.dx - self.m11 * self.dy) / d,
        );
        m.is_finite().then_some(m)
    }
    pub(crate) fn is_finite(&self) -> bool {
        (self.m11 + self.m12 + self.m21 + self.m22 + self.dx + self.dy).is_finite()
    }
    /// How much larger things get, on average.
    pub(crate) fn mean_scale(&self) -> f64 {
        self.determinant().abs().sqrt()
    }
    /// The factor, if it only moves and scales equally in both directions.
    pub(crate) fn plain_scale(&self) -> Option<f64> {
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * self.m11.abs();
        (self.m11 > 0.0 && near(self.m11, self.m22) && near(self.m12, 0.0) && near(self.m21, 0.0)).then_some(self.m11)
    }
}
impl Mul for Matrix {
    type Output = Matrix;
    fn mul(self, b: Matrix) -> Matrix {
        Matrix::new(
            self.m11 * b.m11 + self.m12 * b.m21,
            self.m11 * b.m12 + self.m12 * b.m22,
            self.m21 * b.m11 + self.m22 * b.m21,
            self.m21 * b.m12 + self.m22 * b.m22,
            self.dx * b.m11 + self.dy * b.m21 + b.dx,
            self.dx * b.m12 + self.dy * b.m22 + b.dy,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
    pub a: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const WHITE: Color = Color::rgb(255, 255, 255);
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    pub const TRANSPARENT: Color = Color::argb(0, 255, 255, 255);

    pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> Self {
        Color { a, r, g, b }
    }
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color { a: 255, r, g, b }
    }
    pub const fn with_alpha(self, a: u8) -> Self {
        Color { a, ..self }
    }
    /// "#AARRGGBB" or "#RRGGBB". Anything else is black, so nothing from outside can make this fail.
    pub const fn hex(text: &str) -> Self {
        match Color::parse(text) {
            Some(c) => c,
            None => Color::BLACK,
        }
    }
    const fn parse(text: &str) -> Option<Self> {
        let t = text.as_bytes();
        if (t.len() != 7 && t.len() != 9) || t[0] != b'#' {
            return None;
        }
        let (mut value, mut i) = (0u32, 1);
        while i < t.len() {
            let digit = match t[i] {
                c @ b'0'..=b'9' => c - b'0',
                c @ b'a'..=b'f' => c - b'a' + 10,
                c @ b'A'..=b'F' => c - b'A' + 10,
                _ => return None,
            };
            value = value << 4 | digit as u32;
            i += 1;
        }
        if t.len() == 7 {
            value |= 0xFF00_0000;
        }
        Some(Color::argb((value >> 24) as u8, (value >> 16) as u8, (value >> 8) as u8, value as u8))
    }
    /// The alpha is multiplied in, as 0xAARRGGBB.
    pub(crate) fn premultiplied(self, opacity: f32) -> u32 {
        let a = self.a as f32 * opacity;
        let part = |c: u8| (c as f32 * a / 255.0 + 0.5) as u32;
        ((a + 0.5) as u32) << 24 | part(self.r) << 16 | part(self.g) << 8 | part(self.b)
    }
}

/// Colours along a line or around a spot. Places are relative to the bounds of the shape, from 0 to 1.
#[derive(Debug)]
pub struct Gradient {
    pub(crate) from: Point,
    /// The end of the line, or the radii.
    pub(crate) to: Point,
    pub(crate) table: Arc<[u32; 256]>,
}

#[derive(Clone, Debug, Default)]
pub enum Brush {
    #[default]
    None,
    Solid(Color),
    Linear(Rc<Gradient>),
    Radial(Rc<Gradient>),
}

impl Brush {
    /// Keep the result: it has a table with all its colours.
    pub fn linear(stops: &[(f64, Color)], from: Point, to: Point) -> Brush {
        Brush::Linear(Rc::new(Gradient { from, to, table: table(stops) }))
    }
    /// From the middle of the bounds to their edges.
    pub fn radial(stops: &[(f64, Color)]) -> Brush {
        Brush::Radial(Rc::new(Gradient { from: Point::new(0.5, 0.5), to: Point::new(0.5, 0.5), table: table(stops) }))
    }
    pub(crate) fn is_visible(&self) -> bool {
        !matches!(self, Brush::None | Brush::Solid(Color { a: 0, .. }))
    }
}

fn table(stops: &[(f64, Color)]) -> Arc<[u32; 256]> {
    let mut table = [0; 256];
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return Arc::new(table) };
    for (i, entry) in table.iter_mut().enumerate() {
        let t = i as f64 / 255.0;
        *entry = match stops.iter().position(|s| s.0 >= t) {
            None => last.1.premultiplied(1.0),
            Some(0) => first.1.premultiplied(1.0),
            Some(n) => {
                let ((ta, a), (tb, b)) = (stops[n - 1], stops[n]);
                let k = ((t - ta) / (tb - ta)).clamp(0.0, 1.0);
                // Mixed before the alpha is multiplied in.
                let mix = |a: u8, b: u8| a as f64 + (b as f64 - a as f64) * k;
                let alpha = mix(a.a, b.a);
                let part = |a: u8, b: u8| (mix(a, b) * alpha / 255.0 + 0.5) as u32;
                ((alpha + 0.5) as u32) << 24 | part(a.r, b.r) << 16 | part(a.g, b.g) << 8 | part(a.b, b.b)
            }
        };
    }
    Arc::new(table)
}

impl From<Color> for Brush {
    fn from(c: Color) -> Brush {
        Brush::Solid(c)
    }
}
impl From<&Brush> for Brush {
    fn from(b: &Brush) -> Brush {
        b.clone()
    }
}

/// The caps are flat and the joins mitred, unless they are round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    pub color: Color,
    pub width: f64,
    pub round_cap: bool,
    pub round_join: bool,
}
impl Pen {
    pub const fn new(color: Color, width: f64) -> Self {
        Pen { color, width, round_cap: false, round_join: false }
    }
    pub const fn hex(color: &str, width: f64) -> Self {
        Pen::new(Color::hex(color), width)
    }
    pub const fn round_cap(self) -> Self {
        Pen { round_cap: true, ..self }
    }
    pub const fn round_join(self) -> Self {
        Pen { round_join: true, ..self }
    }
    /// Round caps and joins.
    pub const fn round(self) -> Self {
        self.round_cap().round_join()
    }
}
