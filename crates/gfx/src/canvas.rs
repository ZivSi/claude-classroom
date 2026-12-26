//! What is drawn in one frame.

use crate::picture::Image;
use crate::raster::P;
use crate::text::Mask;
use crate::{path, Brush, Color, Geometry, Gradient, Matrix, Pen, Point, Rect, Text};
use std::sync::Arc;

/// In whole pixels: left, top, right, bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Area {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}
impl Area {
    pub fn and(self, o: Area) -> Area {
        Area { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) }
    }
    pub fn is_empty(self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }
    pub fn contains(self, o: Area) -> bool {
        self.x0 <= o.x0 && self.y0 <= o.y0 && self.x1 >= o.x1 && self.y1 >= o.y1
    }
    /// All pixels that are touched. Numbers that are too large are cut off, and nothing comes from what is not a number.
    fn around(x0: f64, y0: f64, x1: f64, y1: f64) -> Area {
        Area { x0: x0.floor() as i32, y0: y0.floor() as i32, x1: x1.ceil() as i32, y1: y1.ceil() as i32 }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    /// Points of an outline
    Path,
    /// The same, of text
    TextPath,
    /// Two points: an upright rectangle
    Rect,
    /// Letters
    Glyphs,
    Image,
    Shadow,
}

#[derive(Clone, Copy)]
pub(crate) struct Op {
    pub area: Area,
    pub kind: Kind,
    /// Which points, letters, or which one image or shadow
    pub start: u32,
    pub end: u32,
    /// Premultiplied, with the opacity in it
    pub color: u32,
    /// Counted from 1, or 0 for the plain colour. For letters and other text, `text::contrast` instead.
    pub gradient: u32,
}

/// Where in the colour table a pixel is: `x * a + y * b + c`, and for a radial one the distance from there with a second such number.
pub(crate) struct Shade {
    pub table: Arc<[u32; 256]>,
    pub u: [f32; 3],
    pub v: Option<[f32; 3]>,
    pub opacity: u32,
}

pub(crate) struct Glyph {
    pub mask: Arc<Mask>,
    pub x: i32,
    pub y: i32,
}

pub(crate) struct Placed {
    pub image: Arc<Image>,
    pub x: i32,
    pub y: i32,
    /// The rest of the place, in 256ths of a pixel
    pub right: u32,
    pub down: u32,
    pub opacity: u32,
}

pub(crate) struct Shadow {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub radius: f32,
    pub sigma: f32,
}

/// Everything drawn in one frame.
#[derive(Default)]
pub(crate) struct Frame {
    pub ops: Vec<Op>,
    pub points: Vec<P>,
    pub shades: Vec<Shade>,
    pub glyphs: Vec<Glyph>,
    pub images: Vec<Placed>,
    pub shadows: Vec<Shadow>,
    /// What hides everything below, and from which operation on.
    pub covers: Vec<(u32, Area)>,
}

impl Frame {
    fn clear(&mut self) {
        /// Gives memory back after an unusually full frame.
        fn empty<T>(list: &mut Vec<T>) {
            let used = list.len();
            list.clear();
            if list.capacity() > 1024 && list.capacity() / 4 > used {
                list.shrink_to(used * 2);
            }
        }
        empty(&mut self.ops);
        empty(&mut self.points);
        empty(&mut self.shades);
        empty(&mut self.glyphs);
        empty(&mut self.images);
        empty(&mut self.shadows);
        empty(&mut self.covers);
    }
    /// The gradient of an operation that is not text, if it has one.
    pub fn shade(&self, op: &Op) -> Option<&Shade> {
        self.shades.get((op.gradient as usize).wrapping_sub(1))
    }
}

/// Records what is drawn. Everything takes place on the thread of the window. Coordinates are in units, not in pixels.
pub struct Canvas {
    pub(crate) frame: Frame,
    m: Matrix,
    opacity: f64,
    clip: Area,
    /// Of the whole window.
    pub(crate) pixels: usize,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas { frame: Frame::default(), m: Matrix::IDENTITY, opacity: 1.0, clip: Area::default(), pixels: 0 }
    }
}

impl Canvas {
    pub(crate) fn start(&mut self, width: i32, height: i32, m: Matrix) {
        self.frame.clear();
        (self.m, self.opacity) = (m, 1.0);
        self.clip = Area { x0: 0, y0: 0, x1: width, y1: height };
        self.pixels = width.max(0) as usize * height.max(0) as usize;
    }

