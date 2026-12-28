//! Whoever runs tests works in a small laboratory instead of at the laptop: test tubes in a rack, a flask, a pipette, a ruler and a notepad.
//! White coat, square glasses. They let colours drip into the tubes, write that down, measure, and swirl the flask.
//! All shapes and places are lists of small numbers, because the page has to stay small.

use crate::figure::{Face, Look, INK};
use crate::iso::{p3, Camera, Sprite, P3};
use crate::paint::{self, WHITE};
use crate::robot::Kind;
use crate::{pips, smirk};
use crate::walk::smooth;
use classroom_gfx::{Canvas, Color, Matrix, Point};
use std::cell::Cell;

/// Seconds until the laptop has made way for the laboratory, or the other way round.
const CHANGE: f64 = 0.7;
/// Seconds that each of the four acts takes, and those to stretch a hand out and to lift what it holds.
const ACT: f64 = 8.0;
const REACH: f64 = 0.6;
/// So many acts is each seat ahead of the one before. Those side by side are two numbers apart, so they never do the same.
const AHEAD: f64 = 1.4;
/// How fast the hands make circles.
const TURNS: f64 = 7.0;

// The acts. In the first one, colours drip into the tubes.
const DRIP: i8 = 0;
const WRITE: i8 = 1;
const MEASURE: i8 = 2;
const SWIRL: i8 = 3;

// What stands there. 0 is the stand of the tubes, and 6 the bar in front of them.
const PAD: usize = 1;
const PEN: usize = 2;
const FLASK: usize = 3;
const PIPETTE: usize = 4;
const RULER: usize = 5;
/// The first of the four.
const TUBE: usize = 7;
const THINGS: usize = 11;
/// Seen from the middle of the bench: its place, where it is during its act, and that act. Then how far it goes on with each quarter of the act,
/// and how wide the circles are that it makes. The pipette goes from tube to tube, the pen from line to line.
/// At last: so much nearer it counts. The tubes are in their stand, and the pen is on the pad.
static PLACES: [[i8; 11]; THINGS] = [
    [0, 0, 0, 0, 0, 0, -1, 0, 0, 0, -20],
    [-22, -17, 1, -12, -6, 21, WRITE, 0, 0, 0, 0],
    [-14, -11, 2, -12, 1, 22, WRITE, 0, -4, 6, 9],
    [-23, 2, 0, -20, -4, 18, SWIRL, 0, 0, 4, 0],
    [38, 2, 3, 27, 4, 36, DRIP, -10, 0, 0, 0],
    [-11, 7, 0, 3, -6, 27, MEASURE, 0, 0, 2, 0],
    [0, 6, 0, 0, 0, 0, -1, 0, 0, 0, 20],
    [-3, 4, 3, 0, 0, 0, -1, 0, 0, 0, 0],
    [7, 4, 3, 13, -6, 33, MEASURE, 0, 0, 0, 0],
    [17, 4, 3, 0, 0, 0, -1, 0, 0, 0, 0],
    [27, 4, 3, 0, 0, 0, -1, 0, 0, 0, 0],
];
/// What the first and the second hand hold in each act, and where. -1: nothing.
static GRIPS: [[[i8; 4]; 2]; 4] = [
    [[PIPETTE as i8, 0, 0, 21], [-1; 4]],
    [[PEN as i8, 3, -3, 8], [PAD as i8, -14, 0, 0]],
    [[TUBE as i8 + 1, 0, 0, 24], [RULER as i8, -2, 0, 3]],
    [[-1; 4], [FLASK as i8, 0, 0, 23]],
];

pub(crate) const GLASS: Color = Color::hex("#40E8F6FF");
pub(crate) const COAT: Color = Color::hex("#F7FAFF");
const SEAM: Color = Color::hex("#B9C6D6");
/// Six liquids, and what the things are made of.
static COLORS: [Color; 12] = [
    Color::hex("#FF4F81"), Color::hex("#2FA8F0"), Color::hex("#FFC21F"), Color::hex("#46C25A"), Color::hex("#9A5BEA"), Color::hex("#FF8330"),
    INK, SEAM, Color::hex("#F4FAFF"), Color::hex("#3E9C93"), Color::hex("#8A5A33"), COAT,
];

