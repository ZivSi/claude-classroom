//! Paints recorded operations into one small tile of pixels, 0xAARRGGBB with the alpha multiplied in.

use crate::canvas::{Frame, Kind, Op, Placed, Shade, Shadow};
#[cfg(any(target_arch = "x86_64", all(target_arch = "wasm32", target_feature = "simd128")))]
use crate::four;
use crate::picture::Image;
use crate::raster::{Clip, Raster, TILE};
use crate::text::{self, Mask};

pub(crate) type Row = [u32; TILE];

pub(crate) struct Painter {
    pub tile: Box<[Row]>,
    raster: Raster,
}

impl Painter {
    pub fn new() -> Self {
        Painter { tile: vec![[0; TILE]; TILE].into(), raster: Raster::new() }
    }

    /// Nothing but this colour, or what was painted there before. Only in the rows of `needed`.
    pub fn begin(&mut self, needed: Clip, background: u32) {
        self.tile[needed.y0..needed.y1].fill([background; TILE]);
    }
    pub fn go_on(&mut self, needed: Clip, before: &[Row]) {
        self.tile[needed.y0..needed.y1].copy_from_slice(&before[needed.y0..needed.y1]);
    }

    /// Paints over what is in the tile, whose first pixel is at `left`, `top`. Only the pixels in `needed` are right afterwards.
    pub fn paint<'a>(&mut self, frame: &Frame, ops: impl Iterator<Item = &'a Op>, left: i32, top: i32, needed: Clip) {
        for op in ops {
            let part = |v: i32, from: i32| (v - from).clamp(0, TILE as i32) as usize;
            let clip = Clip { x0: part(op.area.x0, left), y0: part(op.area.y0, top), x1: part(op.area.x1, left), y1: part(op.area.y1, top) };
            let inner = clip.and(needed);
            if inner.x0 >= inner.x1 || inner.y0 >= inner.y1 {
                continue;
            }
            // Shapes and colours are rounded from where they begin, so those are always worked out as if the whole tile was needed.
            let clip = if matches!(op.kind, Kind::Path | Kind::TextPath) || op.kind == Kind::Rect && op.gradient > 0 { clip } else { inner };
            let (start, end) = (op.start as usize, op.end as usize);
            match op.kind {
                Kind::Path => {
                    self.raster.add(&frame.points[start..end], left as f32, top as f32, clip, inner);
                    let tile = &mut self.tile;
                    match frame.shade(op) {
                        Some(shade) => {
                            let (mut colors, mut known) = ([0; TILE], usize::MAX);
                            self.raster.sweep(inner, |y, x0, x1, alpha| {
                                if known != y {
                                    known = y;
                                    shade.row(left + clip.x0 as i32, top + y as i32, &mut colors[clip.x0..clip.x1]);
                                }
                                over_row(&mut tile[y][x0..x1], &colors[x0..x1], times(alpha, shade.opacity));
                            });
                        }
                        None if op.color >> 24 == 255 => self.raster.sweep(inner, |y, x0, x1, alpha| {
                            if alpha == 255 {
                                tile[y][x0..x1].fill(op.color);
                            } else {
                                for p in &mut tile[y][x0..x1] {
                                    *p = between(*p, op.color, alpha);
                                }
                            }
                        }),
                        None => self.raster.sweep(inner, |y, x0, x1, alpha| {
                            if x1 - x0 == 1 {
                                let pixel = &mut tile[y][x0];
                                *pixel = over(*pixel, scaled(op.color, alpha));
                            } else {
                                over_all(&mut tile[y][x0..x1], scaled(op.color, alpha));
                            }
                        }),
                    }
                }
                Kind::TextPath => {
                    let table = &text::TABLES[(op.gradient >> 9) as usize & 7];
                    self.raster.add(&frame.points[start..end], left as f32, top as f32, clip, inner);
                    let tile = &mut self.tile;
                    self.raster.sweep(inner, |y, x0, x1, alpha| over_all(&mut tile[y][x0..x1], scaled(op.color, table[alpha as usize & 255] as u32)));
                }
                Kind::Rect => {
                    let ([x0, y0], [x1, y1]) = (frame.points[start], frame.points[start + 1]);
                    let shade = frame.shade(op);
                    let place = [x0 - left as f32, y0 - top as f32, x1 - left as f32, y1 - top as f32];
                    rectangle(&mut self.tile, (clip, inner), place, op.color, shade, left, top);
                }
                Kind::Glyphs => {
                    for g in &frame.glyphs[start..end] {
                        letter(&mut self.tile, clip, &g.mask, g.x - left, g.y - top, op.color, op.gradient);
                    }
                }
                Kind::Image => picture(&mut self.tile, clip, &frame.images[start], left, top),
                Kind::Shadow => shadow(&mut self.tile, clip, &frame.shadows[start], left as f32, top as f32, op.color),
            }
        }
    }
}

