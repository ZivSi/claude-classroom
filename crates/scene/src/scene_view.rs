//! The pink room with one table per account. The wheel zooms, dragging moves, dragging with the right button (or Ctrl)
//! turns, a double-click on the floor resets. Whoever is selected comes close, and a click on the floor shows the whole room again.

mod life;
mod mouse;
mod quiet;
#[cfg(test)]
mod quiet_days;
mod walking;
#[cfg(test)]
mod days;

use crate::account_table::AccountTable;
use crate::cast::Cast;
use crate::teacher::Teacher;
use crate::failure::{Card, Offer};
use crate::figure::FigureTheme;
use crate::floor_plan::{self, Layout, Which};
use crate::iso::{Camera, Sprite, P3};
use crate::lesson::Lesson;
use crate::lounge::{self, Lounge};
use crate::phone::Phone;
use crate::place::{self, Place, Scene};
use crate::spotlight::{self, Spotlight};
use crate::table_state::TableState;
use crate::walk::{Errand, Walk};
use crate::whiteboard::Board;
use crate::{bubble, draw_order, night};
use crate::sorting::sort_by;
use classroom_core::{mission, time, Session, SessionStatus, Time};
use classroom_gfx::{Canvas, Instant, Matrix, Picture, Point, Rect, Size};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// What a click was on.
#[derive(Clone, Debug)]
pub enum SceneEvent {
    /// Someone, and if it was on one of the subagents, which one. None: the floor.
    SessionClicked(Option<Arc<Session>>, Option<String>),
    /// The sofa itself or its name was clicked, not someone on it.
    SofaClicked,
    /// The × of a ghost was pressed.
    RemoveClicked(Arc<Session>),
    /// The button on the card of a session that an error stopped.
    OfferClicked(Arc<Session>),
    /// Someone was clicked with the right button, and if it was on one of the subagents, which one.
    RenameClicked(Arc<Session>, Option<String>),
    /// The teacher, while it leads to the next one.
    TeacherClicked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SceneCursor {
    #[default]
    Default,
    Hand,
    Move,
    Turn,
}

const MAX_SCALE: f64 = 1.25;
const MIN_ZOOM: f64 = 0.4;
const MAX_ZOOM: f64 = 5.0;
/// So much of the room is above and below somebody who was clicked, in its units.
const CLOSE_HEIGHT: f64 = 390.0;
const CLOSE_SCALE: f64 = 2.2;
/// Between two pictures while something glides, in milliseconds.
const GLIDE: u64 = 16;

/// The part of the room that fills the window at zoom 1.
#[derive(Clone, Copy)]
struct Frame {
    center: Point,
    scale: f64,
}

impl Default for Frame {
    fn default() -> Frame {
        Frame { center: Point::default(), scale: 1.0 }
    }
}

/// Which spot on the floor is in the middle of the window, measured from the corner of the nearest table.
struct Anchor {
    /// The account of the table, or none for the sofa.
    account: Option<String>,
    from: P3,
}

#[derive(Clone, Copy)]
struct Click {
    time: i64,
    at: Point,
    on_floor: bool,
}

type Sessions = Vec<Arc<Session>>;

/// The view stays close to whoever is selected.
#[derive(Default)]
struct Focus {
    key: Option<String>,
    /// It glides there. Later it only follows whoever moves.
    glides: bool,
    /// The person moved the view since then.
    is_free: bool,
    /// The view came closer by itself, so it also goes back by itself.
    came: bool,
    /// It is on its way back, slower than the wheel.
    goes_back: bool,
}

pub struct SceneView {
    /// Serious mode: no sofa, no high fives, no waving, and a normal walk (`quiet.rs`). Can change at any time.
    pub serious: bool,
    /// Only without a sofa.
    pub no_sofa: bool,
    pub selected_key: Option<String>,
    /// What the person can do for whoever is selected. While it is there, the teacher says it, and whoever is selected is in a spotlight.
    pub teacher: Option<String>,
    /// The one in view has what it needs, so a click on the teacher leads to the next one. Otherwise it is only there to be read.
    pub teacher_leads: bool,
    /// Account ids in the order of their tables. Takes effect with the next `set_sessions`.
    pub table_order: Vec<String>,
    /// For the countdown on ghosts, in milliseconds. None: they stay.
    pub ghosts_stay_for: Option<i64>,
    /// Whether it gets dark in the evening.
    pub has_evenings: bool,

    /// The room is like that already, and how far those in it are, from 0 to 1.
    is_serious: bool,
    /// It has no sofa.
    is_bare: bool,
    calm: f64,
    /// Those of the last `set_sessions`, for when the sofa comes or goes.
    given: (Sessions, Sessions, Sessions),
    started: Instant,
    /// Stands still for tests: milliseconds since the start, and the time of day.
    fixed_time: Option<(i64, Time)>,
    size: Size,
    /// Pixels of the screen per unit.
    pixels: f64,
    /// Room for the header and, when details are open, for the card on the right: left, top, right, bottom.
    insets: [f64; 4],
    has_teacher: bool,
    cast: Cast,
    tables: Vec<AccountTable>,
    /// In the room as soon as there is anybody, if the person wants a sofa.
    sofa: Option<Lounge>,
    walks: Vec<Walk>,
    phone: Phone,
    board: Board,
    has_opened: bool,
    /// By session, for those that an error stopped.
    offers: HashMap<String, Offer>,
    camera: Camera,
    frame: Option<Frame>,
    /// The size of the window in the last picture, and the middle of its part for the room.
    middle: (Size, Point),
    frame_time: i64,
    zoom: f64,
    zoom_goal: f64,
    zoom_time: i64,
    /// The spot in the window that stays where it is while the zoom changes.
    zoom_at: Point,
    pan: Point,
    anchor: Option<Anchor>,
    focus: Focus,
    spotlight: Spotlight,
    adviser: Teacher,
    lesson: Option<Lesson>,
    drawn_at: i64,
    /// Seconds since the picture before, but not more than fades can use.
    passed: f64,
    /// Where everything stands. Worked out anew when something changes.
    plan: Vec<(Which, P3)>,
    /// The window size for which the arrangement was chosen, or none if something changed since.
    chosen_for: Option<Size>,
    layout: Layout,
    /// The accounts at the tables, and whether there is a sofa. If this or the layout changes, the room fades in anew instead of
    /// tables jumping about.
    arranged: (Vec<String>, bool),
    arranged_at: i64,
    reroute: bool,
    next_route: i64,
    last_scale: f64,
    last_angle: f64,

