//! Whoever runs tests works in a small laboratory instead of at the laptop: a rack with test tubes and a flask. What is only needed for one of the
//! four acts, comes and goes with it: a pipette that lets colours drip into the tubes, a notepad and a pen, a ruler.
//! White coat, square glasses. All shapes and places are lists of small numbers, because the page has to stay small.

use crate::figure::{Face, Look, INK};
use crate::iso::{p3, Camera, Sprite, P3};
use crate::paint::{self, WHITE};
use crate::robot::Kind;
use crate::{pips, smirk};
use crate::walk::smooth;
use classroom_gfx::{Brush, Canvas, Color, Matrix, Point};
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

// What there is. 1 is the bar of the rack, in front of the tubes. From PAD to RULER, it is only there during its act.
const RACK: usize = 0;
const PAD: usize = 2;
const PEN: usize = 3;
const PIPETTE: usize = 4;
const RULER: usize = 5;
const FLASK: usize = 6;
/// The first of the three.
const TUBE: usize = 7;
const THINGS: usize = 10;
/// How far the others go away while it writes, to the side and ahead.
const AWAY: P3 = p3(12.0, 28.0, 0.0);
/// Seen from the middle of the bench: its place, where it is during its act, and that act. Then how far it goes on with each quarter of the act,
/// and how wide the circles are that it makes. The pipette goes from tube to tube, the pen from line to line.
/// At last: so much nearer it counts. The tubes are in their rack, and the pen is on the pad.
static PLACES: [[i8; 11]; THINGS] = [
    [12, 6, 0, 0, 0, 0, -1, 0, 0, 0, -20],
    [12, 14, 0, 0, 0, 0, -1, 0, 0, 0, 20],
    [-26, -13, 0, -26, -13, 0, WRITE, 0, 0, 0, -20],
    [-26, -7, 2, -26, -7, 2, WRITE, 0, -5, 6, 20],
    [27, 6, 48, 27, 6, 48, DRIP, -15, 0, 0, 0],
    [-4, 4, 4, 10, -2, 24, MEASURE, 0, 0, 1, 0],
    [-27, 4, 0, -27, -2, 10, SWIRL, 0, 0, 4, 0],
    [-3, 6, 4, 0, 0, 0, -1, 0, 0, 0, 0],
    [12, 6, 4, 25, 0, 30, MEASURE, 0, 0, 0, 0],
    [27, 6, 4, 0, 0, 0, -1, 0, 0, 0, 0],
];
/// What the first and the second hand hold in each act, and where.
static GRIPS: [[(usize, [i8; 3]); 2]; 4] = [
    [(PIPETTE, [0, 0, 24]), (FLASK, [0, 0, 30])],
    [(PEN, [3, -3, 9]), (PAD, [-14, 2, 4])],
    [(TUBE + 1, [0, 0, 30]), (RULER, [0, 0, 6])],
    [(RACK, [23, 0, 25]), (FLASK, [0, 0, 30])],
];

pub(crate) const GLASS: Color = Color::hex("#40E8F6FF");
pub(crate) const COAT: Color = Color::hex("#F7FAFF");
const SEAM: Color = Color::hex("#B9C6D6");
/// Six liquids, and what the things are made of.
static COLORS: [Color; 12] = [
    Color::hex("#FF4F81"), Color::hex("#2FA8F0"), Color::hex("#FFC21F"), Color::hex("#46C25A"), Color::hex("#9A5BEA"), Color::hex("#FF8330"),
    INK, SEAM, Color::hex("#F4FAFF"), Color::hex("#3E9C93"), Color::hex("#8A5A33"), COAT,
];

