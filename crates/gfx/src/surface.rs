//! Finds out what changed, and paints that.

use crate::canvas::{Area, Frame, Kind, Op};
use crate::paint::Painter;
use crate::pool::Pool;
use crate::raster::{Clip, TILE};
use crate::{Canvas, Matrix, PixelRect};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Larger windows do not exist. The rest is cut off.
const MAX_SIZE: u32 = 32000;

/// One for each window. It remembers one number for each tile and each operation of the last frame, not its pixels.
pub struct Surface {
    canvas: Canvas,
    width: usize,
    height: usize,
    /// For each tile: a number made of everything that touches it, now and in the last frame. 0 is unknown.
    now: Vec<u64>,
    last: Vec<u64>,
    /// Every operation, now and in the last frame: its number and where it is.
    ops: Vec<(u64, Area)>,
    last_ops: Vec<(u64, Area)>,
    /// For each tile: what changed in it.
    parts: Vec<Clip>,
    /// The size of the last frame.
    last_size: (usize, usize),
    /// For each tile: the first operation that can be seen, and later where its list begins.
    first: Vec<u32>,
    lists: Vec<u32>,
    painter: Painter,
    threads: usize,
    pool: Option<Pool>,
}

impl Default for Surface {
    fn default() -> Self {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
        Surface {
            canvas: Canvas::default(),
            width: 0,
            height: 0,
            now: Vec::new(),
            last: Vec::new(),
            ops: Vec::new(),
            last_ops: Vec::new(),
            parts: Vec::new(),
            last_size: (0, 0),
            first: Vec::new(),
            lists: Vec::new(),
            painter: Painter::new(),
            threads,
            pool: None,
        }
    }
}

struct Target(*mut u32);
// SAFETY: every tile is painted by one thread only, and tiles do not overlap.
unsafe impl Sync for Target {}

impl Surface {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a frame. Size in pixels, and pixels per unit. The canvas stands on the origin of the window.
    pub fn begin(&mut self, width: u32, height: u32, scale: f64) -> &mut Canvas {
        (self.width, self.height) = (width.min(MAX_SIZE) as usize, height.min(MAX_SIZE) as usize);
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        self.canvas.start(self.width as i32, self.height as i32, Matrix::scale(scale, scale));
        &mut self.canvas
    }

    /// At most this many threads, with the one that calls. Normally as many as the computer has, up to 4.
    pub fn set_threads(&mut self, count: usize) {
        self.threads = count.clamp(1, 16);
        self.pool = None;
    }

