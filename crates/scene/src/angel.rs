//! The warm light around whoever deserves the person's attention most: rays that turn slowly, small wings, sparkles and a halo.

use crate::paint;
use crate::walk::smooth;
use crate::night;
use classroom_core::Session;
use classroom_gfx::{Brush, Canvas, Color, Geometry, Matrix, PathBuilder, Pen, Point, Rect};
use std::cell::RefCell;
use std::f64::consts::{PI, TAU};

/// Seconds until it is there, and until it is gone.
const FADE: f64 = 0.4;
/// How much higher its bubble and its label are, to make room for the halo.
pub const LIFT: f64 = 15.0;
const MIDDLE: Point = Point::new(-4.0, -98.0);
const HALO: Point = Point::new(-4.0, -164.0);
const RAYS: usize = 16;
const REACH: f64 = 178.0;

struct Shapes {
    glow: Brush,
    rays: Geometry,
    /// Nothing in the middle, so that they never cross a face.
    ray: Brush,
    /// What is around somebody in the dark.
    ring: Brush,
    wing: Geometry,
    feathers: Brush,
    star: Geometry,
}

/// Where somebody with a light was drawn: how strong it is, and whether it has a halo.
type Lit = (Matrix, f64, bool);

thread_local! {
    /// Set before each picture: by session, how much of the light is there.
    static LEVELS: RefCell<Vec<(String, f64)>> = const { RefCell::new(Vec::new()) };
    static LIT: RefCell<Vec<Lit>> = const { RefCell::new(Vec::new()) };
    static SHAPES: Shapes = build();
}

/// Who has the light, and those from whom it goes away.
#[derive(Default)]
pub struct Angels(Vec<(String, f64)>);

impl Angels {
    /// Before each picture. `chosen`: who should have it.
    pub fn update(&mut self, chosen: Option<&str>, seconds: f64) {
        if let Some(key) = chosen.filter(|key| self.0.iter().all(|a| a.0 != *key)) {
            self.0.push((key.to_owned(), 0.0));
        }
        for (key, level) in &mut self.0 {
            let step = if Some(key.as_str()) == chosen { seconds } else { -seconds };
            *level = (*level + step / FADE).clamp(0.0, 1.0);
        }
        self.0.retain(|(key, level)| *level > 0.0 || Some(key.as_str()) == chosen);
        LEVELS.with_borrow_mut(|all| {
            all.clear();
            all.extend(self.0.iter().map(|(key, level)| (key.clone(), smooth(*level))));
        });
        LIT.with_borrow_mut(Vec::clear);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether a light comes or goes.
    pub fn is_changing(&self) -> bool {
        self.0.iter().any(|(_, level)| *level < 1.0) || self.0.len() > 1
    }
}

/// How much of its light is there, from 0 to 1. The light of an agent is around the session that leads it.
pub fn level(session: &Session) -> f64 {
    LEVELS.with_borrow(|all| {
        let is_it = |key: &str| session.key() == key || session.agents.iter().any(|a| a.id == key);
        all.iter().filter(|a| is_it(&a.0)).map(|a| a.1).fold(0.0, f64::max)
    })
}

/// Draws somebody with their light, if they have one. The origin is where their seat stands. `down`: how much lower than on a chair
/// they are. `halo`: not for a ghost, which has its own.
pub fn draw(c: &mut Canvas, session: &Session, time: f64, down: f64, halo: bool, somebody: impl FnOnce(&mut Canvas)) {
    let level = level(session);
    if level <= 0.0 {
        return somebody(c);
    }
    let lower = Matrix::translate(0.0, down);
    c.with_transform(lower, |c| {
        if night::level() > 0.0 {
            LIT.with_borrow_mut(|all| all.push((c.transform(), level, halo)));
        }
        c.with_opacity(level, |c| SHAPES.with(|s| draw_behind(c, s, time)));
    });
    somebody(c);
    if halo {
        c.with_transform(lower, |c| c.with_opacity(level, |c| draw_halo(c, time)));
    }
}

/// The darkness of the evening, with less of it around whoever has the light.
pub fn draw_dark(c: &mut Canvas, window: Rect) {
    let lit = LIT.with_borrow(|all| all.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)));
    // While the light goes from one to the next, neither has a bright spot when they change places here.
    let strength = lit.map_or(0.0, |l| l.1 * 2.0 - 1.0);
    let (Some((at, ..)), Some(back), true) = (lit, c.transform().invert(), strength > 0.0) else { return night::draw_dark(c, window) };
    let at = at * back;
    let (middle, reach) = (at.apply(MIDDLE), at.m11.hypot(at.m12) * 190.0);
    // On whole pixels, or there would be lines between the parts.
    let pixels = c.transform().m11;
    let on_pixel = |v: f64| (v * pixels).round() / pixels;
    let (x0, x1) = (on_pixel(middle.x - reach), on_pixel(middle.x + reach));
    let (y0, y1) = (on_pixel(middle.y - reach), on_pixel(middle.y + reach));
    let (light, soft) = (1.0 - 0.85 * strength, 1.0 - 0.6 * strength);
    c.with_clip(window, |c| {
        let hole = Brush::radial(&[(0.0, night::dark(light)), (0.42, night::dark(light)), (0.65, night::dark(soft)), (1.0, night::dark(1.0))]);
        c.fill_rect(hole, Rect::from_points(Point::new(x0, y0), Point::new(x1, y1)));
        let around = [
            ((window.x, window.y), (window.right(), y0)),
            ((window.x, y1), (window.right(), window.bottom())),
            ((window.x, y0), (x0, y1)),
            ((x1, y0), (window.right(), y1)),
        ];
        for (from, to) in around {
            if to.0 > from.0 && to.1 > from.1 {
                c.fill_rect(night::dark(1.0), Rect::from_points(from.into(), to.into()));
            }
        }
    });
}