    pressed_at: Option<Point>,
    last_pointer: Point,
    /// Where the mouse was last on whoever is hovered.
    hovered_at: Point,
    is_pointer_over: bool,
    dragging: bool,
    turning: bool,
    right_button: bool,
    waiting: Option<(Sessions, Sessions, Sessions)>,
    hovered: Option<String>,
    cursor: SceneCursor,
    click: Option<Click>,
    /// Something changed since the last picture.
    is_stale: bool,
    /// The next picture should follow at once, because something glides.
    glides: bool,
    /// Somebody was moving before the last picture.
    was_moving: bool,
    interval: u64,
}

impl Default for SceneView {
    fn default() -> Self {
        Self::new()
    }
}

/// Over whoever is under the mouse: the name that the person gave it, or what it was started for.
fn hover_text(session: &Session) -> String {
    if session.nickname.is_empty() { mission::in_two_words(session) } else { session.nickname.clone() }
}

/// What stands above the tables. A whole email address is in the way: "sam@gmail.com" is "sam", and "sam · gmail" if there is another sam.
/// The only table needs no title.
fn titles(names: &[&str]) -> Vec<String> {
    if names.len() == 1 {
        return vec![String::new()];
    }
    let parts = |name: &str| name.split_once('@').filter(|p| !p.0.is_empty()).map(|(who, at)| (who.to_owned(), at.to_owned()));
    let short = |name: &str| parts(name).map_or_else(|| name.to_owned(), |p| p.0);
    let longer = |name: &str| parts(name).map_or_else(|| name.to_owned(), |(who, at)| format!("{who} · {}", at.split('.').next().unwrap_or_default()));
    let longest = |name: &str| parts(name).map_or_else(|| name.to_owned(), |(who, at)| format!("{who} · {at}"));
    let is_alone = |of: &dyn Fn(&str) -> String, name: &str| names.iter().filter(|n| of(n) == of(name)).count() == 1;
    names.iter().map(|n| if is_alone(&short, n) { short(n) } else if is_alone(&longer, n) { longer(n) } else { longest(n) }).collect()
}

impl SceneView {
    pub fn new() -> SceneView {
        SceneView {
            serious: false,
            no_sofa: false,
            selected_key: None,
            teacher: None,
            teacher_leads: false,
            table_order: Vec::new(),
            ghosts_stay_for: None,
            has_evenings: true,
            is_serious: false,
            is_bare: false,
            calm: 0.0,
            given: Default::default(),
            started: Instant::now(),
            fixed_time: None,
            size: Size::default(),
            pixels: 1.0,
            insets: [24.0, 96.0, 24.0, 24.0],
            has_teacher: false,
            cast: Cast::new(FigureTheme::default()),
            tables: Vec::new(),
            sofa: None,
            walks: Vec::new(),
            phone: Phone::new(),
            board: Board::new(),
            has_opened: false,
            offers: HashMap::new(),
            camera: Camera::new(0.0),
            frame: None,
            middle: (Size::default(), Point::default()),
            frame_time: 0,
            zoom: 1.0,
            zoom_goal: 1.0,
            zoom_time: 0,
            zoom_at: Point::default(),
            pan: Point::default(),
            anchor: None,
            focus: Focus::default(),
            spotlight: Spotlight::default(),
            adviser: Teacher::default(),
            lesson: None,
            drawn_at: 0,
            passed: 0.0,
            plan: Vec::new(),
            chosen_for: None,
            layout: Layout::default(),
            arranged: (Vec::new(), false),
            arranged_at: 0,
            reroute: false,
            next_route: 0,
            last_scale: 0.0,
            last_angle: 0.0,
            pressed_at: None,
            last_pointer: Point::default(),
            hovered_at: Point::default(),
            is_pointer_over: false,
            dragging: false,
            turning: false,
            right_button: false,
            waiting: None,
            hovered: None,
            cursor: SceneCursor::Default,
            click: None,
            is_stale: true,
            glides: false,
            was_moving: false,
            interval: 50,
        }
    }

    pub fn characters(&self) -> FigureTheme {
        self.cast.theme
    }

    /// Who sits at the tables. Takes effect with the next `set_sessions`.
    pub fn set_characters(&mut self, theme: FigureTheme) {
        self.cast = Cast::new(theme);
    }

    pub fn set_offers(&mut self, offers: HashMap<String, Offer>) {
        self.is_stale |= self.offers != offers;
        self.offers = offers;
    }

    pub fn set_insets(&mut self, left: f64, top: f64, right: f64, bottom: f64) {
        let insets = [left, top, right, bottom];
        self.is_stale |= self.insets != insets;
        self.insets = insets;
    }

    /// Whether the teacher has its own place at the top of the window, also while it says nothing.
    pub fn set_has_teacher(&mut self, on: bool) {
        self.is_stale |= self.has_teacher != on;
        self.has_teacher = on;
    }

    /// The size of the window, and how many pixels a unit has.
    pub fn resize(&mut self, size: Size, scale: f64) {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        self.is_stale |= self.size != size || self.pixels != scale;
        (self.size, self.pixels) = (size, scale);
    }

    /// Where the teacher and its bubble are in the window. Empty while they are not there.
    pub fn teacher_areas(&self) -> [Rect; 2] {
        self.adviser.areas()
    }

    /// Whether the view is not the usual one: moved, zoomed or turned.
    pub fn is_moved(&self) -> bool {
        self.zoom_goal != 1.0 || self.pan != Point::default() || self.camera.angle() != 0.0
    }

    /// For tests and measuring: time only goes on with the next call. Milliseconds since the start, and the time of day.
    pub fn set_time(&mut self, ticks: i64, now: Time) {
        self.fixed_time = Some((ticks, now));
    }

    fn ticks(&self) -> i64 {
        // It does not start at 0, so that everything that never happened was long ago.
        self.fixed_time.map_or_else(|| self.started.elapsed().as_millis() as i64, |t| t.0) + 100_000
    }

    fn seconds(&self) -> f64 {
        self.ticks() as f64 / 1000.0
    }

    fn now(&self) -> Time {
        self.fixed_time.map_or_else(time::now, |t| t.1)
    }