    /// Paints the frame into a buffer of `width * height` pixels, 0x00RRGGBB, or for a browser the bytes red, green, blue, 255. `buffer_is_kept`: it still has the picture of the last
    /// `finish` in it, else everything is painted. Returns what changed; nothing if the frame looks the same.
    pub fn finish(&mut self, buffer: &mut [u32], buffer_is_kept: bool) -> Vec<PixelRect> {
        let (width, height) = (self.width, self.height);
        if width == 0 || height == 0 || buffer.len() < width * height {
            self.last_size = (0, 0); // The next frame is painted completely.
            return Vec::new();
        }
        let (columns, rows) = (width.div_ceil(TILE), height.div_ceil(TILE));
        let everything = !buffer_is_kept || self.last_size != (width, height);
        self.last_size = (width, height);
        let frame = &self.canvas.frame;
        self.now.clear();
        self.now.resize(columns * rows, SEED);
        std::mem::swap(&mut self.ops, &mut self.last_ops);
        self.ops.clear();
        self.first.clear();
        self.first.resize(columns * rows, 0);

        // Everything that touches a tile makes its number. What is hidden there does not count.
        let mut covers = frame.covers.iter().peekable();
        for (n, op) in frame.ops.iter().enumerate() {
            while let Some((_, area)) = covers.next_if(|c| c.0 as usize <= n) {
                for y in area.y0 as usize / TILE..rows {
                    for x in area.x0 as usize / TILE..columns {
                        let tile = |v: usize, end: usize| (v * TILE) as i32..((v + 1) * TILE).min(end) as i32;
                        let (h, v) = (tile(x, width), tile(y, height));
                        if area.contains(Area { x0: h.start, y0: v.start, x1: h.end, y1: v.end }) {
                            self.now[y * columns + x] = SEED;
                            self.first[y * columns + x] = n as u32;
                        }
                    }
                }
            }
            let number = number(frame, op);
            self.ops.push((number, op.area));
            for_tiles(op.area, columns, |tile| self.now[tile] = mix(self.now[tile], number));
        }

        // The tiles that changed, and what is in them.
        let changed: Vec<u32> = (0..self.now.len()).filter(|t| everything || self.last.get(*t) != Some(&self.now[*t])).map(|t| t as u32).collect();
        std::mem::swap(&mut self.now, &mut self.last);
        if changed.is_empty() {
            return Vec::new();
        }
        self.parts.clear();
        if everything {
            self.parts.resize(columns * rows, Clip::ALL);
        } else {
            self.parts.resize(columns * rows, NOTHING);
            let parts = &mut self.parts;
            differences(&self.last_ops, &self.ops, &mut self.lists, |area| {
                for_tiles(area, columns, |tile| {
                    let (left, top) = ((tile % columns * TILE) as i32, (tile / columns * TILE) as i32);
                    let part = |v: i32, from: i32| (v - from).clamp(0, TILE as i32) as usize;
                    let p = &mut parts[tile];
                    *p = Clip { x0: p.x0.min(part(area.x0, left)), y0: p.y0.min(part(area.y0, top)), x1: p.x1.max(part(area.x1, left)), y1: p.y1.max(part(area.y1, top)) };
                });
            });
        }
        // `now` is free: for each tile, where its list begins and ends.
        let ranges = &mut self.now;
        ranges.clear();
        ranges.resize(columns * rows, u64::MAX);
        changed.iter().for_each(|t| ranges[*t as usize] = 0);
        let first = &self.first;
        for (n, op) in frame.ops.iter().enumerate() {
            for_tiles(op.area, columns, |tile| {
                if ranges[tile] != u64::MAX && n as u32 >= first[tile] {
                    ranges[tile] += 1;
                }
            });
        }
        let mut total = 0;
        for t in &changed {
            let range = &mut ranges[*t as usize];
            let count = *range;
            *range = total << 32 | total;
            total += count;
        }
        self.lists.clear();
        self.lists.resize(total as usize, 0);
        for (n, op) in frame.ops.iter().enumerate() {
            for_tiles(op.area, columns, |tile| {
                if ranges[tile] != u64::MAX && n as u32 >= first[tile] {
                    self.lists[ranges[tile] as u32 as usize] = n as u32;
                    ranges[tile] += 1;
                }
            });
        }

        let (next, target) = (AtomicUsize::new(0), Target(buffer.as_mut_ptr()));
        let (target, lists, ranges, parts, changed_) = (&target, &self.lists, &self.now, &self.parts, &changed);
        let work = |painter: &mut Painter| {
            while let Some(tile) = changed_.get(next.fetch_add(1, Ordering::Relaxed)) {
                let tile = *tile as usize;
                let (left, top) = (tile % columns * TILE, tile / columns * TILE);
                let range = (ranges[tile] >> 32) as usize..ranges[tile] as u32 as usize;
                // If nothing explains the change, all of it is painted.
                let part = if parts[tile].x1 == 0 { Clip::ALL } else { parts[tile] };
                painter.paint(frame, lists[range].iter().map(|n| &frame.ops[*n as usize]), left as i32, top as i32, part, 0xFF00_0000);
                let end = part.x1.min(width - left);
                for (y, row) in painter.tile.iter().enumerate().take(part.y1.min(height - top)).skip(part.y0) {
                    // SAFETY: the buffer has at least width * height pixels, and no other thread has this tile.
                    let out = unsafe { std::slice::from_raw_parts_mut(target.0.add((top + y) * width + left + part.x0), end - part.x0) };
                    for (out, p) in out.iter_mut().zip(&row[part.x0..end]) {
                        *out = for_screen(*p);
                    }
                }
            }
        };
        // To wake the others takes a moment too.
        if self.threads > 1 && changed.len() + self.lists.len() / 8 > 32 && changed.len() > 1 {
            let pool = self.pool.get_or_insert_with(|| Pool::new(self.threads - 1));
            pool.run(&work, &mut self.painter);
        } else {
            work(&mut self.painter);
        }
        if self.lists.capacity() > 65536 && self.lists.capacity() / 4 > self.lists.len() {
            self.lists.shrink_to(self.lists.len() * 2);
        }
        areas(&changed, columns, width, height)
    }
}

#[inline]
fn for_screen(p: u32) -> u32 {
    if cfg!(target_family = "wasm") { 0xFF00_0000 | (p & 0xFF) << 16 | (p & 0xFF00) | (p >> 16 & 0xFF) } else { p & 0x00FF_FFFF }
}

const NOTHING: Clip = Clip { x0: TILE, y0: TILE, x1: 0, y1: 0 };

