//! Text in one or several lines.

use crate::cache::Cache;
use crate::geom::between;
use crate::canvas::Kind;
use crate::layout::{Content, Font, Layout};
use crate::path::PathBuilder;
use crate::raster::{Clip, Raster, P, TILE};
use crate::surface::{mix, SEED};
use crate::{font, layout, path, system, Canvas, Color, Matrix, Point, Rect};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Weight {
    #[default]
    Regular,
    Medium,
    SemiBold,
    Bold,
}
impl Weight {
    /// For fonts with two weights only.
    pub(crate) fn is_bold(self) -> bool {
        self >= Weight::SemiBold
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A letter as the share of each pixel that it covers, separately for blue, green and red.
pub(crate) struct Mask {
    pub w: u16,
    pub h: u16,
    /// Where it is, seen from the start of the letter on its line.
    left: i16,
    top: i16,
    pub pixels: Box<[[u8; 3]]>,
    /// Made of all of this.
    pub number: u64,
}

/// Font, glyph, size in 16ths of a pixel, place in quarters of a pixel.
type MaskKey = (Font, u16, u32, u8);
type Masks = Cache<MaskKey, Option<Arc<Mask>>>;

thread_local! {
    static MASKS: RefCell<Masks> = RefCell::new(Cache::new(700_000));
}

/// How Skia changes the shares of letters, or dark ones would look too heavy and light ones too thin. One table for each eighth of
/// the brightness.
pub(crate) static TABLES: std::sync::LazyLock<[[u8; 256]; 8]> = std::sync::LazyLock::new(|| {
    const CONTRAST: f32 = 0.5;
    const GAMMA: f32 = 2.2;
    // `f32` has a power function of its own, which nothing else needs.
    let power = |v: f32, by: f32| f64::from(v).powf(f64::from(by)) as f32;
    std::array::from_fn(|light| {
        let light = light as f32 / 7.0;
        // It guesses that the background is the opposite.
        let (own, other) = (power(light, GAMMA), power(1.0 - light, GAMMA));
        std::array::from_fn(|share| {
            let share = share as f32 / 255.0;
            let share = share + (1.0 - share) * share * CONTRAST * other;
            let mixed = power(own * share + other * (1.0 - share), 1.0 / GAMMA);
            ((mixed - (1.0 - light)) / (light - (1.0 - light)) * 255.0 + 0.5).clamp(0.0, 255.0) as u8
        })
    })
});

/// Which tables a colour needs: for blue, green, red and all together, with three bits each.
fn contrast(c: Color) -> u32 {
    let all = (c.r as u32 * 54 + c.g as u32 * 183 + c.b as u32 * 19) >> 8;
    let eighth = |v: u32| (v * 7 + 127) / 255;
    eighth(c.b as u32) | eighth(c.g as u32) << 3 | eighth(c.r as u32) << 6 | eighth(all) << 9
}

/// Lets go of everything that is only kept for speed.
pub(crate) fn forget() {
    MASKS.with_borrow_mut(Cache::clear);
    layout::forget();
}

/// Text with its layout. Single lines are cheap to make again for each frame, because their layouts are kept. Keep a wrapped one.
#[derive(Clone)]
pub struct Text {
    layout: Rc<Layout>,
    color: Color,
    align: Align,
}

impl Text {
    fn of(layout: Rc<Layout>, color: Color) -> Text {
        Text { layout, color, align: Align::Left }
    }
    /// One line. What does not fit into `max_width` is cut off with an ellipsis.
    pub fn new(text: &str, size: f64, color: Color, weight: Weight, max_width: f64) -> Text {
        Text::of(layout::single(text, size, Font { weight, mono: false }, max_width), color)
    }
    /// The same with characters that are all equally wide.
    pub fn mono(text: &str, size: f64, color: Color, weight: Weight, max_width: f64) -> Text {
        Text::of(layout::single(text, size, Font { weight, mono: true }, max_width), color)
    }
    /// As many lines as needed.
    pub fn wrapped(text: &str, size: f64, color: Color, weight: Weight, max_width: f64) -> Text {
        Text::of(Rc::new(layout::wrap(text, size, Font { weight, mono: false }, max_width)), color)
    }
    pub fn wrapped_mono(text: &str, size: f64, color: Color, weight: Weight, max_width: f64) -> Text {
        Text::of(Rc::new(layout::wrap(text, size, Font { weight, mono: true }, max_width)), color)
    }
    /// Within `max_width`.
    pub fn align(self, align: Align) -> Text {
        Text { align, ..self }
    }

    pub fn text(&self) -> &str {
        &self.layout.text
    }
    /// Of the longest line, without spaces at its end.
    pub fn width(&self) -> f64 {
        self.layout.lines.iter().fold(0.0, |w: f64, l| w.max(l.width as f64))
    }
    pub fn height(&self) -> f64 {
        self.layout.line_height * self.layout.lines.len() as f64
    }
    /// Of the first line, from the top.
    pub fn baseline(&self) -> f64 {
        self.layout.ascent
    }
    pub fn line_height(&self) -> f64 {
        self.layout.line_height
    }
    pub fn line_count(&self) -> usize {
        self.layout.lines.len()
    }
    /// Whether something was cut off.
    pub fn is_trimmed(&self) -> bool {
        self.layout.trimmed
    }

    // For selecting. Places in the text are in bytes, and always between two characters.

    /// The place in the text that is nearest to a point.
    pub fn index_at(&self, p: Point) -> usize {
        let n = ((p.y / self.layout.line_height).max(0.0) as usize).min(self.layout.lines.len() - 1);
        let (line, x) = (&self.layout.lines[n], p.x - self.left(n));
        let mut nearest = (f64::MAX, line.start);
        self.layout.cells(line, |c| {
            for (at, edge) in [(c.start, c.x0), (c.end, c.x1)] {
                let distance = (x - edge as f64).abs();
                if distance < nearest.0 {
                    nearest = (distance, at);
                }
            }
        });
        nearest.1 as usize
    }
    /// A line without width where the cursor stands.
    pub fn caret(&self, index: usize) -> Rect {
        let lines = &self.layout.lines;
        let n = lines.iter().rposition(|l| l.start as usize <= index).unwrap_or(0);
        let mut x = 0.0;
        self.layout.cells(&lines[n], |c| {
            if c.start as usize <= index {
                x = if index >= c.end as usize { c.x1 } else { c.x0 };
            }
        });
        Rect::new(self.left(n) + x as f64, n as f64 * self.layout.line_height, 0.0, self.layout.line_height)
    }
    /// What to paint behind selected text, one or more areas for each line.
    pub fn selection(&self, range: Range<usize>) -> Vec<Rect> {
        let mut areas: Vec<Rect> = Vec::new();
        for (n, line) in self.layout.lines.iter().enumerate() {
            if line.end as usize <= range.start || line.start as usize >= range.end {
                continue;
            }
            let (left, first) = (self.left(n), areas.len());
            self.layout.cells(line, |c| {
                if (c.start as usize) < range.end && c.end as usize > range.start && c.x0 != c.x1 {
                    let (x0, x1) = (left + c.x0.min(c.x1) as f64, left + c.x0.max(c.x1) as f64);
                    match areas[first..].last_mut() {
                        Some(a) if (a.right() - x0).abs() < 0.01 => a.w = x1 - a.x,
                        Some(a) if (a.x - x1).abs() < 0.01 => (a.w, a.x) = (a.right() - x0, x0),
                        _ => areas.push(Rect::new(x0, n as f64 * self.layout.line_height, x1 - x0, self.layout.line_height)),
                    }
                }
            });
        }
        areas
    }
    /// The word around a place, for a double-click.
    pub fn word_at(&self, index: usize) -> Range<usize> {
        let text = self.text();
        let index = layout::cut(text, index).len();
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let after = text[index..].chars().next();
        if after.is_none_or(|c| !is_word(c)) && !text[..index].chars().next_back().is_some_and(is_word) {
            return index..index + after.map_or(0, char::len_utf8);
        }
        let start = text[..index].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(index, |(i, _)| i);
        let end = text[index..].char_indices().find(|(_, c)| !is_word(*c)).map_or(text.len(), |(i, _)| index + i);
        start..end
    }

    /// Where a line begins.
    fn left(&self, line: usize) -> f64 {
        let free = self.layout.max_width - self.layout.lines[line].width as f64;
        match self.align {
            _ if !free.is_finite() => 0.0,
            Align::Left => 0.0,
            Align::Center => free / 2.0,
            Align::Right => free,
        }
    }

    pub(crate) fn draw(&self, c: &mut Canvas, at: Point) {
        let (layout, m) = (&*self.layout, c.transform());
        let color = self.color.premultiplied(c.opacity() as f32);
        if color == 0 || !m.is_finite() || !(at.x + at.y).is_finite() {
            return;
        }
        // Of a long text, only the lines in the window.
        let seen = c.visible();
        let line_at = |y: f64| between(y / layout.line_height, 0.0, layout.lines.len() as f64) as usize;
        let (first, end) = (line_at(seen.y - at.y - layout.line_height), line_at(seen.bottom() - at.y + 2.0 * layout.line_height));
        let size = layout.size * m.mean_scale();
        // Large letters do not fit into a mask, and there are never many of them.
        let small = m.plain_scale().is_some() && size < 48.0;
        for (n, line) in layout.lines.iter().enumerate().take(end).skip(first) {
            let start = at + Point::new(self.left(n), n as f64 * layout.line_height + layout.ascent);
            let bounds = Rect::new(start.x - layout.size, start.y - layout.ascent, line.full as f64 + layout.size * 2.0, layout.line_height);
            // Below this size nobody can read it.
            if size < 0.5 || !c.shows(bounds.inflate(layout.size * 0.2)) {
                continue;
            }
            match &line.content {
                Content::Letters(letters) if small => {
                    let first = c.frame.glyphs.len();
                    let from = m.apply(start);
                    let y = from.y.round() as i32; // Or letters would look blurred
                    let size = (size * 16.0).round().max(1.0) as u32;
                    MASKS.with_borrow_mut(|masks| {
                        for l in letters.iter() {
                            let x = ((from.x + l.x as f64 * m.m11) * 4.0).round() / 4.0;
                            let key = (layout.font, l.glyph, size, ((x - x.floor()) * 4.0) as u8);
                            if let Some(mask) = mask(masks, key) {
                                let (x, y) = ((x.floor() as i32).saturating_add(mask.left as i32), y.saturating_add(mask.top as i32));
                                c.frame.glyphs.push(crate::canvas::Glyph { x, y, mask });
                            }
                        }
                    });
                    c.push_glyphs(first, color, contrast(self.color));
                }
                Content::Letters(letters) => {
                    let mut shape = PathBuilder::new();
                    letters.iter().for_each(|l| outline(layout.font, l.glyph, layout.size as f32, l.x, &mut shape));
                    draw_shape(c, &shape.0, Matrix::translate(start.x, start.y), color, contrast(self.color));
                }
                Content::Shape(shape, _) => {
                    draw_shape(c, shape, Matrix::scale(layout.size, layout.size) * Matrix::translate(start.x, start.y), color, contrast(self.color));
                }
            }
        }
    }
}

fn draw_shape(c: &mut Canvas, shape: &[P], place: Matrix, color: u32, contrast: u32) {
    let (start, m) = (c.frame.points.len(), place * c.transform());
    path::fill(shape, &m, m.mean_scale(), &mut c.frame.points);
    c.push_points(Kind::TextPath, start, color, contrast);
}

/// Adds the outline of one letter.
fn outline(font: Font, glyph: u16, size: f32, x: f32, out: &mut PathBuilder) {
    if font.mono {
        let place = |p: &P| if p[0].is_nan() { *p } else { [p[0] * size + x, p[1] * size] };
        if let Some(shape) = system::mono_glyph(glyph, font.weight.is_bold()) {
            out.0.extend(shape.iter().map(place));
        }
    } else {
        font::outline(glyph, font.weight, size, x, 0.0, out);
    }
}

/// None for a space.
fn mask(masks: &mut Masks, key: MaskKey) -> Option<Arc<Mask>> {
    let size = |m: &Option<Arc<Mask>>| 90 + m.as_ref().map_or(0, |m| m.pixels.len() * 3);
    if let Some(known) = masks.get(&key, size) {
        return known;
    }
    let (font, glyph, pixels, quarter) = key;
    let (mut shape, mut points) = (PathBuilder::new(), Vec::new());
    outline(font, glyph, pixels as f32 / 16.0, quarter as f32 / 4.0, &mut shape);
    path::fill(&shape.0, &Matrix::IDENTITY, 1.0, &mut points);
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in points.iter().filter(|p| !p[0].is_nan()) {
        for i in 0..2 {
            (low[i], high[i]) = (low[i].min(p[i]), high[i].max(p[i]));
        }
    }
    let made = (low[0] < high[0] && low[1] < high[1]).then(|| {
        // One pixel more on both sides, because each part of a pixel also gets something from its neighbours.
        let (left, top) = (low[0].floor() - 1.0, low[1].floor());
        let (w, h) = ((high[0].ceil() - left) as usize + 1, ((high[1].ceil() - top) as usize).min(TILE));
        let mut thirds = vec![0u8; w * 3 * h];
        for p in points.iter_mut() {
            p[0] = (p[0] - left) * 3.0;
        }
        thread_local!(static RASTER: RefCell<Raster> = RefCell::new(Raster::new()));
        RASTER.with_borrow_mut(|raster| {
            for from in (0..w * 3).step_by(TILE) {
                let clip = Clip { x0: 0, y0: 0, x1: TILE.min(w * 3 - from), y1: h };
                raster.add(&points, from as f32, top, clip, clip);
                raster.sweep(clip, |y, x0, x1, alpha| thirds[y * w * 3 + from..][x0..x1].fill(alpha as u8));
            }
        });
        let mut pixels = vec![[0u8; 3]; w * h].into_boxed_slice();
        for (out, row) in pixels.chunks_exact_mut(w).zip(thirds.chunks_exact(w * 3)) {
            for (i, [blue, green, red]) in out.iter_mut().enumerate() {
                let at = |n: usize| row.get(n.wrapping_sub(2)).copied().unwrap_or(0) as u32;
                // FreeType's filter against coloured edges
                let share = |n: usize| ((at(n) + at(n + 4)) * 8 + (at(n + 1) + at(n + 3)) * 77 + at(n + 2) * 86).div_ceil(256).min(255) as u8;
                (*red, *green, *blue) = (share(i * 3), share(i * 3 + 1), share(i * 3 + 2));
            }
        }
        let start = mix(SEED, (w as u64) << 32 | h as u64);
        let number = pixels.chunks(2).fold(start, |n, part| mix(n, part.as_flattened().iter().fold(0, |v, b| v << 8 | *b as u64)));
        Arc::new(Mask { w: w as u16, h: h as u16, left: left as i16, top: top as i16, pixels, number })
    });
    masks.add(key, made.clone(), size(&made));
    made
}
