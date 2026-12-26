//! Everyone who sits at a table.

use crate::failure;
use crate::typing::{self, Typing};
use crate::iso::{p3, Baked, Camera, Sprite, P3};
use crate::pips::Drop;
use crate::{critters, goofs, ninja, paint, pips, robot, smirk, stride};
use classroom_core::SessionStatus;
use classroom_gfx::{Canvas, Color, Matrix, Pen, Point, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

/// Who sits at the tables. The names are saved in the settings, so do not rename them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FigureTheme {
    #[default]
    Robots,
    Smirks,
    Goofs,
    Ninjas,
    Pips,
    Claude,
}

impl FigureTheme {
    pub const ALL: [FigureTheme; 6] =
        [FigureTheme::Robots, FigureTheme::Smirks, FigureTheme::Goofs, FigureTheme::Ninjas, FigureTheme::Pips, FigureTheme::Claude];

    /// As in the settings.
    pub fn name(self) -> &'static str {
        match self {
            FigureTheme::Robots => "Robots",
            FigureTheme::Smirks => "Smirks",
            FigureTheme::Goofs => "Goofs",
            FigureTheme::Ninjas => "Ninjas",
            FigureTheme::Pips => "Pips",
            FigureTheme::Claude => "Claude",
        }
    }

    pub fn parse(name: &str) -> Option<FigureTheme> {
        // The tiny humans of older versions made way for these.
        let name = if name == "Humans" { "Smirks" } else { name };
        FigureTheme::ALL.into_iter().find(|t| t.name() == name)
    }

    /// How many choices there are for each part of its look, in the order in which they are made.
    fn choices(self) -> &'static [u32] {
        match self {
            FigureTheme::Robots => &robot::CHOICES,
            FigureTheme::Smirks => &smirk::CHOICES,
            FigureTheme::Goofs => &goofs::CHOICES,
            FigureTheme::Ninjas => &ninja::CHOICES,
            FigureTheme::Pips => &pips::CHOICES,
            FigureTheme::Claude => &critters::CHOICES,
        }
    }
}

pub(crate) const SEAT_HEIGHT: f64 = 46.0;
/// Seconds from one wave of someone who has finished to the next, and how long one takes.
const WAVE_EVERY: f64 = 8.0;
const WAVE_FOR: f64 = 2.4;
pub(crate) const INK: Color = Color::hex("#17131F");
/// Body and accent.
pub(crate) const PALETTES: [(Color, Color); 10] = [
    (Color::hex("#C9F08A"), Color::hex("#7CC23C")),
    (Color::hex("#2F63E8"), Color::hex("#1B3FB5")),
    (Color::hex("#F4F1F4"), Color::hex("#F28A3C")),
    (Color::hex("#19A68A"), Color::hex("#F49A62")),
    (Color::hex("#F0603A"), Color::hex("#F7A29A")),
    (Color::hex("#9A35D6"), Color::hex("#F2A04E")),
    (Color::hex("#55AEF5"), Color::hex("#E3A6EE")),
    (Color::hex("#F7C83E"), Color::hex("#E8703A")),
    (Color::hex("#F583B4"), Color::hex("#7A3FD0")),
    (Color::hex("#5B2A86"), Color::hex("#9FDDE8")),
];

/// The choices that were made for one look.
pub(crate) type Picks = [usize; 5];

/// How somebody looks. Everybody who looks the same shares it, with its images.
pub(crate) struct Look {
    pub torso: Sprite,
    pub head: Sprite,
    pub body: Color,
    pub sleeve: Color,
    pub hand: Color,
    /// Second colour, also used for its blanket.
    pub accent: Color,
    pub face: Face,
}

/// What is drawn new for every picture.
pub(crate) enum Face {
    Robot(robot::Kind),
    Smirk(Box<Baked<Camera>>),
    Goof,
    Ninja,
    /// The big one, and the tiny one on the table.
    Pip(Box<[Drop; 2]>),
    Claude,
}