/// Finds operations that are in both frames in the same order. Hands out where all others are: outside of that, both frames look the same.
/// `places` only lends its memory.
fn differences(last: &[(u64, Area)], now: &[(u64, Area)], places: &mut Vec<u32>, mut each: impl FnMut(Area)) {
    // Where each number of the last frame is, plus 1. If its place is taken, it is in the next free one, so the same numbers follow in order.
    places.clear();
    places.resize((last.len() * 2 + 1).next_power_of_two(), 0);
    let mask = places.len() - 1;
    for (n, (number, _)) in last.iter().enumerate() {
        let mut place = *number as usize & mask;
        while places[place] != 0 {
            place = (place + 1) & mask;
        }
        places[place] = n as u32 + 1;
    }
    let mut at = 0;
    for (number, area) in now {
        let mut place = *number as usize & mask;
        let found = loop {
            match (places[place] as usize).checked_sub(1) {
                Some(n) if n >= at && last[n].0 == *number => break Some(n),
                None => break None,
                _ => place = (place + 1) & mask,
            }
        };
        if let Some(n) = found {
            last[at..n].iter().for_each(|l| each(l.1));
            at = n + 1;
        } else {
            each(*area);
        }
    }
    last[at..].iter().for_each(|l| each(l.1));
}

fn for_tiles(a: Area, columns: usize, mut each: impl FnMut(usize)) {
    // The area is inside of the window and not empty.
    for y in a.y0 as usize / TILE..=(a.y1 - 1) as usize / TILE {
        for x in a.x0 as usize / TILE..=(a.x1 - 1) as usize / TILE {
            each(y * columns + x);
        }
    }
}

/// Neighbouring tiles become one rectangle.
fn areas(changed: &[u32], columns: usize, width: usize, height: usize) -> Vec<PixelRect> {
    let mut all: Vec<PixelRect> = Vec::new();
    // Only the ones in the last row can still grow.
    let mut open = 0;
    let mut i = 0;
    while i < changed.len() {
        let start = changed[i] as usize;
        let (x, y) = (start % columns, start / columns);
        let mut count = 1;
        while i + count < changed.len() && changed[i + count] as usize == start + count && x + count < columns {
            count += 1;
        }
        i += count;
        let (left, top) = ((x * TILE) as u32, (y * TILE) as u32);
        let (w, h) = (((count * TILE).min(width - x * TILE)) as u32, TILE.min(height - y * TILE) as u32);
        while open < all.len() && all[open].y + all[open].h < top {
            open += 1;
        }
        match all[open..].iter_mut().find(|r| r.x == left && r.w == w && r.y + r.h == top) {
            Some(above) => above.h += h,
            None => all.push(PixelRect { x: left, y: top, w, h }),
        }
    }
    all
}

pub(crate) const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// Every bit of both changes about half of the bits of the result.
#[inline]
pub(crate) fn mix(a: u64, b: u64) -> u64 {
    if cfg!(target_family = "wasm") {
        // There, a product of 128 bits takes many steps.
        let r = (a.rotate_left(23) ^ b).wrapping_mul(0xA076_1D64_78BD_642F);
        return r ^ r >> 32;
    }
    let r = (a ^ 0xA076_1D64_78BD_642F) as u128 * (b ^ 0xE703_7ED1_A0B4_28DB) as u128;
    (r as u64 ^ (r >> 64) as u64).wrapping_add(a.rotate_left(23))
}

/// A number for how something looks and where it is.
fn number(frame: &Frame, op: &Op) -> u64 {
    let pair = |a: u32, b: u32| (a as u64) << 32 | b as u64;
    let floats = |a: f32, b: f32| pair(a.to_bits(), b.to_bits());
    let mut h = mix(pair(op.area.x0 as u32, op.area.y0 as u32), pair(op.area.x1 as u32, op.area.y1 as u32));
    h = mix(h, pair(op.color, op.kind as u32));
    let (start, end) = (op.start as usize, op.end as usize);
    match op.kind {
        Kind::Path | Kind::TextPath | Kind::Rect => {
            for p in &frame.points[start..end] {
                h = mix(h, floats(p[0], p[1]));
            }
        }
        Kind::Glyphs => {
            for g in &frame.glyphs[start..end] {
                h = mix(mix(h, g.mask.number), pair(g.x as u32, g.y as u32));
            }
        }
        Kind::Image => {
            let i = &frame.images[start];
            h = mix(mix(h, i.image.number), pair(i.x as u32, i.y as u32));
            h = mix(h, pair(i.right << 16 | i.down, i.opacity));
        }
        Kind::Shadow => {
            let s = &frame.shadows[start];
            h = mix(mix(mix(h, floats(s.x0, s.y0)), floats(s.x1, s.y1)), floats(s.radius, s.sigma));
        }
    }
    if matches!(op.kind, Kind::Glyphs | Kind::TextPath) {
        return mix(h, op.gradient as u64);
    }
    if let Some(s) = frame.shade(op) {
        h = mix(h, pair(s.opacity, s.v.is_some() as u32));
        for k in [s.u, s.v.unwrap_or_default()] {
            h = mix(mix(h, floats(k[0], k[1])), k[2].to_bits() as u64);
        }
        for c in s.table.chunks_exact(2) {
            h = mix(h, pair(c[0], c[1]));
        }
    }
    h
}
