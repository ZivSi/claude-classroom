//! A small Claude in the corner of the window that says what the person can do for whoever they look at.

use crate::figure::Figure;
use crate::iso::Camera;
use crate::walk::smooth;
use classroom_gfx::{Canvas, Color, Matrix, Point, Rect, Text, Weight};
use std::f64::consts::PI;

/// All times are in seconds.
const FADE: f64 = 0.4;
const NEW_WORDS: f64 = 0.25;
const HOP: f64 = 0.4;
const SIZE: f64 = 0.5;
/// Of the figure, from its left hand to its right one.
const WIDTH: f64 = 56.0;
const HEIGHT: f64 = 64.0;
/// Between the figure and the box of the bubble.
const GAP: f64 = 9.0;
const PAD: Point = Point::new(13.0, 9.0);
const MAX_WIDTH: f64 = 300.0;
const MIN_WIDTH: f64 = 70.0;
const MAX_LINES: usize = 4;
const LETTERS: f64 = 14.0;
const LINE: f64 = 20.0;

#[derive(Default)]
pub struct Coach {
    words: String,
    level: f64,
    /// How long these words are there.
    age: f64,
    time: f64,
    /// Only while it is there.
    figure: Option<Figure>,
    /// With the width and the number of lines for which it was made.
    text: Option<(Text, f64, usize)>,
    /// The figure and its bubble in the window.
    areas: [Rect; 2],
}

impl Coach {
    /// Before each picture.
    pub fn update(&mut self, words: Option<&str>, seconds: f64, time: f64) {
        if words.is_none() && self.figure.is_none() {
            return;
        }
        (self.age, self.time) = (self.age + seconds, time);
        self.level = (self.level + if words.is_some() { seconds } else { -seconds } / FADE).clamp(0.0, 1.0);
        match words {
            Some(words) if words != self.words || self.figure.is_none() => {
                (self.words, self.text, self.age) = (words.to_owned(), None, 0.0);
                self.figure.get_or_insert_with(Figure::coach);
            }
            None if self.level <= 0.0 => *self = Coach::default(),
            _ => {}
        }
    }

    pub fn is_here(&self) -> bool {
        self.figure.is_some()
    }

    /// Whether these words have been drawn already.
    pub fn says(&self, words: Option<&str>) -> bool {
        words.map_or(self.figure.is_none() || self.level < 1.0, |w| self.figure.is_some() && w == self.words)
    }

    /// Fades or hops right now. Otherwise it only blinks.
    pub fn is_lively(&self) -> bool {
        self.is_here() && (self.level < 1.0 || self.age < HOP)
    }

    pub fn contains(&self, at: Point) -> bool {
        self.areas.iter().any(|a| a.contains(at))
    }

    /// `space`: the part of the window that nothing covers. It stands in its lower left corner.
    pub fn draw(&mut self, c: &mut Canvas, space: Rect) {
        self.areas = [Rect::default(); 2];
        let left = space.x + WIDTH + GAP;
        let width = (space.right() - left - PAD.x * 2.0).min(MAX_WIDTH);
        let lines = (((space.h - PAD.y * 2.0) / LINE).max(0.0) as usize).min(MAX_LINES);
        if self.figure.is_none() || lines == 0 || space.h < HEIGHT || width < MIN_WIDTH {
            return;
        }
        if self.text.as_ref().is_none_or(|t| (t.1, t.2) != (width, lines)) {
            self.text = Some((wrap(&self.words, width, lines), width, lines));
        }
        let (Some(figure), Some((text, ..))) = (&self.figure, &self.text) else { return };
        let foot = Point::new(space.x + WIDTH / 2.0, space.bottom());
        self.areas[0] = Rect::new(space.x, foot.y - HEIGHT, WIDTH, HEIGHT);
        let hop = (self.age / HOP).clamp(0.0, 1.0);
        c.with_opacity(smooth(self.level), |c| {
            let lift = (hop * PI).sin();
            c.ellipse(Color::hex("#38A0205F"), None, foot - Point::new(0.0, 3.0), 19.0 - lift * 4.0, 4.0);
            c.with_transform(Matrix::scale(SIZE, SIZE) * Matrix::translate(foot.x + 1.0, foot.y - 4.0 - lift * 7.0), |c| {
                // With open eyes
                figure.draw_walking(c, Camera::new(0.0), 0.0, 0.0, self.time, 1.0, true)
            });
            if self.words.trim().is_empty() {
                return;
            }
            let size = Point::new(text.width() + PAD.x * 2.0, text.height() + PAD.y * 2.0);
            let bottom = foot.y - (HEIGHT - size.y).clamp(0.0, 14.0);
            let area = Rect::new(left, bottom - size.y, size.x, size.y);
            self.areas[1] = area;
            let tail = Point::new(left, (foot.y - 32.0).clamp(area.y + 14.0, (bottom - 14.0).max(area.y + 14.0)));
            draw_box(c, area.translate(Point::new(0.0, 3.0)), tail + Point::new(0.0, 3.0), Color::hex("#2AA0205F"));
            draw_box(c, area, tail, Color::WHITE);
            c.with_opacity((self.age / NEW_WORDS).clamp(0.0, 1.0), |c| c.text(text, area.top_left() + PAD));
        });
    }
}

/// The figure stands to the left, so the tail points there.
fn draw_box(c: &mut Canvas, area: Rect, tail: Point, color: Color) {
    c.rect(color, None, area, 13.0, 13.0);
    c.polygon(color, None, &[tail + Point::new(0.0, -7.0), tail + Point::new(-9.0, 2.0), tail + Point::new(0.0, 7.0)]);
}

/// What does not fit into so many lines is cut off with an ellipsis.
fn wrap(words: &str, width: f64, lines: usize) -> Text {
    let of = |words: &str| Text::wrapped(words, LETTERS, Color::hex("#3A0F2B"), Weight::Medium, width);
    let mut words: String = words.chars().take(1000).map(|c| if c.is_control() { ' ' } else { c }).collect();
    words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let whole = of(&words);
    if whole.line_count() <= lines {
        return whole;
    }
    let ends: Vec<usize> = words.char_indices().map(|(i, _)| i).collect();
    let short = |end: usize| format!("{}\u{2026}", words.get(..end).unwrap_or_default().trim_end_matches([' ', ',', '.', ';', ':']));
    let fits = ends.partition_point(|end| of(&short(*end)).line_count() <= lines);
    let end = ends.get(fits.saturating_sub(1)).copied().unwrap_or(0);
    // Whole words, if there are any.
    let end = words.get(..end).and_then(|w| w.rfind(' ')).filter(|space| end - space < 24).unwrap_or(end);
    of(&short(end))
}
