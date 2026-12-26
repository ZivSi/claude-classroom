//! Where each letter of a text goes.

use crate::cache::Cache;
use crate::raster::P;
use crate::surface::{mix, SEED};
use crate::{font, system, Weight};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Font {
    pub weight: Weight,
    pub mono: bool,
}

/// One character, or an arrow made of several.
#[derive(Clone, Copy)]
pub struct Letter {
    /// A glyph of Inter, or a character in the other font.
    pub glyph: u16,
    /// How long it is in the text.
    bytes: u8,
    pub x: f32,
}

/// A part of a line: its bytes in the text, and where it starts and ends. In text that runs to the left, it starts at the right.
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub start: u32,
    pub end: u32,
    pub x0: f32,
    pub x1: f32,
}
/// A whole line from the system, for a font size of 1.
pub struct Shaped {
    pub shape: Vec<P>,
    /// In the order of the text, which is not that on screen if it runs to the left.
    pub cells: Vec<Cell>,
    pub width: f32,
}

pub enum Content {
    Letters(Box<[Letter]>),
    Shape(Rc<[P]>, Box<[Cell]>),
}
pub struct Line {
    /// Without the end of the line.
    pub start: u32,
    pub end: u32,
    pub width: f32,
    /// With the spaces at the end.
    pub full: f32,
    pub content: Content,
}

pub struct Layout {
    pub text: Box<str>,
    pub font: Font,
    pub size: f64,
    pub max_width: f64,
    pub ascent: f64,
    pub line_height: f64,
    pub trimmed: bool,
    /// At least one.
    pub lines: Box<[Line]>,
}

thread_local!(static LAYOUTS: RefCell<Cache<u64, Rc<Layout>>> = RefCell::new(Cache::new(150_000)));

pub fn forget() {
    LAYOUTS.with_borrow_mut(Cache::clear);
    system::forget();
}

impl Layout {
    fn new(text: &str, font: Font, size: f64, max_width: f64, lines: Vec<Line>, trimmed: bool) -> Layout {
        let (ascent, descent) = if font.mono { system::mono_metrics(font.weight.is_bold()) } else { (font::ASCENT, font::DESCENT) };
        Layout { text: text.into(), font, size, max_width, ascent: ascent * size, line_height: (ascent + descent) * size, trimmed, lines: lines.into() }
    }
    pub fn cells(&self, line: &Line, each: impl FnMut(Cell)) {
        cells(line, self.size, each);
    }
    fn bytes(&self) -> usize {
        let content = |l: &Line| match &l.content {
            Content::Letters(l) => l.len() * 8,
            Content::Shape(p, c) => p.len() * 8 + c.len() * 16,
        };
        250 + self.text.len() + self.lines.iter().map(content).sum::<usize>()
    }
}

/// All places of a line in the order of the text, in units from its left side.
fn cells(line: &Line, size: f64, mut each: impl FnMut(Cell)) {
    match &line.content {
        Content::Letters(letters) => {
            let mut at = line.start;
            for (i, l) in letters.iter().enumerate() {
                // The ellipsis after a cut has no place in the text.
                if at >= line.end {
                    break;
                }
                let end = (at + l.bytes as u32).min(line.end);
                each(Cell { start: at, end, x0: l.x, x1: letters.get(i + 1).map_or(line.full, |next| next.x) });
                at = end;
            }
        }
        Content::Shape(_, cells) => {
            let size = size as f32;
            for c in cells.iter().filter(|c| c.start + line.start < line.end) {
                each(Cell { start: c.start + line.start, end: (c.end + line.start).min(line.end), x0: c.x0 * size, x1: c.x1 * size });
            }
        }
    }
}

/// Characters without any width or picture.
fn is_silent(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{AD}')
}

/// Places the letters of one line, for a font size of 1. None if the font does not have them all, unless `always`.
fn letters(text: &str, font: Font, always: bool) -> Option<(Vec<Letter>, f32)> {
    if font.mono { mono_letters(text, font.weight.is_bold(), always) } else { inter_letters(text, font.weight, always) }
}

fn mono_letters(text: &str, bold: bool, always: bool) -> Option<(Vec<Letter>, f32)> {
    let (mut all, mut x) = (Vec::with_capacity(text.len()), 0.0f32);
    let step = system::mono_advance(bold);
    for c in text.chars() {
        let (shown, width) = match c {
            '\t' => (' ', step * 4.0),
            c if is_silent(c) => (' ', 0.0),
            c => (c, step),
        };
        let glyph = u16::try_from(shown as u32).ok().filter(|g| system::has_mono_glyph(*g, bold));
        all.push(Letter { glyph: glyph.or(always.then_some(b'?' as u16))?, bytes: c.len_utf8() as u8, x });
        x += width;
    }
    Some((all, x))
}

