//! Collects where nothing has happened for days: first dust, then cobwebs.

use crate::paint;
use classroom_core::DAY;
use classroom_gfx::{Brush, Canvas, Color, PathBuilder, Picture, Point, Rect};
use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;

/// From 0 after one day to 1 after four. `untouched` is in milliseconds.
pub fn level(untouched: i64) -> f64 {
    ((untouched as f64 / DAY as f64 - 1.0) / 3.0).clamp(0.0, 1.0)
}

/// Step, width and height; a web has no height.
type Key = (f64, f64, f64);

thread_local! {
    static KNOWN: RefCell<Vec<(Key, Rc<Picture>)>> = const { RefCell::new(Vec::new()) };
}

fn draw_known(c: &mut Canvas, key: Key, make: impl FnOnce() -> Picture) {
    let known = KNOWN.with(|known| known.borrow().iter().find(|k| k.0 == key).map(|k| k.1.clone()));
    let picture = known.unwrap_or_else(|| {
        let new = Rc::new(make());
        KNOWN.with(|known| {
            let mut known = known.borrow_mut();
            // There are only a few sizes.
            if known.len() >= 40 {
                known.clear();
            }
            known.push((key, new.clone()));
        });
        new
    });
    picture.draw(c);
}

/// A thin layer with some fluff, around a point.
pub fn draw(c: &mut Canvas, level: f64, width: f64, height: f64) {
    if level > 0.0 {
        let step = step(level);
        draw_known(c, (step, width, height), || fluff(step, width, height));
    }
}

/// A web in a corner at the origin, that spreads to the right and down.
pub fn draw_web(c: &mut Canvas, level: f64, size: f64) {
    let step = step(level);
    if step > 0.25 {
        draw_known(c, (step, size, 0.0), || web((step - 0.25) / 0.75, size));
    }
}

/// A few levels are enough, and each can be kept as an image.
fn step(level: f64) -> f64 {
    (level * 4.0).ceil() / 4.0
}

fn fluff(level: f64, width: f64, height: f64) -> Picture {
    let picture = Picture::new();
    let dot = |color: Color, x: f64, y: f64, w: f64, h: f64| {
        let faded = color.with_alpha((color.a as f64 * (0.35 + 0.65 * level)) as u8);
        picture.add_ellipse(Rect::new(x - w, y - h, w * 2.0, h * 2.0), faded);
    };
    dot(Color::hex("#60A79BA6"), 0.0, 0.0, width, height);
    dot(Color::hex("#50B9AEB8"), width * 0.2, -height * 0.1, width * 0.7, height * 0.65);
    let count = (4.0 + level * 10.0).ceil() as i32;
    for i in 0..count {
        let (turn, far) = (i as f64 * 2.4, ((i * 37 % 14 + 1) as f64 / 15.0).sqrt());
        let color = if i % 3 == 0 { Color::hex("#D8948896") } else { Color::hex("#D8D9D0D8") };
        let more = (i % 3) as f64;
        dot(color, turn.cos() * width * far, turn.sin() * height * far, 1.5 + more * 0.7, 1.2 + more * 0.5);
    }
    picture
}

fn web(shown: f64, size: f64) -> Picture {
    let at = |ray: i32, far: f64| {
        let angle = ray as f64 * PI / 8.0;
        Point::new(angle.cos() * far * size, angle.sin() * far * size)
    };
    let mut draw = PathBuilder::new();
    for ray in 0..=4 {
        draw.begin(Point::new(0.0, 0.0), false);
        draw.line_to(at(ray, if ray % 2 == 0 { 1.0 } else { 0.86 }));
        draw.end(false);
    }
    for far in [0.3, 0.55, 0.8] {
        draw.begin(at(0, far), false);
        for ray in 1..=4 {
            draw.quad_to((at(ray - 1, far) + at(ray, far)) * 0.4, at(ray, far)); // Threads hang towards the corner
        }
        draw.end(false);
    }
    let shape = draw.build();
    // The dark line makes it visible on light things, too.
    let picture = Picture::new();
    picture.add(&shape, Brush::None, Some(paint::pen(Color::argb((0x90 as f64 * shown) as u8, 0x70, 0x5F, 0x70), 2.6)));
    picture.add(&shape, Brush::None, Some(paint::pen(Color::argb((0xF4 as f64 * shown) as u8, 255, 255, 255), 1.3)));
    picture
}

#[cfg(test)]
mod tests {
    #[test]
    fn dust_takes_days() {
        for (days, level) in [(0.9, 0.0), (2.5, 0.5), (9.0, 1.0)] {
            assert_eq!(level, super::level((days * super::DAY as f64) as i64), "after {days} days");
        }
    }
}
