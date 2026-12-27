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
/// How wide the words can be, and in how many lines. What comes first is better.
const SHAPES: [(f64, usize); 3] = [(300.0, 4), (200.0, 6), (128.0, 9)];
const MIN_WIDTH: f64 = 70.0;
/// It moves when it was in front of somebody for so long, and leaves and comes that quickly.
const PATIENCE: f64 = 0.5;
const MOVE: f64 = 0.2;
/// Around everybody.
const APART: f64 = 5.0;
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
    /// One for each of `SHAPES`, with the width and the number of lines for which it was made, and whether its end is missing.
    texts: [Option<(Text, f64, usize, bool)>; SHAPES.len()],
    /// None: it waits for a place.
    spot: Option<Spot>,
    /// How much of it is there while it changes its place: 0 to 1.
    shown: f64,
    leaves: bool,
    /// Since when it should be somewhere else.
    unhappy: Option<f64>,
    /// The figure and its bubble in the window.
    areas: [Rect; 2],
}

/// The corner in which it stands, and its shape, or none without words.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    corner: Corner,
    shape: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Corner {
    BottomLeft,
    TopLeft,
    BottomRight,
    TopRight,
}

impl Corner {
    /// The first one that is free is taken.
    const ALL: [Corner; 4] = [Corner::BottomLeft, Corner::TopLeft, Corner::BottomRight, Corner::TopRight];

    fn is_right(self) -> bool {
        matches!(self, Corner::BottomRight | Corner::TopRight)
    }

    fn is_top(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::TopRight)
    }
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
                (self.words, self.texts, self.age) = (words.to_owned(), Default::default(), 0.0);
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
        self.is_here() && (self.level < 1.0 || self.age < HOP || self.leaves || self.spot.is_some() && self.shown < 1.0)
    }

    /// The figure and its bubble. Empty while they are not there.
    pub fn areas(&self) -> [Rect; 2] {
        self.areas
    }

    pub fn contains(&self, at: Point) -> bool {
        self.areas.iter().any(|a| a.contains(at))
    }

    /// Chooses where it stands in `space`, the part of the window that nothing covers, so that it is in front of nobody. `taken`: where
    /// everybody is. `names`: those of the tables, which it only covers if there is no other place. `still`: the room does not glide and nobody drags it. Returns false if there is no place for it.
    pub fn place(&mut self, space: Rect, taken: &[Rect], names: &[Rect], still: bool, seconds: f64) -> bool {
        self.shown = (self.shown + if self.leaves { -seconds } else { seconds } / MOVE).clamp(0.0, 1.0);
        if self.leaves && self.shown <= 0.0 {
            (self.spot, self.leaves, self.unhappy) = (None, false, None);
        }
        // The window can have become too small.
        self.spot = self.spot.filter(|spot| self.areas_at(space, *spot).is_some());
        let Some(spot) = self.spot else {
            self.areas = [Rect::default(); 2];
            if still {
                self.spot = self.find(space, taken, names).map(|found| found.1);
                (self.shown, self.leaves, self.unhappy, self.age) = (0.0, false, None, 0.0);
            }
            return !still || self.spot.is_some();
        };
        self.areas = self.areas_at(space, spot).unwrap_or_default();
        let covers = |what: &[Rect]| !self.areas.iter().all(|a| is_free(*a, what, 0.0));
        let (hides_somebody, rank) = (covers(taken), self.rank(spot, covers(names)));
        if !hides_somebody && (rank == 0 || self.find(space, taken, names).is_none_or(|better| better.0 >= rank)) {
            (self.unhappy, self.leaves) = (None, false);
            return true;
        }
        let since = *self.unhappy.get_or_insert(self.time);
        // With new words it moves at once, because everybody reads them anew anyway.
        if still && (self.time - since >= PATIENCE || self.age < PATIENCE) {
            self.leaves = true;
        }
        true
    }

    /// 0 is best. Without words it is of little use, and to be read to the end is more than the name of a table.
    fn rank(&self, spot: Spot, hides_name: bool) -> u8 {
        let is_cut = |shape| self.texts.get(shape).is_some_and(|t: &Option<(Text, f64, usize, bool)>| t.as_ref().is_some_and(|t| t.3));
        spot.shape.map_or(4, |shape| u8::from(is_cut(shape)) * 2) + u8::from(hides_name)
    }

    /// The best place, and its rank.
    fn find(&mut self, space: Rect, taken: &[Rect], names: &[Rect]) -> Option<(u8, Spot)> {
        let shapes = (0..SHAPES.len()).map(Some).chain([None]);
        let spots = shapes.flat_map(|shape| Corner::ALL.map(|corner| Spot { corner, shape }));
        let mut best: Option<(u8, Spot)> = None;
        for spot in spots {
            let Some(areas) = self.areas_at(space, spot).filter(|areas| areas.iter().all(|a| is_free(*a, taken, APART))) else { continue };
            let rank = self.rank(spot, !areas.iter().all(|a| is_free(*a, names, APART)));
            if best.as_ref().is_none_or(|b| rank < b.0) {
                best = Some((rank, spot));
            }
            if rank == 0 {
                break;
            }
        }
        best
    }

    /// How far everybody should move, so that there is a place in the corner at the bottom left. None: a little is not enough.
    pub fn way_out(&mut self, space: Rect, taken: &[Rect]) -> Option<Point> {
        const STEPS: [f64; 4] = [0.0, 40.0, 80.0, 120.0];
        let mut ways: Vec<Point> = STEPS.iter().flat_map(|x| STEPS.map(|y| Point::new(*x, -y))).collect();
        ways.sort_by(|a, b| a.length().total_cmp(&b.length()));
        (0..SHAPES.len()).map(Some).chain([None]).find_map(|shape| {
            let areas = self.areas_at(space, Spot { corner: Corner::BottomLeft, shape })?;
            ways.iter().copied().find(|way| areas.iter().all(|a| is_free(a.translate(*way * -1.0), taken, APART)))
        })
    }

    /// Where the figure and its bubble would be. None: there is not enough space.
    fn areas_at(&mut self, space: Rect, spot: Spot) -> Option<[Rect; 2]> {
        let is_right = spot.corner.is_right();
        if space.h < HEIGHT || space.w < WIDTH {
            return None;
        }
        let x = if is_right { space.right() - WIDTH } else { space.x };
        let mut figure = Rect::new(x, if spot.corner.is_top() { space.y } else { space.bottom() - HEIGHT }, WIDTH, HEIGHT);
        let Some(shape) = spot.shape.filter(|_| !self.words.trim().is_empty()) else { return Some([figure, Rect::default()]) };
        let text = self.text(space, shape)?;
        let size = Point::new(text.width() + PAD.x * 2.0, text.height() + PAD.y * 2.0);
        if spot.corner.is_top() {
            figure.y += (size.y - HEIGHT).max(0.0); // It stands on the same line as its bubble.
        }
        let bottom = figure.bottom() - (HEIGHT - size.y).clamp(0.0, 14.0);
        let left = if is_right { figure.x - GAP - size.x } else { figure.right() + GAP };
        Some([figure, Rect::new(left, bottom - size.y, size.x, size.y)])
    }

    fn text(&mut self, space: Rect, shape: usize) -> Option<&Text> {
        let (width, lines) = *SHAPES.get(shape)?;
        let width = width.min(space.w - WIDTH - GAP - PAD.x * 2.0);
        let lines = lines.min(((space.h - PAD.y * 2.0) / LINE).max(0.0) as usize);
        if lines == 0 || width < MIN_WIDTH {
            return None;
        }
        let known = self.texts.get_mut(shape)?;
        if known.as_ref().is_none_or(|t| (t.1, t.2) != (width, lines)) {
            let (text, is_cut) = wrap(&self.words, width, lines);
            *known = Some((text, width, lines, is_cut));
        }
        known.as_ref().map(|t| &t.0)
    }

    /// After `place`.
    pub fn draw(&self, c: &mut Canvas) {
        let (Some(figure), Some(spot), [stand, area]) = (&self.figure, self.spot, self.areas) else { return };
        if stand.w <= 0.0 {
            return;
        }
        let foot = Point::new(stand.center().x, stand.bottom());
        let hop = (self.age / HOP).clamp(0.0, 1.0);
        c.with_opacity(smooth(self.level) * smooth(self.shown), |c| {
            let lift = (hop * PI).sin();
            c.ellipse(Color::hex("#38A0205F"), None, foot - Point::new(0.0, 3.0), 19.0 - lift * 4.0, 4.0);
            c.with_transform(Matrix::scale(SIZE, SIZE) * Matrix::translate(foot.x + 1.0, foot.y - 4.0 - lift * 7.0), |c| {
                // With open eyes
                figure.draw_walking(c, Camera::new(0.0), 0.0, 0.0, self.time, 1.0, true)
            });
            let Some((text, ..)) = spot.shape.and_then(|shape| self.texts.get(shape)?.as_ref()).filter(|_| area.w > 0.0) else { return };
            // It points at the figure.
            let (edge, way) = if spot.corner.is_right() { (area.right(), 1.0) } else { (area.x, -1.0) };
            let tail = Point::new(edge, (foot.y - 32.0).clamp(area.y + 14.0, (area.bottom() - 14.0).max(area.y + 14.0)));
            draw_box(c, area.translate(Point::new(0.0, 3.0)), tail + Point::new(0.0, 3.0), way, Color::hex("#2AA0205F"));
            draw_box(c, area, tail, way, Color::WHITE);
            c.with_opacity((self.age / NEW_WORDS).clamp(0.0, 1.0), |c| c.text(text, area.top_left() + PAD));
        });
    }
}