/// Written like this, the font shows real arrows. The longest come first.
const ARROWS: [(&str, char); 9] = [
    ("<==>", '\u{27FA}'),
    ("-->", '\u{27F6}'),
    ("<--", '\u{27F5}'),
    ("<==", '\u{27F8}'),
    ("<=>", '\u{21D4}'),
    ("==>", '\u{27F9}'),
    ("->", '\u{2192}'),
    ("<-", '\u{2190}'),
    ("=>", '\u{21D2}'),
];

/// The next character behind at most two spaces.
fn behind_gap<'a>(mut list: impl Iterator<Item = &'a char>) -> Option<char> {
    let mut spaces = 0;
    list.find(|c| {
        let space = matches!(c, ' ' | '\u{A0}');
        spaces += space as i32;
        !space
    })
    .filter(|_| spaces <= 2)
    .copied()
}

fn inter_letters(text: &str, weight: Weight, always: bool) -> Option<(Vec<Letter>, f32)> {
    let (mut all, mut x) = (Vec::with_capacity(text.len()), 0.0f32);
    let chars: Vec<char> = text.chars().collect();
    let (space, unknown) = (font::glyph(' ')?, font::glyph('\u{25A1}')?);
    let is_high = |c: char| c.is_uppercase() || c.is_ascii_digit();
    let is_low = |c: char| c.is_alphabetic() && !c.is_uppercase();
    let is_sign = |c: char| font::case_glyph(c).is_some();
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let (mut before, mut raised, mut i) = (None, false, 0);
    while let Some(&c) = chars.get(i) {
        let starts = |arrow: &str| arrow.chars().enumerate().all(|(n, a)| chars.get(i + n) == Some(&a));
        let arrow = if matches!(c, '-' | '<' | '=') { ARROWS.iter().find(|a| starts(a.0)) } else { None };
        // "x <-1" is a number and no arrow.
        let arrow = arrow.filter(|a| a.0 != "<-" || !digit(chars.get(i + 2).copied()));
        let (shown, count) = arrow.map_or((c, 1), |a| (a.1, a.0.len()));
        let (left, right) = chars.split_at(i);
        let right = &right[count..];
        let mut glyph = font::glyph(shown);
        // Signs stand higher next to capitals and digits.
        let mut high = None;
        if matches!(c, 'x' | '*') {
            if digit(behind_gap(left.iter().rev())) && digit(behind_gap(right.iter())) {
                high = font::case_glyph(if c == 'x' { '\u{D7}' } else { c });
            }
        } else if let Some(sign) = font::case_glyph(shown) {
            let signs = right.iter().take(4).take_while(|c| is_sign(**c)).count();
            let after = &right[signs..];
            let low = left.last().is_some_and(|c| is_low(*c)) || after.first().is_some_and(|c| is_low(*c));
            let left_high = behind_gap(left.iter().rev()).is_some_and(|c| is_high(c) || (raised && is_sign(c)));
            if !low && (left_high || behind_gap(after.iter()).is_some_and(is_high)) {
                high = Some(sign);
            }
        }
        raised = high.is_some() || (raised && c == ' ');
        glyph = high.or(glyph);
        let (glyph, width) = match glyph {
            _ if c == '\t' => (space, font::advance(space, weight) * 4.0),
            _ if is_silent(c) => (space, 0.0),
            Some(glyph) => (glyph, font::advance(glyph, weight)),
            None if always => (unknown, font::advance(unknown, weight)),
            None => return None,
        };
        if width > 0.0 {
            x += before.map_or(0.0, |before| font::kerning(before, glyph, weight));
            before = Some(glyph);
        }
        // The parts of arrows are one byte each.
        all.push(Letter { glyph, bytes: if count > 1 { count } else { c.len_utf8() } as u8, x });
        x += width;
        i += count;
    }
    Some((all, x))
}

/// One line, which starts at this place of the whole text.
fn line(text: &str, start: usize, font: Font, size: f64) -> Line {
    let trailing = text.len() - text.trim_end().len();
    let made = |content: Content, full: f32, width: f32| {
        let k = size as f32;
        Line { start: start as u32, end: (start + text.len()) as u32, width: width * k, full: full * k, content }
    };
    let own = letters(text, font, false);
    if own.is_none() {
        if let Some(s) = system::line(text, font.weight.is_bold(), font.mono) {
            // Spaces at the end do not count, wherever they stand.
            let spaces: f32 = s.cells.iter().filter(|c| c.start as usize >= text.len() - trailing).map(|c| (c.x1 - c.x0).abs()).sum();
            return made(Content::Shape(s.shape.into(), s.cells.into()), s.width, s.width - spaces);
        }
    }
    let (mut all, full) = own.or_else(|| letters(text, font, true)).unwrap_or_default();
    let (mut spaces, mut width) = (trailing, full);
    for l in all.iter().rev() {
        if spaces == 0 {
            break;
        }
        width = l.x;
        spaces = spaces.saturating_sub(l.bytes as usize);
    }
    all.iter_mut().for_each(|l| l.x *= size as f32);
    made(Content::Letters(all.into()), full, width)
}

