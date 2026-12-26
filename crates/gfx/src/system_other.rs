//! Only for looking at the app without Windows: the DejaVu fonts, if they are there. Text that runs to the left stays as it is.

use crate::font::contour;
use crate::layout::{Cell, Shaped};
use crate::path::PathBuilder;
use crate::raster::P;

/// A TrueType file. Everything that is not there counts as 0.
struct Font {
    file: Vec<u8>,
    em: f32,
    long_offsets: bool,
    wide_glyphs: usize,
    glyf: usize,
    loca: usize,
    hmtx: usize,
    /// Tables of characters in the simplest form
    cmap: usize,
    ascent: f32,
    descent: f32,
}

impl Font {
    fn load(name: &str) -> Option<Font> {
        let file = std::fs::read(format!("/usr/share/fonts/truetype/dejavu/{name}.ttf")).ok()?;
        let mut f = Font { file, em: 1.0, long_offsets: false, wide_glyphs: 1, glyf: 0, loca: 0, hmtx: 0, cmap: 0, ascent: 0.0, descent: 0.0 };
        let table = |tag: &[u8]| (0..f.u16(4)).map(|i| 12 + i * 16).find(|t| f.file.get(*t..*t + 4) == Some(tag)).map(|t| f.u32(t + 8));
        let (head, hhea, cmap) = (table(b"head")?, table(b"hhea")?, table(b"cmap")?);
        (f.glyf, f.loca, f.hmtx) = (table(b"glyf")?, table(b"loca")?, table(b"hmtx")?);
        f.cmap = (0..f.u16(cmap + 2)).map(|i| cmap + f.u32(cmap + 8 + i * 8)).find(|t| f.u16(*t) == 4)?;
        f.em = f.u16(head + 18).max(1) as f32;
        f.long_offsets = f.u16(head + 50) == 1;
        f.wide_glyphs = f.u16(hhea + 34).max(1);
        (f.ascent, f.descent) = (f.i16(hhea + 4) / f.em, -f.i16(hhea + 6) / f.em);
        Some(f)
    }
    fn byte(&self, at: usize) -> usize {
        self.file.get(at).copied().unwrap_or(0) as usize
    }
    fn u16(&self, at: usize) -> usize {
        self.byte(at) << 8 | self.byte(at + 1)
    }
    fn u32(&self, at: usize) -> usize {
        self.u16(at) << 16 | self.u16(at + 2)
    }
    fn i16(&self, at: usize) -> f32 {
        self.u16(at) as u16 as i16 as f32
    }

    fn glyph(&self, c: u32) -> usize {
        let (c, t) = (c as usize, self.cmap);
        let count = self.u16(t + 6) / 2;
        let Some(i) = (0..count).find(|i| self.u16(t + 14 + i * 2) >= c).filter(|_| c < 0xFFFF) else { return 0 };
        let start = self.u16(t + 16 + (count + i) * 2);
        let (delta, range_at) = (self.u16(t + 16 + (count * 2 + i) * 2), t + 16 + (count * 3 + i) * 2);
        let range = self.u16(range_at);
        match (c >= start, range) {
            (false, _) => 0,
            (_, 0) => (c + delta) & 0xFFFF,
            _ => match self.u16(range_at + range + (c - start) * 2) {
                0 => 0,
                g => (g + delta) & 0xFFFF,
            },
        }
    }
    fn advance(&self, glyph: usize) -> f32 {
        self.u16(self.hmtx + glyph.min(self.wide_glyphs - 1) * 4) as f32 / self.em
    }