/// Lines with round ends: colour, thickness in fifths, from and to. -1: the liquid, up to its height.
type Lines = &'static [[i8; 8]];
const GLASS_LINES: Lines = &[[7, 43, 0, 0, 4, 0, 0, 24], [8, 33, 0, 0, 4, 0, 0, 24], [-1, 29, 0, 0, 4, 0, 0, 0], [7, 12, -4, 0, 28, 4, 0, 28]];
static LINES: [Lines; THINGS] = [
    &[],
    &[[4, 8, 8, 6, 1, -8, 6, 1], [3, 8, 8, 2, 1, -5, 2, 1], [5, 8, 8, -2, 1, -8, -2, 1], [1, 8, 8, -6, 1, -1, -6, 1]],
    &[[0, 13, 0, 0, 0, 5, 1, 9]],
    &[
        [7, 38, 0, 0, 9, 0, 0, 25], [7, 104, 0, 0, 10, 0, 0, 10], [8, 92, 0, 0, 10, 0, 0, 10], [8, 28, 0, 0, 10, 0, 0, 25],
        [-1, 74, 0, 0, 8, 0, 0, 0], [7, 12, -3, 0, 28, 3, 0, 28],
    ],
    &[[7, 18, 0, 0, 3, 0, 0, 20], [-1, 11, 0, 0, 1, 0, 0, 0], [0, 37, 0, 0, 23, 0, 0, 26]],
    &[
        [2, 32, 0, 0, 3, 0, 0, 28], [6, 5, -3, 0, 5, 1, 0, 5], [6, 5, -3, 0, 10, 0, 0, 10], [6, 5, -3, 0, 15, 1, 0, 15], [6, 5, -3, 0, 20, 0, 0, 20],
        [6, 5, -3, 0, 25, 1, 0, 25],
    ],
    &[[9, 18, -9, 0, 16, 33, 0, 16]],
    GLASS_LINES, GLASS_LINES, GLASS_LINES, GLASS_LINES,
];
/// Boxes: colour, place, size and how round. A stand, a pad, and the coats of robots, goofs, ninjas and smirks, and Claudes: each with a seam and a
/// belt at the back.
static MODELS: [&[[i8; 8]]; 6] = [
    &[[9, -10, 10, 0, 44, 12, 4, 2], [9, -10, 7, 3, 3, 6, 17, 1], [9, 31, 7, 3, 3, 6, 17, 1]],
    &[[10, -13, 10, -2, 26, 20, 2, 1], [8, -11, 9, 0, 22, 18, 1, 1]],
    &[[11, -27, 16, 44, 54, 43, 41, 9], [7, -1, 17, 46, 1, 1, 28, 0], [7, -16, -27, 58, 32, 1, 5, 2]],
    &[[11, -37, 14, 44, 74, 38, 34, 9], [7, -22, -24, 58, 44, 1, 5, 2]],
    &[[11, -24, 15, 44, 48, 31, 43, 9], [7, -1, 16, 46, 1, 1, 28, 0], [7, -14, -16, 58, 28, 1, 5, 2]],
    &[[11, -39, 25, 44, 78, 50, 29, 5], [7, -1, 26, 46, 1, 1, 26, 0], [7, -24, -25, 56, 48, 1, 5, 2]],
];
/// By face, the round ones at last: how far in front it is, the height of the eyes, where a glass begins and ends, half its height,
/// where the frame ends, and the coat.
static FACES: [[i8; 7]; 8] = [
    [26, 114, 2, 21, 8, 35, 2], [30, 112, 2, 20, 8, 27, 2], [24, 113, 3, 32, 13, 36, 2], [26, 98, 2, 25, 10, 32, 3], [24, 112, 3, 21, 8, 28, 4],
    [22, 106, 5, 30, 11, 36, 5], [27, 112, 3, 19, 7, 27, 4], [25, 100, 2, 21, 10, 27, 0],
];

