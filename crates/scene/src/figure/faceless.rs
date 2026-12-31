//! Cubes, Orbs and Slabs: sober themes without a face and without limbs. Each floats a little above its place, and one glowing line shows how it is.
//! Whatever others hold in a hand floats beside them.

use super::{raise, raised_side, beside, wondering, Face, Figure, Look, Picks, AHEAD, SEAT_HEIGHT};
use crate::computer::{share, Shared};
use crate::iso::{p3, Camera, Outline, Sprite, P3};
use crate::typing;
use crate::walk::smooth;
use crate::{laboratory, notebook, paint, phone, whiteboard, wristwatch};
use classroom_core::SessionStatus;
use classroom_gfx::{Brush, Canvas, Color, Geometry, Matrix, PathBuilder, Point};
use std::cell::RefCell;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Cube,
    Orb,
    Slab,
}

/// Colour of the line, tint of the body, and where the line is.
pub(crate) const CHOICES: [u32; 3] = [7, 4, 3];
/// None is like the red, orange or green that say how somebody is.
const LINES: [Color; 7] = [
    Color::hex("#3560FF"), Color::hex("#38B6FF"), Color::hex("#2FE0DC"), Color::hex("#8A5CFF"), Color::hex("#D070FF"), Color::hex("#EDF3FF"), Color::hex("#F2DC9A"),
];
const TINTS: [Color; 4] = [Color::hex("#D5D8E0"), Color::hex("#DFDCD8"), Color::hex("#C3CEDC"), Color::hex("#D2C9DD")];
const GLOSS: Color = Color::hex("#0C0E14");
const OFF: Color = Color::hex("#8A90A0");

/// Height of the lower end above the floor for whoever is at a table, and for whoever glides over the floor.
pub(crate) const BASE: f64 = 76.0;
const GLIDES: f64 = 26.0;
/// Of an orb: its radius, and the height of its middle.
const RADIUS: f64 = 30.0;
const MIDDLE: f64 = BASE + 35.0;

pub(crate) struct Block {
    pub kind: Kind,
    body: Rc<Body>,
    line: Color,
    style: usize,
}

/// Those of one tint share it, whatever the colour of their line.
struct Body {
    is: (Kind, usize, usize),
    shape: Sprite,
    /// With fewer edges, while the room turns or is small. All shapes have to be made anew then.
    coarse: Sprite,
}

impl Body {
    fn draw(&self, c: &mut Canvas, camera: Camera) {
        if Sprite::is_coarse() { &self.coarse } else { &self.shape }.draw(c, camera);
    }
}

thread_local! {
    static BODIES: Shared<Body> = const { RefCell::new(Vec::new()) };
    /// The near half of the ring of an orb. It looks the same from every side.
    static RING: Geometry = {
        let mut path = PathBuilder::new();
        path.begin(on_ring(-1.0), false);
        for i in -11..=12 {
            path.line_to(on_ring(f64::from(i) / 12.0));
        }
        path.end(false).build()
    };
}

pub(crate) fn build(kind: Kind, picks: Picks) -> Look {
    let (line, tint, style) = (LINES[picks[0] % 7], picks[1] % 4, picks[2] % 3);
    let is = (kind, tint, style);
    let body = BODIES.with(|known| share(known, |b| b.is == is, || Body { is, shape: shape(kind, TINTS[tint], style, 4), coarse: shape(kind, TINTS[tint], style, 2) }));
    Look::new(line, TINTS[tint], Face::Block(Block { kind, body, line, style }))
}

/// `steps`: how finely a quarter of a round edge is made.
fn shape(kind: Kind, tint: Color, style: usize, steps: u32) -> Sprite {
    let mut s = Sprite::new();
    match kind {
        Kind::Cube => {
            rounded(&mut s, [62.0, 56.0, 62.0], 13.0, 7.0, steps, tint);
            front(&mut s, [-24.5, BASE + 6.5, 49.0, 49.0], 28.0, 9.0);
        }
        Kind::Slab => {
            rounded(&mut s, [46.0, 20.0, 78.0], 10.0, 5.0, steps, tint);
            // Only a dark strip at one side
            front(&mut s, [slab_x(style) - 5.0, BASE + 9.0, 10.0, 60.0], 10.0, 5.0);
        }
        Kind::Orb => {
            let ring = |up: f64| -> Vec<P3> {
                let (sin, cos) = (up * FRAC_PI_2).sin_cos();
                (0..steps * 7).map(|i| (f64::from(i) / f64::from(steps * 7) * TAU).sin_cos()).map(|(y, x)| p3(x * cos * RADIUS, y * cos * RADIUS, MIDDLE + sin * RADIUS)).collect()
            };
            let half = |way: f64| (0..steps * 2).map(|i| ring(way * f64::from(i) / f64::from(steps * 2))).chain([ring(way * 0.98)]).collect::<Vec<_>>();
            s.loft(half(-1.0), Color::hex("#23262F"));
            s.loft(half(1.0), tint).bias(50.0);
        }
    }
    s
}

