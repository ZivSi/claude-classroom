//! Small still pictures: a theme for the settings, and a face for the timeline.

use crate::figure::{Figure, FigureTheme};
use crate::iso::Camera;
use classroom_core::SessionStatus;
use classroom_gfx::{Canvas, Matrix, Rect};

pub struct FigurePreview {
    theme: FigureTheme,
    figure: Figure,
}

impl FigurePreview {
    pub const WIDTH: f64 = 110.0;
    pub const HEIGHT: f64 = 100.0;
    pub const FACE: f64 = 44.0;

    pub fn new(theme: FigureTheme) -> FigurePreview {
        FigurePreview::of(theme, "preview")
    }

    /// The figure that this session has in the room.
    pub fn of(theme: FigureTheme, session_key: &str) -> FigurePreview {
        FigurePreview { theme, figure: Figure::create(theme, session_key) }
    }

    /// Only the head, in a square with its top left corner at the origin.
    pub fn draw_face(&self, c: &mut Canvas) {
        // Where the head is in the picture of `draw`: left, top and size.
        let (x, y, size) = match self.theme {
            FigureTheme::Cubes => (17.0, 8.0, 78.0),
            FigureTheme::Orbs => (21.0, 12.0, 70.0),
            FigureTheme::Slabs => (15.0, 0.0, 82.0),
            FigureTheme::Robots => (10.0, 0.0, 88.0),
            FigureTheme::Smirks => (24.0, 12.0, 64.0),
            FigureTheme::Goofs => (8.0, 18.0, 94.0),
            FigureTheme::Ninjas => (15.0, 1.0, 82.0),
            FigureTheme::Pips => (15.0, 8.0, 82.0),
            FigureTheme::Claude => (9.0, 2.0, 94.0),
        };
        let scale = Self::FACE / size;
        c.with_clip(Rect::new(0.0, 0.0, Self::FACE, Self::FACE), |c| {
            c.with_transform(Matrix::scale(scale, scale), |c| c.with_transform(Matrix::translate(-x, -y), |c| self.draw(c)));
        });
    }

    /// With its top left corner at the origin.
    pub fn draw(&self, c: &mut Canvas) {
        c.with_clip(Rect::new(0.0, 0.0, Self::WIDTH, Self::HEIGHT), |c| {
            c.with_transform(Matrix::scale(0.78, 0.78) * Matrix::translate(56.0, 131.0), |c| self.figure.draw(c, Camera::new(0.0), SessionStatus::Finished, 1.0));
        });
    }
}