/// Paints everything into an image without background.
pub(crate) fn image(frame: &Frame, w: usize, h: usize) -> Image {
    let mut painter = Painter::new();
    let mut strip = vec![0u32; w * TILE];
    let (mut rows, mut pixels) = (Vec::with_capacity(h), Vec::new());
    for top in (0..h).step_by(TILE) {
        for left in (0..w).step_by(TILE) {
            painter.begin(Clip::ALL, 0);
            painter.paint(frame, frame.ops.iter(), left as i32, top as i32, Clip::ALL);
            let width = TILE.min(w - left);
            for (y, row) in painter.tile.iter().enumerate() {
                strip[y * w + left..][..width].copy_from_slice(&row[..width]);
            }
        }
        for row in strip.chunks_exact(w).take(h - top) {
            let first = row.iter().position(|p| *p != 0).unwrap_or(w);
            let last = row.iter().rposition(|p| *p != 0).map_or(first, |l| l + 1);
            rows.push((pixels.len() as u32, first as u16, (last - first) as u16));
            pixels.extend_from_slice(&row[first..last]);
        }
    }
    static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let number = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Image { w: w as u32, h: h as u32, rows: rows.into(), pixels: pixels.into(), number }
}

/// `a * b / 255`, rounded.
#[inline]
pub(crate) fn times(a: u32, b: u32) -> u32 {
    let t = a * b + 128;
    (t + (t >> 8)) >> 8
}

/// All four parts of a colour times `k / 255`.
#[inline]
pub(crate) fn scaled(c: u32, k: u32) -> u32 {
    const PAIR: u32 = 0x00FF_00FF;
    let part = |v: u32| {
        let t = v * k + 0x0080_0080;
        (t + ((t >> 8) & PAIR)) >> 8 & PAIR
    };
    part(c & PAIR) | part(c >> 8 & PAIR) << 8
}

/// `k / 255` of the second one, and the rest of the first.
#[inline]
fn between(a: u32, b: u32, k: u32) -> u32 {
    const PAIR: u32 = 0x00FF_00FF;
    let part = |a: u32, b: u32| {
        let t = a * (255 - k) + b * k + 0x0080_0080;
        (t + ((t >> 8) & PAIR)) >> 8 & PAIR
    };
    part(a & PAIR, b & PAIR) | part(a >> 8 & PAIR, b >> 8 & PAIR) << 8
}

#[inline]
fn over(below: u32, color: u32) -> u32 {
    // Each part of a colour is at most its alpha, so nothing can overflow. If it did, it would only look wrong.
    color.wrapping_add(scaled(below, 255 - (color >> 24)))
}

/// One colour over many pixels.
#[inline]
fn over_all(below: &mut [u32], color: u32) {
    let rest = 255 - (color >> 24);
    if rest == 0 {
        return below.fill(color);
    }
    #[cfg(any(target_arch = "x86_64", all(target_arch = "wasm32", target_feature = "simd128")))]
    let below = {
        let mut groups = below.chunks_exact_mut(4);
        let (color, rest) = (four::all(color), four::each_part(rest));
        for group in &mut groups {
            four::store(group, four::add(color, four::scaled(four::load(group), rest)));
        }
        groups.into_remainder()
    };
    for p in below {
        *p = over(*p, color);
    }
}

/// Pixels over others, times `k / 255`.
#[inline]
fn over_row(below: &mut [u32], colors: &[u32], k: u32) {
    #[cfg(any(target_arch = "x86_64", all(target_arch = "wasm32", target_feature = "simd128")))]
    let (below, colors) = {
        let (mut groups, mut sources) = (below.chunks_exact_mut(4), colors.chunks_exact(4));
        let share = four::each_part(k);
        for (group, source) in (&mut groups).zip(&mut sources) {
            let mut color = four::load(source);
            if k == 255 {
                if four::is_solid(color) {
                    four::store(group, color);
                    continue;
                }
                if four::is_nothing(color) {
                    continue;
                }
            } else {
                color = four::scaled(color, share);
            }
            four::store(group, four::over(four::load(group), color));
        }
        (groups.into_remainder(), sources.remainder())
    };
    for (p, c) in below.iter_mut().zip(colors) {
        *p = over(*p, if k == 255 { *c } else { scaled(*c, k) });
    }
}

