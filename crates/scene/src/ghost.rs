//! Someone whose session is gone: see-through, asleep, and floating over the chair with a halo.

use crate::figure::Figure;
use crate::iso::Camera;
use classroom_core::SessionStatus;
use classroom_gfx::{Brush, Canvas, Color, Matrix, Pen, Point};

pub fn draw(c: &mut Canvas, camera: Camera, figure: &Figure, time: f64) {
    let rise = -12.0 + (time * 1.6).sin() * 4.0;
    c.with_transform(Matrix::translate(0.0, rise), |c| {
        for i in 0..4 {
            c.ellipse(Color::hex("#24FFFFFF"), None, Point::new(-4.0, -92.0), 62.0 - i as f64 * 7.0, 80.0 - i as f64 * 8.0);
        }
        c.with_opacity(0.42, |c| figure.draw_at_table(c, camera, SessionStatus::Gone, time));
        if figure.floats() {
            return;
        }
        // The halo tilts a little, as if it did not quite fit.
        c.with_transform(Matrix::rotate((time * 1.1).sin() * 0.06) * Matrix::translate(-4.0, -170.0), |c| {
            c.ellipse(Brush::None, Some(Pen::hex("#F2B632", 4.5)), Point::new(0.0, 0.0), 23.0, 7.0)
        });
    });
}
