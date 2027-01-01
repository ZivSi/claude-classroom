//! Everyone who sits at a table.

pub(crate) mod faceless;

use crate::failure;
use crate::laboratory::{self, Lab};
use crate::typing::{self, Typing};
use crate::iso::{p3, Baked, Camera, Sprite, P3};
use crate::pips::Drop;
use crate::walk::half_turn;
use crate::notebook::{self, Notebook};
use crate::phone::{self, Pose};
use crate::wristwatch::{self, Wristwatch};
use crate::{critters, goofs, ninja, paint, pips, robot, smirk, serious, spotlight, stride};
use classroom_core::{Session, SessionStatus};
use classroom_gfx::{Canvas, Color, Matrix, Pen, Point, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::rc::{Rc, Weak};

/// Who sits at the tables. The names are saved in the settings, so do not rename them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FigureTheme {
    #[default]
    Cubes,
    Orbs,
    Slabs,
    Robots,
    Smirks,
    Goofs,
    Ninjas,
    Pips,
    Claude,
}

impl FigureTheme {
    pub const ALL: [FigureTheme; 9] = [
        FigureTheme::Cubes, FigureTheme::Orbs, FigureTheme::Slabs, FigureTheme::Robots, FigureTheme::Smirks, FigureTheme::Goofs, FigureTheme::Ninjas,
        FigureTheme::Pips, FigureTheme::Claude,
    ];

    /// As in the settings.
    pub fn name(self) -> &'static str {
        match self {
            FigureTheme::Cubes => "Cubes",
            FigureTheme::Orbs => "Orbs",
            FigureTheme::Slabs => "Slabs",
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
            FigureTheme::Cubes | FigureTheme::Orbs | FigureTheme::Slabs => &faceless::CHOICES,
            FigureTheme::Robots => &robot::CHOICES,
            FigureTheme::Smirks => &smirk::CHOICES,
            FigureTheme::Goofs => &goofs::CHOICES,
            FigureTheme::Ninjas => &ninja::CHOICES,
            FigureTheme::Pips => &pips::CHOICES,
            FigureTheme::Claude => &critters::CHOICES,
        }
    }
}

const AHEAD: P3 = p3(0.0, 1.0, 0.0);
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
    /// None at all, only a line of light.
    Block(faceless::Block),
    /// The same as Claude with glasses.
    Teacher,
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
    /// Waves to the camera: 0 not at all, 0.5 turned to it, 1 with the arm up (`spotlight.rs`).
    pub greets: Cell<f64>,
    /// It makes a call (`phone.rs`).
    pub phone: Cell<Option<Pose>>,
    /// How much of the spotlight it has. The person looks at it, so it does not have to wave because it has finished.
    pub lit: Cell<f64>,
    /// Whether it runs tests, in a white coat and with glasses.
    pub(crate) lab: Lab,
    pub(crate) notebook: Notebook,
    pub(crate) wristwatch: Wristwatch,
    /// One in four has sunglasses.
    shades: bool,
}

impl Figure {
    pub fn create(theme: FigureTheme, session_key: &str) -> Figure {
        // The same session always gets the same look, also after a restart.
        let hash = session_key.encode_utf16().fold(2166136261u32, |h, c| (h ^ c as u32).wrapping_mul(16777619));
        let mut choices = hash ^ (hash >> 15);
        // Mixed in another way, so that nothing else depends on it.
        let shades = choices.wrapping_mul(0x9E3779B1) >> 30 == 0;
        let phase = (choices % 1000) as f64 / 1000.0 * typing::ROUND; // They slam at different moments, too.
        let mut picks: Picks = [0; 5];
        for (pick, count) in picks.iter_mut().zip(theme.choices()) {
            *pick = (choices % count) as usize;
            choices /= count;
        }
        Figure { shades, phase, look: Figure::look(theme, picks), reach: Cell::new(None), has_mouse: Cell::new(false), greets: Cell::new(0.0), phone: Cell::new(None), lit: Cell::new(0.0), lab: Lab::default(), notebook: Notebook::default(), wristwatch: Wristwatch::default() }
    }