/// Its number in the list.
fn number(face: &Face) -> usize {
    match face {
        Face::Robot(Kind::Cube) => 0,
        Face::Robot(Kind::Helmet) => 1,
        Face::Robot(Kind::Tin) => 2,
        Face::Goof => 3,
        Face::Ninja => 4,
        Face::Claude | Face::Teacher => 5,
        Face::Smirk(_) => 6,
        Face::Pip(_) => 7,
    }
}

/// From 0 to 1, slow at both ends.
#[inline(never)]
fn ease(k: f64) -> f64 {
    smooth(k.clamp(0.0, 1.0))
}

fn small([x, y, z]: [i8; 3]) -> P3 {
    p3(x.into(), y.into(), z.into())
}

/// How far somebody is on the way into the laboratory, and what goes on there.
#[derive(Default)]
pub(crate) struct Lab(Cell<Now>);

#[derive(Clone, Copy, Default)]
struct Now {
    /// 0: at the laptop, 1: in the laboratory.
    level: f64,
    time: f64,
    act: usize,
    /// How much of the act is over.
    part: f64,
    /// How far the hands are at what they need, and how far that is lifted.
    reach: f64,
    lift: f64,
    /// Where the laptop would stand: aside, if its user hides it.
    bench: P3,
}

impl Lab {
    /// Before each picture. `number`: the seat. `calm`: 1 while the hands are needed elsewhere. Then everything is back in its place.
    pub fn follow(&self, tests: bool, camera: Camera, time: f64, number: usize, calm: f64) {
        let before = self.0.get();
        let step = (time - before.time) / CHANGE;
        let level = (before.level + if tests { step } else { -step }).clamp(0.0, 1.0);
        let all = time / ACT + number as f64 * AHEAD;
        let part = all.fract();
        let (edge, ready) = (part.min(1.0 - part) * ACT / REACH, (1.0 - calm) * level);
        let aside = (-camera.facing(p3(0.0, 1.0, 0.0)) / 0.6).clamp(0.0, 1.0);
        let bench = p3(16.0 * aside, 68.0 + 22.0 * aside, 82.0);
        self.0.set(Now { level, time, act: all as usize, part, reach: ease(edge) * ready, lift: ease(edge - 1.0) * ready, bench });
    }

    pub fn leave(&self) {
        self.0.take();
    }

    pub fn level(&self) -> f64 {
        self.0.get().level
    }

    /// How far a hand is from where it lies otherwise.
    pub fn hand(&self, side: f64, rest: P3) -> P3 {
        let now = self.0.get();
        let [thing, x, y, z] = GRIPS[now.act % 4][(side < 0.0) as usize];
        match usize::try_from(thing) {
            Ok(thing) => (now.place(thing) + small([x, y, z]) - rest) * now.reach,
            Err(_) => P3::default(),
        }
    }
}

impl Now {
    /// How much of the work of an act is done, in quarters, without coming and going.
    fn work(&self) -> f64 {
        (self.part * 6.0 - 1.0).clamp(0.0, 3.999)
    }

    /// Where a thing is: on its place, or lifted from there during its act.
    #[inline(never)]
    fn place(&self, thing: usize) -> P3 {
        let [x, y, z, up_x, up_y, up_z, act, on_x, on_y, round, _] = PLACES[thing];
        let home = self.bench + small([x, y, z]);
        if act != (self.act % 4) as i8 {
            return home;
        }
        // Quickly on to the next quarter, but not after the last.
        let work = self.work();
        let done = (work.floor() + ease(work.fract() * 8.0 - 7.0)).min(3.0);
        let (sin, cos) = (self.time * TURNS).sin_cos();
        home + (self.bench + small([up_x, up_y, up_z]) + small([on_x, on_y, 0]) * done + p3(cos, sin, 0.0) * f64::from(round) - home) * self.lift
    }