/// Where the line of a slab is.
fn slab_x(style: usize) -> f64 {
    if style == 1 { 12.0 } else { -12.0 }
}

/// A block with soft edges all around. `upright`: how round it is seen from the front, `edge`: how round the other edges are.
fn rounded(s: &mut Sprite, [width, depth, height]: [f64; 3], upright: f64, edge: f64, steps: u32, color: Color) {
    let ring = |y: f64, inset: f64| -> Vec<P3> {
        let (w, h, r) = (width / 2.0 - inset, height / 2.0 - inset, upright - inset);
        let corners = [(w - r, h - r), (r - w, h - r), (r - w, r - h), (w - r, r - h)];
        let around = (0..4).flat_map(|corner| (0..=steps).map(move |i| (corner, (corner as f64 + f64::from(i) / f64::from(steps)) * FRAC_PI_2)));
        around.map(|(corner, a)| p3(corners[corner].0 + a.cos() * r, y, BASE + height / 2.0 + corners[corner].1 + a.sin() * r)).collect()
    };
    for way in [-1.0, 1.0] {
        let bend = (0..=steps).map(|i| (f64::from(i) / f64::from(steps) * FRAC_PI_2).sin_cos());
        s.loft(std::iter::once(ring(0.0, 0.0)).chain(bend.map(|(sin, cos)| ring(way * (depth / 2.0 - edge * (1.0 - sin)), edge * (1.0 - cos)))).collect(), color);
    }
}

/// The black glossy part of the front, on the last part.
fn front(s: &mut Sprite, [x, z, w, h]: [f64; 4], y: f64, r: f64) {
    s.panel(x, y, z, w, h, r, GLOSS);
    // Light on it, from the upper left
    let shine = Brush::linear(&[(0.0, Color::hex("#50FFFFFF")), (0.55, Color::hex("#12FFFFFF")), (1.0, Color::hex("#00FFFFFF"))], Point::new(0.0, 0.0), Point::new(0.7, 1.0));
    s.mark(Outline::upright(x + 1.5, y, z + 1.5, w - 3.0, h - 3.0, r - 1.5), AHEAD, shine);
}

/// The place on a ring that is nearest to the viewer, as an angle.
const NEAREST: f64 = 0.555;

/// On the near side of the ring of an orb, from its left end at -1 to its right end at 1.
fn on_ring(part: f64) -> Point {
    let a = part * FRAC_PI_2 - NEAREST;
    Camera::new(0.0).project(p3(a.sin() * RADIUS, a.cos() * RADIUS, MIDDLE))
}

/// How the line glows.
struct Light {
    color: Color,
    /// From 0, which is off, to 1.
    strength: f64,
    width: f64,
    /// How much of its length can be seen.
    long: f64,
    /// It looks around, or runs from one end to the other: from -1 to 1.
    aside: f64,
    /// It is at work: only a part of the line is bright, and runs to and fro.
    runs: bool,
}