    fn outline(&self, glyph: usize, x: f32, y: f32, depth: usize, out: &mut PathBuilder) {
        let offset = |g: usize| if self.long_offsets { self.u32(self.loca + g * 4) } else { self.u16(self.loca + g * 2) * 2 };
        let (start, end) = (offset(glyph), offset(glyph + 1));
        if end <= start || depth > 4 {
            return;
        }
        let g = self.glyf + start;
        let contours = self.i16(g);
        let mut at = g + 10;
        if contours < 0.0 {
            loop {
                let flags = self.u16(at);
                let part = self.u16(at + 2);
                let (dx, dy) = if flags & 1 > 0 { (self.i16(at + 4), self.i16(at + 6)) } else { (self.byte(at + 4) as u8 as i8 as f32, self.byte(at + 5) as u8 as i8 as f32) };
                self.outline(part, x + dx / self.em, y - dy / self.em, depth + 1, out);
                at += if flags & 1 > 0 { 8 } else { 6 };
                at += if flags & 8 > 0 { 2 } else if flags & 0x40 > 0 { 4 } else if flags & 0x80 > 0 { 8 } else { 0 };
                if flags & 0x20 == 0 {
                    return;
                }
            }
        }
        let ends: Vec<usize> = (0..contours as usize).map(|i| self.u16(at + i * 2)).collect();
        let count = ends.last().map_or(0, |e| e + 1);
        at += ends.len() * 2;
        at += 2 + self.u16(at);
        let mut flags = Vec::with_capacity(count);
        while flags.len() < count {
            let flag = self.byte(at);
            let times = if flag & 8 > 0 { self.byte(at + 1) + 1 } else { 1 };
            at += if flag & 8 > 0 { 2 } else { 1 };
            flags.extend(std::iter::repeat_n(flag, times));
        }
        let mut axis = |short: usize, same: usize| -> Vec<f32> {
            let mut v = 0.0;
            flags.iter().take(count).map(|f| {
                if f & short > 0 {
                    v += self.byte(at) as f32 * if f & same > 0 { 1.0 } else { -1.0 };
                    at += 1;
                } else if f & same == 0 {
                    v += self.i16(at);
                    at += 2;
                }
                v / self.em
            }).collect()
        };
        let (xs, ys) = (axis(2, 16), axis(4, 32));
        let mut from = 0;
        for end in ends {
            let points: Vec<_> = (from..=end).filter(|i| *i < count).map(|i| (x + xs[i], y - ys[i], flags[i] & 1 > 0)).collect();
            contour(&points, out);
            from = end + 1;
        }
    }
}

thread_local!(static FONTS: [Option<Font>; 4] = ["DejaVuSans", "DejaVuSans-Bold", "DejaVuSansMono", "DejaVuSansMono-Bold"].map(Font::load));

fn with<R>(bold: bool, mono: bool, get: impl FnOnce(&Font) -> R) -> Option<R> {
    FONTS.with(|f| f[(mono as usize) << 1 | bold as usize].as_ref().map(get))
}

pub fn mono(bold: bool) -> (f32, f32, f32) {
    with(bold, true, |f| (f.advance(f.glyph('0' as u32)), f.ascent, f.descent)).unwrap_or((0.6, 0.9, 0.25))
}
pub fn has_mono_glyph(glyph: u16, bold: bool) -> bool {
    with(bold, true, |f| f.glyph(glyph as u32) > 0).unwrap_or(glyph < 128)
}
pub fn mono_glyph(glyph: u16, bold: bool) -> Option<Vec<P>> {
    with(bold, true, |f| {
        let mut shape = PathBuilder::new();
        f.outline(f.glyph(glyph as u32), 0.0, 0.0, 0, &mut shape);
        (!shape.0.is_empty()).then_some(shape.0)
    })?
}
pub fn line(text: &str, bold: bool, mono: bool) -> Option<Shaped> {
    with(bold, mono, |f| {
        let (mut shape, mut cells, mut x) = (PathBuilder::new(), Vec::new(), 0.0);
        for (start, c) in text.char_indices() {
            let glyph = f.glyph(if c.is_control() { 32 } else { c as u32 });
            f.outline(glyph, x, 0.0, 0, &mut shape);
            let next = x + f.advance(glyph);
            cells.push(Cell { start: start as u32, end: (start + c.len_utf8()) as u32, x0: x, x1: next });
            x = next;
        }
        Shaped { shape: shape.0, cells, width: x }
    })
}