    fn is_empty(&self) -> bool {
        self.tables.is_empty() && self.sofa.is_none()
    }

    /// Nobody has looked for a while. With the next `set_sessions` everybody is where they belong, instead of catching up on every walk.
    pub fn skip_ahead(&mut self) {
        self.has_opened = false;
        self.walks.clear();
        self.frame = None;
        if let Some(sofa) = &mut self.sofa {
            *sofa = Lounge::new();
            sofa.rearrange(self.layout.sofa_behind);
        }
        for table in &mut self.tables {
            table.state_mut().forget_changes();
        }
    }

    /// `resting`: those who finished, for the sofa. The latest first. `kept`: those on the sofa whose chair stays free.
    pub fn set_sessions(&mut self, sessions: &[Arc<Session>], resting: &[Arc<Session>], kept: &[Arc<Session>]) {
        // Nothing may move while the person turns the room, so newcomers wait until they let go.
        if self.dragging && self.turning {
            self.waiting = Some((sessions.to_vec(), resting.to_vec(), kept.to_vec()));
            return;
        }
        self.waiting = None;
        self.given = (sessions.to_vec(), resting.to_vec(), kept.to_vec());
        let changes = self.change_mode();
        // Whoever rests is not in the room without a sofa, and whoever goes there leaves it.
        let leaving = if self.is_bare { self.leavers(sessions, resting) } else { Vec::new() };
        let going: Sessions = leaving.iter().map(|l| l.0.clone()).collect();
        let (resting, kept) = if self.is_bare { (&[][..], &going[..]) } else { (resting, kept) };
        // Where everybody was until now
        let exits: Vec<(&str, P3, P3)> = resting.iter().take(lounge::PLACES).filter_map(|s| self.exit(s.key())).collect();
        let sat = |s: &Session| self.sofa.as_ref().and_then(|sofa| sofa.spot_of(s.key()));
        let spots: Vec<(&str, usize)> = sessions.iter().filter_map(|s| Some((s.key(), sat(s)?))).collect();

        self.set_tables(sessions, kept);
        if !self.has_opened {
            self.tables.iter_mut().for_each(AccountTable::settle);
        }
        if self.is_bare || sessions.is_empty() && resting.is_empty() {
            self.sofa = None;
        } else {
            self.sofa.get_or_insert_with(Lounge::new);
        }
        self.chosen_for = None;
        self.make_plan();

        let (now, time) = (self.now(), self.seconds());
        // At the start, everybody is where they belong.
        let calm = !self.has_opened || self.size.w <= 0.0 || changes && !self.is_bare;
        let jumping: Vec<&str> = self.walks.iter().filter(|w| w.is_jumping(time)).map(|w| w.session.key()).collect();
        let newcomers = self.sofa.as_mut().map_or(Vec::new(), |sofa| sofa.invite(resting, time, calm, &jumping, &mut |s, agent| self.cast.figure(s, agent)));
        self.follow_seats(time);
        self.send_to_sofa(newcomers, &exits, calm, time);
        self.send_out(leaving, time);
        self.call_back(sessions, &spots, now, time);
        let here: Vec<&Arc<Session>> = sessions.iter().chain(resting.iter().take(lounge::PLACES)).chain(&going).collect();
        self.walks.retain(|w| here.iter().any(|s| s.key() == w.session.key()));
        // They can have a new name.
        for walk in &mut self.walks {
            if let Some(s) = here.iter().find(|s| s.key() == walk.session.key()) {
                walk.session = Arc::clone(s);
            }
        }
        self.mark_walkers();
        self.has_opened = true;
        self.cast.keep(&here);
        self.look_under_pointer();
        self.is_stale = true;
    }

    /// One table for each account, with the seats and everything else that the tables had until now.
    fn set_tables(&mut self, sessions: &[Arc<Session>], kept: &[Arc<Session>]) {
        let mut all: Vec<&Arc<Session>> = sessions.iter().chain(kept).collect();
        sort_by(&mut all, |a, b| (a.first_seen, a.key()).cmp(&(b.first_seen, b.key())));
        let mut accounts: Vec<(&str, Sessions)> = Vec::new();
        for s in all {
            match accounts.iter_mut().find(|a| a.0 == s.account_id) {
                Some(account) => account.1.push(s.clone()),
                None => accounts.push((&s.account_id, vec![s.clone()])),
            }
        }
        let free: HashSet<String> = kept.iter().map(|s| s.key().to_owned()).collect();
        // Tables keep their order, also when the session that brought an account leaves.
        let mut states: Vec<TableState> = std::mem::take(&mut self.tables).into_iter().map(AccountTable::into_state).collect();
        states.retain(|s| accounts.iter().any(|a| a.0 == s.account_id));
        for (id, _) in &accounts {
            if states.iter().all(|s| s.account_id != *id) {
                states.push(TableState::new(id));
            }
        }
        let place = |s: &TableState| self.table_order.iter().position(|id| *id == s.account_id).unwrap_or(usize::MAX);
        sort_by(&mut states, |a, b| place(a).cmp(&place(b)));
        for state in states {
            let Some((_, seated)) = accounts.iter().find(|a| a.0 == state.account_id) else { continue };
            self.tables.push(AccountTable::new(state, seated, &mut |s, agent| self.cast.figure(s, agent), &free));
        }
        let titles = titles(&self.tables.iter().map(|t| &*t.name).collect::<Vec<_>>());
        for (table, title) in self.tables.iter_mut().zip(titles) {
            (table.title, table.has_sofa) = (title, !self.is_bare);
        }
    }

    /// The key of whoever comes after this one, or before: along one side of each table, back along its other side, and then along the sofa. After
    /// the last comes the first, and so it is without anybody. There can be no sofa. A search without sorting, which would take thousands of bytes in the page.
    pub fn neighbour(&self, of: &str, sofa: &[Arc<Session>], forward: bool) -> Option<String> {
        const SIDE: i64 = 1 << 20;
        let mut all: Vec<(i64, &str)> = Vec::new();
        let mut start = 0;
        for table in &self.tables {
            for seat in table.seats() {
                let number = seat.number as i64;
                all.push((start + if seat.second { 2 * SIDE - number } else { number }, seat.session.key()));
            }
            start += 2 * SIDE;
        }
        for session in sofa.iter().take(if self.serious || self.no_sofa { 0 } else { lounge::PLACES }) {
            start += 1;
            all.push((start, session.key()));
        }
        if !forward {
            all.iter_mut().for_each(|one| one.0 = -one.0);
        }
        let mut after = all.iter().find(|one| one.1 == of).map_or(i64::MIN, |one| one.0);
        loop {
            let mut next: Option<(i64, &str)> = None;
            for one in &all {
                if one.0 > after && next.is_none_or(|next| one.0 < next.0) {
                    next = Some(*one);
                }
            }
            if next.is_some() || after == i64::MIN {
                return next.map(|one| one.1.to_owned());
            }
            after = i64::MIN;
        }
    }