impl Shade {
    /// The colours of some pixels next to each other.
    fn row(&self, x: i32, y: i32, out: &mut [u32]) {
        let start = |k: [f32; 3]| k[0] * x as f32 + k[1] * y as f32 + k[2];
        let mut places = [0i32; TILE];
        let (u, du) = (start(self.u), self.u[0]);
        // The largest and smallest number also stand for everything that is not a number.
        let place = |t: f32| t.max(0.0).min(255.0);
        match self.v {
            None => {
                for (i, p) in places.iter_mut().enumerate() {
                    // SAFETY: from 0 to 255
                    *p = unsafe { (place(u + du * i as i32 as f32) + 0.5).to_int_unchecked() };
                }
            }
            Some(v) => {
                let (v, dv) = (start(v), v[0]);
                for (i, p) in places.iter_mut().enumerate() {
                    let (a, b) = (u + du * i as i32 as f32, v + dv * i as i32 as f32);
                    // SAFETY: from 0 to 255
                    *p = unsafe { (place((a * a + b * b).sqrt()) + 0.5).to_int_unchecked() };
                }
            }
        }
        for (out, p) in out.iter_mut().zip(places) {
            *out = self.table[(p & 255) as usize];
        }
    }
}

/// `clip`: where the colours begin. `needed`: the part of it that is painted.
fn rectangle(tile: &mut [Row], (clip, needed): (Clip, Clip), [x0, y0, x1, y1]: [f32; 4], color: u32, shade: Option<&Shade>, left: i32, top: i32) {
    /// How much of the pixel at `at` lies between the two.
    fn share(at: usize, from: f32, to: f32) -> f32 {
        (to.min(at as f32 + 1.0) - from.max(at as f32)).clamp(0.0, 1.0)
    }
    let mut colors = [0; TILE];
    // The pixels at both ends may be covered in part, those between them are whole.
    let inner = (clip.x0 + (share(clip.x0, x0, x1) < 1.0) as usize, clip.x1 - (share(clip.x1 - 1, x0, x1) < 1.0) as usize);
    for y in needed.y0..needed.y1 {
        let tall = share(y, y0, y1) * 255.0;
        if let Some(shade) = shade {
            shade.row(left + clip.x0 as i32, top + y as i32, &mut colors[clip.x0..clip.x1]);
        }
        let mut part = |from: usize, to: usize, alpha: f32| {
            let (from, to, alpha) = (from.max(needed.x0), to.min(needed.x1), (alpha + 0.5) as u32);
            if from >= to || alpha == 0 {
                return;
            }
            match shade {
                Some(shade) => over_row(&mut tile[y][from..to], &colors[from..to], times(alpha, shade.opacity)),
                None => over_all(&mut tile[y][from..to], scaled(color, alpha)),
            }
        };
        if inner.0 > clip.x0 {
            part(clip.x0, inner.0, tall * share(clip.x0, x0, x1));
        }
        part(inner.0, inner.1, tall);
        if inner.1 < clip.x1 && inner.1 >= inner.0 {
            part(inner.1, clip.x1, tall * share(clip.x1 - 1, x0, x1));
        }
    }
}

fn letter(tile: &mut [Row], clip: Clip, mask: &Mask, x: i32, y: i32, color: u32, contrast: u32) {
    let (from, to) = ((clip.x0 as i32).max(x), (clip.x1 as i32).min(x + mask.w as i32));
    if from >= to {
        return;
    }
    let tables = [0, 3, 6].map(|n| &text::TABLES[(contrast >> n) as usize & 7]);
    let (alpha, parts) = (color >> 24, [color & 255, color >> 8 & 255, color >> 16 & 255]);
    for row in (clip.y0 as i32).max(y)..(clip.y1 as i32).min(y + mask.h as i32) {
        let shares = &mask.pixels[(row - y) as usize * mask.w as usize..][(from - x) as usize..(to - x) as usize];
        for (p, share) in tile[row as usize][from as usize..to as usize].iter_mut().zip(shares) {
            if *share == [0; 3] {
                continue;
            }
            // Red, green and blue lie next to each other on a screen, and each has its own share.
            let mut out = 0xFF00_0000;
            for n in 0..3 {
                let share = tables[n][share[n] as usize] as u32;
                out |= (times(parts[n], share) + times(*p >> (n * 8) & 255, 255 - times(alpha, share))).min(255) << (n * 8);
            }
            *p = out;
        }
    }
}