fn is_free(area: Rect, taken: &[Rect], apart: f64) -> bool {
    let area = area.inflate(apart);
    area.w <= apart * 2.0 || !taken.iter().any(|t| t.intersects(area))
}

/// `way`: the figure stands to the left (-1) or to the right (1), so the tail points there.
fn draw_box(c: &mut Canvas, area: Rect, tail: Point, way: f64, color: Color) {
    c.rect(color, None, area, 13.0, 13.0);
    c.polygon(color, None, &[tail + Point::new(0.0, -7.0), tail + Point::new(9.0 * way, 2.0), tail + Point::new(0.0, 7.0)]);
}

/// What does not fit into so many lines is cut off with an ellipsis. Returns whether it was.
fn wrap(words: &str, width: f64, lines: usize) -> (Text, bool) {
    let of = |words: &str| Text::wrapped(words, LETTERS, Color::hex("#3A0F2B"), Weight::Medium, width);
    let mut words: String = words.chars().take(1000).map(|c| if c.is_control() { ' ' } else { c }).collect();
    words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let whole = of(&words);
    if whole.line_count() <= lines {
        return (whole, false);
    }
    let ends: Vec<usize> = words.char_indices().map(|(i, _)| i).collect();
    let short = |end: usize| format!("{}\u{2026}", words.get(..end).unwrap_or_default().trim_end_matches([' ', ',', '.', ';', ':']));
    let fits = ends.partition_point(|end| of(&short(*end)).line_count() <= lines);
    let end = ends.get(fits.saturating_sub(1)).copied().unwrap_or(0);
    // Whole words, if there are any.
    let end = words.get(..end).and_then(|w| w.rfind(' ')).filter(|space| end - space < 24).unwrap_or(end);
    (of(&short(end)), true)
}
