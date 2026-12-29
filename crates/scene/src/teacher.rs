//! The teacher, a small Claude with round glasses and a stick below the title, always in the same place, that says what the person can do for whoever they look at.

use crate::figure::Figure;
use crate::iso::Camera;
use crate::night;
use crate::walk::smooth;
use classroom_gfx::{between, Brush, Canvas, Color, Matrix, Point, Rect, Size, Text, Weight};
use std::f64::consts::PI;

/// All times are in seconds.
const FADE: f64 = 0.4;
const NEW_WORDS: f64 = 0.25;
const HOP: f64 = 0.4;
const SIZE: f64 = 0.5;
/// Of the figure, from its left hand to its right one.
const WIDTH: f64 = 56.0;
const HEIGHT: f64 = 64.0;
/// Its hat reaches a little higher.
const HAT: f64 = 6.0;
/// Between the figure and the box of the bubble. The stick reaches across.
const GAP: f64 = 27.0;
/// Its name above the words.
const NAME: f64 = 16.0;
const PAD: Point = Point::new(13.0, 9.0);
/// How wide the words can be, and in how many lines. A narrow window has more lines.
const MAX_WIDTH: f64 = 440.0;
const LINES: usize = 3;
const LINES_IF_NARROW: usize = 4;
const NARROW: f64 = 560.0;
/// The room below it keeps at least that much. In a window that is too small for both, it stays away.
const FOR_ROOM: f64 = 100.0;
const LETTERS: f64 = 14.0;
const LINE: f64 = 20.0;
/// So wide is the longest usual advice in one line, with some space for lines that end early.
const LONGEST: f64 = 840.0;

#[derive(Default)]
pub struct Teacher {
    words: String,
    level: f64,
    /// How long these words are there.
    age: f64,
    time: f64,
    /// Only while it is there.
    figure: Option<Figure>,
    /// The words, and the width and the number of lines for which they were made.
    text: Option<(Text, f64, usize)>,
    /// The figure and its bubble in the window.
    areas: [Rect; 2],
}

impl Teacher {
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
                self.figure.get_or_insert_with(Figure::teacher);
            }
            None if self.level <= 0.0 => *self = Teacher::default(),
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

    /// The figure and its bubble. Empty while they are not there.
    pub fn areas(&self) -> [Rect; 2] {
        self.areas
    }

    pub fn contains(&self, at: Point) -> bool {
        self.areas.iter().any(|a| a.contains(at))
    }

    /// How much of the top of `space` belongs to it, so that nobody sits there: the same for all words.
    pub fn strip(space: Rect) -> f64 {
        let least = if space.w < NARROW { LINES_IF_NARROW } else { LINES } as f64;
        let fit = ((space.h - FOR_ROOM - PAD.y * 2.0 - NAME) / LINE).floor();
        if space.w < WIDTH + GAP + 70.0 || fit < least {
            return 0.0;
        }
        // Beside an open card in a small window, it is narrow and gets higher.
        let lines = (LONGEST / Teacher::text_width(space)).ceil().min(fit).max(least);
        lines * LINE + PAD.y * 2.0 + NAME
    }

    fn text_width(space: Rect) -> f64 {
        MAX_WIDTH.min(space.w - WIDTH - GAP - PAD.x * 2.0)
    }

    /// `space`: the part of the window that nothing covers. It stands at its top left, which neither the card nor the room ever moves.
    pub fn place(&mut self, space: Rect) {
        let strip = Teacher::strip(space);
        if strip <= 0.0 || self.figure.is_none() {
            self.areas = [Rect::default(); 2];
            return;
        }
        let stand = Rect::new(space.x, space.y + HAT, WIDTH, HEIGHT);
        let width = Teacher::text_width(space);
        let lines = ((strip - PAD.y * 2.0 - NAME) / LINE) as usize;
        if self.text.as_ref().is_none_or(|t| (t.1, t.2) != (width, lines)) {
            self.text = Some((wrap(&self.words, width, lines), width, lines));
        }
        let size = self.text.as_ref().map_or(Size::default(), |(text, ..)| Size::new(text.width().max(name().width()), text.height() + NAME));
        // One line stands beside its face, and more grow downwards.
        let height = size.h + PAD.y * 2.0;
        let bubble = Rect::new(stand.right() + GAP, space.y + ((HEIGHT + HAT - height) / 2.0).clamp(0.0, 12.0), size.w + PAD.x * 2.0, height);
        self.areas = [stand, if self.words.trim().is_empty() { Rect::default() } else { bubble }];
    }

    /// How much of it is there, from 0 to 1.
    pub fn presence(&self) -> f64 {
        smooth(self.level)
    }

    /// The room fades out at the end of the strip, so softly that nobody looks cut off. Comes before all names: these are never in half.
    pub fn draw_ground(&self, c: &mut Canvas, space: Rect, width: f64) {
        /// Before the end of the strip, and after it.
        const FADE_OUT: (f64, f64) = (16.0, 24.0);
        let bottom = space.y + Teacher::strip(space);
        if self.areas[0].w <= 0.0 {
            return;
        }
        let color = night::floor();
        c.with_opacity(self.presence(), |c| {
            c.fill_rect(color, Rect::new(0.0, 0.0, width, bottom - FADE_OUT.0));
            let stops = [(0.0, color), (0.25, color.with_alpha(0xD6)), (0.75, color.with_alpha(0x29)), (1.0, color.with_alpha(0))];
            let down = Brush::linear(&stops, Point::new(0.0, 0.0), Point::new(0.0, 1.0));
            c.rect(down, None, Rect::new(0.0, bottom - FADE_OUT.0, width, FADE_OUT.0 + FADE_OUT.1), 0.0, 0.0);
        });
    }

    /// After `place`.
    pub fn draw(&self, c: &mut Canvas) {
        let (Some(figure), [stand, area]) = (&self.figure, self.areas) else { return };
        if stand.w <= 0.0 {
            return;
        }
        let foot = Point::new(stand.center().x, stand.bottom());
        let hop = (self.age / HOP).clamp(0.0, 1.0);
        c.with_opacity(smooth(self.level), |c| {
            let lift = (hop * PI).sin();
            c.ellipse(Color::hex("#381F4F8F"), None, foot - Point::new(0.0, 3.0), 19.0 - lift * 4.0, 4.0);
            c.with_transform(Matrix::scale(SIZE, SIZE) * Matrix::translate(foot.x + 1.0, foot.y - 4.0 - lift * 7.0), |c| {
                figure.draw_teaching(c, Camera::new(0.0), self.time)
            });
            let Some((text, ..)) = self.text.as_ref().filter(|_| area.w > 0.0) else { return };
            // It points at the figure.
            let tail = Point::new(area.x, between(foot.y - 32.0, area.y + 14.0, (area.bottom() - 14.0).max(area.y + 14.0)));
            draw_box(c, area.translate(Point::new(0.0, 3.0)), tail + Point::new(0.0, 3.0), Color::hex("#2A1F4F8F"));
            draw_box(c, area, tail, Color::WHITE);
            c.text(&name(), area.top_left() + PAD - Point::new(0.0, 1.0));
            c.with_opacity((self.age / NEW_WORDS).clamp(0.0, 1.0), |c| c.text(text, area.top_left() + PAD + Point::new(0.0, NAME)));
        });
    }
}

