//! Fills shapes into a small tile, with the exact share of each pixel that a shape covers. One tile is 64 pixels wide, so that one
//! number per row can remember which pixels an edge goes through. Everything between two of them is filled at once.

use crate::geom::between;
use std::ops::Range;

pub const TILE: usize = 64;
/// One more for an edge that ends exactly at the right side, and one that keeps the compiler from checking.
const WIDTH: usize = TILE + 2;

/// A point of a flattened outline in pixels. NaN ends a figure.
pub type P = [f32; 2];
pub const END: P = [f32::NAN, 0.0];

/// A part of a tile, in its own pixels. Always within it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}
impl Clip {
    pub const ALL: Clip = Clip { x0: 0, y0: 0, x1: TILE, y1: TILE };

    pub fn and(self, o: Clip) -> Clip {
        Clip { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) }
    }
    /// The smallest one with both in it.
    pub fn with(self, o: Clip) -> Clip {
        Clip { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
}

/// Edges are cut at `top` and `bottom`, and only what is in the rows from `first` to `last` and not right of `right` is noted.
struct Ends {
    top: f32,
    bottom: f32,
    first: f32,
    last: f32,
    right: f32,
    rows: Range<usize>,
}

pub struct Raster {
    /// How much each pixel adds to the cover of itself and all pixels on its right.
    cells: Box<[[f32; WIDTH]; TILE]>,
    touched: [u64; TILE],
}

impl Raster {
    pub fn new() -> Self {
        Raster { cells: vec![[0.0; WIDTH]; TILE].into_boxed_slice().try_into().expect("same size"), touched: [0; TILE] }
    }

    /// Adds closed figures. `left` and `top` is where the tile is. Only the pixels in `needed`, a part of `clip`, are right afterwards.
    pub fn add(&mut self, points: &[P], left: f32, top: f32, clip: Clip, needed: Clip) {
        let ends = Ends {
            top: clip.y0 as f32,
            bottom: clip.y1 as f32,
            first: needed.y0 as f32,
            last: needed.y1 as f32,
            right: needed.x1 as f32,
            rows: needed.y0..needed.y1.min(TILE),
        };
        let mut points = points.iter();
        while let Some(&first) = points.next() {
            if first[0].is_nan() {
                continue;
            }
            let start = [first[0] - left, first[1] - top];
            let mut last = start;
            for p in points.by_ref() {
                if p[0].is_nan() {
                    break;
                }
                let next = [p[0] - left, p[1] - top];
                self.edge(last, next, &ends);
                last = next;
            }
            self.edge(last, start, &ends);
        }
    }

    #[inline]
    fn edge(&mut self, a: P, b: P, ends: &Ends) {
        let (a, b, down) = if a[1] <= b[1] { (a, b, 1.0) } else { (b, a, -1.0) };
        if a[1] >= ends.last || b[1] <= ends.first || b[1] - a[1] < 1e-6 {
            return;
        }
        const RIGHT: f32 = TILE as f32;
        // An edge changes only what is on its right.
        if a[0] >= ends.right && b[0] >= ends.right {
            return;
        }
        let (y0, y1) = (a[1].max(ends.top), b[1].min(ends.bottom));
        if a[0] <= 0.0 && b[0] <= 0.0 {
            return self.upright(0.0, y0, y1, down, &ends.rows);
        }
        if (a[0] - b[0]).abs() < 1e-5 {
            return self.upright(a[0], y0, y1, down, &ends.rows);
        }
        let slope = (b[0] - a[0]) / (b[1] - a[1]);
        let x_at = |y: f32| {
            let x = a[0] + (y - a[1]) * slope;
            // Rounding must not carry it past its ends.
            if slope > 0.0 { between(x, a[0], b[0]) } else { between(x, b[0], a[0]) }
        };
        let (x0, x1) = (x_at(y0), x_at(y1));
        if x0.min(x1) >= 0.0 && x0.max(x1) <= RIGHT {
            return self.slanted(x0, y0, x1, y1, slope, down, &ends.rows);
        }
        // Left of the tile it counts like its left side, right of it not at all.
        let (at_left, at_right) = (a[1] - a[0] / slope, a[1] + (RIGHT - a[0]) / slope);
        let (enter, leave) = if slope > 0.0 { (at_left, at_right) } else { (at_right, at_left) };
        let (enter, leave) = (between(enter, y0, y1), between(leave, y0, y1));
        if slope > 0.0 {
            self.upright(0.0, y0, enter, down, &ends.rows);
        } else {
            self.upright(0.0, leave, y1, down, &ends.rows);
        }
        if enter < leave {
            self.slanted(x_at(enter).clamp(0.0, RIGHT), enter, x_at(leave).clamp(0.0, RIGHT), leave, slope, down, &ends.rows);
        }
    }

    fn upright(&mut self, x: f32, y0: f32, y1: f32, down: f32, rows: &Range<usize>) {
        if y0 >= y1 {
            return;
        }
        let x = x.max(0.0);
        let cell = whole(x).min(TILE);
        let part = x - cell as f32;
        let bit = if cell < TILE { 3u64 << cell } else { 0 };
        for row in whole(y0).max(rows.start)..above(y1).min(rows.end) {
            let height = (y1.min(row as f32 + 1.0) - y0.max(row as f32)) * down;
            self.touched[row] |= bit;
            let cells = &mut self.cells[row];
            cells[cell] += height * (1.0 - part);
            cells[cell + 1] += height * part;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn slanted(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, slope: f32, down: f32, rows: &Range<usize>) {
        let mut x = x0;
        let last = above(y1).min(TILE);
        for row in whole(y0)..last.min(rows.end) {
            let from = y0.max(row as f32);
            let to = y1.min(row as f32 + 1.0);
            let next = if row + 1 == last { x1 } else { (x + (to - from) * slope).clamp(0.0, TILE as f32) };
            let cover = (to - from) * down;
            let (l, r) = if x < next { (x, next) } else { (next, x) };
            x = next;
            // Each row begins where the one before ended, to the last bit.
            if row < rows.start {
                continue;
            }
            let first = whole(l).min(TILE);
            let end = above(r).max(first + 1).min(TILE + 1);
            let cells = &mut self.cells[row];
            if end - first == 1 {
                let part = (l + r) * 0.5 - first as f32;
                cells[first] += cover * (1.0 - part);
                cells[first + 1] += cover * part;
            } else {
                // The share left of each pixel's right side, as a sum of small trapezoids.
                let per = cover / (r - l);
                let head = first as f32 + 1.0 - l;
                let mut before = 0.5 * per * head * head;
                cells[first] += before;
                for (i, cell) in cells[first + 1..end - 1].iter_mut().enumerate() {
                    let area = per * (head + i as f32 + 0.5);
                    *cell += area - before;
                    before = area;
                }
                let tail = r - (end - 1) as f32;
                let area = cover - 0.5 * per * tail * tail;
                cells[end - 1] += area - before;
                cells[end] += cover - area;
            }
            // One more than the last, which gets the rest.
            let bits = (end + 1 - first).min(64) as u32;
            if first < TILE {
                self.touched[row] |= (u64::MAX >> (64 - bits)) << first;
            }
        }
    }

    /// Hands out what is covered in this part, from 1 to 255, and is empty afterwards. The part must have all rows that were needed.
    #[inline]
    pub fn sweep(&mut self, clip: Clip, mut span: impl FnMut(usize, usize, usize, u32)) {
        for row in clip.y0..clip.y1 {
            let mut bits = std::mem::take(&mut self.touched[row]);
            if bits == 0 {
                continue;
            }
            let cells = &mut self.cells[row];
            let (mut sum, mut x) = (0.0f32, 0);
            let limit = clip.x1;
            while bits != 0 {
                let next = bits.trailing_zeros() as usize;
                if next >= limit {
                    cells[next..].fill(0.0);
                    break;
                }
                if next > x {
                    let alpha = alpha(sum);
                    let (from, to) = (x.max(clip.x0), next.min(limit));
                    if alpha > 0 && from < to {
                        span(row, from, to, alpha);
                    }
                }
                let run = (!(bits >> next)).trailing_zeros() as usize;
                let run = run.min(TILE - next);
                for (i, cell) in cells[next..next + run].iter_mut().enumerate() {
                    sum += std::mem::take(cell);
                    let (at, alpha) = (next + i, alpha(sum));
                    if alpha > 0 && at >= clip.x0 && at < limit {
                        span(row, at, at + 1, alpha);
                    }
                }
                x = next + run;
                bits = if x < 64 { bits & (u64::MAX << x) } else { 0 };
            }
            if x < limit {
                let alpha = alpha(sum);
                if alpha > 0 {
                    span(row, x.max(clip.x0), limit, alpha);
                }
            }
            cells[TILE] = 0.0;
            cells[TILE + 1] = 0.0;
        }
    }
}

/// Without the part behind the point. For everything that lies in a tile, so from 0 to 64.
#[inline]
fn whole(v: f32) -> usize {
    // What is not a number or negative becomes 0, and a rounded number of that size always fits.
    let v = if v > 0.0 { v.min(1000.0) } else { 0.0 };
    // SAFETY: from 0 to 1000
    unsafe { v.to_int_unchecked::<i32>() as usize }
}
/// The next whole number, if it is not one. The processors of 2005 cannot do this by themselves, and a call takes long.
#[inline]
fn above(v: f32) -> usize {
    let below = whole(v);
    below + ((below as i32 as f32) < v) as usize
}

/// From 0 to 255.
#[inline]
fn alpha(cover: f32) -> u32 {
    let share = cover.abs() * 255.0 + 0.5;
    let share = if share < 255.0 { share } else { 255.0 };
    // SAFETY: from 0 to 255, also if it is not a number
    unsafe { share.to_int_unchecked::<i32>() as u32 }
}