    /// With what a tube is filled and how high, and how many seconds ago the drops fell in.
    fn filled(&self, i: usize) -> (Color, f64, f64) {
        let progress = (self.act % 4) as f64 + self.part;
        let since = (progress - 0.75 + i as f64 / 6.0) * ACT;
        // In the end it is poured away, but for a little.
        (COLORS[(self.act / 4 * 2 + i + if since < 0.0 { 4 } else { 0 }) % 6], 8.0 + 9.0 * (ease(since) - ease(progress * 2.0 - 7.0)), since)
    }
}

thread_local! {
    /// What does not move is kept, from each side.
    static KEPT: [Sprite; 6] = std::array::from_fn(|i| {
        let mut all = Sprite::new();
        for b in MODELS[i] {
            let [color, x, y, z, w, d, h, r] = b.map(f64::from);
            all.box_(x, y, z, w, d, h, r, COLORS[color as usize]);
        }
        all
    });
}

/// What whoever tests wears, before (0) and after the head (1), and on the face (2). Goofs are little more than a head.
pub(crate) fn wear(c: &mut Canvas, look: &Look, camera: Camera, level: f64, step: u8) {
    if level <= 0.0 {
        return;
    }
    let (ahead, i) = (camera.facing(p3(0.0, 1.0, 0.0)), number(&look.face));
    let [y, z, near, far, half, ear, model] = FACES[i];
    c.with_opacity(level, |c| {
        if step < 2 {
            if model > 0 && step == (model == 3 && ahead <= 0.0) as u8 {
                KEPT.with(|all| all[model as usize].draw(c, camera));
            }
        } else if ahead > 0.05 {
            let (sin, cos) = if i == 6 { smirk::front(camera) } else { pips::front(camera) }.sin_cos();
            // On the dark screen of a robot, a dark frame would be lost.
            let pen = paint::pen(if i < 2 { COLORS[2] } else { INK }, 2.8).round_join();
            for side in [-1, 1] {
                let at = |x: i8, up: i8| {
                    let p = small([x * side, y, z + up]);
                    // The round ones are drawn upright, and only their faces go around them.
                    if i < 6 { camera.project(p) } else { Point::new(p.y * sin + p.x * cos, -p.z) }
                };
                c.line(pen, at(0, 2), at(near, 2));
                c.line(pen, at(far, 2), at(ear, 2));
                c.polygon(GLASS, Some(pen), &[at(near, -half), at(far, -half), at(far, half), at(near, half)]);
            }
        }
    });
}

/// What stands on the table and what they hold. The origin is that of the seat.
pub(crate) fn draw(c: &mut Canvas, camera: Camera, lab: &Lab) {
    let now = lab.0.get();
    // First the laptop goes, then this comes.
    let shown = now.level * 2.0 - 1.0;
    if shown <= 0.0 {
        return;
    }
    let mut open: [f64; THINGS] = std::array::from_fn(|i| camera.depth(now.place(i)) + f64::from(PLACES[i][10]));
    c.with_opacity(shown, |c| {
        for _ in 0..THINGS {
            let next = (1..THINGS).fold(0, |a, b| if open[b] < open[a] { b } else { a });
            open[next] = f64::INFINITY;
            now.draw(c, camera, next);
        }
    });
}