fn name() -> Text {
    Text::new("Teacher", 12.0, Color::hex("#0B66B8"), Weight::Bold, 200.0)
}

/// The tail points at the figure, to the left.
fn draw_box(c: &mut Canvas, area: Rect, tail: Point, color: Color) {
    c.rect(color, None, area, 13.0, 13.0);
    c.polygon(color, None, &[tail + Point::new(0.0, -7.0), tail + Point::new(-9.0, 2.0), tail + Point::new(0.0, 7.0)]);
}

/// What does not fit into so many lines is cut off: after a whole sentence if most of it is there, otherwise with an ellipsis.
fn wrap(words: &str, width: f64, lines: usize) -> Text {
    let of = |words: &str| Text::wrapped(words, LETTERS, Color::hex("#10243F"), Weight::Medium, width);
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
    let sentence = words.get(..end).and_then(|w| w.rfind(". ")).filter(|dot| dot * 2 > end);
    if let Some(whole) = sentence.and_then(|dot| words.get(..=dot)) {
        return of(whole);
    }
    // Whole words, if there are any.
    let end = words.get(..end).and_then(|w| w.rfind(' ')).filter(|space| end - space < 24).unwrap_or(end);
    of(&short(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_can_be_read_beside_an_open_card() {
        let advice = "It wants to use \"NotebookEdit\". Allow it if that looks right. If not, deny it and say what to do instead.";
        for (width, height) in [(1280.0, 800.0), (900.0, 600.0), (640.0, 520.0)] {
            // As wide as in the app, with a card on the right.
            let space = Rect::new(24.0, 96.0, width - 24.0 - 408.0, height - 120.0);
            let lines = ((Teacher::strip(space) - PAD.y * 2.0 - NAME) / LINE) as usize;
            let whole = Text::wrapped(advice, LETTERS, Color::WHITE, Weight::Medium, Teacher::text_width(space));
            assert!(whole.line_count() <= lines, "{width}: {} lines in {lines}", whole.line_count());
            assert!(space.h - Teacher::strip(space) >= FOR_ROOM);
        }
        // Where there is no room for all of it, it ends with a whole sentence.
        let short = "It wants to use \"NotebookEdit\". Allow it if that looks right.";
        let of = |words: &str| Text::wrapped(words, LETTERS, Color::WHITE, Weight::Medium, 120.0);
        let lines = of(short).line_count();
        assert_eq!((of(short).width(), lines), (wrap(advice, 120.0, lines).width(), wrap(advice, 120.0, lines).line_count()));
    }
}