    /// Who lies or sits where in the lounge right now: the key, and a number in `lounge::SPOTS`.
    pub fn sleepers(&self) -> Vec<(&str, usize)> {
        self.sofa.iter().flat_map(|s| s.sleepers()).collect()
    }

    /// Somebody goes to the lounge or back, or moves over there, or a place still grows.
    pub fn is_anybody_moving(&self) -> bool {
        !self.walks.is_empty() || self.glides || self.sofa.as_ref().is_some_and(Lounge::is_moving)
    }

    /// Call now and then. Returns true if the light has changed.
    pub fn update_light(&mut self) -> bool {
        let level = if self.has_evenings {
            let at = time::local(self.now());
            night::at(at.hour as f64 + at.minute as f64 / 60.0 + at.second as f64 / 3600.0)
        } else {
            0.0
        };
        if level == night::level() {
            return false;
        }
        night::set_level(level);
        self.is_stale = true;
        true
    }

    fn place(&self, which: Which) -> Option<&dyn Place> {
        match which {
            Which::Table(i) => self.tables.get(i).map(|t| t as &dyn Place),
            Which::Sofa => self.sofa.as_ref().map(|s| s as &dyn Place),
            Which::Board => Some(&self.board),
        }
    }

    /// All places, and where the middle of each is on the floor.
    fn places(&self) -> impl Iterator<Item = (Which, &dyn Place, P3)> {
        self.plan.iter().filter_map(|(which, floor)| Some((*which, self.place(*which)?, *floor)))
    }

    fn make_plan(&mut self) {
        self.plan = floor_plan::make(&self.tables, self.sofa.as_ref(), self.layout);
    }

    /// From a place's own coordinates to those of the room.
    fn in_room(&self, which: Which, at: P3) -> P3 {
        self.places().find(|p| p.0 == which).map_or(at, |(_, place, floor)| floor + at - place.center())
    }

    pub fn draw(&mut self, c: &mut Canvas) {
        self.catch_up();
        // Whoever walks, moves over on the sofa or glides away with the room can leave the mouse behind. Once more when they are there.
        let moves = self.is_anybody_moving();
        if std::mem::replace(&mut self.was_moving, moves) || moves {
            self.look_under_pointer();
        }
        (self.is_stale, self.glides) = (false, false);
        let window = Rect::from_size(self.size);
        c.fill_rect(night::DAY, window);
        let (time, now) = (self.seconds(), self.now());
        self.update_teacher();
        self.calm_down();
        self.update_frame();
        self.keep_place();
        self.follow_selected();
        self.update_zoom();
        self.finish_walks(time);
        self.live(time, now);
        if let Some(sofa) = &mut self.sofa {
            sofa.advance(time);
        }
        self.kick_controllers(time);
        let places = self.arrange();
        let scale = self.frame.map_or(1.0, |f| f.scale) * self.zoom * self.pixels;
        let turns = self.camera.angle() != self.last_angle;
        let still = scale == self.last_scale && !turns;
        (self.last_scale, self.last_angle) = (scale, self.camera.angle());
        // Nobody sees small bevels in a turning room, and all shapes have to be made anew for every picture of it.
        if still || turns {
            Sprite::set_coarse(scale < if turns { 1.2 } else { 0.5 });
        }
        Picture::begin(scale, still);
        self.adviser.place(self.window_part());
        let fade = ((self.ticks() - self.arranged_at) as f64 / 350.0).clamp(0.0, 1.0);
        self.draw_room(c, window, &places, time, now);
        // It comes out of the wall as it is now: in the evening, the one of the day would be a flash.
        if fade < 1.0 {
            c.fill_rect(night::floor().with_alpha(((1.0 - fade) * 255.0).round() as u8), window);
        }
        self.draw_popup(c, &places, time, now);
        Picture::end();
        self.adviser.draw(c);
        if let Some(lesson) = &self.lesson {
            lesson.draw(c, window, self.window_part());
        }
        self.interval = if self.walks.iter().any(|w| w.stand.is_none()) || self.sofa.as_ref().is_some_and(|s| s.is_moving() || s.is_playing()) {
            33
        } else if self.tables.iter().any(|t| t.is_lively(now, time)) {
            50
        } else if self.tables.iter().any(|t| t.is_anybody_awake(now)) {
            125
        } else {
            200 // They only breathe.
        };
        if self.is_calming() || self.lesson.is_some() || self.adviser.is_lively() || self.spotlight.is_moving() {
            self.interval = self.interval.min(50);
        } else if self.adviser.is_here() {
            self.interval = self.interval.min(100); // It blinks.
        }
    }

    /// The teacher explains this once, in front of everything else, until the person clicks.
    pub fn teach(&mut self, words: &str) {
        if self.lesson() == Some(words) {
            return;
        }
        (self.lesson, self.is_stale) = (Some(Lesson::new(words)), true);
    }

    /// The teacher comes to the front, and the page shows a board beside it until it ends the lesson.
    pub fn teach_beside(&mut self, words: &str) {
        (self.lesson, self.is_stale) = (Some(Lesson::with_board(words)), true);
    }

    /// What it explains right now.
    pub fn lesson(&self) -> Option<&str> {
        self.lesson.as_ref().filter(|l| l.is_open()).map(Lesson::words)
    }

    /// Returns whether there was one.
    pub fn end_lesson(&mut self) -> bool {
        let is_open = self.lesson().is_some();
        self.lesson.iter_mut().for_each(Lesson::end);
        self.is_stale |= is_open;
        is_open
    }