    /// From here to the pixels, with the scale of the screen in it.
    pub fn transform(&self) -> Matrix {
        self.m
    }
    /// What can be seen at most, in the coordinates that are valid here. To leave out what is outside anyway.
    pub fn visible(&self) -> Rect {
        let c = self.clip;
        let area = Rect::new(c.x0 as f64, c.y0 as f64, (c.x1 - c.x0).max(0) as f64, (c.y1 - c.y0).max(0) as f64);
        self.m.invert().map_or(Rect::default(), |back| area.transform(back))
    }
    pub fn with_transform<R>(&mut self, m: Matrix, draw: impl FnOnce(&mut Canvas) -> R) -> R {
        let before = self.m;
        self.m = m * before;
        let result = draw(self);
        self.m = before;
        result
    }
    /// Makes each shape inside more transparent.
    pub fn with_opacity<R>(&mut self, opacity: f64, draw: impl FnOnce(&mut Canvas) -> R) -> R {
        let before = self.opacity;
        self.opacity *= opacity.max(0.0).min(1.0); // What is not a number becomes 0
        let result = draw(self);
        self.opacity = before;
        result
    }
    /// The edges are rounded to whole pixels. In a turned view it is the upright rectangle around the turned one.
    pub fn with_clip<R>(&mut self, rect: Rect, draw: impl FnOnce(&mut Canvas) -> R) -> R {
        let r = rect.transform(self.m);
        let area = Area { x0: r.x.round() as i32, y0: r.y.round() as i32, x1: r.right().round() as i32, y1: r.bottom().round() as i32 };
        let before = self.clip;
        self.clip = before.and(area);
        let result = draw(self);
        self.clip = before;
        result
    }

    pub fn fill_rect(&mut self, brush: impl Into<Brush>, rect: Rect) {
        self.shape(&brush.into(), None, &path::rounded(rect, 0.0, 0.0), rect);
    }
    pub fn rect(&mut self, brush: impl Into<Brush>, pen: Option<Pen>, rect: Rect, rx: f64, ry: f64) {
        self.shape(&brush.into(), pen, &path::rounded(rect, rx, ry), rect);
    }
    pub fn ellipse(&mut self, brush: impl Into<Brush>, pen: Option<Pen>, center: Point, rx: f64, ry: f64) {
        let area = Rect::new(center.x - rx, center.y - ry, rx * 2.0, ry * 2.0);
        self.shape(&brush.into(), pen, &path::ellipse(area), area);
    }
    pub fn line(&mut self, pen: Pen, a: Point, b: Point) {
        self.shape(&Brush::None, Some(pen), &path::line(a, b), Rect::from_points(a, b));
    }
    pub fn geometry(&mut self, brush: impl Into<Brush>, pen: Option<Pen>, shape: &Geometry) {
        self.shape(&brush.into(), pen, &shape.0, shape.bounds());
    }
    /// A polygon that is only needed once.
    pub fn polygon(&mut self, brush: impl Into<Brush>, pen: Option<Pen>, points: &[Point]) {
        let mut shape = Vec::with_capacity(points.len() + 2);
        path::push_polygon(&mut shape, points);
        self.shape(&brush.into(), pen, &shape, path::bounds(&shape));
    }
    /// The point is the top left corner.
    pub fn text(&mut self, text: &Text, at: Point) {
        text.draw(self, at);
    }

    /// Behind a rounded rectangle, `dy` below it. It fades out over about `blur` units.
    pub fn shadow(&mut self, rect: Rect, radius: f64, blur: f64, dy: f64, color: Color) {
        let r = rect.translate(Point::new(0.0, dy)).transform(self.m);
        let scale = self.m.mean_scale();
        let sigma = if blur > 0.0 { (0.288675 * blur + 0.5) * scale } else { 0.01 };
        let (radius, reach) = ((radius * scale).max(0.0).min(r.w.min(r.h) / 2.0), sigma * 3.0);
        let area = Area::around(r.x - reach, r.y - reach, r.right() + reach, r.bottom() + reach);
        if !(r.x + r.y + r.w + r.h + radius + sigma).is_finite() || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let at = self.frame.shadows.len() as u32;
        if self.push(Kind::Shadow, area, at, at + 1, color.premultiplied(self.opacity as f32), 0) {
            let [x0, y0, x1, y1] = [r.x, r.y, r.right(), r.bottom()].map(|v| v as f32);
            self.frame.shadows.push(Shadow { x0, y0, x1, y1, radius: radius as f32, sigma: sigma as f32 });
        }
    }