impl Look {
    /// Without a face, and with the arms of the most common kind.
    pub fn new(body: Color, accent: Color, face: Face) -> Look {
        Look { torso: Sprite::new(), head: Sprite::new(), body, sleeve: body, hand: accent, accent, face }
    }
}

thread_local! {
    static LOOKS: RefCell<HashMap<(FigureTheme, Picks), Weak<Look>>> = RefCell::new(HashMap::new());
}

/// Someone sitting at the origin and looking along +Y, modelled from all sides because the room can turn.
/// This moves the parts; each theme builds them and draws a face.
/// A figure must stay below Z = 155, where the speech bubble starts, and be at most 80 wide.
pub struct Figure {
    /// Makes figures blink and bob at different moments.
    phase: f64,
    look: Rc<Look>,
    /// Something to stretch a hand out to, seen from this seat, or none.
    pub reach: Cell<Option<P3>>,
    /// Works with a keyboard and a mouse instead of a small computer.
    pub has_mouse: Cell<bool>,
}

impl Figure {
    pub fn create(theme: FigureTheme, session_key: &str) -> Figure {
        // The same session always gets the same look, also after a restart.
        let hash = session_key.encode_utf16().fold(2166136261u32, |h, c| (h ^ c as u32).wrapping_mul(16777619));
        let mut choices = hash ^ (hash >> 15);
        let phase = (choices % 1000) as f64 / 1000.0 * typing::ROUND; // They slam at different moments, too.
        let mut picks: Picks = [0; 5];
        for (pick, count) in picks.iter_mut().zip(theme.choices()) {
            *pick = (choices % count) as usize;
            choices /= count;
        }
        Figure { phase, look: Figure::look(theme, picks), reach: Cell::new(None), has_mouse: Cell::new(false) }
    }

    fn look(theme: FigureTheme, picks: Picks) -> Rc<Look> {
        LOOKS.with(|looks| {
            if let Some(known) = looks.borrow().get(&(theme, picks)).and_then(Weak::upgrade) {
                return known;
            }
            let new = Rc::new(match theme {
                FigureTheme::Robots => robot::build(picks),
                FigureTheme::Smirks => smirk::build(picks),
                FigureTheme::Goofs => goofs::build(picks),
                FigureTheme::Ninjas => ninja::build(picks),
                FigureTheme::Pips => pips::build(picks),
                FigureTheme::Claude => critters::build(picks),
            });
            let mut looks = looks.borrow_mut();
            looks.retain(|_, l| l.strong_count() > 0);
            looks.insert((theme, picks), Rc::downgrade(&new));
            new
        })
    }

    #[cfg(test)]
    pub fn looks_like(&self, other: &Figure) -> bool {
        Rc::ptr_eq(&self.look, &other.look) && self.phase == other.phase
    }

    /// Main colour, also used for the computer.
    pub fn color(&self) -> Color {
        self.look.body
    }

    /// Second colour, also used for its blanket.
    pub fn accent(&self) -> Color {
        self.look.accent
    }

    pub fn sole(&self) -> Color {
        paint::shade(self.look.sleeve, -0.3)
    }

    /// What it does at its computer, or none if it does not work.
    pub(crate) fn typing(&self, status: SessionStatus, time: f64) -> Option<Typing> {
        let now = (status == SessionStatus::Working).then(|| typing::at(time + self.phase))?;
        Some(if self.has_mouse.get() || self.reach.get().is_some() { now.calm() } else { now })
    }