impl Block {
    fn light(&self, status: SessionStatus, t: f64, greets: f64) -> Light {
        let wave = |speed: f64| 0.5 + 0.5 * (t * speed).sin();
        let light = Light { color: self.line, strength: 0.9, width: 1.0, long: 1.0, aside: 0.0, runs: false };
        let light = match status {
            SessionStatus::Working => Light { strength: 0.85 + 0.15 * wave(2.6), aside: (t * 1.7).sin(), long: 0.5, runs: true, ..light },
            SessionStatus::NeedsYou => Light { color: paint::shade(self.line, 0.35), strength: 0.75 + 0.25 * wave(5.0), width: 1.45 + 0.35 * wave(5.0), ..light },
            SessionStatus::Finished => Light { aside: wondering(t).x, ..light },
            // It flickers now and then.
            SessionStatus::Failed => Light { color: Color::hex("#FF2B3F"), strength: if (t * 11.0).sin() * (t * 4.3).sin() > 0.5 { 0.45 } else { 1.0 }, width: 1.25, ..light },
            SessionStatus::Gone => Light { color: OFF, strength: 0.4, width: 0.7, long: 0.4, ..light },
            _ => Light { strength: 0.42, width: 0.75, long: 0.4, ..light },
        };
        Light { width: light.width + greets * 0.8, strength: light.strength + (1.0 - light.strength) * greets, long: light.long + (1.0 - light.long) * greets, ..light }
    }

    fn draw(&self, c: &mut Canvas, camera: Camera, light: &Light, shades: Option<&Look>) {
        let (to_us, half) = (camera.facing(AHEAD) > 0.03, 0.5 * light.long);
        if !to_us && self.kind != Kind::Orb {
            // Only a glow at the edge of the front, which is on the far side
            let (w, h, y) = if self.kind == Kind::Cube { (30.5, 62.0, 20.0) } else { (22.5, 78.0, 5.0) };
            let side = if camera.facing(p3(1.0, 0.0, 0.0)) > 0.0 { w } else { -w };
            let corner = |x: f64, z: f64| camera.project(p3(x, y, BASE + z));
            let edge = [corner(-side * 0.55, h), corner(side * 0.6, h), corner(side * 0.9, h - 3.0), corner(side, h - 12.0), corner(side, 14.0)];
            for (width, strength) in [(17.0, 0.1), (11.0, 0.16), (6.0, 0.35)] {
                let pen = paint::round_pen(see_through(light.color, strength * light.strength), width);
                edge.windows(2).for_each(|p| c.line(pen, p[0], p[1]));
            }
        }
        self.body.draw(c, camera);
        if let Some(look) = shades {
            // Before the light, which shines through.
            laboratory::put_on(c, look, camera, Some(0.0));
        }
        if self.kind == Kind::Orb {
            RING.with(|ring| {
                for (width, strength) in [(9.0, 0.12), (3.4, 0.5)] {
                    c.geometry(Brush::None, Some(paint::round_pen(see_through(light.color, strength * light.strength), width * (0.5 + 0.5 * light.width))), ring);
                }
            });
            // The brightest part of it is in front.
            let ahead = camera.rotate(AHEAD);
            let part = (ahead.x.atan2(ahead.y) + NEAREST + light.aside * if light.runs { 0.8 } else { 0.4 }) / FRAC_PI_2;
            let part = part - 4.0 * (part / 4.0).round_ties_even();
            let long = 0.3 * light.long;
            if part.abs() < 1.0 {
                let ends = [part - long, part, part + long].map(|p| on_ring(p.clamp(-1.0, 1.0)));
                glow(c, &ends, light, 4.6);
            }
            return;
        }
        if !to_us {
            return;
        }
        let at = |x: f64, y: f64, z: f64| camera.project(p3(x, y, BASE + z));
        if self.kind == Kind::Cube {
            let (long, z) = ([33.0, 26.0, 33.0][self.style] * half, [31.0, 31.0, 23.0][self.style]);
            let x = light.track(c, &|x| at(x, 28.0, z), long, 4.0);
            glow(c, &[at(x - long, 28.0, z), at(x + long, 28.0, z)], light, 4.0);
        } else {
            let (x, long) = (slab_x(self.style), if self.style == 2 { 36.0 } else { 48.0 } * half);
            let z = 39.0 + light.track(c, &|z| at(x, 10.0, 39.0 + z), long, 3.6);
            glow(c, &[at(x, 10.0, z - long), at(x, 10.0, z + long)], light, 3.6);
        }
    }
}

impl Light {
    /// Draws the faint part, and says where the middle of the bright one is. `half`: half of its length.
    fn track(&self, c: &mut Canvas, on: &dyn Fn(f64) -> Point, half: f64, width: f64) -> f64 {
        if !self.runs {
            return self.aside * 4.0;
        }
        let end = half / self.long;
        c.line(paint::round_pen(see_through(self.color, 0.35), width * 0.8), on(-end), on(end));
        self.aside * (end - half)
    }
}

