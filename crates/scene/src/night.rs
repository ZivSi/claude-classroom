//! Dark evenings with lamps on the tables. By day, nothing of this is drawn.

use crate::iso::{p3, Camera, Sprite};
use classroom_gfx::{Brush, Canvas, Color, Matrix, Picture, Point, Rect};
use std::cell::Cell;

const DARKNESS: f64 = 0.55;
/// How much darker the room is around a spotlight, by day and at night.
const DIMMED: (f64, f64) = (0.3, 0.15);
const DARK: Color = Color::hex("#221650");
/// The floor by day.
pub(crate) const DAY: Color = Color::hex("#FFD9E1");

thread_local! {
    static LEVEL: Cell<f64> = const { Cell::new(0.0) };
    static DIM: Cell<f64> = const { Cell::new(0.0) };
    static LIGHT: Picture = shine();
    static LAMP: Sprite = build();
}

/// 0 by day and 1 at night, set before each picture.
pub fn level() -> f64 {
    LEVEL.with(|l| l.get())
}

pub fn set_level(level: f64) {
    LEVEL.with(|l| l.set(level));
}

/// How much of a spotlight is there, from 0 to 1. Set before each picture.
pub(crate) fn set_dim(dim: f64) {
    DIM.with(|d| d.set(dim));
}

/// Whether the room is darker because of a spotlight. Text on the floor has to be stronger then.
pub fn is_dim() -> bool {
    DIM.with(|d| d.get()) > 0.5
}

fn darkness() -> f64 {
    let level = level();
    DARKNESS * level + DIM.with(|d| d.get()) * (DIMMED.0 + (DIMMED.1 - DIMMED.0) * level)
}

/// Whether text on the floor has to be light.
pub fn is_dark() -> bool {
    level() > 0.5
}

pub fn title() -> Color {
    if is_dark() { Color::hex("#FFF3F7") } else { Color::hex("#5A1440") }
}

pub fn subtitle() -> Color {
    if is_dark() { Color::hex("#F1CFE0") } else if is_dim() { title() } else { Color::hex("#94456F") }
}

/// The floor as it looks now.
pub fn floor() -> Color {
    let k = darkness();
    let mix = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * k) as u8;
    Color::rgb(mix(DAY.r, DARK.r), mix(DAY.g, DARK.g), mix(DAY.b, DARK.b))
}

/// Gets dark from six to half past eight in the evening, and light from six to half past seven. `hours`: since midnight.
pub fn at(hours: f64) -> f64 {
    let dark = 1.0 - ((hours - 6.0) / 1.5).min((20.5 - hours) / 2.5).clamp(0.0, 1.0);
    (dark * 100.0).round_ties_even() / 100.0
}

/// What lies over everything. `light`: how much a spotlight is there, from 0 to 1.
pub fn veil(light: f64) -> Color {
    let (around, inside) = (darkness(), DARKNESS * level() * 0.12);
    DARK.with_alpha((255.0 * (around + (inside - around) * light)) as u8)
}

/// What a lamp lights up around it.
pub fn draw_light(c: &mut Canvas, at: Point) {
    let draw = |c: &mut Canvas| c.with_transform(Matrix::translate(at.x, at.y), |c| LIGHT.with(|l| l.draw(c)));
    if level() >= 1.0 { draw(c) } else { c.with_opacity(level(), draw) }
}

fn shine() -> Picture {
    let light = Picture::new();
    light.add_ellipse(Rect::new(-300.0, -205.0, 600.0, 410.0), Brush::radial(&[(0.0, Color::hex("#A0FFDFA0")), (0.45, Color::hex("#50FFCF9A")), (1.0, Color::hex("#00FFC59A"))]));
    light.add_ellipse(Rect::new(-11.0, -36.0, 22.0, 10.0), Color::hex("#FFF6D8")); // The lamp itself
    light
}

fn build() -> Sprite {
    let mut s = Sprite::new();
    s.slab(-9.0, -8.0, 3.0, 18.0, 16.0, 3.0, 7.0, Color::hex("#8A5A77"));
    s.bar(p3(0.0, 0.0, 3.0), p3(0.0, 0.0, 34.0), 3.0, Color::hex("#8A5A77"));
    s.slab(-15.0, -14.0, 47.0, 30.0, 28.0, 15.0, 13.0, Color::hex("#FFE3A3"));
    s
}

/// Appears in the evening.
pub fn draw_lamp(c: &mut Canvas, camera: Camera) {
    let draw = |c: &mut Canvas| LAMP.with(|l| l.draw(c, camera));
    if level() * 3.0 >= 1.0 { draw(c) } else { c.with_opacity(level() * 3.0, draw) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn evenings_are_dark() {
        for (hour, level) in [(12.0, 0.0), (18.0, 0.0), (19.25, 0.5), (20.5, 1.0), (23.9, 1.0), (0.0, 1.0), (5.9, 1.0), (7.5, 0.0)] {
            assert_eq!(level, super::at(hour), "at {hour}");
        }
    }
}