    pub(crate) fn opacity(&self) -> f64 {
        self.opacity
    }
    /// Whether anything of it can be seen.
    pub(crate) fn shows(&self, bounds: Rect) -> bool {
        let r = bounds.transform(self.m);
        self.opacity > 0.001 && !Area::around(r.x - 1.0, r.y - 1.0, r.right() + 1.0, r.bottom() + 1.0).and(self.clip).is_empty()
    }

    /// False if nothing of it can be seen.
    fn push(&mut self, kind: Kind, area: Area, start: u32, end: u32, color: u32, gradient: u32) -> bool {
        let area = area.and(self.clip);
        if area.is_empty() || (color == 0 && (gradient == 0 || matches!(kind, Kind::Glyphs | Kind::TextPath))) {
            return false;
        }
        self.frame.ops.push(Op { area, kind, start, end, color, gradient });
        true
    }

    /// Draws a shape with these bounds, which do not contain the pen.
    pub(crate) fn shape(&mut self, brush: &Brush, pen: Option<Pen>, shape: &[P], bounds: Rect) {
        if !self.m.is_finite() || !(bounds.x + bounds.y + bounds.w + bounds.h).is_finite() {
            return;
        }
        let pen = pen.filter(|pen| pen.color.a > 0 && pen.width > 0.0 && pen.width.is_finite());
        // Not for the pen: a sharp corner can reach far out.
        if !self.shows(bounds.inflate(pen.map_or(0.0, |pen| pen.width * if pen.round_join || shape.len() < 5 { 1.0 } else { 5.0 }))) {
            return;
        }
        let scale = self.m.mean_scale().max(0.01);
        if brush.is_visible() {
            self.fill(brush, shape, bounds, scale);
        }
        if let Some(pen) = pen {
            let start = self.frame.points.len();
            path::stroke(shape, &pen, &self.m, scale, &mut self.frame.points);
            self.push_points(Kind::Path, start, pen.color.premultiplied(self.opacity as f32), 0);
        }
    }

    fn fill(&mut self, brush: &Brush, shape: &[P], bounds: Rect, scale: f64) {
        let (color, gradient) = match brush {
            Brush::None => return,
            Brush::Solid(c) => (c.premultiplied(self.opacity as f32), 0),
            Brush::Linear(g) => (0, self.shade(g, bounds, false)),
            Brush::Radial(g) => (0, self.shade(g, bounds, true)),
        };
        let start = self.frame.points.len();
        let box_ = path::radius(shape);
        let upright = self.m.m12 == 0.0 && self.m.m21 == 0.0;
        if let (Some(radius), true) = (box_, upright) {
            let r = bounds.transform(self.m);
            if color >> 24 == 255 {
                // The inner part of an opaque one. The arc comes as near to the corner as this.
                let inset = radius * self.m.m11.abs().max(self.m.m22.abs()) * 0.3;
                let inner = Area {
                    x0: (r.x + inset).ceil() as i32,
                    y0: (r.y + inset).ceil() as i32,
                    x1: (r.right() - inset).floor() as i32,
                    y1: (r.bottom() - inset).floor() as i32,
                }
                .and(self.clip);
                if inner.x1.saturating_sub(inner.x0) >= 64 && inner.y1.saturating_sub(inner.y0) >= 64 {
                    self.frame.covers.push((self.frame.ops.len() as u32, inner));
                }
            }
            if radius == 0.0 {
                self.frame.points.extend([[r.x as f32, r.y as f32], [r.right() as f32, r.bottom() as f32]]);
                if !self.push(Kind::Rect, Area::around(r.x, r.y, r.right(), r.bottom()), start as u32, start as u32 + 2, color, gradient) {
                    self.frame.points.truncate(start);
                }
                return;
            }
        }
        path::fill(shape, &self.m, scale, &mut self.frame.points);
        self.push_points(Kind::Path, start, color, gradient);
    }