fn see_through(color: Color, strength: f64) -> Color {
    // Few steps, so that a slow pulse does not change every picture.
    color.with_alpha(((strength * 32.0).round().clamp(0.0, 32.0) * 7.97) as u8)
}

/// A line of light: wide and faint, then narrow and bright.
fn glow(c: &mut Canvas, along: &[Point], light: &Light, width: f64) {
    let width = width * light.width;
    let white = paint::shade(light.color, 0.65);
    let core = if light.strength > 0.5 { 0.9 } else { 0.0 };
    for (color, more, strength) in [(light.color, 3.4, 0.15), (light.color, 2.0, 0.3), (light.color, 1.0, 1.0), (white, 0.36, core)] {
        if strength > 0.0 {
            let pen = paint::round_pen(see_through(color, strength * light.strength), width * more);
            along.windows(2).for_each(|p| c.line(pen, p[0], p[1]));
        }
    }
}

/// The nearest height that is whole pixels on screen, in steps that are not too small. The body stays sharp, and most pictures do not have to
/// paint it again.
fn on_pixel(c: &Canvas, high: f64) -> f64 {
    let scale = c.transform().m22.abs();
    if scale <= 0.01 {
        return high;
    }
    let step = (scale * 0.4).ceil() / scale;
    (high / step).round_ties_even() * step
}

fn shadow(c: &mut Canvas, high: f64, size: f64) {
    let size = size * (1.0 - high * 0.012);
    c.ellipse(Color::hex("#22203050"), None, Point::new(0.0, 0.0), 33.0 * size, 15.0 * size);
    c.ellipse(Color::hex("#2A203050"), None, Point::new(0.0, 0.0), 23.0 * size, 10.0 * size);
}

impl Figure {
    /// It has no limbs and no face, and floats.
    pub fn floats(&self) -> bool {
        matches!(self.look.face, Face::Block(_))
    }

    /// How high it is above its usual place.
    fn hover(&self, status: SessionStatus, time: f64) -> f64 {
        let t = time + self.phase;
        // Each at its own pace
        let calm = (t * (0.65 + self.phase * 3.7 % 0.3)).sin();
        match status {
            SessionStatus::NeedsYou => 5.0 + (t * 2.2).sin() * 2.5,
            SessionStatus::Failed => -11.0,
            SessionStatus::Finished | SessionStatus::Working => calm * 2.2,
            _ => -7.0 + calm * 1.2,
        }
    }

    /// The body and its light. `high`: how high it is above its usual place.
    pub(super) fn draw_block(&self, c: &mut Canvas, block: &Block, camera: Camera, (face, greets): (SessionStatus, f64), time: f64, high: f64) {
        let mut light = block.light(face, time + self.phase, greets.max(self.wave(face, time)));
        let pose = self.phone.get().unwrap_or_default();
        if pose.talks {
            light.width += 0.5 + 0.5 * (time * 9.0).sin();
        }
        light.aside += pose.shake;
        let looks = self.wristwatch.looks();
        if looks > 0.0 {
            light.aside = (looks * raised_side(camera) * 8.0).round() / 8.0;
        }
        c.with_transform(Matrix::translate(0.0, pose.nod * 5.0 - high), |c| block.draw(c, camera, &light, self.shades.then_some(&self.look)));
    }

    pub(super) fn draw_block_at_table(&self, c: &mut Canvas, block: &Block, camera: Camera, status: SessionStatus, time: f64) {
        let greeting = self.greeting();
        let mut high = self.hover(status, time);
        if let Some(now) = self.typing(status, time) {
            high -= now.bend * 3.0;
            if !self.has_mouse.get() && self.reach.get().is_none() {
                // It hits the table instead of slamming its computer there.
                let hit = typing::at(time + self.phase);
                high += (hit.lift * 15.0 - (hit.jump - 1.0).max(0.0) * 1.6) * (1.0 - greeting.0) * (1.0 - self.kit());
            }
        }
        let high = on_pixel(c, high);
        let seat = camera.project(p3(0.0, 0.0, SEAT_HEIGHT + 2.0));
        c.with_transform(Matrix::translate(seat.x, seat.y), |c| shadow(c, high, 1.0));
        let own = self.turned(camera).unwrap_or(camera);
        self.draw_block(c, block, own, (self.face(status), greeting.1), time, high);
        if let Some(pose) = self.phone.get().filter(|p| p.up > 0.5) {
            phone::draw(c, floating_phone(camera, pose.up), &pose, time);
        }
        let looks = self.wristwatch.looks();
        if looks > 0.0 {
            // It floats up beside whoever has no wrist.
            let at = floating_phone(camera, looks) + Point::new(0.0, (time * 1.7).sin() * 1.5);
            c.with_opacity(looks, |c| wristwatch::draw(c, at, 11.0, 0.0, time));
        }
    }