    /// The light and the teacher come, change or leave.
    fn update_teacher(&mut self) {
        let now = self.ticks();
        // After a long time without pictures, they still fade.
        let seconds = 0.05f64.min((now - self.drawn_at) as f64 / 1000.0).max(0.0);
        (self.drawn_at, self.passed) = (now, seconds);
        let chosen = self.shown_key().filter(|_| self.teacher.is_some());
        // Whoever needs nobody only waves hello.
        let needs = |s: &Session| {
            let is_it = chosen == Some(s.key()) || s.agents.iter().any(|a| Some(&*a.id) == chosen);
            is_it && matches!(s.status_at(time::now()), SessionStatus::NeedsYou | SessionStatus::Failed)
        };
        let needs_person = chosen.is_some() && self.tables.iter().any(|t| t.seats().iter().any(|seat| needs(&seat.session)));
        let chosen = chosen.map(str::to_owned);
        self.spotlight.update(chosen.as_deref(), needs_person, seconds);
        self.adviser.update(self.teacher.as_deref(), seconds, now as f64 / 1000.0);
        self.lesson.take_if(|l| !l.update(seconds, now as f64 / 1000.0));
    }

    fn draw_room(&self, c: &mut Canvas, window: Rect, places: &[(Which, Matrix)], time: f64, now: Time) {
        let camera = self.camera;
        // Whoever looks closely at one table does not have to wait for the others. Shadows reach a little further.
        let shown: Vec<(Which, &dyn Place, Matrix, Scene)> = places
            .iter()
            .filter_map(|(which, matrix)| {
                let (place, visible) = (self.place(*which)?, window.transform(matrix.invert()?));
                let reach = place.bounds(camera);
                let reach = Rect::new(reach.x - 90.0, reach.y - 90.0, reach.w + 180.0, reach.h + 200.0);
                let strip = self.strip_end().and_then(|end| Some((matrix.invert()?.apply(Point::new(0.0, end)).y, self.adviser.presence())));
                visible.intersects(reach).then_some((*which, place, *matrix, Scene { camera, time, now, visible, strip }))
            })
            .collect();
        for (_, place, matrix, _) in &shown {
            c.with_transform(*matrix, |c| place.draw_shadow(c, camera));
        }
        let view = self.view();
        if !places.is_empty() {
            self.draw_parts(c, &shown, view, time);
        }
        spotlight::draw_dark(c, window);
        if night::level() > 0.0 {
            for (_, place, matrix, scene) in &shown {
                c.with_transform(*matrix, |c| place.draw_light(c, scene));
            }
        }
        spotlight::draw_light(c);
        let part = self.window_part();
        self.adviser.draw_ground(c, part, self.size.w);
        for (_, place, matrix, scene) in &shown {
            // Where the room is moved behind the title of the window, half a name says nothing either. In the whole room it begins right below.
            let top = matrix.apply(place.plate_area(camera).top_left()).y;
            let opacity = place::below(top + 1.0, part.y) * scene.shows(place.plate_area(camera).y + 1.0);
            c.with_opacity(opacity, |c| c.with_transform(*matrix, |c| place.draw_plate(c, camera, now)));
        }
        let (selected, hovered) = (self.selected_key.as_deref(), self.hovered.as_deref());
        for (_, place, matrix, scene) in &shown {
            c.with_transform(*matrix, |c| place.draw_labels(c, scene, selected, hovered, self.ghosts_stay_for));
        }
        if !places.is_empty() {
            for (at, i) in self.walkers(time) {
                let walk = &self.walks[i];
                if walk.errand != Errand::None {
                    self.draw_stroller(c, view, walk, at, time, now);
                } else if !walk.back {
                    let (key, tag) = (Some(walk.session.key()), self.walker_tag(at));
                    let top = view.apply(tag.top_left()).y;
                    let hidden = self.strip_end().map_or(0.0, |end| self.adviser.presence() * (1.0 - place::below(top, end)));
                    c.with_opacity((1.0 - hidden) * walk.shown(time), |c| {
                        c.with_transform(view, |c| lounge::draw_tag(c, tag, &walk.session, now, key == selected, key == hovered))
                    });
                }
            }
        }
    }

    /// What the mouse shows above whoever is under it.
    fn draw_popup(&self, c: &mut Canvas, places: &[(Which, Matrix)], time: f64, now: Time) {
        let Some(key) = self.hovered.as_deref().filter(|_| !self.dragging) else { return };
        match self.failure_card(places) {
            Some((_, card)) => card.draw(c, card.button.is_some_and(|b| b.contains(self.last_pointer))),
            None => self.draw_mission(c, places, key, time, now),
        }
    }

    /// Where the strip of the teacher ends in the window. None: it is not there.
    fn strip_end(&self) -> Option<f64> {
        let part = self.window_part();
        (self.adviser.areas()[0].w > 0.0).then(|| part.y + Teacher::strip(part))
    }

    /// Who is on the way, and where. The farthest first.
    fn walkers(&self, time: f64) -> Vec<(P3, usize)> {
        let mut walkers: Vec<(P3, usize)> = self.walks.iter().enumerate().map(|(i, w)| (w.position(time).0, i)).collect();
        sort_by(&mut walkers, |a, b| self.camera.depth(a.0).total_cmp(&self.camera.depth(b.0)));
        walkers
    }