fn picture(tile: &mut [Row], clip: Clip, placed: &Placed, left: i32, top: i32) {
    let image = &*placed.image;
    let (x, y) = (placed.x - left, placed.y - top);
    /// The pixels of one row that lie in the columns `x0..x1` of the tile, and where they begin.
    fn row(image: &Image, n: i32, x: i32, x0: i32, x1: i32) -> (usize, &[u32]) {
        let Some(&(at, first, count)) = usize::try_from(n).ok().and_then(|n| image.rows.get(n)) else { return (0, &[]) };
        let start = x + first as i32;
        let (from, to) = (start.max(x0), (start + count as i32).min(x1));
        if from >= to {
            return (0, &[]);
        }
        ((from - x0) as usize, &image.pixels[at as usize + (from - start) as usize..at as usize + (to - start) as usize])
    }
    if placed.right == 0 && placed.down == 0 {
        for (n, line) in tile.iter_mut().enumerate().take(clip.y1).skip(clip.y0) {
            let (from, pixels) = row(image, n as i32 - y, x, clip.x0 as i32, clip.x1 as i32);
            over_row(&mut line[clip.x0 + from..][..pixels.len()], pixels, placed.opacity);
        }
        return;
    }
    // Between the pixels: each one is a mix of four. The columns begin one further left.
    let (x0, width) = (clip.x0 as i32 - 1, clip.x1 - clip.x0 + 1);
    let load = |n: i32, line: &mut [u32; TILE + 1]| {
        line.fill(0);
        let (from, pixels) = row(image, n, x, x0, clip.x1 as i32);
        line[from..from + pixels.len()].copy_from_slice(pixels);
    };
    let (mut above, mut here, mut down, mut mixed) = ([0; TILE + 1], [0; TILE + 1], [0; TILE + 1], [0; TILE + 1]);
    load(clip.y0 as i32 - y - 1, &mut above);
    for n in clip.y0..clip.y1 {
        load(n as i32 - y, &mut here);
        mix_rows(&here[..width], &above[..width], placed.down, &mut down[..width]);
        mix_rows(&down[1..width], &down[..width - 1], placed.right, &mut mixed[..width - 1]);
        over_row(&mut tile[n][clip.x0..clip.x1], &mixed[..width - 1], placed.opacity);
        std::mem::swap(&mut above, &mut here);
    }
}

/// `mix` for pixels next to each other. All three have the same length.
#[inline]
fn mix_rows(a: &[u32], b: &[u32], k: u32, out: &mut [u32]) {
    #[cfg(any(target_arch = "x86_64", all(target_arch = "wasm32", target_feature = "simd128")))]
    let (a, b, out) = {
        let (mut first, mut second, mut groups) = (a.chunks_exact(4), b.chunks_exact(4), out.chunks_exact_mut(4));
        let (most, part) = (four::each_part(256 - k), four::each_part(k));
        for ((group, a), b) in (&mut groups).zip(&mut first).zip(&mut second) {
            four::store(group, four::mix(four::load(a), four::load(b), most, part));
        }
        (first.remainder(), second.remainder(), groups.into_remainder())
    };
    for ((out, a), b) in out.iter_mut().zip(a).zip(b) {
        *out = mix(*a, *b, k);
    }
}

/// `k` 256ths of the second one, and the rest of the first.
#[inline]
fn mix(a: u32, b: u32, k: u32) -> u32 {
    const PAIR: u32 = 0x00FF_00FF;
    let part = |a: u32, b: u32| ((a * (256 - k) + b * k + 0x0080_0080) >> 8) & PAIR;
    part(a & PAIR, b & PAIR) | part(a >> 8 & PAIR, b >> 8 & PAIR) << 8
}

