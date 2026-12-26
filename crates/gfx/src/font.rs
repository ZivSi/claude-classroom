//! The font Inter. `fonts/make.py` makes the file and describes it.

use crate::path::PathBuilder;
use crate::{Point, Weight};

static FILE: &[u8] = include_bytes!("../fonts/inter.bin");
/// Font units per em, above and below the baseline.
const EM: f32 = 2816.0;
pub const ASCENT: f64 = 2728.0 / 2816.0;
pub const DESCENT: f64 = 680.0 / 2816.0;

const fn u16_at(at: usize) -> usize {
    FILE[at] as usize | (FILE[at + 1] as usize) << 8
}
const GLYPHS: usize = u16_at(0);
const CHARS: usize = u16_at(2);
const CASES: usize = u16_at(4);
const LEFT: usize = u16_at(6);
const RIGHT: usize = u16_at(8);
const VALUES: usize = u16_at(10);
const CHAR_LIST: usize = 12;
const CASE_LIST: usize = CHAR_LIST + CHARS * 4;
const GLYPH_LIST: usize = CASE_LIST + CASES * 4;
const HAS_KERNING: usize = GLYPH_LIST + GLYPHS * 10;
const BEFORE: usize = HAS_KERNING + (LEFT * RIGHT).div_ceil(8);
const KERNING: usize = BEFORE + LEFT * 2;
const OUTLINES: usize = KERNING + VALUES * 4;

/// How far a weight is from Regular to Bold.
fn share(weight: Weight) -> f32 {
    match weight {
        Weight::Regular => 0.0,
        Weight::Medium => 1.0 / 3.0,
        Weight::SemiBold => 2.0 / 3.0,
        Weight::Bold => 1.0,
    }
}

/// Looks something up in a sorted list of code points, which is followed by the glyphs.
fn find(list: usize, count: usize, c: char) -> Option<u16> {
    let (c, mut low, mut high) = (c as usize, 0, count);
    while low < high {
        let middle = (low + high) / 2;
        let here = u16_at(list + middle * 2);
        if here == c {
            return Some(u16_at(list + (count + middle) * 2) as u16);
        }
        if here < c { low = middle + 1 } else { high = middle }
    }
    None
}
pub fn glyph(c: char) -> Option<u16> {
    find(CHAR_LIST, CHARS, c)
}
/// The form that stands next to capitals and digits, if there is one.
pub fn case_glyph(c: char) -> Option<u16> {
    find(CASE_LIST, CASES, c)
}

/// In ems.
pub fn advance(glyph: u16, weight: Weight) -> f32 {
    let at = GLYPH_LIST + glyph as usize * 10;
    let (regular, bold) = (u16_at(at) as f32, u16_at(at + 2) as f32);
    (regular + (bold - regular) * share(weight)).round() / EM
}

/// How much further apart these two stand than usual.
pub fn kerning(left: u16, right: u16, weight: Weight) -> f32 {
    let class = |glyph: u16, at: usize| FILE[GLYPH_LIST + glyph as usize * 10 + at] as usize;
    let (left, right) = (class(left, 8), class(right, 9));
    let has = |bit: usize| FILE[HAS_KERNING + bit / 8] >> (bit % 8) & 1 == 1;
    let row = left * RIGHT;
    if !has(row + right) {
        return 0.0;
    }
    let value = KERNING + (u16_at(BEFORE + left * 2) + (row..row + right).filter(|b| has(*b)).count()) * 4;
    let [regular, bold] = [value, value + 2].map(|at| u16_at(at) as u16 as i16 as f32);
    (regular + (bold - regular) * share(weight)).round() / EM
}

struct Reader(usize);
impl Reader {
    fn number(&mut self) -> i32 {
        let (mut value, mut shift) = (0u32, 0);
        loop {
            let byte = FILE[self.0] as u32;
            self.0 += 1;
            value |= (byte & 127) << shift;
            shift += 7;
            if byte < 128 {
                return (value >> 1) as i32 ^ -((value & 1) as i32);
            }
        }
    }
}

/// Adds the outline of a glyph with this many pixels per em, its baseline starting at `x`, `y`.
pub fn outline(glyph: u16, weight: Weight, size: f32, x: f32, y: f32, out: &mut PathBuilder) {
    let start = |glyph: usize| {
        let at = GLYPH_LIST + glyph * 10 + 4;
        OUTLINES + (u16_at(at) | u16_at(at + 2) << 16)
    };
    let (mut r, k, scale) = (Reader(start(glyph as usize)), share(weight), size / EM);
    let contours = r.number();
    if contours == 0 {
        for _ in 0..r.number() {
            let [part, dx, dy, bx, by] = std::array::from_fn(|_| r.number());
            outline(part as u16, weight, size, x + (dx as f32 + bx as f32 * k) * scale, y - (dy as f32 + by as f32 * k) * scale, out);
        }
        return;
    }
    let mut points: Vec<(f32, f32, bool)> = Vec::new();
    let (mut px, mut py, mut dx, mut dy) = (0, 0, 0, 0);
    for _ in 0..contours {
        points.clear();
        for _ in 0..r.number() {
            let step = r.number();
            px += step >> 1;
            py += r.number();
            points.push((px as f32, py as f32, step & 1 == 1));
        }
        for p in &mut points {
            dx += r.number();
            dy += r.number();
            *p = (x + (p.0 + dx as f32 * k) * scale, y - (p.1 + dy as f32 * k) * scale, p.2);
        }
        contour(&points, out);
    }
}

/// A closed figure as TrueType has it: points on the line and control points, and in the middle of two control points lies one on the line.
pub fn contour(points: &[(f32, f32, bool)], out: &mut PathBuilder) {
    let n = points.len();
    let at = |i: usize| Point::new(points[i % n].0 as f64, points[i % n].1 as f64);
    let Some(first) = (0..n).find(|i| points[*i].2) else { return };
    out.begin(at(first), true);
    let mut i = 1;
    while i <= n {
        let here = first + i;
        if points[here % n].2 {
            if i < n {
                out.line_to(at(here));
            }
        } else {
            let on = points[(here + 1) % n].2;
            out.quad_to(at(here), if on { at(here + 1) } else { (at(here) + at(here + 1)) / 2.0 });
            i += on as usize;
        }
        i += 1;
    }
    out.end(true);
}
