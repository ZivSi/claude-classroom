//! A small still picture of a theme, for the settings.

use crate::figure::{Figure, FigureTheme};
use crate::iso::Camera;
use classroom_core::SessionStatus;
use classroom_gfx::{Canvas, Matrix, Rect};

pub struct FigurePreview {
    figure: Figure,
}

impl FigurePreview {
    pub const WIDTH: f64 = 110.0;
    pub const HEIGHT: f64 = 100.0;

    pub fn new(theme: FigureTheme) -> FigurePreview {
        FigurePreview { figure: Figure::create(theme, "preview") }
    }

    /// With its top left corner at the origin.
    pub fn draw(&self, c: &mut Canvas) {
        c.with_clip(Rect::new(0.0, 0.0, Self::WIDTH, Self::HEIGHT), |c| {
            c.with_transform(Matrix::scale(0.78, 0.78) * Matrix::translate(56.0, 131.0), |c| self.figure.draw(c, Camera::new(0.0), SessionStatus::Finished, 1.0));
        });
    }
}
