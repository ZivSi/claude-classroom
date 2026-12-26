//! Flat shapes that are drawn again and again.

use crate::raster::P;
use crate::{paint, path, Brush, Canvas, Geometry, Matrix, Pen, Point, Rect};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Instant;

/// In pixels. Larger ones are rare and have few shapes for their size.
const MAX_AREA: f64 = 1_000_000.0;
/// For making images, per picture of the room, in milliseconds. The rest has to wait, so that nothing stutters.
const TIME_PER_FRAME: f64 = 5.0;
/// In bytes, for all images together: one and a half times as much as the window has, within these limits.
const MAX_BYTES: (usize, usize) = (6 << 20, 24 << 20);
/// Fewer shapes than this are painted as quickly as an image.
const MIN_SHAPES: usize = 4;

/// Pixels with the alpha multiplied in. The empty ones at both ends of each row are left out.
pub(crate) struct Image {
    pub w: u32,
    pub h: u32,
    /// Where each row starts in `pixels`, in which column, and how many there are.
    pub rows: Box<[(u32, u16, u16)]>,
    pub pixels: Box<[u32]>,
    /// No two images have the same.
    pub number: u64,
}
impl Image {
    fn bytes(&self) -> usize {
        self.pixels.len() * 4 + self.rows.len() * 8
    }
}

struct Cached {
    image: Arc<Image>,
    scale: f64,
    left: f64,
    top: f64,
}
#[derive(Default)]
struct Cache {
    cached: RefCell<Option<Cached>>,
    used_in: Cell<u64>,
}

#[derive(Clone, Copy, Default)]
struct State {
    scale: f64,
    still: bool,
    time_left: f64,
    frame: u64,
    bytes: usize,
}

thread_local! {
    static STATE: Cell<State> = const { Cell::new(State { scale: 0.0, still: false, time_left: 0.0, frame: 0, bytes: 0 }) };
    /// All with an image.
    static PAINTED: RefCell<Vec<Weak<Cache>>> = const { RefCell::new(Vec::new()) };
}
fn change(change: impl FnOnce(&mut State)) {
    let mut state = STATE.get();
    change(&mut state);
    STATE.set(state);
}

/// Lets go of all images that were last used so many frames ago.
fn clean(frames: u64) {
    let now = STATE.get().frame;
    let mut bytes = 0;
    PAINTED.with_borrow_mut(|all| {
        all.retain(|p| {
            let Some(p) = p.upgrade() else { return false };
            let mut cached = p.cached.borrow_mut();
            if now - p.used_in.get() >= frames {
                *cached = None;
            }
            bytes += cached.as_ref().map_or(0, |c| c.image.bytes());
            cached.is_some()
        });
        if all.is_empty() {
            *all = Vec::new();
        }
    });
    change(|s| s.bytes = bytes);
}

struct Item {
    /// Where its points begin. They end where those of the next one begin.
    start: u32,
    bounds: [f32; 4],
    fill: Brush,
    pen: Option<Box<Pen>>,
}

/// Shapes that belong together. Once it is drawn twice at the same size, it is painted into an image of exactly that size, and from
/// then on only that is copied. All images together stay below a limit, and unused ones go. Shapes can also be added through `&self`.
#[derive(Default)]
pub struct Picture {
    items: RefCell<Vec<Item>>,
    points: RefCell<Vec<P>>,
    cache: Rc<Cache>,
    last_scale: Cell<f64>,
    too_large_at: Cell<f64>,
}

impl Picture {
    pub fn new() -> Self {
        Self::default()
    }

    /// Before the room is drawn: pixels of the screen per unit, and whether neither the scale nor the angle changes. Outside of
    /// `begin` and `end`, pictures are drawn without images.
    pub fn begin(scale: f64, still: bool) {
        change(|s| (s.scale, s.still, s.time_left, s.frame) = (scale, still, TIME_PER_FRAME, s.frame + 1));
    }
    pub fn end() {
        change(|s| (s.scale, s.still) = (0.0, false));
        if STATE.get().frame.is_multiple_of(64) {
            clean(200); // About ten seconds
        }
    }
    /// As given to `begin`, or 0.
    pub fn scale() -> f64 {
        STATE.get().scale
    }
    pub fn is_still() -> bool {
        STATE.get().still
    }