    /// Makes an operation of all points from `start` on.
    pub(crate) fn push_points(&mut self, kind: Kind, start: usize, color: u32, gradient: u32) {
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in &self.frame.points[start..] {
            // Ends of figures are not numbers, and so never smaller or larger.
            if p[0] < low[0] {
                low[0] = p[0];
            }
            if p[0] > high[0] {
                high[0] = p[0];
            }
            if !p[0].is_nan() {
                low[1] = low[1].min(p[1]);
                high[1] = high[1].max(p[1]);
            }
        }
        let area = Area::around(low[0] as f64, low[1] as f64, high[0] as f64, high[1] as f64);
        let end = self.frame.points.len();
        if low[0] > high[0] || end >= u32::MAX as usize || !self.push(kind, area, start as u32, end as u32, color, gradient) {
            self.frame.points.truncate(start);
        }
    }

    fn shade(&mut self, g: &Gradient, bounds: Rect, radial: bool) -> u32 {
        // From the shape's own square, from 0 to 1, to the pixels
        let place = Matrix::scale(bounds.w.max(1e-6), bounds.h.max(1e-6)) * Matrix::translate(bounds.x, bounds.y) * self.m;
        let opacity = (self.opacity * 255.0 + 0.5) as u32;
        let number = |a: f64, b: f64, c: f64| [a, b, c + (a + b) / 2.0].map(|v| v as f32); // In the middle of a pixel
        let steps = 255.0;
        let shade = if radial {
            let to = Matrix::scale(g.to.x.max(1e-6), g.to.y.max(1e-6)) * Matrix::translate(g.from.x, g.from.y) * place;
            to.invert().map(|b| (number(b.m11 * steps, b.m21 * steps, b.dx * steps), Some(number(b.m12 * steps, b.m22 * steps, b.dy * steps))))
        } else {
            // The line is made first and then the transform, so the colours stand across the line in the shape's own units.
            let own = |p: Point| Point::new(bounds.x + p.x * bounds.w, bounds.y + p.y * bounds.h);
            let (from, along) = (own(g.from), own(g.to) - own(g.from));
            let d = along / (along.x * along.x + along.y * along.y).max(1e-9);
            self.m.invert().map(|b| {
                let at = |p: Point| (p.x * d.x + p.y * d.y) * steps;
                (number(at(Point::new(b.m11, b.m12)), at(Point::new(b.m21, b.m22)), at(Point::new(b.dx, b.dy) - from)), None)
            })
        };
        let Some((u, v)) = shade else { return 0 };
        self.frame.shades.push(Shade { table: g.table.clone(), u, v, opacity });
        self.frame.shades.len() as u32
    }

    pub(crate) fn push_glyphs(&mut self, start: usize, color: u32, contrast: u32) {
        let mut area = Area { x0: i32::MAX, y0: i32::MAX, x1: i32::MIN, y1: i32::MIN };
        for g in &self.frame.glyphs[start..] {
            area.x0 = area.x0.min(g.x);
            area.y0 = area.y0.min(g.y);
            area.x1 = area.x1.max(g.x + g.mask.w as i32);
            area.y1 = area.y1.max(g.y + g.mask.h as i32);
        }
        let end = self.frame.glyphs.len() as u32;
        if start as u32 == end || !self.push(Kind::Glyphs, area, start as u32, end, color, contrast) {
            self.frame.glyphs.truncate(start);
        }
    }

    pub(crate) fn push_image(&mut self, image: &Arc<Image>, x: f64, y: f64) {
        // In eighths of a pixel: nobody sees more, and a slow movement does not paint everything anew each time.
        let (x, y) = ((x * 8.0).round() / 8.0, (y * 8.0).round() / 8.0);
        let rest = |v: f64| ((v - v.floor()) * 256.0) as u32;
        let placed = Placed {
            image: image.clone(),
            x: x.floor() as i32,
            y: y.floor() as i32,
            right: rest(x),
            down: rest(y),
            opacity: (self.opacity * 255.0 + 0.5) as u32,
        };
        let area = Area::around(x, y, x + image.w as f64, y + image.h as f64);
        let at = self.frame.images.len() as u32;
        if placed.opacity > 0 && self.push(Kind::Image, area, at, at + 1, u32::MAX, 0) {
            self.frame.images.push(placed);
        }
    }
}
