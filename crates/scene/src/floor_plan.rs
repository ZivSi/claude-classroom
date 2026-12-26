//! Decides where each table stands. It is worked out anew from the current lengths for every picture, so while one
//! table grows, the others make room at the same speed and nothing ever touches.

use crate::account_table::AccountTable;
use crate::iso::{Camera, P3};
use crate::lounge::Lounge;
use crate::place::Place;
use classroom_gfx::{Point, Size};

const GAP: f64 = 14.0;
const SOFA_GAP: f64 = 70.0;

/// How the room is arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub per_row: usize,
    /// The sofa stands behind the tables instead of beside them.
    pub sofa_behind: bool,
}

impl Default for Layout {
    fn default() -> Layout {
        Layout { per_row: 1, sofa_behind: false }
    }
}

/// Which place: the number of a table, or the sofa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Table(usize),
    Sofa,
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
    for per_row in 1..=sizes.len() {
        let tables = measure(sizes.chunks(per_row));
        for sofa_behind in [false, true] {
            let (w, h) = match side {
                Some(side) if sofa_behind => (tables.w.max(side.w), tables.h + SOFA_GAP + side.h),
                Some(side) => (tables.w + SOFA_GAP + side.w, tables.h.max(side.h)),
                None => (tables.w, tables.h),
            };
            let scale = max_scale.min((space.w / w).min(space.h / h));
            if scale > largest {
                (best, largest) = (Layout { per_row, sofa_behind }, scale);
            }
        }
    }
    best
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
    if let Some(sofa) = sofa {
        // Away from the tables: to the right of them all, or behind them all.
        let bounds = sofa.bounds(straight);
        let corner = if layout.sofa_behind { Point::new(right - bounds.w, top - SOFA_GAP - bounds.h) } else { Point::new(right + SOFA_GAP, -bounds.h / 2.0) };
        result.push((Which::Sofa, Camera::floor_at(corner - bounds.top_left() + straight.project(sofa.center()))));
    }
    result
}
