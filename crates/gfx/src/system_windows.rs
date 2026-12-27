//! Windows itself lays out what Inter does not have (GDI with Uniscribe): it finds a font for each script, joins Arabic letters
//! and puts text that runs to the left into the right order. It hands out outlines, so that text looks the same at every size.

use crate::layout::{Cell, Shaped};
use crate::path::PathBuilder;
use crate::raster::P;
use crate::Point;
use std::ffi::c_void;
use std::ptr::{null, null_mut};

/// Outlines are asked for at this size, which leaves nothing of the rounding to whole pixels.
const EM: i32 = 1024;

type Handle = *mut c_void;
#[repr(C)]
struct LogFont {
    height: i32,
    width: i32,
    escapement: i32,
    orientation: i32,
    weight: i32,
    italic: u8,
    underline: u8,
    strike_out: u8,
    charset: u8,
    out_precision: u8,
    clip_precision: u8,
    quality: u8,
    pitch_and_family: u8,
    face: [u16; 32],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Xy {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Default)]
struct TextMetric {
    height: i32,
    ascent: i32,
    descent: i32,
    /// Everything else
    more: [i32; 13],
}

crate::late! { "gdi32.dll":
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
    fn CreateFontIndirectW(font: *const LogFont) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn SetTextAlign(dc: Handle, align: u32) -> u32;
    fn GetTextFaceW(dc: Handle, count: i32, face: *mut u16) -> i32;
    fn GetTextMetricsW(dc: Handle, metric: *mut TextMetric) -> i32;
    fn GetTextExtentPoint32W(dc: Handle, text: *const u16, count: i32, size: *mut Xy) -> i32;
    fn GetGlyphIndicesW(dc: Handle, text: *const u16, count: i32, glyphs: *mut u16, flags: u32) -> u32;
    fn TextOutW(dc: Handle, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn BeginPath(dc: Handle) -> i32;
    fn EndPath(dc: Handle) -> i32;
    fn AbortPath(dc: Handle) -> i32;
    fn GetPath(dc: Handle, points: *mut Xy, kinds: *mut u8, count: i32) -> i32;
}
crate::late! { "usp10.dll":
    fn ScriptStringAnalyse(
        dc: Handle, text: *const c_void, count: i32, glyphs: i32, charset: i32, flags: u32, width: i32, control: *const c_void, state: *const c_void,
        dx: *const i32, tabs: *const c_void, class: *const u8, result: *mut Handle,
    ) -> i32;
    fn ScriptStringOut(string: Handle, x: i32, y: i32, options: u32, rect: *const c_void, from: i32, to: i32, disabled: i32) -> i32;
    fn ScriptStringCPtoX(string: Handle, index: i32, trailing: i32, x: *mut i32) -> i32;
    fn ScriptString_pSize(string: Handle) -> *const Xy;
    fn ScriptStringFree(string: *mut Handle) -> i32;
}

/// A place to draw text with its four fonts. It stays as long as its thread.
struct Fonts {
    dc: Handle,
    fonts: [Handle; 4],
    mono: [(f32, f32, f32); 2],
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

impl Fonts {
    /// If something fails here, the handles are null, and all functions of GDI then do nothing.
    fn new() -> Fonts {
        // SAFETY: plain calls with structures that live long enough.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            SetBkMode(dc, 1); // Without a background, which would be a part of the outline
            SetTextAlign(dc, 24); // From the baseline
            let make = |bold: bool, names: &[&str]| {
                let mut font = null_mut();
                for name in names {
                    let mut face = [0u16; 32];
                    let name = wide(name);
                    face[..name.len()].copy_from_slice(&name);
                    let (weight, pitch) = (if bold { 700 } else { 400 }, if names.len() > 1 { 1 | 0x30 } else { 0 });
                    let wanted = LogFont {
                        height: -EM, width: 0, escapement: 0, orientation: 0, weight, italic: 0, underline: 0, strike_out: 0,
                        charset: 1, out_precision: 4, clip_precision: 0, quality: 4, pitch_and_family: pitch, face,
                    };
                    DeleteObject(font);
                    font = CreateFontIndirectW(&wanted);
                    SelectObject(dc, font);
                    let mut found = [0u16; 32];
                    GetTextFaceW(dc, 32, found.as_mut_ptr());
                    if found == face {
                        break; // Else Windows took a font that it finds similar
                    }
                }
                font
            };
            const MONO: [&str; 3] = ["Cascadia Mono", "Consolas", "Courier New"];
            let fonts = [make(false, &["Segoe UI"]), make(true, &["Segoe UI"]), make(false, &MONO), make(true, &MONO)];
            let mono = [2, 3].map(|n: usize| {
                SelectObject(dc, fonts[n]);
                let (mut metric, mut size) = (TextMetric::default(), Xy::default());
                GetTextMetricsW(dc, &mut metric);
                GetTextExtentPoint32W(dc, wide("0").as_ptr(), 1, &mut size);
                if size.x <= 0 || metric.ascent <= 0 {
                    return (0.6, 0.9, 0.25);
                }
                let em = EM as f32;
                (size.x as f32 / em, metric.ascent as f32 / em, metric.descent as f32 / em)
            });
            Fonts { dc, fonts, mono }
        }
    }

    fn select(&self, bold: bool, mono: bool) -> Handle {
        // SAFETY: both live as long as this.
        unsafe { SelectObject(self.dc, self.fonts[(mono as usize) << 1 | bold as usize]) };
        self.dc
    }

    /// The outline of what is drawn by `draw`, for a font size of 1.
    fn outline(&self, draw: impl FnOnce(Handle)) -> Vec<P> {
        // SAFETY: the lists have as much room as `GetPath` asked for.
        let (points, kinds) = unsafe {
            BeginPath(self.dc);
            draw(self.dc);
            EndPath(self.dc);
            let count = GetPath(self.dc, null_mut(), null_mut(), 0).max(0) as usize;
            let (mut points, mut kinds) = (vec![Xy::default(); count], vec![0u8; count]);
            if count > 0 && GetPath(self.dc, points.as_mut_ptr(), kinds.as_mut_ptr(), count as i32) != count as i32 {
                points.clear();
            }
            AbortPath(self.dc);
            (points, kinds)
        };
        let mut shape = PathBuilder::new();
        let at = |i: usize| points.get(i).map_or(Point::default(), |p| Point::new(p.x as f64 / EM as f64, p.y as f64 / EM as f64));
        let mut i = 0;
        while i < points.len() {
            match kinds[i] & 6 {
                6 => {
                    shape.begin(at(i), true);
                }
                4 => {
                    shape.cubic_to(at(i), at(i + 1), at(i + 2));
                    i += 2;
                }
                _ => {
                    shape.line_to(at(i));
                }
            }
            i += 1;
        }
        shape.0.shrink_to_fit();
        shape.0
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and nobody else has them. The place goes first, because it holds one of the fonts.
        unsafe {
            DeleteDC(self.dc);
            for font in self.fonts {
                DeleteObject(font);
            }
        }
    }
}

thread_local!(static FONTS: Fonts = Fonts::new());

pub fn mono(bold: bool) -> (f32, f32, f32) {
    FONTS.with(|f| f.mono[bold as usize])
}

pub fn has_mono_glyph(glyph: u16, bold: bool) -> bool {
    FONTS.with(|f| {
        let mut index = 0xFFFF;
        // SAFETY: one character in, one number out.
        unsafe { GetGlyphIndicesW(f.select(bold, true), &glyph, 1, &mut index, 1) };
        index != 0xFFFF
    })
}

pub fn mono_glyph(glyph: u16, bold: bool) -> Option<Vec<P>> {
    FONTS.with(|f| {
        f.select(bold, true);
        // SAFETY: one character.
        let shape = f.outline(|dc| unsafe {
            TextOutW(dc, 0, 0, &glyph, 1);
        });
        (!shape.is_empty()).then_some(shape)
    })
}

pub fn line(text: &str, bold: bool, mono: bool) -> Option<Shaped> {
    // Breaks and tabs would be drawn as boxes.
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let units = wide(&clean);
    if units.is_empty() {
        return None;
    }
    let count = i32::try_from(units.len()).ok()?;
    FONTS.with(|f| {
        let dc = f.select(bold, mono);
        let mut string = null_mut();
        // Glyphs, with other fonts for what this one does not have
        const FLAGS: u32 = 0x80 | 0x20 | 0x1000;
        // SAFETY: the text lives longer than the string, which is freed below.
        unsafe {
            let result = ScriptStringAnalyse(dc, units.as_ptr().cast(), count, count * 3 / 2 + 16, -1, FLAGS, 0, null(), null(), null(), null(), null(), &mut string);
            if result < 0 || string.is_null() {
                return None;
            }
            let size = ScriptString_pSize(string);
            let width = if size.is_null() { 0 } else { (*size).x };
            let em = EM as f32;
            let place = |index: usize, trailing: bool| {
                let mut x = 0;
                ScriptStringCPtoX(string, index as i32, trailing as i32, &mut x);
                x as f32 / em
            };
            let mut cells = Vec::with_capacity(units.len());
            let mut unit = 0;
            for ((start, c), clean) in text.char_indices().zip(clean.chars()) {
                let last = unit + clean.len_utf16() - 1;
                cells.push(Cell { start: start as u32, end: (start + c.len_utf8()) as u32, x0: place(unit, false), x1: place(last, true) });
                unit = last + 1;
            }
            let shape = f.outline(|_| {
                ScriptStringOut(string, 0, 0, 0, null(), 0, 0, 0);
            });
            ScriptStringFree(&mut string);
            let blank = clean.chars().all(char::is_whitespace);
            (width > 0 && (blank || !shape.is_empty())).then_some(Shaped { shape, cells, width: width as f32 / em })
        }
    })
}