impl Now {
    #[inline(never)]
    fn draw(&self, c: &mut Canvas, camera: Camera, thing: usize) {
        let (place, round) = (self.place(thing), self.act / 4);
        let acts = PLACES[thing][6] == (self.act % 4) as i8;
        let (work, tilt) = if acts { (self.work(), (self.time * TURNS).sin() * 0.14 * self.lift) } else { (-1.0, 0.0) };
        if thing <= PAD {
            let at = camera.project(place);
            c.with_transform(Matrix::translate(at.x, at.y), |c| KEPT.with(|all| all[thing].draw(c, camera)));
        }
        // The liquid, small dots of it or of air, how far they are on their way, and how far that is
        let (mut lines, mut liquid, mut high, mut dots, mut way, mut to) = (LINES[thing], WHITE, 13.0, WHITE, -1.0, 16.0);
        match thing {
            // Line by line
            PAD if acts => lines = &lines[..work as usize + 1],
            // What is swirled turns into another colour.
            FLASK => (liquid, high, way) = (COLORS[(round + 3 + (work > 2.0) as usize) % 6], 8.0, work),
            // They fall into the tube, and then bubbles rise there.
            PIPETTE => {
                liquid = COLORS[(round * 2 + 3 - work as usize) % 6];
                (dots, way, to) = (liquid, work.fract() * 5.0 - 1.0, -22.0);
            }
            TUBE.. => (liquid, high, way) = self.filled(thing - TUBE),
            _ => {}
        }
        let near = |[x, y, z]: [f64; 3]| camera.project(place + p3(x + z * tilt, y, z));
        for line in lines {
            let [color, width, x, y, z, to_x, to_y, to_z] = line.map(f64::from);
            let (color, to_z) = if color < 0.0 { (liquid, high) } else { (COLORS[color as usize], to_z) };
            c.line(paint::round_pen(color, width * 0.2), near([x, y, z]), near([to_x, to_y, to_z]));
        }
        for i in 0..3 {
            let way = way - f64::from(i) * 0.3;
            if (0.0..1.0).contains(&way) {
                c.ellipse(dots, None, near([0.0, 0.0, way * to]), 1.7, 1.7);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Long at it.
    fn in_lab(number: usize, time: f64, calm: f64) -> Lab {
        let lab = Lab::default();
        lab.follow(true, Camera::new(0.0), 1.0, number, calm);
        lab.follow(true, Camera::new(0.0), time, number, calm);
        lab
    }

    #[test]
    fn neighbours_never_do_the_same() {
        for i in 0..4000 {
            for number in 0..12 {
                let act = |n: usize| in_lab(n, 100.0 + i as f64 / 50.0, 0.0).0.get().act % 4;
                assert_ne!(act(number), act(number + 2), "{number} {i}");
            }
        }
    }

    #[test]
    fn everybody_does_all_of_it() {
        let acts: std::collections::HashSet<usize> = (0..40).map(|i| in_lab(3, 100.0 + i as f64, 0.0).0.get().act % 4).collect();
        assert_eq!(4, acts.len());
    }

    #[test]
    fn no_hand_and_no_thing_leaps() {
        for i in 0..(ACT * 1600.0) as usize {
            let at = |i: usize| in_lab(1, 100.0 + i as f64 / 200.0, 0.0);
            let (a, b) = (at(i), at(i + 1));
            for side in [-1.0, 1.0] {
                let rest = p3(side * 16.0, 53.0, 88.0);
                let way = a.hand(side, rest) - b.hand(side, rest);
                assert!(way.dot(way).sqrt() < 1.8, "{side} {i}: {way:?}");
            }
            let (a, b) = (a.0.get(), b.0.get());
            for thing in 0..THINGS {
                let way = a.place(thing) - b.place(thing);
                assert!(way.dot(way).sqrt() < 1.8, "{thing} {i}: {way:?}");
            }
            for tube in 0..4 {
                assert!((a.filled(tube).1 - b.filled(tube).1).abs() < 0.3, "{i}");
            }
        }
    }

    #[test]
    fn a_change_takes_a_moment_and_a_wave_puts_everything_back() {
        let lab = Lab::default();
        let follow = |tests, time| lab.follow(tests, Camera::new(0.0), time, 0, 0.0);
        follow(false, 50.0);
        assert_eq!(0.0, lab.level());
        follow(true, 50.1);
        assert!(lab.level() > 0.0 && lab.level() < 0.5);
        follow(true, 51.0);
        assert_eq!(1.0, lab.level());
        follow(false, 52.0);
        assert_eq!(0.0, lab.level());
        assert!((0..400).all(|i| in_lab(0, 100.0 + i as f64 / 9.0, 1.0).hand(1.0, p3(16.0, 53.0, 88.0)) == P3::default()));
    }
}