/// Once more over the darkness of the evening.
pub fn draw_light(c: &mut Canvas, time: f64) {
    let Some(back) = c.transform().invert() else { return };
    for (at, level, halo) in LIT.take() {
        c.with_transform(at * back, |c| {
            c.with_opacity(level * night::level(), |c| {
                SHAPES.with(|s| {
                    c.ellipse(&s.ring, None, MIDDLE, 165.0, 165.0);
                    c.with_opacity(0.4, |c| draw_rays(c, s, time));
                    draw_sparkles(c, s, time);
                });
                if halo {
                    draw_halo(c, time);
                }
            })
        });
    }
}

fn draw_behind(c: &mut Canvas, s: &Shapes, time: f64) {
    c.ellipse(&s.glow, None, MIDDLE, 142.0, 142.0);
    draw_rays(c, s, time);
    for side in [-1.0, 1.0] {
        let beat = (time * 1.7).sin() * 0.05;
        c.with_transform(Matrix::rotate(beat) * Matrix::scale(side * 0.88, 0.88) * Matrix::translate(MIDDLE.x, -72.0), |c| {
            c.geometry(&s.feathers, Some(paint::pen(Color::hex("#90F0BC4A"), 1.4)), &s.wing);
        });
    }
    draw_sparkles(c, s, time);
}

fn draw_rays(c: &mut Canvas, s: &Shapes, time: f64) {
    // Ten times a second is enough for something so slow, and the pictures in between cost less.
    let angle = (time * 10.0).floor() * 0.006 % TAU;
    c.with_transform(Matrix::rotate(angle) * Matrix::translate(MIDDLE.x, MIDDLE.y), |c| c.geometry(&s.ray, None, &s.rays));
}

/// They rise beside the body, never in front of it.
fn draw_sparkles(c: &mut Canvas, s: &Shapes, time: f64) {
    for i in 0..6 {
        let n = i as f64;
        let way = (time / 5.0 + n * 0.37).rem_euclid(1.0);
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let at = MIDDLE + Point::new(side * (68.0 + n * 6.0) + (time * 0.9 + n * 2.0).sin() * 5.0, 60.0 - 140.0 * way);
        let size = (way * PI).sin() * (0.75 + 0.25 * (time * 3.0 + n).sin());
        c.with_transform(Matrix::scale(size, size) * Matrix::translate(at.x, at.y), |c| c.geometry(Color::hex("#F0FFF6CC"), None, &s.star));
    }
}

fn draw_halo(c: &mut Canvas, time: f64) {
    let at = HALO + Point::new(0.0, (time * 1.5).sin() * 1.5);
    c.with_transform(Matrix::rotate((time * 0.9).sin() * 0.04) * Matrix::translate(at.x, at.y), |c| {
        for pen in [Pen::hex("#48FFD35A", 11.0), Pen::hex("#F2B632", 5.0), Pen::hex("#FFF3B8", 1.8)] {
            c.ellipse(Brush::None, Some(pen), Point::default(), 25.0, 7.0);
        }
    });
}

fn build() -> Shapes {
    let radial = |stops: &[(f64, &str)]| Brush::radial(&stops.iter().map(|(at, color)| (*at, Color::hex(color))).collect::<Vec<_>>());
    let mut rays = PathBuilder::new();
    for i in 0..RAYS {
        let (middle, half) = (i as f64 / RAYS as f64 * TAU, if i % 2 == 0 { 0.075 } else { 0.04 });
        let to = |angle: f64| Point::new(angle.cos() * REACH, angle.sin() * REACH);
        rays.begin(Point::default(), true).line_to(to(middle - half)).line_to(to(middle + half)).end(true);
    }
    // The one on the right: up from the shoulder to its tip, and back along the ends of three feathers.
    let p = Point::new;
    let wing = PathBuilder::new()
        .begin(p(10.0, 0.0), true)
        .cubic_to(p(22.0, -44.0), p(58.0, -66.0), p(98.0, -68.0))
        .cubic_to(p(100.0, -50.0), p(94.0, -38.0), p(83.0, -32.0))
        .cubic_to(p(86.0, -16.0), p(78.0, -7.0), p(67.0, -5.0))
        .cubic_to(p(66.0, 7.0), p(56.0, 13.0), p(46.0, 11.0))
        .cubic_to(p(32.0, 16.0), p(18.0, 12.0), p(10.0, 0.0))
        .end(true)
        .build();
    let point = |i: usize| {
        let (angle, reach) = (i as f64 * PI / 4.0, if i.is_multiple_of(2) { 7.0 } else { 1.8 });
        Point::new(angle.sin() * reach, -angle.cos() * reach)
    };
    Shapes {
        glow: radial(&[(0.0, "#F0FFF6D0"), (0.45, "#D0FFE796"), (0.72, "#60FFD978"), (1.0, "#00FFD270")]),
        rays: rays.build(),
        ray: radial(&[(0.0, "#00FFF3BC"), (0.32, "#00FFF3BC"), (0.5, "#90FFF3BC"), (0.75, "#48FFEBA4"), (0.98, "#00FFE48C")]),
        ring: radial(&[(0.0, "#00FFD98A"), (0.35, "#00FFD98A"), (0.65, "#50FFD98A"), (1.0, "#00FFC96A")]),
        wing,
        feathers: Brush::linear(&[(0.3, Color::hex("#80FFF6D8")), (0.8, Color::hex("#FAFFFFFF"))], Point::new(0.0, 0.8), Point::new(1.0, 0.2)),
        star: Geometry::polygon(&std::array::from_fn::<_, 8, _>(point)),
    }
}