    /// Where the elbow and the hand are of someone who types, slams the computer on the table or has both arms up.
    fn typing_arm(now: &Typing, camera: Camera, side: f64) -> (P3, P3) {
        let mix = |a: P3, b: P3, part: f64| a + (b - a) * part;
        let (mut elbow, mut hand) = (p3(side * 30.0, 32.0, 90.0), p3(side * 15.0, 53.0, 88.0 + now.hands[(side > 0.0) as usize]));
        if side == raised_side(camera) {
            let held = typing_hold(camera);
            (elbow, hand) = (mix(elbow, p3(side * 40.0, 18.0, 96.0), now.lift), mix(hand, held + p3(0.0, -2.0, 4.0), now.lift));
        }
        (mix(elbow, p3(side * 43.0, 14.0, 104.0), now.fists), mix(hand, p3(side * 38.0, 18.0, 142.0), now.fists))
    }

    /// Draws everything except hands that rest on the table (see draw_hands).
    pub fn draw(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, time: f64) {
        let wave = self.wave(status, time);
        if wave > 0.0 && camera.facing(p3(0.0, 1.0, 0.0)) < -0.5 {
            self.draw_wave(c, camera, wave, time); // From behind, the body covers the arm until it comes up.
        }
        self.draw_with_face(c, camera, status, status, time);
    }

    /// How far the arm of someone who has finished is up: 0 to 1. A short wave now and then, until it leaves for the sofa.
    /// Nobody waves who is part of a team or has a hand elsewhere.
    pub(crate) fn wave(&self, status: SessionStatus, time: f64) -> f64 {
        if status != SessionStatus::Finished || self.has_mouse.get() || self.reach.get().is_some() {
            return 0.0;
        }
        let now = (time + self.phase).rem_euclid(WAVE_EVERY);
        let up = (now / 0.35).min((WAVE_FOR - now) / 0.35).clamp(0.0, 1.0);
        up * up * (3.0 - 2.0 * up)
    }

    fn draw_wave(&self, c: &mut Canvas, camera: Camera, up: f64, time: f64) {
        let side = raised_side(camera);
        let sway = ((time + self.phase) * 9.0).sin() * 9.0 * up;
        let (elbow, hand) = (p3(side * 30.0, 30.0, 90.0), p3(side * 17.0, 52.0, 88.0));
        let elbow = elbow + (p3(side * 46.0, 8.0, 94.0) - elbow) * up;
        let hand = hand + (p3(side * (54.0 + sway), 8.0, 128.0) - hand) * up;
        self.arm(c, camera.project(p3(side * 23.0, 14.0, 82.0)), camera.project(elbow), camera.project(hand));
    }

    /// `face`: the status that its face shows.
    fn draw_with_face(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, face: SessionStatus, time: f64) {
        let typing = self.typing(status, time);
        if let Some(now) = typing.as_ref().filter(|now| now.fists + now.lift > 0.0 && camera.facing(p3(0.0, 1.0, 0.0)) < -0.5) {
            // From behind, the body covers them until they come up beside the head.
            for side in [-1.0, 1.0].into_iter().filter(|side| now.fists > 0.0 || *side == raised_side(camera)) {
                let (elbow, hand) = Figure::typing_arm(now, camera, side);
                self.arm(c, camera.project(p3(side * 23.0, 14.0, 82.0)), camera.project(elbow), camera.project(hand));
            }
        }
        // Whoever types bends over the keys, the head more than the body.
        let lean = typing.map_or_else(|| Point::new(0.0, bob(status, time + self.phase)), |now| camera.project(p3(0.0, 6.0, -3.0) * now.bend));
        let body = if typing.is_some() { lean * 0.4 } else { Point::default() };
        c.with_transform(Matrix::translate(body.x, body.y), |c| self.look.torso.draw(c, camera));
        // Before the head, so that it never crosses the face.
        if status == SessionStatus::NeedsYou {
            // Always the arm on the viewer's right, where the head does not hide it.
            let side = raised_side(camera);
            let sway = ((time + self.phase) * 6.0).sin() * 5.0;
            self.arm(c, camera.project(p3(side * 24.0, 0.0, 78.0)), camera.project(p3(side * 50.0, 0.0, 92.0)), camera.project(p3(side * (54.0 + sway), 0.0, 128.0)));
        }
        c.with_transform(Matrix::translate(lean.x, lean.y), |c| {
            if let Face::Pip(both) = &self.look.face {
                both[0].draw(c, camera, face, time + self.phase);
                return;
            }
            if let Face::Smirk(head) = &self.look.face {
                smirk::draw_head(c, head, &Eyes { camera, status: face, t: time + self.phase });
                return;
            }
            self.look.head.draw(c, camera);
            if camera.facing(p3(0.0, 1.0, 0.0)) > 0.05 {
                self.draw_face(c, camera, face, time);
            }
        });
    }