/// Lines with round ends, as they look from every side: colour, thickness in quarters, from and to, each to the side and up.
/// The liquid: -1 its lower end, -2 a column with a flat top, -3 its surface.
type Lines = &'static [[i8; 6]];
const TUBE_LINES: Lines = &[
    [7, 52, 0, 7, 0, 33], [8, 41, 0, 7, 0, 33], [-1, 41, 0, 7, 0, 7], [-2, 41, 0, 7, 0, 0],
    [-3, 9, -4, 0, 4, 0], [11, 7, -2, 10, -2, 29], [7, 13, -6, 39, 6, 39],
];
static LINES: [Lines; THINGS] = [
    &[],
    &[],
    &[],
    &[[0, 15, 0, 0, 5, 14]],
    &[[7, 26, 0, 3, 0, 22], [8, 15, 0, 3, 0, 22], [-1, 15, 0, 3, 0, 13], [0, 42, 0, 25, 0, 30]],
    &[[2, 36, 0, 4, 0, 36], [6, 6, 0, 6, 4, 6], [6, 6, 0, 13, 4, 13], [6, 6, 0, 20, 4, 20], [6, 6, 0, 27, 4, 27], [6, 6, 0, 34, 4, 34]],
    &[
        [7, 40, 0, 14, 0, 34], [7, 120, 0, 15, 0, 15], [8, 108, 0, 15, 0, 15], [8, 28, 0, 14, 0, 34], [-1, 48, -5, 8, 5, 8], [-3, 9, -11, 0, 11, 0],
        [11, 9, -8, 17, -5, 22], [7, 13, -5, 37, 5, 37],
    ],
    TUBE_LINES, TUBE_LINES, TUBE_LINES,
];
/// Boxes: colour, place, size and how round. The rack and its bar, a pad, and the coats of robots, goofs, ninjas and smirks, and Claudes: each with
/// a seam and a belt at the back.
static MODELS: [&[[i8; 8]]; 7] = [
    &[[9, -25, 9, 0, 50, 18, 5, 2], [9, -25, 9, 5, 4, 18, 17, 1], [9, 21, 9, 5, 4, 18, 17, 1]],
    &[[9, -25, 2, 18, 50, 3, 4, 1]],
    &[[10, -15, 12, 0, 30, 24, 2, 1], [8, -13, 10, 2, 26, 20, 1, 1]],
    &[[11, -27, 16, 44, 54, 43, 41, 9], [7, -1, 17, 46, 1, 1, 28, 0], [7, -16, -27, 58, 32, 1, 5, 2]],
    &[[11, -37, 14, 44, 74, 38, 34, 9], [7, -22, -24, 58, 44, 1, 5, 2]],
    &[[11, -24, 15, 44, 48, 31, 43, 9], [7, -1, 16, 46, 1, 1, 28, 0], [7, -14, -16, 58, 28, 1, 5, 2]],
    &[[11, -39, 25, 44, 78, 50, 29, 5], [7, -1, 26, 46, 1, 1, 26, 0], [7, -24, -25, 56, 48, 1, 5, 2]],
];
/// By face, the round ones at last: how far in front it is, the height of the eyes, where a glass begins and ends, half its height,
/// where the frame ends, and the coat. Then those without a face, who only have sunglasses.
static FACES: [[i8; 7]; 11] = [
    [26, 114, 2, 21, 8, 35, 3], [30, 112, 2, 20, 8, 27, 3], [24, 113, 3, 32, 13, 36, 3], [26, 98, 2, 25, 10, 32, 4], [24, 112, 3, 21, 8, 28, 5],
    [22, 106, 5, 30, 11, 36, 6], [27, 112, 3, 19, 7, 27, 5], [25, 100, 2, 21, 10, 27, 0],
    [28, 112, 3, 28, 12, 31, 0], [24, 118, 3, 22, 8, 27, 0], [11, 117, 2, 21, 9, 23, 0],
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
        Face::Block(block) => 8 + block.kind as usize,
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
        let aside = ease(-camera.facing(p3(0.0, 1.0, 0.0)) / 0.6);
        let bench = p3(14.0 * aside, 68.0, 82.0);
        self.0.set(Now { level, time, act: all as usize, part, reach: ease(edge) * ready, lift: ease(edge - 1.0) * ready, bench });
    }

    #[inline(never)]
    pub fn leave(&self) {
        self.0.set(Now::default());
    }

    pub fn level(&self) -> f64 {
        self.0.get().level
    }

    /// How far a hand is from where it lies otherwise.
    pub fn hand(&self, side: f64, rest: P3) -> P3 {
        let now = self.0.get();
        let (thing, at) = GRIPS[now.act % 4][(side < 0.0) as usize];
        (now.place(thing) + small(at) - rest) * now.reach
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
        let mut home = self.bench + small([x, y, z]);
        let acts = act == (self.act % 4) as i8;
        if !acts && self.act % 4 == WRITE as usize {
            home = home + AWAY * self.lift;
        }
        if !acts {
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
        (COLORS[(self.act / 4 * 2 + i + if since < 0.0 { 4 } else { 0 }) % 6], 14.0 + 12.0 * (ease(since) - ease(progress * 2.0 - 7.0)), since)
    }
}

thread_local! {
    /// What does not move is kept, from each side. And sunglasses: dark above, lighter below.
    static KEPT: ([Sprite; 7], Brush) = (std::array::from_fn(|i| {
        let mut all = Sprite::new();
        for b in MODELS[i] {
            let [color, x, y, z, w, d, h, r] = b.map(f64::from);
            all.box_(x, y, z, w, d, h, r, COLORS[color as usize]);
        }
        all
    }), Brush::linear(&[(0.0, Color::hex("#F80A0C18")), (0.45, Color::hex("#F02A1E54")), (1.0, Color::hex("#D0A478EC"))], Point::new(0.0, 0.0), Point::new(0.1, 1.0)));
}

/// What whoever tests wears: the coat, before the head is drawn, and later the glasses.
pub(crate) fn wear(c: &mut Canvas, look: &Look, camera: Camera, level: f64, glasses: bool) {
    if level <= 0.0 {
        return;
    }
    c.with_opacity(level, |c| {
        let model = FACES[number(&look.face)][6];
        if glasses {
            put_on(c, look, camera, None);
        } else if model > 0 {
            // Pips have a coat of their own.
            KEPT.with(|all| all.0[model as usize].draw(c, camera));
        }
    });
}

