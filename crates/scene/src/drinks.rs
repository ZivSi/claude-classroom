//! Shows how full a conversation is: first a mug, then more and more energy cans. Some characters drink from tall cans with a
//! claw mark, in the colours of the drinks that the user likes.

use crate::iso::{p3, Camera, Sprite, P3};
use classroom_gfx::{Canvas, Color, Geometry, Matrix, Point};

const MAX_CANS: usize = 5;

thread_local! {
    static SETS: [Sprite; MAX_CANS + 1] = std::array::from_fn(build);
    static TALL: [Sprite; TASTES.len()] = std::array::from_fn(|i| tall_can(Color::hex(TASTES[i].0)));
    static CLAWS: [Geometry; 3] = claws();
}

/// Of the can and of its claw mark.
const TASTES: [(&str, &str); 12] = [
    ("#17181B", "#8FE01E"),
    ("#F4F6F8", "#9AA3AF"),
    ("#2B9FDB", "#FFB02E"),
    ("#FF4F9A", "#FFFFFF"),
    ("#17181B", "#3FA9F5"),
    ("#F6D51F", "#D97706"),
    ("#8ED02F", "#F1F5F9"),
    ("#E4232E", "#17181B"),
    ("#17B3B8", "#EEF2F6"),
    ("#8A1C5B", "#F06AA8"),
    ("#F59A1B", "#16A5A5"),
    ("#E2BC55", "#FFFFFF"),
];
/// Where each can stands, and the colours of the ordinary ones.
const PLACES: [(f64, f64); MAX_CANS] = [(0.0, 0.0), (-3.0, 17.0), (13.0, 9.0), (-6.0, -16.0), (11.0, -9.0)];
const COLORS: [&str; MAX_CANS] = ["#22B8A6", "#F2A81D", "#7C5CE0", "#EF5DA8", "#3E8EF0"];

/// How many cans there are. Few at first, because the end is what matters.
fn cans(fullness: f64) -> usize {
    match fullness {
        f if f < 0.25 => 0,
        f if f < 0.45 => 1,
        f if f < 0.6 => 2,
        f if f < 0.72 => 3,
        f if f < 0.85 => 4,
        _ => MAX_CANS,
    }
}

/// Everyone keeps their own taste.
fn taste(who: &str) -> Option<usize> {
    let hash = who.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    let hash = (hash ^ hash >> 32) as usize;
    // Every other one. Most of them start with the black and green one.
    hash.is_multiple_of(2).then(|| if (hash / 2).is_multiple_of(3) { hash / 8 % TASTES.len() } else { 0 })
}

/// `who`: the session, which decides what it drinks.
pub fn draw(c: &mut Canvas, camera: Camera, fullness: f64, who: &str) {
    let count = cans(fullness);
    let Some(first) = taste(who).filter(|_| count > 0) else { return SETS.with(|sets| sets[count].draw(c, camera)) };
    let at = |i: usize| p3(PLACES[i].0, PLACES[i].1, 0.0);
    let mut order: [usize; MAX_CANS] = std::array::from_fn(|i| i);
    order[..count].sort_by(|a, b| camera.depth(at(*a)).total_cmp(&camera.depth(at(*b))));
    for i in &order[..count] {
        draw_tall(c, camera, at(*i), (first + i) % TASTES.len());
    }
}

/// Always shows its mark, from wherever one looks.
fn draw_tall(c: &mut Canvas, camera: Camera, at: P3, taste: usize) {
    let foot = camera.project(at);
    c.with_transform(Matrix::translate(foot.x, foot.y), |c| TALL.with(|t| t[taste].draw(c, camera)));
    let front = camera.project(at + p3(0.0, 0.0, 17.5)) + Point::new(0.0, 3.4);
    c.with_transform(Matrix::translate(front.x, front.y), |c| CLAWS.with(|claws| claws.iter().for_each(|claw| c.geometry(Color::hex(TASTES[taste].1), None, claw))));
}

fn tall_can(color: Color) -> Sprite {
    let mut s = Sprite::new();
    s.slab(-6.0, -6.0, 2.5, 12.0, 12.0, 2.5, 5.5, Color::hex("#C9CED8"));
    s.slab(-7.0, -7.0, 28.0, 14.0, 14.0, 25.5, 6.5, color);
    s.slab(-5.8, -5.8, 31.0, 11.6, 11.6, 3.0, 5.3, Color::hex("#DDE1E9"));
    s
}

/// Three scratches with ragged edges, around the middle.
fn claws() -> [Geometry; 3] {
    let claw = |x: f64, top: f64, bottom: f64| {
        let middle = (top + bottom) / 2.0;
        Geometry::polygon(&[
            Point::new(x - 1.5, top + 0.5), Point::new(x + 1.4, top - 0.4), Point::new(x + 1.0, middle - 2.6), Point::new(x + 1.6, middle - 1.2),
            Point::new(x + 0.7, middle + 1.5), Point::new(x + 0.2, bottom), Point::new(x - 0.7, middle + 2.2), Point::new(x - 0.3, middle + 0.4),
            Point::new(x - 1.2, middle - 1.6), Point::new(x - 0.7, middle - 3.0),
        ])
    };
    [claw(-3.7, -7.2, 5.6), claw(0.0, -6.4, 8.4), claw(3.7, -7.2, 5.6)]
}

fn build(cans: usize) -> Sprite {
    let mut s = Sprite::new();
    if cans == 0 {
        let cup = Color::hex("#FFF4EA");
        s.bar(p3(6.0, 0.0, 4.0), p3(12.0, 0.0, 7.0), 3.0, cup);
        s.bar(p3(12.0, 0.0, 7.0), p3(6.0, 0.0, 12.0), 3.0, cup);
        s.slab(-7.0, -7.0, 15.0, 14.0, 14.0, 15.0, 6.5, cup);
        s.slab(-5.0, -5.0, 15.6, 10.0, 10.0, 0.6, 4.8, Color::hex("#7A4A34"));
        return s;
    }
    for ((x, y), color) in PLACES.into_iter().zip(COLORS).take(cans) {
        s.slab(x - 6.0, y - 6.0, 3.0, 12.0, 12.0, 3.0, 5.5, Color::hex("#C9CED8"));
        s.slab(x - 6.5, y - 6.5, 20.0, 13.0, 13.0, 17.0, 6.0, Color::hex(color));
        s.slab(x - 5.5, y - 5.5, 23.0, 11.0, 11.0, 3.0, 5.0, Color::hex("#DDE1E9"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_have_their_own_taste_and_keep_it() {
        let tastes: Vec<Option<usize>> = (0..1000).map(|i| taste(&format!("session-{i}"))).collect();
        assert!((400..600).contains(&tastes.iter().flatten().count()));
        assert!((0..TASTES.len()).all(|t| tastes.contains(&Some(t))));
        assert_eq!(taste("a"), taste("a"));
    }

    #[test]
    fn cans_follow_the_conversation() {
        assert_eq!([0, 1, 2, 3, 4, 5, 5], [0.1, 0.3, 0.5, 0.65, 0.8, 0.9, 1.0].map(cans));
    }
}