    fn draw_face(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, time: f64) {
        let face = Eyes { camera, status, t: time + self.phase };
        match &self.look.face {
            Face::Robot(kind) => robot::draw_face(c, *kind, &face),
            Face::Goof => goofs::draw_face(c, &face),
            Face::Ninja => ninja::draw_face(c, &face),
            Face::Claude => critters::draw_face(c, &face),
            Face::Pip(_) | Face::Smirk(_) => {}
        }
    }

    /// What lies on the table, drawn after it.
    pub fn draw_hands(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, time: f64) {
        let t = time + self.phase;
        let hidden = camera.facing(p3(0.0, 1.0, 0.0)) < -0.5; // By the body
        let reach = self.reach.get();
        let typing = self.typing(status, time);
        for side in [-1.0, 1.0] {
            if hidden && reach.is_none() {
                continue;
            }
            if side == raised_side(camera) && status == SessionStatus::NeedsYou {
                continue; // This one is raised.
            }
            let wave = self.wave(status, time);
            if side == raised_side(camera) && wave > 0.0 {
                if !hidden {
                    self.draw_wave(c, camera, wave, time);
                }
                continue;
            }
            if let Some(goal) = reach.filter(|goal| side == if goal.x >= 0.0 { 1.0 } else { -1.0 }) {
                let shoulder = p3(side * 23.0, 14.0, 82.0);
                let way = goal - shoulder;
                let hand = shoulder + way * (66.0 / way.dot(way).sqrt()).min(1.0);
                self.arm(c, camera.project(shoulder), camera.project((shoulder + hand) * 0.5 + p3(0.0, 0.0, 4.0)), camera.project(hand));
                continue;
            }
            if hidden {
                continue;
            }
            let working = status == SessionStatus::Working;
            let (mut elbow, mut resting) = (p3(side * 30.0, 30.0, 90.0), p3(side * 17.0, 52.0, 88.0));
            if let Some(now) = &typing {
                (elbow, resting) = Figure::typing_arm(now, camera, side);
            }
            if self.has_mouse.get() && side == 1.0 {
                // Pushes the mouse around.
                let t = t * 2.2;
                let busy = if working { 1.0 } else { 0.0 };
                resting = p3(27.0 + (t * 1.3).sin() * 3.0 * busy, 53.0 + (t * 1.9).cos() * 2.5 * busy, 88.0);
            }
            self.arm(c, camera.project(p3(side * 23.0, 14.0, 82.0)), camera.project(elbow), camera.project(resting));
        }
        if let Face::Pip(both) = &self.look.face {
            // In a team there is company enough, and the table is full.
            if !self.has_mouse.get() {
                pips::draw_helper(c, &both[1], camera, status, t + 1.9);
            }
        }
    }

    fn arm(&self, c: &mut Canvas, shoulder: Point, elbow: Point, hand: Point) {
        let pen = paint::round_pen(self.look.sleeve, 7.5);
        c.line(pen, shoulder, elbow);
        c.line(pen, elbow, hand);
        c.ellipse(self.look.hand, None, hand, 6.5, 6.0);
    }

