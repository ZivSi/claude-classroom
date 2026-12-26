//! Finds the outline of what is painted in pixels.

use crate::path::PathBuilder;
use crate::raster::P;
use crate::Point;

/// How far a simplified outline may be off, in pixels.
const TOLERANCE: f32 = 0.12;

/// How much ink each pixel needs, from red, green, blue and alpha. Emoji have colours of their own, and only one is left here: they
/// become a drawing of their edge and of what is dark in them.
pub fn ink(pixels: &[u8], width: usize) -> Vec<u8> {
    let (pixels, _) = pixels.as_chunks::<4>();
    let light = |p: &[u8; 4]| (p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) >> 8;
    if !pixels.iter().any(|p| p[3] > 128 && light(p) > 40) {
        return pixels.iter().map(|p| p[3]).collect();
    }
    const EDGE: usize = 3;
    let alpha = |i: Option<usize>| i.and_then(|i| pixels.get(i)).map_or(0, |p| p[3]);
    let one = |(i, p): (usize, &[u8; 4])| {
        let inside = [i.checked_sub(EDGE), i.checked_add(EDGE), i.checked_sub(EDGE * width), i.checked_add(EDGE * width)].into_iter().map(alpha).min().unwrap_or(0);
        let dark = if light(p) < 110 { 255 } else { 0 };
        p[3].min(dark.max(255 - inside))
    };
    pixels.iter().enumerate().map(one).collect()
}

/// The outlines around everything with more than half of the ink. Figures inside of others run the other way round, so they are holes.
pub fn outline(ink: &[u8], width: usize) -> Vec<P> {
    let mut out = PathBuilder::new();
    if width == 0 {
        return out.0;
    }
    let height = ink.len() / width;
    // Between the middles of four pixels at a time. Outside of the picture there is no ink.
    let (columns, rows) = (width + 1, height + 1);
    let at = |x: usize, y: usize| -> f32 {
        if x == 0 || y == 0 || x > width || y > height { 0.0 } else { ink.get((y - 1) * width + x - 1).copied().unwrap_or(0) as f32 }
    };
    const HALF: f32 = 127.5;
    let is_in = |x, y| at(x, y) > HALF;
    // From which side of a square the outline comes, and where it leaves. 0: top, 1: right, 2: bottom, 3: left. The ink is on its right.
    let leave = |x: usize, y: usize, from: usize| -> Option<usize> {
        // The corners clockwise from the top left. Side `n` lies between the corners `n` and `n + 1`.
        let corner = [is_in(x, y), is_in(x + 1, y), is_in(x + 1, y + 1), is_in(x, y + 1)];
        // The outline comes in where the corner before the side has ink and the next one has none, and leaves where it is the other way.
        (1..4).map(|n| (from + 4 - n) % 4).find(|side| !corner[*side] && corner[(side + 1) % 4])
    };
    let enters = |x: usize, y: usize| is_in(x, y) && !is_in(x + 1, y);
    let mut seen = vec![false; columns * rows];
    let mut line: Vec<P> = Vec::new();
    for start in 0..columns * rows {
        let (mut x, mut y) = (start % columns, start / columns);
        // Every closed outline goes down through the top of some square.
        if seen[start] || !enters(x, y) {
            continue;
        }
        line.clear();
        let mut from = 0;
        loop {
            if from == 0 && std::mem::replace(&mut seen[y * columns + x], true) {
                break;
            }
            let between = |a: f32, b: f32| (HALF - a) / (b - a);
            let (fx, fy) = (x as f32 - 0.5, y as f32 - 0.5);
            line.push(match from {
                0 => [fx + between(at(x, y), at(x + 1, y)), fy],
                1 => [fx + 1.0, fy + between(at(x + 1, y), at(x + 1, y + 1))],
                2 => [fx + between(at(x, y + 1), at(x + 1, y + 1)), fy + 1.0],
                _ => [fx, fy + between(at(x, y), at(x, y + 1))],
            });
            let Some(to) = leave(x, y, from) else { break };
            // The next square, which cannot lie outside: there is no ink there.
            match to {
                0 if y > 0 => y -= 1,
                1 if x + 1 < columns => x += 1,
                2 if y + 1 < rows => y += 1,
                3 if x > 0 => x -= 1,
                _ => break,
            }
            from = (to + 2) % 4;
        }
        add(&line, &mut out);
    }
    out.0
}

fn add(line: &[P], out: &mut PathBuilder) {
    if line.len() < 3 {
        return;
    }
    let point = |p: P| Point::new(p[0] as f64, p[1] as f64);
    // In two halves, because the ends of a closed line are the same.
    let middle = line.len() / 2;
    out.begin(point(line[0]), true);
    let mut keep = |i: usize| {
        out.line_to(point(line[i % line.len()]));
    };
    for (first, last) in [(0, middle), (middle, line.len())] {
        // Douglas and Peucker: leaves out what lies nearly on the line between its neighbours.
        let mut open = vec![(first, last)];
        while let Some((a, b)) = open.pop() {
            let (p, q) = (line[a], line[b % line.len()]);
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let length = (dx * dx + dy * dy).sqrt();
            let far = |r: P| if length > 0.01 { ((r[0] - p[0]) * dy - (r[1] - p[1]) * dx).abs() / length } else { (r[0] - p[0]).hypot(r[1] - p[1]) };
            let farthest = (a + 1..b).map(|i| (i, far(line[i]))).max_by(|a, b| a.1.total_cmp(&b.1));
            match farthest {
                Some((i, distance)) if distance > TOLERANCE => open.extend([(i, b), (a, i)]),
                _ => keep(b),
            }
        }
    }
    out.end(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twice the area, with its sign, and the number of points of each figure.
    fn figures(shape: &[P]) -> Vec<(f32, usize)> {
        let figures = shape.split(|p| p[0].is_nan()).filter(|f| !f.is_empty());
        figures.map(|f| ((0..f.len()).map(|i| (f[i], f[(i + 1) % f.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum(), f.len())).collect()
    }

    fn picture(rows: &[&str]) -> (Vec<u8>, usize) {
        (rows.iter().flat_map(|r| r.bytes()).map(|b| if b == b'#' { 255 } else { 0 }).collect(), rows[0].len())
    }

    #[test]
    fn finds_a_block() {
        let (ink, width) = picture(&["######", "######", "######", "######"]);
        let found = figures(&outline(&ink, width));
        assert_eq!(1, found.len());
        assert!((found[0].0.abs() / 2.0 - 24.0).abs() < 1.0, "{found:?}");
        assert!(found[0].1 <= 10, "straight sides need few points: {found:?}");
    }

    #[test]
    fn holes_run_the_other_way() {
        let (ink, width) = picture(&["#######", "#######", "##...##", "##...##", "##...##", "#######", "#######"]);
        let found = figures(&outline(&ink, width));
        assert_eq!(2, found.len());
        assert!(found[0].0 * found[1].0 < 0.0, "{found:?}");
        assert!((found.iter().map(|f| f.0).sum::<f32>().abs() / 2.0 - 40.0).abs() < 1.5, "{found:?}");
    }

    #[test]
    fn takes_any_picture() {
        assert!(outline(&[], 0).is_empty());
        assert!(outline(&[0; 12], 5).is_empty());
        let mut seed = 7u32;
        for width in 1..40 {
            let noise: Vec<u8> = (0..width * 23 + 3).map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            }).collect();
            outline(&noise, width);
            ink(&noise, width);
        }
        assert_eq!(vec![9, 0], ink(&[0, 0, 0, 9, 0, 0, 0, 0], 2), "black letters stay as they are");
    }
}
