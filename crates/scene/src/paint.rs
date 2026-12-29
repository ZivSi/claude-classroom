//! Colours and pens.

use classroom_gfx::{Color, Matrix, Pen};

pub const WHITE: Color = Color::WHITE;

/// With flat ends and sharp corners.
pub const fn pen(color: Color, width: f64) -> Pen {
    Pen::new(color, width)
}

/// With round ends.
pub const fn round_pen(color: Color, width: f64) -> Pen {
    Pen::new(color, width).round_cap()
}

/// Lighter above zero, darker below. Dark sides lean towards the blue of the room.
pub fn shade(c: Color, amount: f64) -> Color {
    let amount = (amount.clamp(-1.0, 1.0) * 100.0).round_ties_even() / 100.0;
    let target = if amount >= 0.0 { WHITE } else { Color::hex("#0A2350") };
    let k = amount.abs();
    let mix = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * k).round_ties_even() as u8;
    Color { a: c.a, r: mix(c.r, target.r), g: mix(c.g, target.g), b: mix(c.b, target.b) }
}

/// An upright surface whose heights count from here.
pub fn raise(surface: Matrix, height: f64) -> Matrix {
    Matrix::translate(0.0, height) * surface
}