    /// Everything that stands on the floor or walks there, from far to near.
    fn draw_parts(&self, c: &mut Canvas, shown: &[(Which, &dyn Place, Matrix, Scene)], view: Matrix, time: f64) {
        let mut walkers = self.walkers(time);
        // Inside the L, the sofa draws them together with its beanbags.
        let sofa_corner = self.in_room(Which::Sofa, P3::default());
        let mut visitors = Vec::new();
        if self.sofa.is_some() {
            walkers.retain(|(at, i)| {
                let own = *at - sofa_corner;
                let corner = self.sofa.as_ref().and_then(|s| s.corner_at(own));
                if let Some(corner) = corner {
                    visitors.push((corner, own, *i));
                }
                corner.is_none()
            });
        }
        let draw_walk = |c: &mut Canvas, i: usize| {
            let walk = &self.walks[i];
            walk.draw(c, self.camera, time, sofa_corner + lounge::SPOTS[walk.spot].at);
        };
        let mut floors = Vec::new();
        // Whose part it is, and which one of its parts
        let mut parts: Vec<(usize, usize)> = Vec::new();
        for (owner, (which, place, ..)) in shown.iter().enumerate() {
            let first = floors.len();
            place.parts(&mut floors);
            let corner = self.in_room(*which, P3::default());
            for floor in &mut floors[first..] {
                *floor = floor.translate(Point::new(corner.x, corner.y));
            }
            parts.extend((0..floors.len() - first).map(|i| (owner, i)));
        }
        for (at, i) in &walkers {
            let at = self.beside_chair(self.walks[*i].session.key(), *at);
            floors.push(Rect::new(at.x - 6.0, at.y - 6.0, 12.0, 12.0));
            parts.push((shown.len(), *i));
        }
        for i in draw_order::sort(&floors, self.camera) {
            let (owner, index) = parts[i];
            let Some((which, place, matrix, scene)) = shown.get(owner) else {
                c.with_transform(view, |c| draw_walk(c, index));
                continue;
            };
            c.with_transform(*matrix, |c| match (&self.sofa, which) {
                (Some(sofa), Which::Sofa) => {
                    let visitors: Vec<(P3, usize)> = visitors.iter().filter(|v| v.0 == index).map(|v| (v.1, v.2)).collect();
                    sofa.draw(index, c, scene, &visitors, &|c, i| {
                        let shift = self.camera.project(sofa_corner);
                        c.with_transform(Matrix::translate(-shift.x, -shift.y), |c| draw_walk(c, i));
                    })
                }
                _ => place.draw_part(index, c, scene),
            });
        }
    }

    fn walker_tag(&self, at: P3) -> Rect {
        let at = self.camera.project(at);
        Rect::new(at.x - 48.0, at.y + 16.0, 96.0, 36.0)
    }

    fn draw_mission(&self, c: &mut Canvas, places: &[(Which, Matrix)], key: &str, time: f64, now: Time) {
        let [_, top, right, _] = self.insets;
        let room = Rect::from_size(self.size).deflate_sides(8.0, top, right.min(self.size.w / 2.0).max(8.0), 8.0);
        let taken = self.adviser.areas();
        if let Some(walk) = self.walks.iter().find(|w| w.session.key() == key) {
            let (at, size, _) = walk.position(time);
            let tip = self.camera.project(at) + Point::new(0.0, -165.0 * size);
            bubble::draw_mission(c, self.view(), tip, &hover_text(&walk.session), room, &taken);
            return;
        }
        for (which, matrix) in places {
            let tip = self.place(*which).and_then(|p| p.mission_tip(self.camera, key, now));
            if let (Some(tip), Some(session)) = (tip, self.find_session(key)) {
                bubble::draw_mission(c, *matrix, tip, &hover_text(session), room, &taken);
                return;
            }
        }
    }

    /// The card of whoever is under the mouse, if an error stopped them.
    fn failure_card(&self, places: &[(Which, Matrix)]) -> Option<(Arc<Session>, Card)> {
        let (key, now) = (self.hovered.as_deref()?, self.now());
        let session = self.find_session(key).filter(|s| s.status_at(now) == SessionStatus::Failed)?;
        let tip = places.iter().find_map(|(which, matrix)| Some(matrix.apply(self.place(*which)?.mission_tip(self.camera, key, now)?)))?;
        let [_, _, right, _] = self.insets;
        let top = self.strip_end().map_or(82.0, |end| end + 4.0);
        let room = Rect::new(12.0, top, (self.size.w - right - 12.0).max(0.0), (self.size.h - top - 12.0).max(0.0));
        let offer = self.offers.get(key).cloned().unwrap_or_default();
        Some((session.clone(), Card::new(tip, session.failure()?, &offer, room)))
    }

    /// Whether this session is in the room.
    pub fn has(&self, key: &str) -> bool {
        self.find_session(key).is_some()
    }

    fn find_session(&self, key: &str) -> Option<&Arc<Session>> {
        let mut seated = self.tables.iter().flat_map(|t| t.seats()).map(|s| &s.session);
        let leaves = || self.walks.iter().filter(|w| w.leaves).map(|w| &w.session).find(|s| s.key() == key);
        seated.find(|s| s.key() == key).or_else(|| self.sofa.as_ref()?.guest(key)).or_else(leaves)
    }

    /// From a place's own screen coordinates to those of the room. The floor turns as one solid piece: the distances between
    /// tables never change.
    fn offset(&self, place: &dyn Place, floor: P3) -> Point {
        self.camera.project(floor) - self.camera.project(place.center())
    }

    /// The parts of the picture of the room that the places need.
    fn areas(&self) -> impl Iterator<Item = Rect> + '_ {
        self.places().map(|(_, place, floor)| place.bounds(self.camera).translate(self.offset(place, floor)))
    }

    /// What is not covered by the header or a card.
    /// The part of the window for the room.
    fn space(&self) -> Rect {
        let part = self.window_part();
        part.deflate_sides(0.0, if self.has_teacher { Teacher::strip(part) } else { 0.0 }, 0.0, 0.0)
    }

    /// The part of the window that nothing covers.
    fn window_part(&self) -> Rect {
        let [left, top, right, bottom] = self.insets;
        Rect::from_size(self.size).deflate_sides(left, top, right, bottom)
    }

    /// From each place's own screen coordinates to the window. Farthest table first, because nearer ones cover it.
    fn arrange(&self) -> Vec<(Which, Matrix)> {
        let space = self.space();
        if self.is_empty() || space.w <= 0.0 || space.h <= 0.0 || self.frame.is_none() {
            return Vec::new();
        }
        let view = self.view();
        // Not while the size changes, or everything would tremble.
        let is_still = view.m11 * self.pixels == self.last_scale && self.camera.angle() == self.last_angle;
        let on_pixel = |d: f64| if is_still { (d * self.pixels).round_ties_even() / self.pixels } else { d };
        let mut all: Vec<(f64, Which, Matrix)> = self
            .places()
            .map(|(which, place, floor)| {
                let offset = self.offset(place, floor);
                let m = Matrix::translate(offset.x, offset.y) * view;
                (self.camera.depth(floor), which, Matrix { dx: on_pixel(m.dx), dy: on_pixel(m.dy), ..m })
            })
            .collect();
        sort_by(&mut all, |a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|(_, which, matrix)| (which, matrix)).collect()
    }