    /// Upright on two legs, for those on their way to the sofa. The origin is on the floor.
    /// `legs`: 0 as on a chair, 1 with straight legs. `looks`: with wide open eyes, because somebody has clicked it.
    pub fn draw_walking(&self, c: &mut Canvas, camera: Camera, distance: f64, swing: f64, time: f64, legs: f64, looks: bool) {
        let face = if looks { SessionStatus::NeedsYou } else { SessionStatus::Finished };
        let colors = stride::Colors { leg: self.look.sleeve, sole: self.sole(), sleeve: self.look.sleeve, hand: self.look.hand };
        stride::draw(c, camera, stride::at(distance, swing), legs, colors, |c| self.draw_with_face(c, camera, SessionStatus::Finished, face, time));
    }
}

/// Where someone holds up the computer: beside the head, on the viewer's right. Seen from its user.
pub(crate) fn typing_hold(camera: Camera) -> P3 {
    p3(raised_side(camera) * 46.0, 24.0, 116.0)
}

fn raised_side(camera: Camera) -> f64 {
    if camera.project(p3(1.0, 0.0, 0.0)).x >= 0.0 { 1.0 } else { -1.0 }
}

pub(crate) fn is_asleep(status: SessionStatus) -> bool {
    matches!(status, SessionStatus::Idle | SessionStatus::Quiet | SessionStatus::Gone)
}

fn bob(status: SessionStatus, t: f64) -> f64 {
    match status {
        SessionStatus::NeedsYou => -(t * 4.0).sin().abs() * 5.0,
        SessionStatus::Finished => 0.0,
        // It trembles.
        SessionStatus::Failed => 2.0 + (t * 31.0).sin() * 0.7 * (t * 1.7).sin().max(0.0),
        _ => 4.0 + (t * 1.2).sin() * 1.5,
    }
}

/// Where eyes look that race along a line and jump back to the next one: -1 to 1.
pub(crate) fn reading(t: f64) -> f64 {
    let part = (t / 1.2).rem_euclid(1.0);
    if part < 0.85 { (part / 0.85 * 5.0).floor() * 0.5 - 1.0 } else { 1.0 - (part - 0.85) / 0.15 * 2.0 }
}

/// Draws eyes and mouths that show the status.
pub(crate) struct Eyes {
    pub camera: Camera,
    pub status: SessionStatus,
    /// With the phase of the figure.
    pub t: f64,
}

