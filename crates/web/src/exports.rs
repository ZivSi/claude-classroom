//! The functions for the page's script. Texts go through memory: the script asks for space with `space`, writes UTF-8 there, and says how
//! long it is. What the page has to say waits at `said` after `take`.

use crate::page::Page;
use classroom_gfx::Point;
use std::cell::RefCell;

struct Shared {
    page: Page,
    input: Vec<u8>,
    said: String,
    preview: Vec<u32>,
}

thread_local!(static SHARED: RefCell<Shared> = RefCell::new(Shared { page: Page::new(), input: Vec::new(), said: String::new(), preview: Vec::new() }));

fn with<R: Default>(run: impl FnOnce(&mut Shared) -> R) -> R {
    // The script never calls while a call is running, so it is always free.
    SHARED.with(|s| s.try_borrow_mut().map(|mut s| run(&mut s)).unwrap_or_default())
}

fn page<R: Default>(run: impl FnOnce(&mut Page) -> R) -> R {
    with(|s| run(&mut s.page))
}

/// Runs something with the text that the script wrote, and lets go of a large one.
fn with_input<R: Default>(length: usize, run: impl FnOnce(&mut Page, &[u8]) -> R) -> R {
    with(|s| {
        let input = std::mem::take(&mut s.input);
        run(&mut s.page, input.get(..length).unwrap_or_default())
    })
}

thread_local!(static FAILED: RefCell<String> = const { RefCell::new(String::new()) });

/// Keeps the words of a panic for the script: in a browser, it only ends as "unreachable".
fn listen_to_panics() {
    std::panic::set_hook(Box::new(|panic| {
        let place = panic.location().map_or_else(String::new, |place| format!(" at {}:{}", place.file(), place.line()));
        FAILED.with(|f| f.replace(format!("{}{place}", panic.payload_as_str().unwrap_or("without words"))));
    }));
}

/// Once, before anything else.
#[no_mangle]
extern "C" fn begin() {
    listen_to_panics();
}

/// After something has gone wrong: how long the words are that wait at `failed_at`.
#[no_mangle]
extern "C" fn failed() -> usize {
    FAILED.with(|f| f.borrow().len())
}

#[no_mangle]
extern "C" fn failed_at() -> *const u8 {
    FAILED.with(|f| f.borrow().as_ptr())
}

#[no_mangle]
extern "C" fn space(length: usize) -> *mut u8 {
    with(|s| {
        s.input = vec![0; length];
        Some(s.input.as_mut_ptr())
    })
    .unwrap_or(std::ptr::null_mut())
}

/// A whole `RoomState`. False if it is not understood; then everything stays as it was.
#[no_mangle]
extern "C" fn set_state(length: usize) -> bool {
    with_input(length, Page::set_state)
}

/// Nobody has seen the page for a while. The next state shows everybody where they are now.
#[no_mangle]
extern "C" fn skip_ahead() {
    page(|p| p.scene.skip_ahead())
}

/// A `Command` of a card.
#[no_mangle]
extern "C" fn command(length: usize) {
    with_input(length, Page::command)
}

/// In pixels, and pixels per unit.
#[no_mangle]
extern "C" fn resize(width: u32, height: u32, scale: f64) {
    page(|p| p.resize(width, height, scale))
}

/// How much the card covers, in units: at the right side, or at the bottom of a narrow page. `top`: where the header ends, if it is high.
#[no_mangle]
extern "C" fn covered(right: f64, bottom: f64, top: f64) {
    page(|p| p.set_covered(right, bottom, top))
}

/// Draws. Returns after how many milliseconds the next picture is due.
#[no_mangle]
extern "C" fn draw() -> f64 {
    page(Page::draw)
}

/// Whether something changed, so that the next picture should come at once.
#[no_mangle]
extern "C" fn is_stale() -> bool {
    page(|p| p.is_stale())
}

/// The picture: four bytes for each pixel.
#[no_mangle]
extern "C" fn pixels() -> *const u32 {
    page(|p| Some(p.pixels().as_ptr())).unwrap_or(std::ptr::null())
}

/// What the last `draw` changed: x, y, width and height of each area.
#[no_mangle]
extern "C" fn areas() -> *const u32 {
    page(|p| Some(p.areas().as_ptr().cast())).unwrap_or(std::ptr::null())
}
#[no_mangle]
extern "C" fn area_count() -> usize {
    page(|p| p.areas().len())
}

#[no_mangle]
extern "C" fn pressed(x: f64, y: f64, right: bool, ctrl: bool) {
    page(|p| p.pressed(Point::new(x, y), right, ctrl))
}
#[no_mangle]
extern "C" fn moved(x: f64, y: f64) {
    page(|p| p.moved(Point::new(x, y)))
}
#[no_mangle]
extern "C" fn released(x: f64, y: f64, right: bool) {
    page(|p| p.released(Point::new(x, y), right))
}
#[no_mangle]
extern "C" fn left() {
    page(|p| p.scene.pointer_left())
}
#[no_mangle]
extern "C" fn offline() {
    page(Page::offline)
}
#[no_mangle]
extern "C" fn lost() {
    page(Page::lost)
}
#[no_mangle]
extern "C" fn wheel(x: f64, y: f64, by: f64) {
    page(|p| p.wheel(Point::new(x, y), by))
}
/// 0: arrow, 1: hand, 2: moving, 3: turning.
#[no_mangle]
extern "C" fn cursor() -> u32 {
    page(|p| p.scene.cursor() as u32)
}

/// What the page has to say since the last time, as JSON (`News`). Returns its length, or 0 for nothing.
#[no_mangle]
extern "C" fn take() -> usize {
    with(|s| {
        s.said = s.page.take();
        s.said.len()
    })
}
#[no_mangle]
extern "C" fn said() -> *const u8 {
    with(|s| Some(s.said.as_ptr())).unwrap_or(std::ptr::null())
}

/// A small picture of a theme, 110 by 100 units.
#[no_mangle]
extern "C" fn preview(theme: usize, width: u32, height: u32, scale: f64) -> *const u32 {
    with(|s| {
        s.preview = crate::page::preview(theme, width, height, scale);
        Some(s.preview.as_ptr())
    })
    .unwrap_or(std::ptr::null())
}

/// The face of the session whose key the script wrote, 44 by 44 units.
#[no_mangle]
extern "C" fn face(length: usize, width: u32, scale: f64) -> *const u32 {
    let pixels = with_input(length, |page, key| page.face(key, width, scale));
    with(|s| {
        s.preview = pixels;
        Some(s.preview.as_ptr())
    })
    .unwrap_or(std::ptr::null())
}