/// Something that is not a number, or without any sense, becomes a small size.
fn sane(size: f64) -> f64 {
    size.max(1.0).min(1000.0)
}
/// At most so many bytes, and whole characters.
pub fn cut(text: &str, bytes: usize) -> &str {
    let end = (0..=bytes.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    &text[..end]
}

/// The first line of a text, which is cut off where it gets too wide.
pub fn single(text: &str, size: f64, font: Font, max_width: f64) -> Rc<Layout> {
    let size = sane(size);
    let text = cut(text.split(['\n', '\r']).next().unwrap_or(""), 2000);
    let mut key = mix(mix(SEED, size.to_bits()), (font.weight as u64) << 1 | font.mono as u64);
    key = mix(mix(key, max_width.to_bits()), text.len() as u64);
    for part in text.as_bytes().chunks(8) {
        key = mix(key, part.iter().fold(0, |v, b| v << 8 | *b as u64));
    }
    let same = |l: &Rc<Layout>| *l.text == *text && l.size == size && l.font == font && l.max_width.to_bits() == max_width.to_bits();
    if let Some(known) = LAYOUTS.with_borrow_mut(|all| all.get(&key, |l| l.bytes())).filter(same) {
        return known;
    }
    let mut only = line(text, 0, font, size);
    let too_wide = only.width as f64 > max_width;
    if too_wide {
        let dots = line("\u{2026}", 0, font, size).width as f64;
        let (mut end, mut width, mut full) = (0, dots, false);
        cells(&only, size, |c| {
            width += (c.x1 - c.x0).abs() as f64;
            full |= width > max_width;
            if !full {
                end = c.end as usize;
            }
        });
        let short = if dots > max_width { String::new() } else { format!("{}\u{2026}", cut(text, end)) };
        only = line(&short, 0, font, size);
        only.end = end as u32;
    }
    let made = Rc::new(Layout::new(text, font, size, max_width, vec![only], too_wide));
    LAYOUTS.with_borrow_mut(|all| all.add(key, made.clone(), made.bytes()));
    made
}

/// Whether a new line may begin between the end of the first and the start of the second.
fn can_break(before: &str, after: char) -> bool {
    let mut back = before.chars().rev();
    let Some(last) = back.next() else { return false };
    // Chinese, Japanese and Korean do not need spaces.
    let wide = |c: char| matches!(c, '\u{2E80}'..='\u{D7FF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}' | '\u{20000}'..='\u{3FFFF}');
    let closes = |c: char| "\u{3001}\u{3002}\u{300D}\u{300F}\u{FF01}\u{FF09}\u{FF0C}\u{FF1F}).,!?:;".contains(c);
    match last {
        _ if matches!(after, ' ' | '\t') => false,
        ' ' | '\t' => true,
        // An option such as "--all" stays in one piece.
        '-' => after.is_alphabetic() && back.find(|c| *c != '-').is_some_and(|c| c != ' '),
        '/' => after.is_alphabetic(),
        '|' | '\u{2013}' | '\u{2014}' => after != last,
        _ => (wide(last) || wide(after)) && !closes(after),
    }
}

pub fn wrap(text: &str, size: f64, font: Font, max_width: f64) -> Layout {
    let size = sane(size);
    // Places are 32-bit numbers, and nobody reads that much.
    let text = cut(text, 4 << 20);
    let mut lines = Vec::new();
    let mut start = 0;
    for paragraph in text.split('\n') {
        let next = start + paragraph.len() + 1;
        let mut rest = paragraph.strip_suffix('\r').unwrap_or(paragraph);
        if rest.is_empty() {
            lines.push(line("", start, font, size));
        }
        while !rest.is_empty() {
            // A part of it is enough for one line, so a very long one does not take very long.
            let part = cut(rest, 1000);
            let whole = line(part, start, font, size);
            if part.len() == rest.len() && whole.width as f64 <= max_width {
                lines.push(whole);
                break;
            }
            let (mut end, mut width, mut fits, mut full) = (0, 0.0, 0, false);
            cells(&whole, size, |c| {
                let at = c.start as usize - start;
                if full {
                    return;
                }
                let here = part[at..].chars().next().unwrap_or(' ');
                if can_break(&part[..at], here) {
                    end = at;
                }
                width += (c.x1 - c.x0).abs() as f64;
                // Spaces at the end may hang over.
                full = width > max_width && !matches!(here, ' ' | '\t');
                if !full {
                    fits = c.end as usize - start;
                }
            });
            let first = part.chars().next().map_or(1, char::len_utf8);
            let end = if !full { part.len() } else if end > 0 { end } else { fits.max(first) };
            lines.push(line(&rest[..end], start, font, size));
            rest = &rest[end..];
            start += end;
        }
        start = next;
    }
    Layout::new(text, font, size, max_width, lines, false)
}
