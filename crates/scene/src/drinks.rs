//! What stands beside somebody: a mug while their conversation is young. A long one earns a can with a claw mark, but there is only
//! one of those on a whole table, so that it stays tidy (`TableState::can`).

use crate::iso::{p3, Camera, Sprite};
use classroom_gfx::{Canvas, Color, Geometry, Matrix, Point};

/// Of the can and of its claw mark.
const BLACK: Color = Color::hex("#17181B");
const GREEN: Color = Color::hex("#8FE01E");

thread_local! {
    static MUG: Sprite = mug();
    static CAN: Sprite = can();
    static CLAWS: [Geometry; 3] = claws();
}

/// Whether a conversation is so full that it can have the can of its table. Before that, it has a mug.
pub fn earns_can(fullness: f64) -> bool {
    fullness >= 0.25
}

pub fn draw_mug(c: &mut Canvas, camera: Camera) {
    MUG.with(|mug| mug.draw(c, camera));
}

/// Always shows its mark, from wherever one looks.
pub fn draw_can(c: &mut Canvas, camera: Camera) {
    CAN.with(|can| can.draw(c, camera));
    let front = camera.project(p3(0.0, 0.0, 17.5)) + Point::new(0.0, 3.4);
    c.with_transform(Matrix::translate(front.x, front.y), |c| CLAWS.with(|claws| claws.iter().for_each(|claw| c.geometry(GREEN, None, claw))));
}

fn can() -> Sprite {
    let mut s = Sprite::new();
    s.slab(-6.0, -6.0, 2.5, 12.0, 12.0, 2.5, 5.5, Color::hex("#C9CED8"));
    s.slab(-7.0, -7.0, 28.0, 14.0, 14.0, 25.5, 6.5, BLACK);
    s.slab(-5.8, -5.8, 31.0, 11.6, 11.6, 3.0, 5.3, Color::hex("#DDE1E9"));
    s
}

/// Three scratches with ragged edges, around the middle.
fn claws() -> [Geometry; 3] {
    let claw = |x: f64, top: f64, bottom: f64| {
        let middle = (top + bottom) / 2.0;
        Geometry::polygon(&[
            Point::new(x - 1.5, top + 0.5), Point::new(x + 1.4, top - 0.4), Point::new(x + 1.0, middle - 2.6), Point::new(x + 1.6, middle - 1.2),
            Point::new(x + 0.7, middle + 1.5), Point::new(x + 0.2, bottom), Point::new(x - 0.7, middle + 2.2), Point::new(x - 0.3, middle + 0.4),
            Point::new(x - 1.2, middle - 1.6), Point::new(x - 0.7, middle - 3.0),
        ])
    };
    [claw(-3.7, -7.2, 5.6), claw(0.0, -6.4, 8.4), claw(3.7, -7.2, 5.6)]
}

fn mug() -> Sprite {
    let mut s = Sprite::new();
    let cup = Color::hex("#FFF4EA");
    s.bar(p3(6.0, 0.0, 4.0), p3(12.0, 0.0, 7.0), 3.0, cup);
    s.bar(p3(12.0, 0.0, 7.0), p3(6.0, 0.0, 12.0), 3.0, cup);
    s.slab(-7.0, -7.0, 15.0, 14.0, 14.0, 15.0, 6.5, cup);
    s.slab(-5.0, -5.0, 15.6, 10.0, 10.0, 0.6, 4.8, Color::hex("#7A4A34"));
    s
}
