//! The fonts of a browser. It gives no outlines, only pixels: a text is painted there in a large size, and `trace.rs` finds its outline.

use crate::layout::{Cell, Shaped};
use crate::raster::P;
use crate::trace;

#[link(wasm_import_module = "page")]
unsafe extern "C" {
    /// The width of a text for a font size of 1. `font`: 1 is bold, 2 has equally wide characters.
    fn text_width(text: *const u8, length: usize, font: u32) -> f64;
    /// How far lines reach above (0) or below (1) the baseline, for a font size of 1.
    safe fn text_reach(font: u32, below: u32) -> f64;
    /// Paints a text into `width * height` pixels, black where it has no colour of its own. Red, green, blue and alpha, one byte each.
    fn text_paint(text: *const u8, length: usize, font: u32, size: f64, x: f64, y: f64, width: usize, height: usize, pixels: *mut u8);
}

/// Pixels per em: more than any label has. Of a long line, less is enough.
const SIZE: f64 = 56.0;
const MAX_WIDTH: f64 = 2500.0;

fn font(bold: bool, mono: bool) -> u32 {
    bold as u32 | (mono as u32) << 1
}

fn width(text: &str, font: u32) -> f32 {
    // SAFETY: the page only reads these bytes, during the call.
    let width = unsafe { text_width(text.as_ptr(), text.len(), font) };
    if width.is_finite() { width.clamp(0.0, 1e5) as f32 } else { 0.0 }
}

fn shape(text: &str, font: u32, width: f32) -> Vec<P> {
    let size = SIZE.min(MAX_WIDTH / (width as f64 + 1.0));
    // Letters can reach out of their line.
    let (left, top) = ((size * 0.5).ceil(), (size * 1.3).ceil());
    let (w, h) = ((width as f64 * size + left * 2.0).ceil() as usize, (top + size * 0.6).ceil() as usize);
    if text.trim().is_empty() {
        return Vec::new();
    }
    let mut pixels = vec![0u8; w * h * 4];
    // SAFETY: the page writes exactly `w * h * 4` bytes, during the call.
    unsafe { text_paint(text.as_ptr(), text.len(), font, size, left, top, w, h, pixels.as_mut_ptr()) };
    let mut out = trace::outline(&trace::ink(&pixels, w), w);
    for p in out.iter_mut().filter(|p| !p[0].is_nan()) {
        *p = [(p[0] - left as f32) / size as f32, (p[1] - top as f32) / size as f32];
    }
    out
}

pub fn mono(bold: bool) -> (f32, f32, f32) {
    let font = font(bold, true);
    let reach = |below, usual: f32| Some(text_reach(font, below) as f32).filter(|r| (0.1..3.0).contains(r)).unwrap_or(usual);
    (width("0", font), reach(0, 0.9), reach(1, 0.25))
}

/// The browser takes what is missing from other fonts. That is as good if it is as wide.
pub fn has_mono_glyph(glyph: u16, bold: bool) -> bool {
    let Some(c) = char::from_u32(glyph as u32) else { return false };
    let font = font(bold, true);
    (width(c.encode_utf8(&mut [0; 4]), font) - width("0", font)).abs() < 0.002
}

pub fn mono_glyph(glyph: u16, bold: bool) -> Option<Vec<P>> {
    let c = char::from_u32(glyph as u32)?;
    let font = font(bold, true);
    let mut text = [0; 4];
    let text = c.encode_utf8(&mut text);
    Some(shape(text, font, width(text, font))).filter(|s| !s.is_empty())
}

pub fn line(text: &str, bold: bool, mono: bool) -> Option<Shaped> {
    // More than any label shows.
    let text = crate::layout::cut(text, 800);
    let font = font(bold, mono);
    let all = width(text, font);
    let mut x = 0.0;
    let cells = text.char_indices().map(|(start, c)| {
        let end = start + c.len_utf8();
        // Only the widths count for what is cut off, so this is good enough for text that runs to the left.
        let next = width(&text[..end], font).max(x).min(all);
        let cell = Cell { start: start as u32, end: end as u32, x0: x, x1: next };
        x = next;
        cell
    });
    let cells = cells.collect();
    Some(Shaped { shape: shape(text, font, all), cells, width: all })
}