    /// The one that gives advice (`teacher.rs`). It has a look of its own, so that its images are not those of somebody in the room.
    pub(crate) fn teacher() -> Figure {
        Figure { shades: false, phase: 0.0, look: Rc::new(critters::teacher()), reach: Cell::new(None), has_mouse: Cell::new(false), greets: Cell::new(0.0), phone: Cell::new(None), lit: Cell::new(0.0), lab: Lab::default(), notebook: Notebook::default(), wristwatch: Wristwatch::default() }
    }

    fn look(theme: FigureTheme, picks: Picks) -> Rc<Look> {
        LOOKS.with(|looks| {
            if let Some(known) = looks.borrow().get(&(theme, picks)).and_then(Weak::upgrade) {
                return known;
            }
            let new = Rc::new(match theme {
                FigureTheme::Cubes => faceless::build(faceless::Kind::Cube, picks),
                FigureTheme::Orbs => faceless::build(faceless::Kind::Orb, picks),
                FigureTheme::Slabs => faceless::build(faceless::Kind::Slab, picks),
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

    /// How high its blanket reaches: below its chin. The mouth of a goof is lower than those of others.
    pub(crate) fn chin(&self) -> f64 {
        if matches!(self.look.face, Face::Goof) { 45.0 } else { 64.0 }
    }

    pub fn sole(&self) -> Color {
        paint::shade(self.look.sleeve, -0.3)
    }

    /// What it does at its computer, or none if it does not work.
    pub(crate) fn typing(&self, status: SessionStatus, time: f64) -> Option<Typing> {
        let now = (status == SessionStatus::Working).then(|| typing::at(time + self.phase))?;
        let now = if self.has_mouse.get() || self.reach.get().is_some() || self.floats() { now.calm() } else { now };
        // The computer goes down before the hand comes up. Nobody types who is on the phone, and in the laboratory there are no keys.
        // And nobody who only waits.
        let up = self.phone.get().map_or(0.0, |p| p.up).max(self.wristwatch.level());
        let keys = (1.0 - up) * (1.0 - self.kit());
        let now = Typing { hands: now.hands.map(|h| h * keys), ..now };
        Some(match (1.0 - self.greeting().0) * (1.0 - up) * (1.0 - self.kit()) {
            1.0 => now,
            rest => Typing { lift: now.lift * rest, fists: now.fists * rest, jump: now.jump * rest, bend: now.bend * rest, winks: false, ..now },
        })
    }

    /// It is just about to slam its computer on the table, or does so.
    pub(crate) fn slams(&self, time: f64) -> bool {
        self.typing(SessionStatus::Working, time).is_some_and(|t| t.winks || t.lift > 0.0 || t.fists > 0.0)
    }

    /// Before each picture: what the spotlight makes it do.
    pub fn greet(&self, session: &Session) {
        self.greets.set(spotlight::greeting(session));
        self.lit.set(spotlight::level(session));
    }

    /// Before each picture: a white coat for whoever tests. `number`: the seat.
    pub fn dress(&self, tests: bool, camera: Camera, time: f64, number: usize) {
        self.lab.follow(tests, camera, time, number, self.greeting().0);
    }

    /// Before each picture: a notebook and a pencil for whoever makes a plan. A team has its shared screen there.
    pub fn plan(&self, plans: bool, camera: Camera, time: f64, number: usize) {
        self.notebook.follow(plans && !self.has_mouse.get(), camera, time, number);
    }

    /// Before each picture: whoever only waits looks at the watch. A team has work to do.
    pub fn wait(&self, waits: bool, time: f64, number: usize) {
        self.wristwatch.follow(waits && !self.has_mouse.get(), time, number);
    }

    /// How far its computer has made way for something else, from 0 to 1.
    pub(crate) fn kit(&self) -> f64 {
        self.lab.level().max(self.notebook.level())
    }

    /// Has the coat on, and its hands full.
    pub fn is_testing(&self) -> bool {
        self.lab.level() > 0.0
    }

    /// How far it has turned to the camera, and how far its arm is up to wave.
    fn greeting(&self) -> (f64, f64) {
        if self.reach.get().is_some() { (0.0, 0.0) } else { spotlight::parts(self.greets.get()) }
    }

    /// Whoever sits with the back to the camera looks around to wave: how the camera sees it then.
    fn turned(&self, camera: Camera) -> Option<Camera> {
        let k = self.greeting().0;
        if k <= 0.0 || camera.facing(AHEAD) > 0.2 {
            return None;
        }
        let way = half_turn(camera.towards_viewer() - PI / 2.0) * k;
        // In fixed steps, so that its picture is not made anew every time.
        Some(camera.turned((way / 0.1).round_ties_even() * 0.1))
    }

    /// What its face shows.
    fn face(&self, status: SessionStatus) -> SessionStatus {
        let calls = self.phone.get().is_some_and(|p| p.up > 0.5);
        let wakes = (self.greeting().0 > 0.5 || calls) && !matches!(status, SessionStatus::Failed | SessionStatus::Gone);
        if wakes { SessionStatus::NeedsYou } else { status }
    }

    /// On the sofa or a beanbag. It only wakes up to wave.
    pub fn draw_resting(&self, c: &mut Canvas, camera: Camera, time: f64) {
        self.lab.leave();
        self.notebook.leave();
        self.wristwatch.leave();
        if let Face::Block(block) = &self.look.face {
            return self.draw_block_resting(c, block, camera, time);
        }
        let up = self.greeting().1;
        let camera = self.turned(camera).unwrap_or(camera);
        if up > 0.0 {
            self.draw_arm(c, camera, &self.waving_arm(camera, raised_side(camera), up, time), true, true);
        }
        self.draw_with_face(c, camera, SessionStatus::Idle, self.face(SessionStatus::Idle), time);
    }

    /// Draws everything but the arms, for those who are not at a table.
    pub fn draw(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, time: f64) {
        self.draw_with_face(c, camera, status, status, time);
    }

    /// Draws everything except what lies on the table (see draw_hands).
    pub fn draw_at_table(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, time: f64) {
        if let Face::Block(block) = &self.look.face {
            return self.draw_block_at_table(c, block, camera, status, time);
        }
        if let Some(camera) = self.turned(camera) {
            let (side, up) = (raised_side(camera), self.greeting().1);
            self.draw_arm(c, camera, &self.waving_arm(camera, side, up, time), true, true);
            self.draw_with_face(c, camera, status, self.face(status), time);
            return self.draw_arm(c, camera, &self.waving_arm(camera, -side, 0.0, time), true, true);
        }
        // Behind the body: whatever is raised, so that it never crosses the face, and the upper arm on the far side.
        for side in [-1.0, 1.0] {
            let arm = self.arm(camera, side, status, time);
            if arm.behind {
                self.draw_arm(c, camera, &arm, true, true);
            } else if arm.is_far(camera, side) && camera.facing(AHEAD) > 0.0 {
                self.draw_arm(c, camera, &arm, true, false);
            }
        }
        self.draw_with_face(c, camera, status, self.face(status), time);
        if let Some(pose) = self.phone.get().filter(|p| p.up > 0.5) {
            // Before the head, or nobody would see it.
            let arm = self.arm(camera, raised_side(camera), status, time);
            self.draw_arm(c, camera, &arm, false, true);
            let hand = camera.project(arm.hand);
            phone::draw(c, hand - Point::new(0.0, 7.0), &pose, time);
            // The fingers are around it.
            c.ellipse(self.look.hand, None, hand + Point::new(-1.0, 3.0), 7.0, 5.0);
        }
        if self.wristwatch.looks() > 0.5 {
            let arm = self.arm(camera, raised_side(camera), status, time);
            self.draw_arm(c, camera, &arm, false, true);
            self.draw_wristwatch(c, camera, &arm, time);
        }
        if self.notebook.thinks() > 0.5 {
            let arm = self.arm(camera, raised_side(camera), status, time);
            self.draw_arm(c, camera, &arm, false, true);
            self.draw_pencil(c, camera.project(arm.hand));
        }
    }

    /// Between the hand and the elbow.
    fn draw_wristwatch(&self, c: &mut Canvas, camera: Camera, arm: &Arm, time: f64) {
        let (elbow, hand) = (camera.project(arm.elbow), camera.project(arm.hand));
        let way = hand - elbow;
        wristwatch::draw(c, elbow + way * 0.62, 8.0, way.y.atan2(way.x), time);
    }

    fn draw_pencil(&self, c: &mut Canvas, hand: Point) {
        notebook::draw_pencil(c, hand, self.notebook.thinks(), (self.notebook.level() * 2.0 - 1.0).max(0.0));
        c.ellipse(self.look.hand, None, hand, 6.5, 5.5);
    }

    /// Without a table in front of it: hangs down, or waves. `up`: 0 to 1.
    fn waving_arm(&self, camera: Camera, side: f64, up: f64, time: f64) -> Arm {
        let (elbow, hand) = (p3(side * 33.0, 16.0, 56.0), p3(side * 29.0, 30.0, 47.0));
        self.raised_arm(camera, side, elbow, hand, (up, spotlight::sway(time) * up, p3(0.0, 0.0, 130.0)))
    }

    /// Where an arm is right now.
    fn arm(&self, camera: Camera, side: f64, status: SessionStatus, time: f64) -> Arm {
        let shoulder = p3(side * 23.0, 14.0, 70.0);
        if let Some(goal) = self.reach.get().filter(|goal| side == if goal.x >= 0.0 { 1.0 } else { -1.0 }) {
            let way = goal - shoulder;
            let hand = shoulder + way * (74.0 / way.dot(way).sqrt()).min(1.0);
            return Arm { shoulder, elbow: (shoulder + hand) * 0.5 + p3(0.0, 0.0, 4.0), hand, behind: false };
        }
        let t = time + self.phase;
        let (elbow, mut hand) = (p3(side * 31.0, 37.0, 82.0), p3(side * 16.0, 53.0, 88.0));
        if self.is_testing() && !self.has_mouse.get() {
            hand = hand + self.lab.hand(side, hand);
        }
        if self.has_mouse.get() && side == 1.0 {
            // Pushes the mouse around.
            let busy = if status == SessionStatus::Working { 1.0 } else { 0.0 };
            hand = p3(27.0 + (t * 2.86).sin() * 3.0 * busy, 53.0 + (t * 4.18).cos() * 2.5 * busy, 88.0);
        }
        // How far it is up, how far it swings outwards, and where its hand is then.
        let is_raised = side == raised_side(camera);
        if let Some(pose) = self.phone.get().filter(|_| is_raised) {
            return self.raised_arm(camera, side, elbow, hand, (pose.up, self.ear(), p3(0.0, 0.0, 104.0)));
        }
        if is_raised && self.wristwatch.level() > 0.0 && self.greeting().1 <= 0.0 {
            // Before the chest on that side, where the head can look at it.
            return self.raised_arm(camera, side, elbow, hand, (self.wristwatch.looks(), self.ear() - 6.0, p3(0.0, 0.0, 88.0)));
        }
        if self.notebook.level() > 0.0 {
            hand = hand + self.notebook.hand(is_raised, side, hand);
            if is_raised && self.greeting().1 <= 0.0 {
                let scratch = self.notebook.scratch();
                return self.raised_arm(camera, side, elbow, hand, (self.notebook.thinks(), self.ear() + 6.0 + scratch, p3(0.0, 0.0, self.chin() + 58.0 + scratch)));
            }
        }
        let (mut up, mut sway, mut top) = (0.0, 0.0, p3(0.0, 0.0, 130.0));
        if let Some(now) = self.typing(status, time) {
            hand.z += now.hands[(side > 0.0) as usize];
            up = now.fists;
            if is_raised && now.lift > 0.0 {
                (up, sway, top.z) = (now.lift, -4.0, 114.0);
            }
        } else if is_raised && status == SessionStatus::NeedsYou {
            up = 1.0 - serious::level();
            sway = (t * 6.0).sin() * 5.0 * up;
        } else if is_raised {
            up = self.wave(status, time);
            sway = (t * 9.0).sin() * 8.0 * up;
        }
        let waves = self.greeting().1;
        if is_raised && waves > up {
            (up, sway) = (waves, spotlight::sway(time) * waves);
        }
        self.raised_arm(camera, side, elbow, hand, (up, sway, top))
    }

    /// How much nearer than usual a hand has to be to reach the head. Some are narrow.
    fn ear(&self) -> f64 {
        if matches!(self.look.face, Face::Smirk(..) | Face::Pip(_)) { -22.0 } else { -8.0 }
    }

    /// From where its elbow and its hand lie to beside the head.
    fn raised_arm(&self, camera: Camera, side: f64, elbow: P3, hand: P3, (up, sway, top): (f64, f64, P3)) -> Arm {
        let shoulder = p3(side * 23.0, 14.0, 70.0);
        if up <= 0.0 {
            return Arm { shoulder, elbow, hand, behind: false };
        }
        let out = if side == raised_side(camera) { 1.0 } else { -1.0 };
        Arm {
            shoulder,
            elbow: raise(elbow, beside(camera, out * 50.0) + p3(0.0, 0.0, 92.0), up),
            hand: raise(hand, beside(camera, out * (60.0 + sway)) + top, up),
            behind: up > 0.5,
        }
    }

    /// How far the arm of someone who has finished is up: 0 to 1. A short wave now and then, until it leaves for the sofa.
    /// Nobody waves who is part of a team or has a hand elsewhere, and in serious mode nobody at all.
    pub(crate) fn wave(&self, status: SessionStatus, time: f64) -> f64 {
        if status != SessionStatus::Finished || self.has_mouse.get() || self.reach.get().is_some() {
            return 0.0;
        }
        let now = (time + self.phase).rem_euclid(WAVE_EVERY);
        let up = (now / 0.35).min((WAVE_FOR - now) / 0.35).clamp(0.0, 1.0);
        up * up * (3.0 - 2.0 * up) * (1.0 - self.lit.get()) * (1.0 - serious::level())
    }

    /// `face`: the status that its face shows.
    fn draw_with_face(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, face: SessionStatus, time: f64) {
        if let Face::Block(block) = &self.look.face {
            return self.draw_block(c, block, camera, (face, 0.0), time, 0.0);
        }
        let typing = self.typing(status, time);
        // Whoever types bends over the keys, the head more than the body.
        let lean = typing.map_or_else(|| Point::new(0.0, bob(status, time + self.phase)), |now| camera.project(p3(0.0, 6.0, -3.0) * now.bend));
        let body = if typing.is_some() { lean * 0.4 } else { Point::default() };
        let wear = |c: &mut Canvas, camera: Camera, glasses: bool| laboratory::wear(c, &self.look, camera, self.lab.level(), glasses);
        // A yes bends the head at the neck. A no goes from side to side, in fixed steps so that its picture is not made anew every time.
        let pose = self.phone.get().unwrap_or_default();
        let looks = (self.wristwatch.looks() * 8.0).round() / 8.0;
        let bend = pose.nod * 0.3 + looks * 0.2;
        let nod = if bend > 0.0 { camera.bent(p3(0.0, 0.0, self.chin()), bend) } else { Matrix::IDENTITY };
        c.with_transform(Matrix::translate(body.x, body.y), |c| {
            self.look.torso.draw(c, camera);
            wear(c, camera, false);
        });
        let camera = if pose.shake == 0.0 { camera } else { camera.turned((pose.shake * 3.0).round_ties_even() * 0.16) };
        let camera = if looks == 0.0 { camera } else { camera.turned(raised_side(camera) * camera.facing(AHEAD).signum() * looks * 0.5) };
        c.with_transform(nod * Matrix::translate(lean.x, lean.y), |c| {
            if let Face::Pip(both) = &self.look.face {
                both[0].draw(c, camera, face, time + self.phase, self.lab.level() > 0.5);
            } else if let Face::Smirk(head) = &self.look.face {
                smirk::draw_head(c, head, &Eyes { camera, status: face, t: time + self.phase });
            } else {
                self.look.head.draw(c, camera);
                if camera.facing(p3(0.0, 1.0, 0.0)) > 0.05 {
                    self.draw_face(c, camera, face, time);
                }
            }
            wear(c, camera, true);
            if self.shades && !self.is_testing() {
                // Whoever wants something or sleeps has them on the forehead, or nobody would see the eyes.
                let up = if matches!(face, SessionStatus::Working | SessionStatus::Finished) { 0.0 } else { 24.0 };
                laboratory::put_on(c, &self.look, camera, Some(up));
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
            Face::Teacher => critters::draw_teacher(c, &face),
            Face::Pip(_) | Face::Smirk(_) | Face::Block(_) => {}
        }
    }

    /// What lies on the table, drawn after it.
    pub fn draw_hands(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, time: f64) {
        if self.floats() {
            return self.draw_block_things(c, camera, time);
        }
        let hidden = self.turned(camera).is_some() || camera.facing(AHEAD) < -0.5 && self.kit() <= 0.0; // By the body
        // The laboratory. A team has its shared screen there, and only the coat and the glasses show that somebody tests.
        let lab = |c: &mut Canvas, before: bool| {
            if before == (camera.facing(AHEAD) <= 0.0) && !self.has_mouse.get() {
                laboratory::draw(c, camera, &self.lab);
                notebook::draw(c, camera, &self.notebook);
            }
        };
        lab(c, true);
        for side in [-1.0, 1.0] {
            let arm = self.arm(camera, side, status, time);
            if !arm.behind && (!hidden || self.reach.get().is_some()) {
                // Of the far one, only the lower half is in front of the body. Of a tester seen from behind, the body comes later and hides it.
                let whole = !arm.is_far(camera, side) || self.reach.get().is_some() || self.kit() > 0.0 && camera.facing(AHEAD) <= 0.0;
                self.draw_arm(c, camera, &arm, whole, true);
            }
        }
        lab(c, false);
        if self.notebook.level() > 0.5 && self.notebook.thinks() <= 0.5 && self.turned(camera).is_none() {
            self.draw_pencil(c, camera.project(self.arm(camera, raised_side(camera), status, time).hand));
        }
        if let Some(pose) = self.phone.get().filter(|p| p.up <= 0.5) {
            let side = raised_side(camera);
            let at = if pose.rings { p3(side * 42.0, 60.0, 84.0) } else { self.arm(camera, side, status, time).hand };
            phone::draw(c, camera.project(at), &pose, time);
        }
        if let Face::Pip(both) = &self.look.face {
            // In a team there is company enough, and the table is full. So it is while it tests.
            if !self.has_mouse.get() && self.kit() <= 0.0 {
                pips::draw_helper(c, &both[1], camera, status, time + self.phase + 1.9);
            }
        }
    }

    fn draw_arm(&self, c: &mut Canvas, camera: Camera, arm: &Arm, upper: bool, lower: bool) {
        let pen = paint::round_pen(paint::shade(self.look.sleeve, self.lab.level() * 0.94), 7.5);
        let [shoulder, elbow, hand] = [arm.shoulder, arm.elbow, arm.hand].map(|p| camera.project(p));
        if upper {
            c.line(pen, shoulder, elbow);
        }
        if lower {
            c.line(pen, elbow, hand);
            c.ellipse(self.look.hand, None, hand, 6.5, 6.0);
        }
    }

    /// Upright on two legs, for those on their way to the sofa. The origin is on the floor.
    /// `legs`: 0 as on a chair, 1 with straight legs. `looks`: with wide open eyes, because somebody has clicked it.
    pub fn draw_walking(&self, c: &mut Canvas, camera: Camera, distance: f64, swing: f64, time: f64, legs: f64, looks: bool) {
        self.lab.leave();
        self.notebook.leave();
        self.wristwatch.leave();
        if let Face::Block(block) = &self.look.face {
            return self.draw_block_gliding(c, block, camera, time, legs, looks);
        }
        let up = if looks { self.greeting().1 } else { 0.0 };
        let wave = (up, spotlight::sway(time) * up);
        let face = if looks { SessionStatus::NeedsYou } else { SessionStatus::Finished };
        let colors = stride::Colors { leg: self.look.sleeve, sole: self.sole(), sleeve: self.look.sleeve, hand: self.look.hand };
        stride::draw(c, camera, stride::walking(distance, swing, serious::level()), legs, colors, wave, self.reach.get(), &|c| self.draw_with_face(c, camera, SessionStatus::Finished, face, time));
    }
}

impl Figure {
    /// The teacher stands there with open eyes, and points at its words with a stick.
    pub(crate) fn draw_teaching(&self, c: &mut Canvas, camera: Camera, time: f64) {
        const UP: f64 = 0.8;
        let hand = camera.project(stride::raised_hand(camera, UP));
        let colors = stride::Colors { leg: self.look.sleeve, sole: self.sole(), sleeve: self.look.sleeve, hand: self.look.hand };
        stride::draw(c, camera, stride::at(0.0, 0.0), 1.0, colors, (UP, 0.0), None, &|c| {
            self.draw_with_face(c, camera, SessionStatus::Finished, SessionStatus::NeedsYou, time)
        });
        let along = Point::new(0.8, -0.6);
        c.line(paint::round_pen(Color::hex("#8A5A33"), 4.6), hand - along * 14.0, hand + along * 48.0);
        c.line(paint::round_pen(Color::hex("#FFF6E4"), 4.6), hand + along * 45.0, hand + along * 49.0);
        c.ellipse(self.look.hand, None, hand, 6.0, 5.8);
    }
}

/// Seen from the seat of its owner.
struct Arm {
    shoulder: P3,
    elbow: P3,
    hand: P3,
    /// Raised, and drawn behind the head.
    behind: bool,
}

impl Arm {
    /// On the side of the body that the viewer does not see.
    fn is_far(&self, camera: Camera, side: f64) -> bool {
        camera.facing(p3(side, 0.0, 0.0)) < 0.0
    }
}

/// Where the computer is that someone lifts from `place` on the table: up beside the head, on the viewer's right. Seen from its user.
pub(crate) fn typing_hold(camera: Camera, place: P3, lift: f64) -> P3 {
    raise(place, beside(camera, 80.0) + p3(0.0, 0.0, 106.0), lift)
}

/// From the table up beside the head: first out to the side and then up, so that nothing passes the face.
pub(crate) fn raise(from: P3, to: P3, part: f64) -> P3 {
    let way = to - from;
    let out = 1.0 - (1.0 - part).powi(3);
    from + p3(way.x * out, way.y * out, way.z * part.powi(3))
}

/// So far to the viewer's right, whichever way the figure looks.
pub(crate) fn beside(camera: Camera, right: f64) -> P3 {
    Camera::new(-camera.angle()).rotate(Camera::floor_at(Point::new(right, 0.0)))
}

pub(crate) fn raised_side(camera: Camera) -> f64 {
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

/// Where the eyes of somebody look who has finished and has nothing to do: to the ceiling and to the sides, never down. From -1 to 1, and up is 1.
pub(crate) fn wondering(t: f64) -> Point {
    const SPOTS: [(f64, f64); 7] = [(-0.7, 1.0), (0.4, 1.0), (1.0, 0.1), (0.8, 0.9), (0.0, 0.0), (-1.0, 0.1), (0.0, 1.0)];
    let turn = t / 1.9;
    let spot = |i: f64| SPOTS[i.rem_euclid(SPOTS.len() as f64) as usize];
    let ((from_x, from_y), (to_x, to_y)) = (spot(turn.floor() - 1.0), spot(turn.floor()));
    // A quick glance, then they stay there for a while.
    let part = (turn.rem_euclid(1.0) / 0.2).min(1.0);
    let part = part * part * (3.0 - 2.0 * part);
    Point::new(from_x + (to_x - from_x) * part, from_y + (to_y - from_y) * part)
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
            if asleep || blink {
                let rise = if asleep { -size * 0.24 } else { 0.0 };
                let half = size * 0.52;
                let left = camera.project(eye + p3(-half, 0.0, 0.0));
                let top = camera.project(eye + p3(0.0, 0.0, rise));
                let right = camera.project(eye + p3(half, 0.0, 0.0));
                c.line(pen, left, top);
                c.line(pen, top, right);
                continue;
            }
            let look = eye + match status {
                // Down at their computer and from side to side
                SessionStatus::Working => p3(reading(t) * size * 0.24, 0.0, -size * 0.28),
                SessionStatus::Finished => p3(wondering(t).x * size * 0.6, 0.0, wondering(t).y * size * 0.65),
                _ => P3::default(),
            };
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

    /// The hand that holds the page went on typing, which looked like clapping.
    #[test]
    fn with_the_notebook_no_hand_types() {
        let (figure, camera) = (Figure::create(FigureTheme::Robots, "a"), Camera::new(0.0));
        figure.plan(true, camera, 1.0, 0);
        let hands = |time: f64| {
            figure.plan(true, camera, time, 0);
            [-1.0, 1.0].map(|side| (figure.arm(camera, side, SessionStatus::Working, time).hand, side == raised_side(camera)))
        };
        let first = hands(100.0);
        for i in 0..4000 {
            let time = 100.0 + f64::from(i) / 100.0;
            for (at, (hand, writes)) in hands(time).into_iter().enumerate() {
                let way = hand - first[at].0;
                assert!(writes || way.dot(way) < 1e-9, "{time}: {way:?}");
                assert!(!writes || figure.notebook.thinks() > 0.0 || way.z.abs() < 1e-9, "{time}: {way:?}");
            }
        }
    }

    #[test]
    fn whoever_has_finished_looks_around() {
        let all: Vec<Point> = (0..1400).map(|i| wondering(i as f64 / 100.0)).collect();
        assert!(all.iter().all(|p| p.x.abs() <= 1.0 && (0.0..=1.0).contains(&p.y)), "never down");
        assert!(all.windows(2).all(|p| (p[1].x - p[0].x).abs() < 0.1 && (p[1].y - p[0].y).abs() < 0.1), "no jumps");
        for (x, y) in [(-1.0, 0.1), (1.0, 0.1), (0.0, 1.0)] {
            assert!(all.iter().any(|p| (p.x - x).abs() < 0.01 && (p.y - y).abs() < 0.01), "{x} {y}");
        }
    }

    /// How somebody looks from one side, with or without sunglasses. `lab`: runs tests.
    fn picture(theme: FigureTheme, shades: bool, lab: bool, status: SessionStatus, turn: f64) -> Vec<u32> {
        let (figure, camera) = (Figure { shades, ..Figure::create(theme, "a") }, Camera::new(turn));
        for time in [1.0, 2.0] {
            figure.dress(lab, camera, time, 0);
        }
        let (mut surface, mut pixels) = (classroom_gfx::Surface::new(), vec![0; 40_000]);
        surface.begin(200, 200, 1.0).with_transform(Matrix::translate(100.0, 180.0), |c| figure.draw_at_table(c, camera, status, 2.0));
        surface.finish(&mut pixels, false);
        pixels
    }

    #[test]
    fn some_always_have_sunglasses() {
        for theme in FigureTheme::ALL {
            let wears = |key: &str| Figure::create(theme, key).shades;
            assert!((900..1100).contains(&(0..4000).filter(|i| wears(&format!("session-{i}"))).count()), "one in four");
            // The same ones for ever
            let first: Vec<i32> = (0..30).filter(|i| wears(&format!("session-{i}"))).collect();
            assert_eq!([1, 12, 14, 18, 21, 23], first[..], "{}", theme.name());
        }
        assert!(!Figure::teacher().shades);
    }

    #[test]
    fn whoever_tests_has_only_one_pair() {
        use SessionStatus::{NeedsYou, Working};
        for theme in FigureTheme::ALL {
            let differs = |lab, status, turn| picture(theme, true, lab, status, turn) != picture(theme, false, lab, status, turn);
            assert!(differs(false, Working, 0.0) && differs(false, NeedsYou, 0.0), "{}", theme.name());
            // Those without a face get no others.
            assert_eq!(Figure::create(theme, "a").floats(), differs(true, Working, 0.0), "{}", theme.name());
        }
        for theme in [FigureTheme::Orbs, FigureTheme::Smirks, FigureTheme::Pips] {
            assert!(picture(theme, true, false, Working, 3.1) == picture(theme, false, false, Working, 3.1), "from behind: {}", theme.name());
        }
    }

    #[test]
    fn sunglasses_do_not_hide_the_line() {
        for theme in [FigureTheme::Cubes, FigureTheme::Orbs, FigureTheme::Slabs] {
            let red = |shades| {
                let is_red = |p: &&u32| matches!(p.to_be_bytes(), [_, r, g, b] if r > 200 && g < 90 && b < 110);
                picture(theme, shades, false, SessionStatus::Failed, 0.0).iter().filter(is_red).count()
            };
            assert!(red(false) > 50 && red(true) * 10 >= red(false) * 9, "{}: {} {}", theme.name(), red(true), red(false));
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
        assert_eq!((FigureTheme::Cubes, FigureTheme::Cubes), (FigureTheme::default(), FigureTheme::ALL[0]), "for whoever never chose one");
        assert_eq!(None, FigureTheme::parse(""));
        assert_eq!(Some(FigureTheme::Smirks), FigureTheme::parse("Humans"), "chosen in an older version");
        assert_eq!(None, FigureTheme::parse("Dragons"));
    }
}