    /// From the room to the window.
    fn view(&self) -> Matrix {
        let frame = self.frame.unwrap_or_default();
        let (scale, middle) = (frame.scale * self.zoom, self.space().center() + self.pan);
        Matrix::translate(-frame.center.x, -frame.center.y) * Matrix::scale(scale, scale) * Matrix::translate(middle.x, middle.y)
    }

    /// Whether the room is arranged like this already.
    fn is_arranged(&self, layout: Layout) -> bool {
        let (accounts, sofa) = &self.arranged;
        layout == self.layout && *sofa == self.sofa.is_some() && accounts.iter().map(String::as_str).eq(self.tables.iter().map(|t| t.account_id()))
    }

    /// Chooses again how the tables stand, for a window of this size.
    fn rearrange(&mut self, window: Size) {
        let layout = floor_plan::choose(&self.tables, self.sofa.as_ref(), Size::new(window.w.max(1.0), window.h.max(1.0)), MAX_SCALE);
        if self.is_arranged(layout) {
            return;
        }
        let old = std::mem::replace(&mut self.layout, layout);
        self.board.size = layout.board_size;
        if self.is_arranged(Layout { board: layout.board, board_size: layout.board_size, ..old }) {
            // Only the whiteboard has another place. The others stay where they are, and the view glides.
            self.make_plan();
            self.leave_missing_board();
            (self.glides, self.reroute) = (true, true);
            return;
        }
        if let Some(sofa) = &mut self.sofa {
            sofa.rearrange(layout.sofa_behind);
        }
        self.arranged = (self.tables.iter().map(|t| t.account_id().to_owned()).collect(), self.sofa.is_some());
        self.arranged_at = self.ticks();
        self.make_plan();
        self.frame = None;
        self.move_walks();
    }

    /// Moves the view towards showing the whole room. It holds still while the person turns the room, because a
    /// real room does not change its size either, and glides into place when they let go.
    fn update_frame(&mut self) {
        let now = self.ticks();
        let seconds = 0.1f64.min((now - self.frame_time) as f64 / 1000.0);
        self.frame_time = now;
        let space = self.space();
        if self.is_empty() || space.w <= 0.0 || space.h <= 0.0 {
            self.frame = None;
            return;
        }
        self.stay_put(space.center());
        if self.frame.is_some() && self.dragging && self.turning {
            return;
        }
        // The details card only pushes the room aside: that is no reason to move tables.
        let window = Rect::from_size(self.size).deflate_sides(24.0, 96.0, 24.0, 24.0).size();
        if self.chosen_for != Some(window) {
            self.chosen_for = Some(window);
            self.rearrange(window);
        }
        let mut growing = false;
        for table in &mut self.tables {
            growing |= table.grow(seconds);
        }
        growing |= self.sofa.as_mut().is_some_and(|s| s.grow(seconds));
        if growing {
            self.make_plan();
            self.glides = true;
        }
        self.reroute_walks(growing);
        let time = self.seconds();
        for walk in self.walks.iter_mut().filter(|w| w.is_held() && self.selected_key.as_deref() != Some(w.session.key())) {
            walk.let_go(time);
        }

        let Some(all) = self.areas().reduce(|a, b| a.union(b)) else { return };
        let goal = Frame { center: all.center(), scale: MAX_SCALE.min((space.w / all.w).min(space.h / all.h)) };
        let step = 1.0 - (-seconds * 6.0).exp();
        self.frame = match self.frame {
            Some(old) if (old.scale / goal.scale - 1.0).abs() >= 0.001 || old.center.distance(goal.center) >= 0.5 => {
                // Smoother than the timer, and only for as long as the view moves.
                self.glides = true;
                Some(Frame { center: old.center + (goal.center - old.center) * step, scale: old.scale + (goal.scale - old.scale) * step })
            }
            _ => Some(goal),
        };
    }

    /// A card opens or closes, or the teacher comes: the room is where it was, and glides aside from there instead of jumping.
    fn stay_put(&mut self, middle: Point) {
        let (size, before) = std::mem::replace(&mut self.middle, (self.size, middle));
        let zoom = self.zoom;
        let Some(frame) = self.frame.as_mut().filter(|_| size == self.size && before != middle) else { return };
        frame.center += (middle - before) / (frame.scale * zoom);
        self.set_anchor();
    }

    /// Comes close to whoever is selected, and shows the whole room again when nobody is.
    fn follow_selected(&mut self) {
        if self.focus.key.as_deref() != self.shown_key() {
            let (came, key) = (self.focus.came, self.shown_key().map(str::to_owned));
            let is_nobody = key.is_none();
            self.focus = Focus { key, glides: !is_nobody, came, ..Focus::default() };
            if came && is_nobody {
                self.focus = Focus { goes_back: true, ..Focus::default() };
                self.zoom_goal = 1.0;
                if self.zoom == 1.0 {
                    self.set_pan(Point::default());
                }
            }
        }
        let now = self.ticks();
        let seconds = 0.05f64.min((now - self.zoom_time) as f64 / 1000.0);
        let (Some(key), Some(frame), false) = (&self.focus.key, self.frame, self.focus.is_free) else { return };
        let time = self.seconds();
        let walker = self.walks.iter().find(|w| w.session.key() == key).map(|w| self.camera.project(w.position(time).0) + Point::new(0.0, -70.0));
        let seated = || self.places().find_map(|(_, place, floor)| Some(place.middle_of(self.camera, key)? + self.offset(place, floor)));
        let Some(at) = walker.or_else(seated) else { return };
        let close = CLOSE_SCALE.min(self.space().h / CLOSE_HEIGHT);
        let goal = (close / frame.scale).clamp(1.3, MAX_ZOOM);
        let old = frame.scale * self.zoom;
        let away = (at - frame.center) * old + self.pan;
        let arrived = (self.zoom / goal - 1.0).abs() < 0.003 && away.distance(Point::default()) < 0.5;
        if arrived && !self.focus.glides {
            return;
        }
        self.focus.came = true;
        let step = if arrived { 1.0 } else { 1.0 - (-seconds * 7.0).exp() };
        self.zoom *= (goal / self.zoom).powf(step);
        self.zoom_goal = self.zoom;
        // They come to the middle on a straight line.
        self.set_pan(away * (1.0 - step) - (at - frame.center) * (frame.scale * self.zoom));
        self.glides |= !arrived;
        if arrived {
            self.focus.glides = false;
            self.look_under_pointer();
        }
    }

