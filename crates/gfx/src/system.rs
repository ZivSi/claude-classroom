//! Fonts of the computer: one with equally wide characters, and whatever Inter does not have.

#[cfg(windows)]
#[path = "system_windows.rs"]
mod platform;
#[cfg(target_family = "wasm")]
#[path = "system_browser.rs"]
mod platform;
#[cfg(not(any(windows, target_family = "wasm")))]
#[path = "system_other.rs"]
mod platform;

use crate::cache::Cache;
use crate::layout::Shaped;
use crate::raster::P;
use std::cell::RefCell;
use std::rc::Rc;

type Shape = Option<Rc<[P]>>;
thread_local! {
    static GLYPHS: RefCell<Cache<(u16, bool), Shape>> = RefCell::new(Cache::new(100_000));
    static KNOWN: RefCell<Cache<(u16, bool), bool>> = RefCell::new(Cache::new(500));
}

pub fn forget() {
    GLYPHS.with_borrow_mut(Cache::clear);
}

/// The width of each character, for a font size of 1.
pub fn mono_advance(bold: bool) -> f32 {
    platform::mono(bold).0
}
/// How far the lines reach above and below the baseline, for a font size of 1.
pub fn mono_metrics(bold: bool) -> (f64, f64) {
    let (_, ascent, descent) = platform::mono(bold);
    (ascent as f64, descent as f64)
}
/// Whether a character can stand by itself. Text that runs to the left, joined letters and accents need the whole line,
/// even if the font has them.
pub fn has_mono_glyph(glyph: u16, bold: bool) -> bool {
    if matches!(glyph, 0x300..=0x36F | 0x590..=0x10FF | 0x1780..=0x18AF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE) {
        return false;
    }
    KNOWN.with_borrow_mut(|all| {
        all.get(&(glyph, bold), |_| 1).unwrap_or_else(|| {
            let known = platform::has_mono_glyph(glyph, bold);
            all.add((glyph, bold), known, 1);
            known
        })
    })
}
/// The outline of a character for a font size of 1, with its baseline at 0.
pub fn mono_glyph(glyph: u16, bold: bool) -> Shape {
    let size = |s: &Shape| 40 + s.as_ref().map_or(0, |s| s.len() * 8);
    GLYPHS.with_borrow_mut(|all| {
        all.get(&(glyph, bold), size).unwrap_or_else(|| {
            let shape: Shape = platform::mono_glyph(glyph, bold).map(Into::into);
            all.add((glyph, bold), shape.clone(), size(&shape));
            shape
        })
    })
}
/// A whole line in any script, in the right order. None if the system cannot do it.
pub fn line(text: &str, bold: bool, mono: bool) -> Option<Shaped> {
    platform::line(text, bold, mono)
}