/// The blurred shape of a rounded rectangle. It is so smooth that a few points of it are enough, with straight lines between them.
fn shadow(tile: &mut [Row], clip: Clip, s: &Shadow, left: f32, top: f32, color: u32) {
    const STEPS: [usize; 3] = [8, 4, 1];
    let step = *STEPS.iter().find(|n| s.sigma >= **n as f32 * 1.8).unwrap_or(&1);
    let points = TILE / step + 1;
    let line = |row: usize| {
        let mut line = [0.0f32; TILE + 1];
        for (i, v) in line.iter_mut().enumerate().take(points) {
            *v = blurred(s, left + (i * step) as f32 + 0.5, top + row as f32 + 0.5);
        }
        line
    };
    let first = clip.y0 / step * step;
    let (mut a, mut b) = (line(first), line(first + step));
    for (y, pixels) in tile.iter_mut().enumerate().take(clip.y1).skip(clip.y0) {
        if y % step == 0 && y > first {
            a = std::mem::replace(&mut b, [0.0; TILE + 1]);
            b = line(y + step);
        }
        let down = (y % step) as f32 / step as f32;
        for (x, p) in pixels.iter_mut().enumerate().take(clip.x1).skip(clip.x0) {
            let (i, right) = (x / step, (x % step) as f32 / step as f32);
            let at = |l: &[f32; TILE + 1]| l[i] + (l[(i + 1).min(TILE)] - l[i]) * right;
            let share = at(&a) + (at(&b) - at(&a)) * down;
            *p = over(*p, scaled(color, (share * 255.0 + 0.5).clamp(0.0, 255.0) as u32));
        }
    }
}

/// How dark a shadow is at a place, from 0 to 1.
fn blurred(s: &Shadow, x: f32, y: f32) -> f32 {
    /// The share of a blurred edge that is on its left.
    fn edge(t: f32) -> f32 {
        let a = t.abs() * std::f32::consts::FRAC_1_SQRT_2;
        let d = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
        let tail = 0.5 / (d * d * d * d);
        if t < 0.0 { tail } else { 1.0 - tail }
    }
    let across = |inset: f32| edge((x - s.x0 - inset) / s.sigma) - edge((x - s.x1 + inset) / s.sigma);
    let down = |from: f32, to: f32| edge((y - from) / s.sigma) - edge((y - to) / s.sigma);
    // The straight middle, and the round ends in slices.
    let mut sum = across(0.0) * down(s.y0 + s.radius, s.y1 - s.radius);
    const SLICES: usize = 5;
    if s.radius > 0.0 {
        for i in 0..SLICES {
            let (t0, t1) = (s.radius * i as f32 / SLICES as f32, s.radius * (i + 1) as f32 / SLICES as f32);
            let up = s.radius - (t0 + t1) / 2.0;
            let inset = s.radius - (s.radius * s.radius - up * up).max(0.0).sqrt();
            sum += across(inset) * (down(s.y0 + t0, s.y0 + t1) + down(s.y1 - t1, s.y1 - t0));
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Many at once must give the same as one by one.
    #[test]
    fn four_are_like_one() {
        let mut seed = 7u64;
        let mut random = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as u32
        };
        // Also many that are solid or nothing, alone and in groups.
        let mut pixels = |kind: u32| -> Vec<u32> {
            let one = |r: u32, alpha: u32| scaled(r | 0xFF00_0000, alpha);
            (0..23).map(|_| (random(), random())).map(|(r, a)| one(r, [a & 255, 255, 0, [0, 255, a & 255][r as usize % 3]][kind as usize % 4])).collect()
        };
        for n in 0..4000u32 {
            let (below, colors, k) = (pixels(n), pixels(n / 4), if n % 3 == 0 { 255 } else { n * 7 % 256 });
            let each = |f: &dyn Fn(u32, u32) -> u32| -> Vec<u32> { below.iter().zip(&colors).map(|(a, b)| f(*a, *b)).collect() };
            let mut out = below.clone();
            over_row(&mut out, &colors, k);
            assert_eq!(each(&|a, b| over(a, if k == 255 { b } else { scaled(b, k) })), out);
            out.clone_from(&below);
            over_all(&mut out, colors[0]);
            assert_eq!(each(&|a, _| over(a, colors[0])), out);
            mix_rows(&below, &colors, k, &mut out);
            assert_eq!(each(&|a, b| mix(a, b, k)), out);
        }
    }
}