    /// What it works with moves by itself.
    pub(super) fn draw_block_things(&self, c: &mut Canvas, camera: Camera, time: f64) {
        if !self.has_mouse.get() {
            laboratory::draw(c, camera, &self.lab);
            notebook::draw(c, camera, &self.notebook);
        }
        if self.notebook.level() > 0.5 && self.turned(camera).is_none() {
            let (side, thinks) = (raised_side(camera), self.notebook.thinks());
            let rest = p3(side * 16.0, 53.0, 88.0);
            // While it thinks, the pencil hangs in the air above the page.
            let up = p3(0.0, 0.0, thinks * (15.0 + (time * 1.7).sin() * 2.0));
            notebook::draw_pencil(c, camera.project(rest + self.notebook.hand(true, side, rest) + up), 0.0, self.notebook.level() * 2.0 - 1.0);
        }
        if let Some(pose) = self.phone.get().filter(|p| p.up <= 0.5) {
            phone::draw(c, floating_phone(camera, pose.up), &pose, time);
        }
    }

    /// Glides over the floor. `legs`: 0 as at a table, 1 near the floor.
    pub(super) fn draw_block_gliding(&self, c: &mut Canvas, block: &Block, camera: Camera, time: f64, legs: f64, looks: bool) {
        let up = if looks { self.greeting().1.max(0.6) } else { 0.0 };
        let high = self.hover(SessionStatus::Working, time) * legs - (BASE - GLIDES) * smooth(legs);
        // The pen writes by itself.
        let pen = |c: &mut Canvas| if let Some(goal) = self.reach.get() { whiteboard::draw_floating_pen(c, camera, goal) };
        // The board is ahead, so the pen is behind the body if its back is to be seen.
        let behind = camera.facing(AHEAD) < 0.0;
        if behind {
            pen(c);
        }
        self.draw_block(c, block, camera, (if looks { SessionStatus::NeedsYou } else { SessionStatus::Working }, up), time, high);
        if !behind {
            pen(c);
        }
    }

    /// Lies still on the sofa, with a dim light. The origin is `BASE` below its lower end.
    pub(super) fn draw_block_resting(&self, c: &mut Canvas, block: &Block, camera: Camera, time: f64) {
        let greeting = self.greeting();
        c.with_transform(Matrix::translate(0.0, -BASE), |c| shadow(c, 0.0, 1.0));
        self.draw_block(c, block, self.turned(camera).unwrap_or(camera), (self.face(SessionStatus::Idle), greeting.1), time, greeting.1 * 6.0);
    }
}

