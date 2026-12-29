//! What the window looks like, and what is where on it.

use crate::Note;
use classroom_core::{duration, Time, MINUTE};
use classroom_gfx::{Canvas, Color, Matrix, Pen, Point, Rect, Text, Weight};
use classroom_scene::figure::FigureTheme;
use classroom_scene::figure_preview::FigurePreview;

pub const WIDTH: f64 = 384.0;
pub const ROW: f64 = 88.0;
/// "and 2 more are waiting"
const MORE: f64 = 32.0;
/// More would hide too much of the screen.
pub const MOST: usize = 4;
const LEFT: f64 = 74.0;

/// A part of the window that can be clicked.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Note(String),
    Close(String),
    More,
}

/// What stands in the window, from the top to the bottom. The one that waits longest is at the bottom, so the others do not move when one comes.
pub struct Picture {
    pub theme: FigureTheme,
    /// The longest first, at most `MOST`.
    pub notes: Vec<Note>,
    pub more: usize,
}

impl Picture {
    pub fn height(&self) -> f64 {
        self.top() + self.notes.len() as f64 * ROW
    }

    fn top(&self) -> f64 {
        if self.more > 0 { MORE } else { 0.0 }
    }

    fn row(&self, n: usize) -> Rect {
        Rect::new(0.0, self.top() + (self.notes.len() - 1 - n) as f64 * ROW, WIDTH, ROW)
    }

    fn close(row: Rect) -> Rect {
        Rect::new(row.right() - 40.0, row.y, 40.0, 40.0)
    }

    pub fn at(&self, p: Point) -> Option<Place> {
        if self.more > 0 && Rect::new(0.0, 0.0, WIDTH, MORE).contains(p) {
            return Some(Place::More);
        }
        let n = (0..self.notes.len()).find(|n| self.row(*n).contains(p))?;
        let key = self.notes[n].key.clone();
        Some(if Self::close(self.row(n)).contains(p) { Place::Close(key) } else { Place::Note(key) })
    }

    pub fn draw(&self, c: &mut Canvas, hovered: Option<&Place>, now: Time) {
        const INK: Color = Color::hex("#10243F");
        const QUIET: Color = Color::hex("#566577");
        let whole = Rect::new(0.0, 0.0, WIDTH, self.height());
        c.fill_rect(Color::WHITE, whole);
        for (n, note) in self.notes.iter().enumerate() {
            let row = self.row(n);
            let (strong, light) = if note.failed { (Color::hex("#DC2626"), Color::hex("#FEF2F2")) } else { (Color::hex("#F5A80B"), Color::hex("#FFF8E6")) };
            if matches!(hovered, Some(Place::Note(key) | Place::Close(key)) if *key == note.key) {
                c.fill_rect(light, row);
            }
            if row.y > 0.0 {
                c.fill_rect(Color::hex("#DCE6F0"), Rect::new(0.0, row.y, WIDTH, 1.0));
            }
            c.fill_rect(strong, Rect::new(0.0, row.y, 6.0, ROW));
            c.with_transform(Matrix::translate(18.0, row.y + (ROW - FigurePreview::FACE) / 2.0), |c| FigurePreview::of(self.theme, &note.key).draw_face(c));

            let waited = now.saturating_sub(note.since);
            let time = Text::new(&if waited < MINUTE { String::new() } else { duration(waited) }, 12.0, QUIET, Weight::Regular, 100.0);
            let right = row.right() - 40.0 - time.width();
            let title = Text::new(&note.title(), 15.0, INK, Weight::Bold, right - 8.0 - LEFT);
            c.text(&title, Point::new(LEFT, row.y + 13.0));
            c.text(&time, Point::new(right, row.y + 15.0));
            c.text(&Text::new(note.asks(), 13.0, if note.failed { strong } else { INK }, Weight::Regular, WIDTH - LEFT - 16.0), Point::new(LEFT, row.y + 36.0));
            c.text(&Text::new(&note.task, 12.0, QUIET, Weight::Regular, WIDTH - LEFT - 16.0), Point::new(LEFT, row.y + 57.0));

            let (close, is_on) = (Self::close(row), matches!(hovered, Some(Place::Close(key)) if *key == note.key));
            let pen = Pen::new(if is_on { INK } else { QUIET }, if is_on { 2.2 } else { 1.6 });
            let (x, y) = (close.x + 20.0, close.y + 22.0);
            c.line(pen, Point::new(x - 4.5, y - 4.5), Point::new(x + 4.5, y + 4.5));
            c.line(pen, Point::new(x + 4.5, y - 4.5), Point::new(x - 4.5, y + 4.5));
        }
        if self.more > 0 {
            let words = format!("and {} more", self.more);
            let color = if hovered == Some(&Place::More) { INK } else { QUIET };
            c.text(&Text::new(&words, 13.0, color, Weight::SemiBold, WIDTH - LEFT), Point::new(LEFT, 8.0));
        }
        c.rect(Color::TRANSPARENT, Some(Pen::new(Color::hex("#BFD0E1"), 1.0)), Rect::new(0.5, 0.5, WIDTH - 1.0, self.height() - 1.0), 0.0, 0.0);
    }
}