    /// The person moves the view: from now on it stays where they want it.
    fn let_view_go(&mut self) {
        (self.focus.is_free, self.focus.goes_back) = (true, false);
    }

    /// Moves the zoom a step towards its goal.
    fn update_zoom(&mut self) {
        let now = self.ticks();
        let seconds = 0.05f64.min((now - self.zoom_time) as f64 / 1000.0);
        self.zoom_time = now;
        if self.zoom == self.zoom_goal {
            return;
        }
        let zoom = if (self.zoom / self.zoom_goal - 1.0).abs() < 0.003 {
            self.zoom_goal
        } else {
            self.zoom * (self.zoom_goal / self.zoom).powf(1.0 - (-seconds * if self.focus.goes_back { 7.0 } else { 16.0 }).exp())
        };
        let pan = if self.zoom_goal == 1.0 {
            // Ends with the whole room in the middle, so that it also stays in sight when somebody comes or goes.
            self.pan * ((zoom - 1.0) / (self.zoom - 1.0))
        } else {
            // Keep the spot under the pointer where it is.
            self.pan - (self.zoom_at - self.space().center() - self.pan) * (zoom / self.zoom - 1.0)
        };
        self.zoom = zoom;
        self.set_pan(pan);
        if self.zoom != self.zoom_goal {
            self.glides = true;
        } else if self.is_pointer_over && !self.dragging {
            self.hovered = self.hit(self.last_pointer).map(|s| s.key().to_owned()); // Somebody else may be under the pointer now.
        }
    }

    /// Glides closer or further away. `at` stays in place.
    fn zoom_by(&mut self, factor: f64, at: Point) {
        let mut goal = (self.zoom_goal * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        // Stops at the whole room on the way past it.
        if (goal - 1.0).abs() < 0.001 || (goal - 1.0) * (self.zoom_goal - 1.0) < 0.0 {
            goal = 1.0;
        }
        if goal == self.zoom_goal || goal.is_nan() {
            return;
        }
        self.let_view_go();
        (self.zoom_goal, self.zoom_at) = (goal, at);
        self.is_stale = true;
    }

    /// The whole room again, from its usual side.
    pub fn show_all(&mut self) {
        (self.zoom, self.zoom_goal, self.pan, self.anchor, self.camera) = (1.0, 1.0, Point::default(), None, Camera::new(0.0));
        self.let_view_go();
        self.is_stale = true;
    }

    /// Moves the view. There is always a table or the sofa in the window.
    fn set_pan(&mut self, pan: Point) {
        let frame = self.frame.unwrap_or_default();
        let scale = frame.scale * self.zoom;
        let space = self.space();
        // The spot of the room that would be in the middle of the window
        let middle = frame.center - pan / scale;
        let nearest = self
            .areas()
            .map(|a| {
                let a = a.inflate_xy(space.w * 0.3 / scale, space.h * 0.3 / scale);
                Point::new(middle.x.max(a.x).min(a.right()), middle.y.max(a.y).min(a.bottom()))
            })
            .min_by(|a, b| a.distance(middle).total_cmp(&b.distance(middle)));
        self.pan = match nearest {
            Some(nearest) if nearest != middle => (frame.center - nearest) * scale,
            _ => pan,
        };
        self.set_anchor();
    }

    fn set_anchor(&mut self) {
        let before = self.anchor.take();
        let Some(frame) = self.frame else { return };
        if (self.zoom == 1.0 && self.pan == Point::default()) || self.is_empty() {
            return;
        }
        let middle = Camera::floor_at(frame.center - self.pan / (frame.scale * self.zoom));
        let middle = Camera::new(-self.camera.angle()).rotate(middle);
        let far = |p: P3| (p - middle).dot(p - middle);
        let Some((which, place, floor)) = self.places().filter(|p| p.0 != Which::Board).min_by(|a, b| far(a.2).total_cmp(&far(b.2))) else { return };
        let from = middle - (floor - place.center());
        let name = self.account_of(which);
        // This happens in every picture, so the name is used again.
        let account = before.map(|a| a.account).filter(|a| a.as_deref() == name).unwrap_or_else(|| name.map(str::to_owned));
        self.anchor = Some(Anchor { account, from });
    }

    fn account_of(&self, which: Which) -> Option<&str> {
        match which {
            Which::Table(i) => self.tables.get(i).map(AccountTable::account_id),
            Which::Sofa | Which::Board => None,
        }
    }

    /// Whoever looks at a part of the room goes on looking at it, also when tables come, grow or make room, when the window changes
    /// its size, and while the room turns.
    fn keep_place(&mut self) {
        let (Some(anchor), Some(frame)) = (&self.anchor, self.frame) else { return };
        let Some(corner) = self.places().find(|p| self.account_of(p.0) == anchor.account.as_deref()).map(|(_, place, floor)| floor - place.center()) else { return };
        self.set_pan((frame.center - self.camera.project(corner + anchor.from)) * (frame.scale * self.zoom));
    }

    /// How long after the last picture the next one should follow. None: nothing moves in an empty room.
    pub fn next_frame(&self) -> Option<Duration> {
        (!self.is_empty() || self.adviser.is_here() || self.lesson.is_some()).then(|| Duration::from_millis(if self.glides { GLIDE } else { self.interval }))
    }

    /// Whether something changed since the last picture, so that it should not wait for `next_frame`.
    pub fn needs_draw(&self) -> bool {
        self.is_stale || self.has_switched() || !self.adviser.says(self.teacher.as_deref())
    }

    /// When the window is minimised, nobody needs images of anything.
    pub fn forget_pictures(&mut self) {
        Picture::forget_all();
    }
}

#[cfg(test)]
mod tests {
    use super::titles;

    #[test]
    fn no_table_shows_an_email_address() {
        assert_eq!(vec![""], titles(&["sam@gmail.com"]));
        assert_eq!(vec!["sam", "kim", "Work"], titles(&["sam@gmail.com", "kim@gmail.com", "Work"]));
        assert_eq!(vec!["sam · gmail", "sam · shop", "kim"], titles(&["sam@gmail.com", "sam@shop.com", "kim@shop.com"]));
        assert_eq!(vec!["sam · shop.com", "sam · shop.org"], titles(&["sam@shop.com", "sam@shop.org"]));
        assert_eq!(vec!["", "@odd"], titles(&["", "@odd"]));
    }
}
