//! The teacher explains something once: large, in a spotlight in the middle of the window, while everything else is dark.

use crate::figure::Figure;
use crate::iso::Camera;
use crate::spotlight;
use crate::walk::smooth;
use classroom_gfx::{Canvas, Color, Matrix, Point, Rect, Text, Weight};

/// In seconds. Whoever does not click is not kept for ever.
const COME: f64 = 0.45;
const LAST: f64 = 15.0;
/// Of the figure at its natural size, with its hat.
const HEIGHT: f64 = 140.0;
const PAD: Point = Point::new(22.0, 16.0);

pub struct Lesson {
    words: String,
    figure: Figure,
    level: f64,
    age: f64,
    time: f64,
    leaves: bool,
    /// The page itself shows the words, on a board beside the teacher, and says when it is over.
    has_board: bool,
}

impl Lesson {
    pub fn new(words: &str) -> Lesson {
        Lesson { words: words.to_owned(), figure: Figure::teacher(), level: 0.0, age: 0.0, time: 0.0, leaves: false, has_board: false }
    }

    pub fn with_board(words: &str) -> Lesson {
        Lesson { has_board: true, ..Lesson::new(words) }
    }

    /// Before each picture. Returns whether it is still there.
    pub fn update(&mut self, seconds: f64, time: f64) -> bool {
        (self.age, self.time) = (self.age + seconds, time);
        self.leaves |= self.age > LAST && !self.has_board;
        self.level = (self.level + if self.leaves { -seconds } else { seconds } / COME).clamp(0.0, 1.0);
        !self.leaves || self.level > 0.0
    }

    pub fn end(&mut self) {
        self.leaves = true;
    }

    /// Whether it still wants to be read.
    pub fn is_open(&self) -> bool {
        !self.leaves
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    /// `space`: the part of the window that nothing covers.
    pub fn draw(&self, c: &mut Canvas, window: Rect, space: Rect) {
        let level = smooth(self.level);
        if self.has_board {
            return self.draw_beside(c, window, level, space.y);
        }
        // It grows a little too much, and back.
        let grown = level * (1.0 + 0.35 * (1.0 - level));
        let center = |words: &str, size: f64, color: &str, weight| Text::wrapped(words, size, Color::hex(color), weight, (space.w - 2.0 * PAD.x - 24.0).clamp(80.0, 380.0));
        let texts = [
            center("Teacher", 14.0, "#0B66B8", Weight::Bold),
            center(&self.words, 18.0, "#10243F", Weight::SemiBold),
            center("Click to go on", 13.0, "#3F5B7C", Weight::Regular),
        ];
        let gaps = [4.0, 10.0, 0.0];
        let wide = texts.iter().map(Text::width).fold(0.0, f64::max) + PAD.x * 2.0;
        let high = texts.iter().map(Text::height).sum::<f64>() + gaps.iter().sum::<f64>() + PAD.y * 2.0;
        // Both together stand in the middle.
        let size = ((space.h - high - 50.0) / HEIGHT).clamp(0.4, 1.5);
        let top = space.y + (space.h - high - 24.0 - HEIGHT * size).max(0.0) / 2.0;
        let foot = Point::new(space.center().x, top + HEIGHT * size);
        self.draw_figure(c, window, foot, size, (level, grown));
        c.with_opacity(level, |c| {
            let area = Rect::new(foot.x - wide / 2.0, foot.y + 24.0, wide, high);
            c.rect(Color::WHITE, None, area, 16.0, 16.0);
            let tail = Point::new(foot.x, area.y);
            c.polygon(Color::WHITE, None, &[tail + Point::new(-10.0, 1.0), tail + Point::new(0.0, -11.0), tail + Point::new(10.0, 1.0)]);
            let mut y = area.y + PAD.y;
            for (text, gap) in texts.iter().zip(gaps) {
                c.text(text, Point::new(area.x + PAD.x, y));
                y += text.height() + gap;
            }
        });
    }

    /// The places are those of `#lesson` in room.css: the board is at the right of the teacher, or below it in a narrow window.
    fn draw_beside(&self, c: &mut Canvas, window: Rect, level: f64, head: f64) {
        let is_wide = window.w >= 820.0;
        // What the board leaves free above it.
        let free = 250f64.min(window.h * 0.28) - head - 8.0;
        let size = if is_wide { 1.7f64.min(window.h / 260.0) } else { (free / HEIGHT).clamp(0.6, 0.85) }.max(0.3);
        let middle = window.center();
        let foot = if is_wide { Point::new(middle.x - 295.0, middle.y + HEIGHT * size / 2.0) } else { Point::new(middle.x, window.y + head + HEIGHT * size) };
        self.draw_figure(c, window, foot, size, (level, level * (1.0 + 0.35 * (1.0 - level))));
    }

    fn draw_figure(&self, c: &mut Canvas, window: Rect, foot: Point, size: f64, (level, grown): (f64, f64)) {
        spotlight::draw_alone(c, window, foot - Point::new(0.0, 62.0 * size), size * 0.95, level);
        c.with_opacity(level, |c| {
            c.ellipse(Color::hex("#551F4F8F"), None, foot - Point::new(0.0, 2.0), 38.0 * size, 8.0 * size);
            let grown = size * grown;
            c.with_transform(Matrix::scale(grown, grown) * Matrix::translate(foot.x, foot.y - 4.0), |c| self.figure.draw_teaching(c, Camera::new(0.0), self.time));
        });
    }
}
