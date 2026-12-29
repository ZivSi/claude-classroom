//! A spotlight on whoever is in view while the monitoring is on: the rest of the room is a bit darker, and they wave to the camera.

use crate::{night, serious};
use crate::walk::smooth;
use classroom_core::Session;
use classroom_gfx::{Brush, Canvas, Color, Geometry, Matrix, Point, Rect};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;

/// Seconds until it is there, and until it is gone.
const FADE: f64 = 0.4;
/// The middle of somebody, from where their seat stands.
const MIDDLE: Point = Point::new(-4.0, -84.0);
/// How far around it everything is as bright as ever, softly at the edge.
const REACH: f64 = 138.0;
/// The first wave starts when the light is there. Only whoever needs the person waves again: seconds from one to the next, and how long one takes.
const FIRST: f64 = 0.35;
const EVERY: f64 = 11.0;
const LONG: f64 = 3.6;

struct Light {
    key: String,
    /// 0 to 1
    level: f64,
    /// Seconds since it came
    age: f64,
}

thread_local! {
    /// Set before each picture: by session, how much of the light is there, and how much they greet.
    static LEVELS: RefCell<Vec<(String, f64, f64)>> = const { RefCell::new(Vec::new()) };
    /// Whoever has the light has a hand elsewhere, for a toss or a high five.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// Where they were drawn, and how strong their light is.
    static LIT: RefCell<Vec<(Matrix, f64)>> = const { RefCell::new(Vec::new()) };
    /// Where the light was in the picture before.
    static BEFORE: Cell<Option<Matrix>> = const { Cell::new(None) };
}

/// Who has the light, and those from whom it goes away.
#[derive(Default)]
pub struct Spotlight {
    lights: Vec<Light>,
    /// How dark the room around it is, from 0 to 1. It stays so while the light goes from one to the next.
    dim: f64,
}

impl Spotlight {
    /// Before each picture. `chosen`: who should have it. `needs_person`: whether they wait for the person.
    pub fn update(&mut self, chosen: Option<&str>, needs_person: bool, seconds: f64) {
        if let Some(key) = chosen.filter(|key| self.lights.iter().all(|l| l.key != *key)) {
            self.lights.push(Light { key: key.to_owned(), level: 0.0, age: 0.0 });
        }
        let step = |on: bool| if on { seconds / FADE } else { -seconds / FADE };
        let is_busy = BUSY.take();
        for light in &mut self.lights {
            light.level = (light.level + step(Some(light.key.as_str()) == chosen)).clamp(0.0, 1.0);
            // Nobody turns around to wave in the middle of a toss. The wave comes after it.
            if serious::level() >= 1.0 {
                // Whoever has not waved yet does so when serious mode is over.
                light.age = 0.0;
            } else if !is_busy || greets(light.age) > 0.0 {
                let next = FIRST + (((light.age - FIRST) / EVERY).floor().max(0.0) + 1.0) * EVERY;
                // It stops just before the next wave, which comes at once when they need the person after all.
                light.age = if needs_person { light.age + seconds } else { (light.age + seconds).min(next - 1e-6) };
            }
        }
        self.lights.retain(|l| l.level > 0.0 || Some(l.key.as_str()) == chosen);
        self.dim = (self.dim + step(chosen.is_some())).clamp(0.0, 1.0);
        night::set_dim(smooth(self.dim));
        LEVELS.with_borrow_mut(|all| {
            all.clear();
            all.extend(self.lights.iter().map(|l| (l.key.clone(), smooth(l.level), greets(l.age) * l.level * (1.0 - serious::level()))));
        });
        LIT.with_borrow_mut(Vec::clear);
        if chosen.is_some() {
            BEFORE.set(None);
        }
    }

    /// Whether it comes or goes, or somebody waves.
    pub fn is_moving(&self) -> bool {
        self.lights.iter().any(|l| l.level < 1.0 || greets(l.age) > 0.0) || self.lights.len() > 1 || self.lights.is_empty() && self.dim > 0.0
    }
}

fn greets(age: f64) -> f64 {
    let now = if age < FIRST { return 0.0 } else { (age - FIRST) % EVERY };
    (now / 0.6).min((LONG - now) / 0.6).clamp(0.0, 1.0)
}