/// From the table up beside the body.
fn floating_phone(camera: Camera, up: f64) -> Point {
    camera.project(raise(p3(raised_side(camera) * 42.0, 60.0, 84.0), beside(camera, 62.0) + p3(0.0, 0.0, 108.0), up))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure::FigureTheme;
    use crate::iso::P3;
    use crate::lounge::Lounge;
    use crate::phone::Pose;
    use crate::place::{Place, Scene};
    use crate::walk::Walk;
    use crate::{ghost, serious};
    use classroom_core::Session;
    use classroom_gfx::{Rect, Surface};
    use std::sync::Arc;

    const THEMES: [FigureTheme; 3] = [FigureTheme::Cubes, FigureTheme::Orbs, FigureTheme::Slabs];
    const SIGNAL: Color = Color::hex("#FF00FF");

    /// Somebody whose sleeves, hands and feet are in a colour that nothing else has.
    fn painted(theme: FigureTheme) -> Figure {
        let build = |kind| build(kind, [0; 5]);
        let look = match theme {
            FigureTheme::Cubes => build(Kind::Cube),
            FigureTheme::Orbs => build(Kind::Orb),
            FigureTheme::Slabs => build(Kind::Slab),
            _ => crate::robot::build([0; 5]),
        };
        let look = Rc::new(Look { sleeve: SIGNAL, hand: SIGNAL, ..look });
        Figure { look, ..Figure::create(theme, "a") }
    }

    /// How many pixels a limb has in this picture.
    fn limbs(draw: &dyn Fn(&mut Canvas)) -> usize {
        const SIZE: u32 = 420;
        let (mut surface, mut pixels) = (Surface::new(), vec![0; (SIZE * SIZE) as usize]);
        let c = surface.begin(SIZE, SIZE, 1.0);
        c.fill_rect(Color::WHITE, Rect::new(0.0, 0.0, f64::from(SIZE), f64::from(SIZE)));
        c.with_transform(Matrix::translate(210.0, 280.0), draw);
        surface.finish(&mut pixels, false);
        // Feet are a darker shade of it.
        let is_limb = |p: &&u32| {
            let [_, r, g, b] = p.to_be_bytes().map(i32::from);
            r - g > 110 && b - g > 110 && (r - b).abs() < 60
        };
        pixels.iter().filter(is_limb).count()
    }

    /// All that somebody does, from four sides.
    fn poses(theme: FigureTheme) -> Vec<(String, usize)> {
        use SessionStatus::*;
        let mut all = Vec::new();
        for turn in [0.0, 1.4, 3.1, 4.6] {
            let camera = Camera::new(turn);
            let mut add = |what: &str, draw: &dyn Fn(&mut Canvas)| all.push((format!("{} {what} {turn}", theme.name()), limbs(draw)));
            let at_table = |f: &Figure, status: SessionStatus, time: f64, c: &mut Canvas| {
                f.draw_at_table(c, camera, status, time);
                f.draw_hands(c, camera, status, time);
            };
            for status in [Working, NeedsYou, Finished, Idle, Quiet, Failed] {
                let f = painted(theme);
                add(&format!("{status:?}"), &|c| at_table(&f, status, 1.0 - f.phase, c));
            }
            let f = painted(theme);
            for since in [0.6, 1.1, 5.0] {
                add(&format!("hits the computer {since}"), &|c| at_table(&f, Working, since - f.phase, c));
            }
            f.reach.set(Some(p3(60.0, 60.0, 95.0)));
            add("tosses", &|c| at_table(&f, Working, 3.0, c));
            f.reach.set(None);
            f.greets.set(1.0);
            add("greets", &|c| at_table(&f, Finished, 3.0, c));
            f.greets.set(0.0);
            f.has_mouse.set(true);
            add("in a team", &|c| at_table(&f, Working, 3.0, c));
            f.has_mouse.set(false);
            for up in [0.0, 0.4, 1.0] {
                f.phone.set(Some(Pose { up, rings: up == 0.0, talks: up == 1.0, ..Pose::default() }));
                add(&format!("phones {up}"), &|c| at_table(&f, Working, 3.0, c));
            }
            f.phone.set(None);
            for i in 0..20 {
                f.dress(true, camera, f64::from(i) * 1.9, 0);
                add(&format!("tests {i}"), &|c| at_table(&f, Working, f64::from(i) * 1.9, c));
            }
            let f = painted(theme);
            for i in 0..10 {
                f.plan(true, camera, f64::from(i), 0);
                add(&format!("plans {i}"), &|c| at_table(&f, Working, f64::from(i), c));
            }
            let f = painted(theme);
            for i in 0..10 {
                f.wait(true, f64::from(i), 0);
                add(&format!("waits {i}"), &|c| at_table(&f, Working, f64::from(i), c));
            }
            let f = painted(theme);
            add("gone", &|c| ghost::draw(c, camera, &f, 1.0));
            add("rests", &|c| {
                f.greets.set(1.0);
                f.draw_resting(c, camera, 1.0);
                f.greets.set(0.0);
            });
            for level in [0.0, 1.0] {
                serious::set_level(level);
                for goal in [None, Some(p3(14.0, 62.0, 112.0))] {
                    f.reach.set(goal);
                    add(&format!("walks, serious {level}, writes {}", goal.is_some()), &|c| f.draw_walking(c, camera, 17.0, 1.0, 1.0, 1.0, false));
                }
                f.reach.set(None);
                // Up from the chair, over the floor and onto the sofa
                let walk = Walk::new(Arc::default(), Rc::new(painted(theme)), vec![P3::default(), p3(30.0, 0.0, 0.0)], 0, false, 0.0, 1.0);
                for time in [0.4, 1.0, 1.3, 1.6, 1.9] {
                    add(&format!("on the way, serious {level}, {time}"), &|c| walk.draw(c, camera, time, P3::default()));
                }
                let walk = Walk::out(Arc::default(), Rc::new(painted(theme)), vec![P3::default(), p3(60.0, 0.0, 0.0)], 0.0, 1.0);
                add(&format!("leaves, serious {level}"), &|c| walk.draw(c, camera, 1.0, P3::default()));
            }
            serious::set_level(0.0);
        }
        all
    }

    #[test]
    fn nobody_without_a_face_has_a_limb() {
        for theme in THEMES {
            for (pose, limb) in poses(theme) {
                assert_eq!(0, limb, "{pose}");
            }
        }
        // The robots show that this finds them.
        let robots = poses(FigureTheme::Robots);
        let with = robots.iter().filter(|p| p.1 > 20).count();
        assert!(with * 4 > robots.len() * 3, "{with} of {}: {robots:?}", robots.len());
    }

    #[test]
    fn nobody_without_a_face_has_a_limb_on_the_sofa() {
        let on_sofa = |theme: FigureTheme| {
            let guests: Vec<_> = (0..9).map(|i| Arc::new(Session { session_id: i.to_string(), ..Session::default() })).collect();
            let mut lounge = Lounge::new();
            lounge.invite(&guests, 0.0, true, &[], &mut |_, _| Rc::new(painted(theme)));
            let mut parts = Vec::new();
            lounge.parts(&mut parts);
            let scene = Scene { camera: Camera::new(0.0), time: 50.0, now: classroom_core::time::now(), visible: Rect::new(-1e6, -1e6, 2e6, 2e6), strip: None };
            limbs(&|c| c.with_transform(Matrix::scale(0.5, 0.5) * Matrix::translate(-100.0, -60.0), |c| (0..parts.len()).for_each(|i| lounge.draw_part(i, c, &scene))))
        };
        for theme in THEMES {
            assert_eq!(0, on_sofa(theme), "{}", theme.name());
        }
        assert!(on_sofa(FigureTheme::Robots) > 0);
    }

    #[test]
    fn they_can_be_told_apart() {
        for theme in THEMES {
            let all: Vec<Figure> = (0..3000).map(|i| Figure::create(theme, &format!("session-{i}"))).collect();
            let mut looks: Vec<_> = all.iter().map(|f| Rc::as_ptr(&f.look)).collect();
            looks.sort();
            looks.dedup();
            assert_eq!(84, looks.len(), "{}", theme.name());
            // The bodies are shared, or their pictures would need more memory than those of others.
            assert!(BODIES.with(|b| b.borrow().iter().filter(|b| b.strong_count() > 0).count()) <= 12);
        }
        let far = |a: Color, b: Color| (i32::from(a.r) - i32::from(b.r)).abs() + (i32::from(a.g) - i32::from(b.g)).abs() + (i32::from(a.b) - i32::from(b.b)).abs();
        for (i, a) in LINES.iter().enumerate() {
            assert!(LINES[..i].iter().all(|b| far(*a, *b) > 80), "{i}");
        }
    }

    #[test]
    fn floats_calmly() {
        for i in 0..50 {
            let f = Figure::create(FigureTheme::Cubes, &i.to_string());
            for status in [SessionStatus::Working, SessionStatus::Finished, SessionStatus::Idle] {
                let all: Vec<f64> = (0..2000).map(|i| f.hover(status, f64::from(i) / 100.0)).collect();
                assert!(all.windows(2).all(|p| (p[0] - p[1]).abs() < 0.03));
                let (low, high) = all.iter().fold((f64::MAX, f64::MIN), |a, b| (a.0.min(*b), a.1.max(*b)));
                assert!((1.0..5.0).contains(&(high - low)), "{status:?} {low} {high}");
            }
        }
    }
}