impl Eyes {
    /// Two eyes that show the status. A corner radius of zero or more gives square eyes.
    pub fn eyes(&self, c: &mut Canvas, middle: P3, spread: f64, size: f64, color: Color, corner: Option<f64>) {
        let (camera, status, t) = (self.camera, self.status, self.t);
        let asleep = is_asleep(status);
        let blink = t % 4.3 < 0.14;
        let pen = Pen::new(color, (size * 0.3).max(2.4)).round();

        for side in [-spread, spread] {
            let eye = middle + p3(side, 0.0, 0.0);
            if status == SessionStatus::Failed {
                c.with_transform(camera.surface(eye.y, false), |c| failure::draw_bolt(c, Point::new(eye.x, eye.z), size * 0.95, 1.0, 1.0, t));
                continue;
            }
            let blink = blink || side > 0.0 && status == SessionStatus::Working && typing::at(t).winks;
            if asleep || blink || status == SessionStatus::Finished {
                // A line for closed eyes, an arch for happy ones.
                let rise = if status == SessionStatus::Finished && !blink { size * 0.57 } else if asleep { -size * 0.24 } else { 0.0 };
                let half = size * 0.52;
                let left = camera.project(eye + p3(-half, 0.0, 0.0));
                let top = camera.project(eye + p3(0.0, 0.0, rise));
                let right = camera.project(eye + p3(half, 0.0, 0.0));
                c.line(pen, left, top);
                c.line(pen, top, right);
                continue;
            }
            // Working figures look down at their computer and from side to side.
            let working = status == SessionStatus::Working;
            let look = eye + if working { p3(reading(t) * size * 0.24, 0.0, -size * 0.28) } else { P3::default() };
            let s = if status == SessionStatus::NeedsYou { size * 1.24 } else { size };
            match corner {
                None => camera.draw_spot(c, color, look, s * 0.42, s * 0.46),
                Some(corner) => c.with_transform(camera.surface(look.y, false), |c| {
                    c.rect(color, None, Rect::new(look.x - s / 2.0, look.z - s / 2.0, s, s), corner, corner);
                }),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session keeps its look, also after an update.
    #[test]
    fn everybody_looks_as_ever() {
        let keys = ["a", "session-1", "h\u{e9}\u{6f22}\u{1f600}", "0b0f3c1e-5a4d-4c8e-9a55-7d1f6a2e8b11"];
        let expected = [
            (FigureTheme::Robots, "#F4F1F4/#F28A3C #19A68A/#F49A62 #F7C83E/#E8703A #C9F08A/#7CC23C"),
            (FigureTheme::Smirks, "#F583B4/#7A3FD0 #5B2A86/#9FDDE8 #2F63E8/#1B3FB5 #C9F08A/#7CC23C"),
            (FigureTheme::Goofs, "#F27B5B/#E8503A #6FC04A/#3D4C8F #6FC04A/#FFB62E #8C6BE8/#E8503A"),
            (FigureTheme::Ninjas, "#5A1F3B/#E8303A #7A2430/#F583B4 #7A2430/#F583B4 #3A3A42/#F7C83E"),
            (FigureTheme::Pips, "#F583B4/#7A3FD0 #5B2A86/#9FDDE8 #2F63E8/#1B3FB5 #C9F08A/#7CC23C"),
            (FigureTheme::Claude, "#C9653F/#19A68A #D97757/#F583B4 #D97757/#F583B4 #D97757/#F7C83E"),
        ];
        for (theme, colors) in expected {
            for (key, colors) in keys.into_iter().zip(colors.split(' ')) {
                let figure = Figure::create(theme, key);
                let (body, accent) = colors.split_once('/').unwrap_or_default();
                assert_eq!((Color::hex(body), Color::hex(accent)), (figure.color(), figure.accent()), "{} {key}", theme.name());
            }
        }
    }

    #[test]
    fn those_who_look_the_same_share_it() {
        let all: Vec<Figure> = (0..500).map(|i| Figure::create(FigureTheme::Robots, &i.to_string())).collect();
        let mut looks: Vec<_> = all.iter().map(|f| Rc::as_ptr(&f.look)).collect();
        looks.sort();
        looks.dedup();
        assert_eq!(30, looks.len());
        drop(all);
        let _last = Figure::create(FigureTheme::Robots, "x");
        assert_eq!(1, LOOKS.with(|l| l.borrow().len()));
    }

    #[test]
    fn whoever_has_finished_waves_now_and_then() {
        let figure = Figure::create(FigureTheme::Robots, "a");
        let up = |status| (0..8000).filter(|i| figure.wave(status, *i as f64 / 1000.0) > 0.0).count();
        assert!((2000..2500).contains(&up(SessionStatus::Finished)));
        assert_eq!(0, up(SessionStatus::Working) + up(SessionStatus::NeedsYou) + up(SessionStatus::Idle));
        for i in 0..16000 {
            let at = |i: i32| figure.wave(SessionStatus::Finished, i as f64 / 1000.0);
            assert!((at(i) - at(i + 1)).abs() < 0.01, "the arm never leaps");
        }
        figure.has_mouse.set(true);
        assert_eq!(0, up(SessionStatus::Finished), "it is part of a team");
    }

    #[test]
    fn the_settings_know_all_themes() {
        for theme in FigureTheme::ALL {
            assert_eq!(Some(theme), FigureTheme::parse(theme.name()));
        }
        assert_eq!(Some(FigureTheme::Smirks), FigureTheme::parse("Humans"), "chosen in an older version");
        assert_eq!(None, FigureTheme::parse("Dragons"));
    }
}