fn of(session: &Session) -> Option<(f64, f64)> {
    LEVELS.with_borrow(|all| {
        // The light of an agent is on the session that leads it.
        let is_it = |key: &str| session.key() == key || session.agents.iter().any(|a| a.id == key);
        all.iter().filter(|l| is_it(&l.0)).map(|l| (l.1, l.2)).max_by(|a, b| a.0.total_cmp(&b.0))
    })
}

/// How far somebody is with waving to the camera: 0 not at all, 0.5 turned to it, 1 with the arm up.
pub fn greeting(session: &Session) -> f64 {
    of(session).map_or(0.0, |l| l.1)
}

/// How much of the light somebody has.
pub fn level(session: &Session) -> f64 {
    of(session).map_or(0.0, |l| l.0)
}

/// Whether somebody has some of the light.
pub fn is_on(session: &Session) -> bool {
    of(session).is_some()
}

/// While somebody has a hand elsewhere, they do not begin to wave.
pub fn wait(session: &Session) {
    if of(session).is_some() {
        BUSY.set(true);
    }
}

/// Remembers where somebody is, if the light is on them. The origin is where their seat stands. `down`: how much lower than on a
/// chair they are.
pub fn mark(c: &Canvas, session: &Session, down: f64) {
    if let Some((level, _)) = of(session) {
        LIT.with_borrow_mut(|all| all.push((Matrix::translate(0.0, down) * c.transform(), level)));
    }
}

/// Whoever had the light can leave the room at once. It fades where they were, or that spot would be dark for a moment.
fn keep_light() {
    let level = LEVELS.with_borrow(|all| all.iter().map(|l| l.1).fold(0.0, f64::max));
    if let Some(at) = BEFORE.get().filter(|_| level > 0.0) {
        LIT.with_borrow_mut(|all| if all.is_empty() { all.push((at, level)) });
    }
}

/// The darkness of the evening and around the light. By day and without a light, nothing is drawn.
pub fn draw_dark(c: &mut Canvas, window: Rect) {
    let veil = night::veil(0.0);
    if veil.a == 0 {
        return;
    }
    keep_light();
    // While the light goes from one to the next, neither has a bright spot when they change places here.
    let lit = LIT.with_borrow(|all| all.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)));
    let (Some((at, level)), Some(back)) = (lit, c.transform().invert()) else { return c.fill_rect(veil, window) };
    let strength = level * 2.0 - 1.0;
    if strength <= 0.0 {
        return c.fill_rect(veil, window);
    }
    let (middle, size) = place(at * back);
    darken(c, window, middle, REACH * size, [night::veil(strength), night::veil(strength * 0.5), veil]);
}

/// All but what is around the middle. The colours: in the light, at its edge and everywhere else.
fn darken(c: &mut Canvas, window: Rect, middle: Point, reach: f64, [light, soft, veil]: [Color; 3]) {
    // On whole pixels, or there would be lines between the parts.
    let pixels = c.transform().m11;
    let on_pixel = |v: f64| (v * pixels).round() / pixels;
    let (x0, x1) = (on_pixel(middle.x - reach), on_pixel(middle.x + reach));
    let (y0, y1) = (on_pixel(middle.y - reach), on_pixel(middle.y + reach));
    c.with_clip(window, |c| {
        let hole = Brush::radial(&[(0.0, light), (0.8, light), (0.9, soft), (1.0, veil)]);
        c.fill_rect(hole, Rect::from_points(Point::new(x0, y0), Point::new(x1, y1)));
        let around = [
            ((window.x, window.y), (window.right(), y0)),
            ((window.x, y1), (window.right(), window.bottom())),
            ((window.x, y0), (x0, y1)),
            ((x1, y0), (window.right(), y1)),
        ];
        for (from, to) in around {
            if to.0 > from.0 && to.1 > from.1 {
                c.fill_rect(veil, Rect::from_points(from.into(), to.into()));
            }
        }
    });
}

/// A light in the window itself, and everything else dark. Whoever is behind it is only faintly there, so that they do not get mixed up
/// with the one in the light. `level`: from 0 to 1.
pub fn draw_alone(c: &mut Canvas, window: Rect, middle: Point, size: f64, level: f64) {
    let dark = |part: f64| Color::hex("#1E0A18").with_alpha((level * part * 175.0) as u8);
    darken(c, window, middle, REACH * size, [night::floor().with_alpha((level * 215.0) as u8), dark(0.5), dark(1.0)]);
    c.with_transform(Matrix::scale(size, size) * Matrix::translate(middle.x, middle.y), |c| c.with_opacity(level, draw_beam));
}