    pub fn add(&self, shape: &Geometry, fill: impl Into<Brush>, pen: Option<Pen>) {
        self.push(&shape.0, fill.into(), pen);
    }
    /// The same as `add` with these shapes, but without making a `Geometry`. Good for models that turn.
    pub fn add_polygon(&self, points: &[Point], fill: impl Into<Brush>) {
        let start = self.points.borrow().len();
        path::push_polygon(&mut self.points.borrow_mut(), points);
        self.item(start, fill.into(), None);
    }
    pub fn add_ellipse(&self, bounds: Rect, fill: impl Into<Brush>) {
        self.push(&path::ellipse(bounds), fill.into(), None);
    }
    pub fn add_line(&self, a: Point, b: Point, pen: Pen) {
        self.push(&path::line(a, b), Brush::None, Some(pen));
    }
    fn push(&self, shape: &[P], fill: Brush, pen: Option<Pen>) {
        let start = self.points.borrow().len();
        self.points.borrow_mut().extend_from_slice(shape);
        self.item(start, fill, pen);
    }
    fn item(&self, start: usize, fill: Brush, pen: Option<Pen>) {
        let mut points = self.points.borrow_mut();
        if !fill.is_visible() && pen.is_none_or(|p| p.color.a == 0) {
            return points.truncate(start);
        }
        let b = path::bounds(&points[start..]);
        let bounds = [b.x, b.y, b.w, b.h].map(|v| v as f32);
        self.items.borrow_mut().push(Item { start: start as u32, bounds, fill, pen: pen.map(Box::new) });
        self.forget();
    }
    /// With the pens.
    pub fn bounds(&self) -> Rect {
        self.items.borrow().iter().fold(Rect::default(), |all, i| all.union(rect(i.bounds).inflate(i.pen.as_ref().map_or(0.0, |p| p.width))))
    }

    pub fn draw(&self, c: &mut Canvas) {
        if self.items.borrow().is_empty() {
            return;
        }
        if self.items.borrow().capacity() > self.items.borrow().len() {
            self.items.borrow_mut().shrink_to_fit();
            self.points.borrow_mut().shrink_to_fit();
        }
        let items = self.items.borrow();
        let state = STATE.get();
        if state.scale > 0.0 && items.len() >= MIN_SHAPES {
            if let Some(scale) = c.transform().plain_scale() {
                // An image only pays off if the next pictures can use it too, which they cannot in a turning room.
                let pays_off = state.still && scale == self.last_scale.replace(scale) && self.too_large_at.get() != scale;
                let known = self.cache.cached.borrow().as_ref().is_some_and(|i| i.scale == scale);
                if known || (pays_off && state.time_left > 0.0 && c.shows(self.bounds()) && self.paint(scale, c.pixels * 6)) {
                    self.cache.used_in.set(state.frame);
                    if let Some(i) = &*self.cache.cached.borrow() {
                        let m = c.transform();
                        c.push_image(&i.image, m.dx + i.left, m.dy + i.top);
                    }
                    return;
                }
            }
        }
        self.draw_shapes(c, &items);
    }

    fn draw_shapes(&self, c: &mut Canvas, items: &[Item]) {
        let points = self.points.borrow();
        for (n, i) in items.iter().enumerate() {
            let end = items.get(n + 1).map_or(points.len(), |next| next.start as usize);
            c.shape(&i.fill, i.pen.as_deref().copied(), &points[i.start as usize..end], rect(i.bounds));
        }
    }

    /// Lets go of all images, and of all letters and layouts that are kept for the next frame. For a window that is not seen.
    pub fn forget_all() {
        clean(0);
        crate::text::forget();
    }
    /// Lets go of the image, not of the shapes.
    fn forget(&self) {
        if let Some(old) = self.cache.cached.take() {
            change(|s| s.bytes = s.bytes.saturating_sub(old.image.bytes()));
        }
    }

    fn paint(&self, scale: f64, limit: usize) -> bool {
        let limit = limit.clamp(MAX_BYTES.0, MAX_BYTES.1);
        let start = Instant::now();
        self.forget();
        let all = self.bounds();
        // Whole pixels, so that nothing gets blurred.
        let (left, top) = ((all.x * scale).floor() - 1.0, (all.y * scale).floor() - 1.0);
        let (w, h) = ((all.right() * scale).ceil() + 1.0 - left, (all.bottom() * scale).ceil() + 1.0 - top);
        self.too_large_at.set(scale);
        if !(w * h <= MAX_AREA && w < 16000.0 && h < 16000.0) {
            return false;
        }
        let mut canvas = Canvas::default();
        canvas.start(w as i32, h as i32, Matrix::scale(scale, scale) * Matrix::translate(-left, -top));
        self.draw_shapes(&mut canvas, &self.items.borrow());
        let image = paint::image(&canvas.frame, w as usize, h as usize);
        if STATE.get().bytes + image.bytes() > limit {
            clean(2);
            if STATE.get().bytes + image.bytes() > limit {
                return false;
            }
        }
        self.too_large_at.set(0.0);
        let taken = start.elapsed().as_secs_f64() * 1000.0;
        change(|s| (s.bytes, s.time_left) = (s.bytes + image.bytes(), s.time_left - taken));
        self.cache.cached.replace(Some(Cached { image: Arc::new(image), scale, left, top }));
        PAINTED.with_borrow_mut(|all| {
            if !all.iter().any(|p| p.as_ptr() == Rc::as_ptr(&self.cache)) {
                all.push(Rc::downgrade(&self.cache));
            }
        });
        true
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // The memory of the thread may already be gone at the end of the program.
        if let Some(old) = self.cache.cached.take() {
            let _ = STATE.try_with(|state| state.set(State { bytes: state.get().bytes.saturating_sub(old.image.bytes()), ..state.get() }));
        }
    }
}

fn rect(b: [f32; 4]) -> Rect {
    let [x, y, w, h] = b.map(|v| v as f64);
    Rect::new(x, y, w, h)
}
