//! Decides where each table stands. It is worked out anew from the current lengths for every picture, so while one
//! table grows, the others make room at the same speed and nothing ever touches.

use crate::account_table::AccountTable;
use crate::iso::{Camera, P3};
use crate::lounge::Lounge;
use crate::place::Place;
use crate::whiteboard::{self, Side};
use classroom_gfx::{Point, Rect, Size};

const GAP: f64 = 14.0;
const SOFA_GAP: f64 = 70.0;

/// How the room is arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub per_row: usize,
    /// The sofa stands behind the tables instead of beside them.
    pub sofa_behind: bool,
    /// Where the whiteboard stands: see `whiteboard::beside`.
    pub board: Side,
    /// How large it is: see `whiteboard::size`.
    pub board_size: u8,
}

impl Default for Layout {
    fn default() -> Layout {
        Layout { per_row: 1, sofa_behind: false, board: 0, board_size: 0 }
    }
}

/// Which place: the number of a table, or the sofa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Table(usize),
    Sofa,
    Board,
}

/// How wide and high rows of tables are together.
fn measure(rows: std::slice::Chunks<Size>) -> Size {
    let gaps = GAP * (rows.len() as f64 - 1.0);
    let mut all = Size::new(0.0, gaps);
    for row in rows {
        all.w = all.w.max(width(row));
        all.h += row.iter().fold(0.0, |h: f64, b| h.max(b.h));
    }
    all
}

fn width(row: &[Size]) -> f64 {
    row.iter().map(|b| b.w).sum::<f64>() + GAP * (row.len() as f64 - 1.0)
}

/// How many tables fit in a row so that they are shown largest. Always for the unturned room: otherwise tables would
/// swap places while turning. Uses the final lengths, so that it changes once and not halfway through growing.
pub fn choose(all: &[AccountTable], sofa: Option<&Lounge>, space: Size, max_scale: f64) -> Layout {
    let straight = Camera::new(0.0);
    let sizes: Vec<Size> = all.iter().map(|t| t.final_bounds(straight).size()).collect();
    let side = sofa.map(|s| s.final_bounds(straight).size());
    let mut best = Layout::default();
    let mut largest = f64::MIN;
    let mut best_without = None;
    for per_row in 1..=sizes.len() {
        let tables = measure(sizes.chunks(per_row));
        for sofa_behind in [false, true] {
            let floor = Rect::new(-tables.w / 2.0, -tables.h / 2.0, tables.w, tables.h);
            let sofa = side.map(|side| (rect(sofa_at(floor, side, sofa_behind), side), sofa_behind));
            // The whiteboard only takes room that is free, or almost. It is larger where that costs nothing.
            for (board_size, board) in (0..5).flat_map(|size| (0..3).map(move |side| (size, side))) {
                let size = whiteboard::bounds(straight, board_size).size();
                let Some(at) = whiteboard::beside(board, floor, sofa, size) else { continue };
                let all = sofa.iter().fold(floor.union(rect(at, size)), |all, s| all.union(s.0));
                let scale = max_scale.min((space.w / all.w).min(space.h / all.h));
                if board_size == 0 && scale * whiteboard::size(0) < 0.6 {
                    continue; // Too small to be read.
                }
                let is_same = best.per_row == per_row && best.sofa_behind == sofa_behind;
                if scale > largest * if is_same && board_size > best.board_size { 0.99 } else { 1.0 } {
                    (best, largest) = (Layout { per_row, sofa_behind, board, board_size }, largest.max(scale));
                }
            }
        }
        // Without a sofa, the tables of a small window do not have to leave room for a whiteboard that nobody could read.
        let scale = max_scale.min((space.w / tables.w).min(space.h / tables.h));
        if sofa.is_none() && largest < 0.0 && best_without.is_none_or(|b: (f64, usize)| scale > b.0) {
            best_without = Some((scale, per_row));
        }
    }
    match best_without {
        Some((_, per_row)) if largest < 0.0 => Layout { per_row, board: whiteboard::NOWHERE, ..Layout::default() },
        _ => best,
    }
}

fn rect(at: Point, size: Size) -> Rect {
    Rect::from_size(size).translate(at)
}

/// The top left corner of the sofa: away from the tables, to the right of them all, or behind them all.
fn sofa_at(tables: Rect, sofa: Size, behind: bool) -> Point {
    if behind { Point::new(tables.right() - sofa.w, tables.y - SOFA_GAP - sofa.h) } else { Point::new(tables.right() + SOFA_GAP, -sofa.h / 2.0) }
}

/// Where the middle of each place is on the floor of the room.
pub fn make(all: &[AccountTable], sofa: Option<&Lounge>, layout: Layout) -> Vec<(Which, P3)> {
    let mut result = Vec::with_capacity(all.len() + 1);
    if all.is_empty() {
        result.extend(sofa.map(|_| (Which::Sofa, P3::default())));
        return result;
    }
    let straight = Camera::new(0.0);
    let per_row = layout.per_row.max(1);
    let bounds: Vec<_> = all.iter().map(|t| t.bounds(straight)).collect();
    let sizes: Vec<Size> = bounds.iter().map(|b| b.size()).collect();
    let mut right = 0f64;
    let mut y = -measure(sizes.chunks(per_row)).h / 2.0;
    let top = y;
    for (i, row) in sizes.chunks(per_row).enumerate() {
        let mut x = -width(row) / 2.0;
        for n in i * per_row..i * per_row + row.len() {
            result.push((Which::Table(n), Camera::floor_at(Point::new(x, y) - bounds[n].top_left() + straight.project(all[n].center()))));
            x += sizes[n].w + GAP;
        }
        right = right.max(x - GAP);
        y += row.iter().fold(0.0, |h: f64, b| h.max(b.h)) + GAP;
    }
    let tables = Rect::new(-right, top, right * 2.0, top * -2.0);
    let mut beside = None;
    if let Some(sofa) = sofa {
        let bounds = sofa.bounds(straight);
        let corner = sofa_at(tables, bounds.size(), layout.sofa_behind);
        beside = Some((rect(corner, bounds.size()), layout.sofa_behind));
        result.push((Which::Sofa, Camera::floor_at(corner - bounds.top_left() + straight.project(sofa.center()))));
    }
    let bounds = whiteboard::bounds(straight, layout.board_size);
    if let Some(corner) = whiteboard::beside(layout.board, tables, beside, bounds.size()) {
        result.push((Which::Board, Camera::floor_at(corner - bounds.top_left() + straight.project(whiteboard::center(layout.board_size)))));
    }
    result
}