/// The light itself, over the darkness: a beam from above, and its warm spot.
pub fn draw_light(c: &mut Canvas) {
    let Some(back) = c.transform().invert() else { return };
    // In the evening, the lamp on the table is there as well.
    let strength = 1.0 - 0.4 * night::level();
    let all = LIT.take();
    BEFORE.set(all.first().map(|l| l.0));
    for (at, level) in all {
        let (middle, size) = place(at * back);
        c.with_transform(Matrix::scale(size, size) * Matrix::translate(middle.x, middle.y), |c| c.with_opacity(level * strength, draw_beam));
    }
}

fn draw_beam(c: &mut Canvas) {
    let color = |alpha: u8| Color::hex("#FFF4C4").with_alpha(alpha);
    c.ellipse(Brush::radial(&[(0.0, color(0x16)), (0.75, color(0x20)), (0.88, color(0x34)), (1.0, color(0))]), None, Point::default(), REACH, REACH);
    // Several in one another make a soft edge. Each fades a bit higher, so that nobody sees steps.
    for i in 0..6 {
        let i = f64::from(i);
        let (lamp, half, foot, width) = (Point::new(150.0, -760.0), 20.0 - 2.0 * i, 20.0 - 11.0 * i, 122.0 - 9.0 * i);
        let beam = Geometry::polygon(&[
            Point::new(lamp.x - half, lamp.y),
            Point::new(lamp.x + half, lamp.y),
            Point::new(width, foot),
            Point::new(-width, foot),
        ]);
        c.geometry(Brush::linear(&[(0.82, color(0x0E)), (1.0, color(0))], Point::new(0.0, 0.0), Point::new(0.0, 1.0)), None, &beam);
    }
}

/// The middle of the light and its size, also for somebody who lies.
fn place(at: Matrix) -> (Point, f64) {
    (at.apply(MIDDLE), Point::new(at.m11, at.m12).length())
}

/// How far they have turned to the camera, and how far the arm is up.
pub(crate) fn parts(greeting: f64) -> (f64, f64) {
    (smooth((greeting * 2.0).min(1.0)), smooth((greeting * 2.0 - 1.0).max(0.0)))
}

/// The hand goes from side to side, and never to the face.
pub(crate) fn sway(time: f64) -> f64 {
    (time * 3.0 * PI).sin() * 9.0 + 5.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_goes_and_makes_them_wave_now_and_then() {
        let mut light = Spotlight::default();
        light.update(None, false, 1.0);
        assert!(!light.is_moving() && night::veil(0.0).a == 0);
        light.update(Some("a"), false, 0.1);
        assert!(light.is_moving());
        let mut waves = |needs: bool| {
            (0..220).filter(|_| {
                light.update(Some("a"), needs, 0.1);
                light.is_moving()
            }).count()
        };
        assert!((35..43).contains(&waves(false)), "once, to say hello");
        assert_eq!(0, waves(false), "and never again");
        assert!((70..85).contains(&waves(true)), "twice in 22 seconds, to get help");
        // From one to the next, the room does not get bright in between.
        let dark = night::veil(0.0).a;
        assert!(dark > 0);
        for _ in 0..10 {
            light.update(Some("b"), false, 0.1);
            assert_eq!(dark, night::veil(0.0).a);
        }
        assert_eq!(1, light.lights.len());
        light.update(None, false, 1.0);
        assert!(!light.is_moving() && night::veil(0.0).a == 0);
    }

    #[test]
    fn nobody_waves_in_the_middle_of_a_toss() {
        let (mut light, session) = (Spotlight::default(), Session { session_id: "a".into(), ..Session::default() });
        for _ in 0..50 {
            light.update(Some("a"), false, 0.05);
            wait(&session);
            assert_eq!(0.0, greeting(&session));
        }
        light.update(Some("a"), false, 0.05);
        for _ in 0..20 {
            light.update(Some("a"), false, 0.05);
        }
        assert_eq!(1.0, greeting(&session), "but right after it");
        for _ in 0..60 {
            wait(&session);
            light.update(Some("a"), false, 0.05);
        }
        assert_eq!(0.0, greeting(&session), "a wave that has begun goes on to its end");
    }
}