/// The square glasses of whoever tests, or sunglasses that are pushed up so far.
#[inline(never)]
pub(crate) fn put_on(c: &mut Canvas, look: &Look, camera: Camera, shades: Option<f64>) {
    let i = number(&look.face);
    let [y, z, near, far, half, ear, _] = FACES[i];
    let (dark, round, ahead) = (shades.is_some(), matches!(i, 6 | 7), camera.facing(p3(0.0, 1.0, 0.0)));
    let (sin, cos) = if i == 6 { smirk::front(camera) } else { pips::front(camera) }.sin_cos();
    // On the dark screen of a robot, a dark frame would be lost.
    let color = if dark && matches!(i, 0 | 1 | 8) { COAT } else if !dark && i < 2 { COLORS[2] } else { INK };
    let pen = paint::pen(color, 2.8).round_join();
    for side in [-1, 1] {
        let at: &dyn Fn(i8, i8, i8) -> Point = &|x, y, up| {
            let p = small([x * side, y, z + up]) + p3(0.0, 0.0, shades.unwrap_or(0.0));
            // The round ones are drawn upright, and only their faces go around them.
            if round { Point::new(p.y * sin + p.x * cos, -p.z) } else { camera.project(p) }
        };
        if dark && camera.facing(p3(side.into(), 0.0, 0.0)) > 0.05 && ahead > -0.4 {
            c.line(paint::round_pen(INK, 3.4), at(ear, y, 3), at(ear, 0, 3));
        }
        if if i == 6 { cos } else { ahead } <= 0.05 {
            continue;
        }
        let up = if dark { half - 3 } else { 2 };
        c.line(pen, at(0, y, up), at(near, y, up));
        c.line(pen, at(far, y, up), at(ear, y, up));
        // Sunglasses are narrower below.
        let cut = if dark { 4 } else { 0 };
        let glass = [(near, half), (far, half), (far, 0), (far - cut, -half), (near + cut, -half), (near, 0)].map(|(x, up)| at(x, y, up));
        c.polygon(if dark { KEPT.with(|all| all.1.clone()) } else { GLASS.into() }, Some(pen), &glass);
        if dark {
            // Light on it
            c.line(paint::round_pen(Color::hex("#A0FFFFFF"), 2.2), at(near + 8 - side * 3, y, -1), at(near + 8 + side * 3, y, half - 3));
        }
    }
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
        let stays = !(PAD..FLASK).contains(&thing);
        if !stays && !acts {
            return;
        }
        let (work, tilt) = if acts { (self.work(), (self.time * TURNS).sin() * 0.12 * self.lift) } else { (-1.0, 0.0) };
        // The liquid, small dots of it or of air, how far they are on their way, and how far that is
        let (mut liquid, mut high, mut way, mut to) = (WHITE, 13.0, -1.0, 22.0);
        match thing {
            // What is swirled turns into another colour.
            FLASK => (liquid, way) = (COLORS[(round + 3 + (work > 2.0) as usize) % 6], work),
            // They fall into the tube, and then bubbles rise there.
            PIPETTE => {
                liquid = COLORS[(round * 2 + 2 - work as usize % 3) % 6];
                (way, to) = (work.fract() * 5.0 - 1.0, -24.0);
            }
            TUBE.. => (liquid, high, way) = self.filled(thing - TUBE),
            _ => {}
        }
        c.with_opacity(if stays { 1.0 } else { self.reach }, |c| {
            let at = camera.project(place);
            if thing <= PAD {
                c.with_transform(Matrix::translate(at.x, at.y), |c| KEPT.with(|all| all.0[thing].draw(c, camera)));
            }
            if thing == PAD {
                // Line by line
                for i in 0..=work as i32 {
                    let long = (work - f64::from(i)).min(1.0) * 18.0;
                    let start = place + p3(10.0, 6.0 - f64::from(i) * 5.0, 3.0);
                    c.line(paint::pen(COLORS[i as usize], 2.2), camera.project(start), camera.project(start - p3(long, 0.0, 0.0)));
                }
            }
            let near = |x: f64, z: f64| at + Point::new(x + z * tilt, -z);
            for line in LINES[thing] {
                let [kind, width, x, mut z, to_x, mut to_z] = line.map(f64::from);
                let mut pen = paint::round_pen(if kind < 0.0 { liquid } else { COLORS[kind as usize] }, width * 0.25);
                if kind < -1.0 {
                    to_z = high;
                    pen.round_cap = false;
                }
                if kind < -2.0 {
                    z = high;
                    pen.color = paint::shade(liquid, 0.4);
                }
                c.line(pen, near(x, z), near(to_x, to_z));
            }
            for i in 0..3 {
                let way = way - f64::from(i) * 0.3;
                if (0.0..1.0).contains(&way) {
                    c.ellipse(if to < 0.0 { liquid } else { WHITE }, None, near(0.0, way * to), 2.0, 2.0);
                }
            }
        });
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
            for tube in 0..3 {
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
